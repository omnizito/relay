use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Agent {
    #[default]
    ChatGpt,
    Claude,
    Gemini,
}
pub const AGENTS: [Agent; 3] = [Agent::ChatGpt, Agent::Claude, Agent::Gemini];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Auth {
    Checking,
    Missing,
    Out,
    Connected,
    Other,
    Unknown,
}
impl Auth {
    pub fn label(self) -> &'static str {
        match self {
            Self::Missing => "Install",
            Self::Checking => "Checking",
            Self::Out => "Sign in",
            Self::Connected => "Signed in",
            Self::Other => "Other login",
            Self::Unknown => "Check login",
        }
    }
}

impl Agent {
    pub fn name(self) -> &'static str {
        match self {
            Self::ChatGpt => "ChatGPT",
            Self::Claude => "Claude",
            Self::Gemini => "Gemini",
        }
    }
    pub fn cli(self) -> &'static str {
        match self {
            Self::ChatGpt => "Codex",
            Self::Claude => "Claude Code",
            Self::Gemini => "Antigravity",
        }
    }
    pub fn url(self) -> &'static str {
        match self {
            Self::ChatGpt => "https://developers.openai.com/codex/cli/",
            Self::Claude => "https://code.claude.com/docs/en/setup",
            Self::Gemini => "https://antigravity.google/docs/cli/",
        }
    }
    pub fn exe(self) -> &'static str {
        match self {
            Self::ChatGpt => "codex",
            Self::Claude => "claude",
            Self::Gemini => "agy",
        }
    }
    pub fn locate(self) -> Option<PathBuf> {
        let home = dirs::home_dir()?;
        let local = dirs::data_local_dir()?;
        let mut paths = Vec::new();
        if cfg!(windows) {
            paths.extend([
                local.join("Programs/OpenAI/Codex/bin"),
                home.join(".local/bin"),
                local.join("agy/bin"),
            ]);
        } else {
            paths.extend([
                home.join(".local/bin"),
                home.join(".agy/bin"),
                PathBuf::from("/opt/homebrew/bin"),
            ]);
        }
        paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
        // Never resolve executables from the selected project or relative PATH entries.
        let name = format!("{}{}", self.exe(), env::consts::EXE_SUFFIX);
        paths
            .into_iter()
            .filter(|p| p.is_absolute())
            .map(|p| p.join(&name))
            .find(|p| p.is_file())
    }
    pub(crate) fn query(
        self,
        project: Option<&Path>,
        args: &[&str],
    ) -> std::result::Result<std::process::Output, Auth> {
        self.query_with_home(project, args, None)
    }

    pub(crate) fn query_with_home(
        self,
        project: Option<&Path>,
        args: &[&str],
        codex_home: Option<&Path>,
    ) -> std::result::Result<std::process::Output, Auth> {
        let Some(path) = self.locate() else {
            return Err(Auth::Missing);
        };
        let mut cmd = Command::new(path);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = project.map(Path::to_owned).or_else(dirs::data_local_dir) {
            cmd.current_dir(dir);
        }
        for key in API_ENV {
            cmd.env_remove(key);
        }
        if let Some(home) = codex_home {
            cmd.env("CODEX_HOME", home);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let Ok(mut child) = cmd.spawn() else {
            return Err(Auth::Unknown);
        };
        // Model catalogs are larger than the OS pipe buffer. Drain both streams
        // while waiting so slow or unavailable clients cannot block startup.
        use std::io::Read;
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let out = thread::spawn(move || {
            let mut b = Vec::new();
            let _ = stdout.take(12 * 1024 * 1024).read_to_end(&mut b);
            b
        });
        let err = thread::spawn(move || {
            let mut b = Vec::new();
            let _ = stderr.take(512 * 1024).read_to_end(&mut b);
            b
        });
        let start = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if start.elapsed() < Duration::from_secs(12) => {
                    thread::sleep(Duration::from_millis(70))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Auth::Unknown);
                }
            }
        };
        if !status.success() {
            return Err(if status.code() == Some(1) {
                Auth::Out
            } else {
                Auth::Unknown
            });
        }
        Ok(std::process::Output {
            status,
            stdout: out.join().unwrap_or_default(),
            stderr: err.join().unwrap_or_default(),
        })
    }
    pub fn probe(self, project: Option<&Path>) -> Auth {
        self.probe_with_home(project, None)
    }

    pub(crate) fn probe_in_codex_home(self, home: &Path) -> Auth {
        self.probe_with_home(Some(home), Some(home))
    }

    fn probe_with_home(self, project: Option<&Path>, codex_home: Option<&Path>) -> Auth {
        let args: &[&str] = match self {
            Self::ChatGpt => &["login", "status"],
            Self::Claude => &["auth", "status", "--json"],
            Self::Gemini => &["--settings", r#"{"modelProvider":""}"#, "login", "--status"],
        };
        let output = match self.query_with_home(project, args, codex_home) {
            Ok(o) => o,
            Err(a) => return a,
        };
        self.classify(&output.stdout, &output.stderr)
    }
    pub fn models(self) -> Vec<(String, String)> {
        match self {
            Self::ChatGpt => {
                let Ok(out) = self.query(
                    None,
                    &[
                        "-c",
                        r#"forced_login_method="chatgpt""#,
                        "-c",
                        r#"model_provider="openai""#,
                        "debug",
                        "models",
                    ],
                ) else {
                    return vec![];
                };
                let Ok(json) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
                    return vec![];
                };
                json["models"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|v| v["visibility"] == "list")
                    .filter_map(|v| {
                        let id = v["slug"].as_str()?;
                        Some((
                            id.into(),
                            v["display_name"].as_str().unwrap_or(id).to_owned(),
                        ))
                    })
                    .collect()
            }
            Self::Claude => ["Sonnet", "Opus", "Haiku"]
                .into_iter()
                .map(|name| (name.to_lowercase(), name.to_owned()))
                .collect(),
            Self::Gemini => {
                let Ok(out) =
                    self.query(None, &["--settings", r#"{"modelProvider":""}"#, "models"])
                else {
                    return vec![];
                };
                String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .filter_map(|line| {
                        let (id, label) = line.split_once('\t')?;
                        (!id.is_empty()
                            && !label.trim().is_empty()
                            && id.bytes().all(|c| {
                                c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.')
                            }))
                        .then(|| (id.to_string(), label.trim().to_owned()))
                    })
                    .collect()
            }
        }
    }
    fn classify(self, stdout: &[u8], stderr: &[u8]) -> Auth {
        let text = format!(
            "{} {}",
            String::from_utf8_lossy(stdout),
            String::from_utf8_lossy(stderr)
        )
        .to_lowercase();
        if text.contains("api key") || text.contains("api_key") || text.contains("api-key") {
            return Auth::Other;
        }
        match self {
            Self::ChatGpt => {
                if text.contains("logged in using chatgpt") {
                    Auth::Connected
                } else {
                    Auth::Unknown
                }
            }
            Self::Claude => {
                let Ok(v) = serde_json::from_slice::<serde_json::Value>(stdout) else {
                    return Auth::Unknown;
                };
                if v["loggedIn"] != true {
                    Auth::Out
                } else if v["authMethod"] == "claude.ai" && v["apiProvider"] == "firstParty" {
                    Auth::Connected
                } else {
                    Auth::Other
                }
            }
            Self::Gemini => {
                if text.contains("google oauth") && text.contains("signed in as") {
                    Auth::Connected
                } else {
                    Auth::Unknown
                }
            }
        }
    }
    pub fn login_args(self) -> &'static [&'static str] {
        match self {
            Self::ChatGpt => &[
                "-c",
                r#"forced_login_method="chatgpt""#,
                "-c",
                r#"model_provider="openai""#,
                "login",
            ],
            Self::Claude => &["auth", "login", "--claudeai"],
            Self::Gemini => &["--settings", r#"{"modelProvider":""}"#, "login"],
        }
    }
    /// Opens the client's own sign-in in a visible console window.
    pub fn login(self) -> Result<()> {
        let Some(exe) = self.locate() else {
            bail!("Install {} first, then refresh.", self.cli())
        };
        console::spawn(&exe, self.login_args(), dirs::home_dir().as_deref(), None).map(drop)
    }

    pub(crate) fn login_in_codex_home(self, home: &Path) -> Result<()> {
        let exe = self.locate().context("Install Codex first, then refresh")?;
        console::spawn(&exe, self.login_args(), Some(home), Some(home)).map(drop)
    }

    pub(crate) fn open_console(self, args: &[&str], folder: &Path) -> Result<()> {
        let exe = self.locate().context("Install the provider CLI first")?;
        console::spawn(&exe, args, Some(folder), None).map(drop)
    }

    pub(crate) fn open_temporary_console(
        self,
        args: &[&str],
        folder: tempfile::TempDir,
    ) -> Result<()> {
        let exe = self.locate().context("Install the provider CLI first")?;
        let process = console::spawn(&exe, args, Some(folder.path()), None)?;
        thread::spawn(move || {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::System::Threading::{INFINITE, WaitForSingleObject};
            unsafe { WaitForSingleObject(process.as_raw_handle(), INFINITE) };
            drop(folder);
        });
        Ok(())
    }
}

/// Starts a program in its own console window. std::process::Command always passes the
/// parent's standard handles, and a windowed app has none, so the child would get no
/// usable input or output and exit at once. CreateProcessW without STARTF_USESTDHANDLES
/// lets the new console provide them.
#[cfg(windows)]
mod console {
    use super::API_ENV;
    use anyhow::{Result, bail};
    use std::{
        ffi::OsStr,
        os::windows::{
            ffi::OsStrExt,
            io::{FromRawHandle, OwnedHandle},
        },
        path::Path,
    };
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            CREATE_NEW_CONSOLE, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, PROCESS_INFORMATION,
            STARTUPINFOW,
        },
    };

    fn wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain([0]).collect()
    }

    // MSVC command-line quoting, as the C runtime parses it back into argv.
    pub(super) fn quote(arg: &str, out: &mut String) {
        if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
            out.push_str(arg);
            return;
        }
        out.push('"');
        let mut slashes = 0;
        for c in arg.chars() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
                    slashes = 0;
                }
                _ => {
                    out.extend(std::iter::repeat_n('\\', slashes));
                    slashes = 0;
                }
            }
            if c != '\\' {
                out.push(c);
            }
        }
        out.extend(std::iter::repeat_n('\\', slashes * 2));
        out.push('"');
    }

    // The current environment without API keys, so sign-in uses the subscription.
    pub(super) fn environment(codex_home: Option<&Path>) -> Vec<u16> {
        let mut block = Vec::new();
        for (key, value) in std::env::vars_os() {
            if API_ENV.iter().any(|k| key.eq_ignore_ascii_case(k))
                || (codex_home.is_some() && key.eq_ignore_ascii_case("CODEX_HOME"))
            {
                continue;
            }
            block.extend(key.encode_wide());
            block.push(u16::from(b'='));
            block.extend(value.encode_wide());
            block.push(0);
        }
        if let Some(home) = codex_home {
            block.extend("CODEX_HOME=".encode_utf16());
            block.extend(home.as_os_str().encode_wide());
            block.push(0);
        }
        block.push(0);
        block
    }

    pub(super) fn spawn(
        exe: &Path,
        args: &[&str],
        dir: Option<&Path>,
        codex_home: Option<&Path>,
    ) -> Result<OwnedHandle> {
        let mut line = String::new();
        quote(&exe.to_string_lossy(), &mut line);
        for arg in args {
            line.push(' ');
            quote(arg, &mut line);
        }
        let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
        let exe = wide(exe.as_os_str());
        let dir = dir.map(|d| wide(d.as_os_str()));
        let env = environment(codex_home);
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut info = PROCESS_INFORMATION::default();
        let ok = unsafe {
            CreateProcessW(
                exe.as_ptr(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_NEW_CONSOLE | CREATE_UNICODE_ENVIRONMENT,
                env.as_ptr().cast(),
                dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
                &startup,
                &mut info,
            )
        };
        if ok == 0 {
            bail!(
                "Could not start the provider console: {}",
                std::io::Error::last_os_error()
            );
        }
        unsafe {
            CloseHandle(info.hThread);
            Ok(OwnedHandle::from_raw_handle(info.hProcess))
        }
    }
}

pub(crate) const API_ENV: &[&str] = &[
    "OPENAI_API_KEY",
    "OPENAI_BASE_URL",
    "CODEX_API_KEY",
    "CODEX_ACCESS_TOKEN",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "GOOGLE_GEMINI_BASE_URL",
    "GOOGLE_GENAI_USE_VERTEXAI",
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_accept_recognized_account_sessions() {
        for agent in AGENTS {
            assert_ne!(agent.classify(b"ok", b""), Auth::Connected);
            assert_eq!(agent.classify(b"Logged in using API key", b""), Auth::Other);
        }
        assert_eq!(
            Agent::ChatGpt.classify(b"", b"Logged in using ChatGPT"),
            Auth::Connected
        );
        assert_eq!(
            Agent::Claude.classify(
                br#"{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty"}"#,
                b""
            ),
            Auth::Connected
        );
        assert_eq!(
            Agent::Gemini.classify(b"Signed in as me (Google OAuth).", b""),
            Auth::Connected
        );
        assert_eq!(
            Agent::Claude.classify(br#"{"loggedIn":true,"authMethod":"api_key"}"#, b""),
            Auth::Other
        );
    }
    #[test]
    fn console_quoting_round_trips_login_args() {
        for agent in AGENTS {
            let mut line = String::new();
            for (i, arg) in agent.login_args().iter().enumerate() {
                if i > 0 {
                    line.push(' ');
                }
                console::quote(arg, &mut line);
            }
            let parsed = parse(&line);
            assert_eq!(parsed, agent.login_args(), "{agent:?}");
        }
        for arg in ["", "a b", r#"x\"y"#, r"C:\Program Files\", r"tail\"] {
            let mut line = String::new();
            console::quote(arg, &mut line);
            assert_eq!(parse(&line), [arg]);
        }
    }
    #[test]
    fn console_environment_drops_api_keys() {
        let env = String::from_utf16_lossy(&console::environment(None));
        assert!(env.ends_with("\0\0"));
        for key in API_ENV {
            assert!(
                !env.split('\0')
                    .any(|v| v.to_uppercase().starts_with(&format!("{key}=")))
            );
        }
    }
    // The MSVC runtime's argv rules, to check quote() against.
    fn parse(line: &str) -> Vec<String> {
        let (mut args, mut cur, mut quoted, mut any) = (vec![], String::new(), false, false);
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    let mut n = 1;
                    while chars.peek() == Some(&'\\') {
                        chars.next();
                        n += 1;
                    }
                    if chars.peek() == Some(&'"') {
                        cur.extend(std::iter::repeat_n('\\', n / 2));
                        if n % 2 == 1 {
                            chars.next();
                            cur.push('"');
                        }
                    } else {
                        cur.extend(std::iter::repeat_n('\\', n));
                    }
                    any = true;
                }
                '"' => {
                    quoted = !quoted;
                    any = true;
                }
                ' ' | '\t' if !quoted => {
                    if any {
                        args.push(std::mem::take(&mut cur));
                        any = false;
                    }
                }
                _ => {
                    cur.push(c);
                    any = true;
                }
            }
        }
        if any {
            args.push(cur);
        }
        args
    }
}
