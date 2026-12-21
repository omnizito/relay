use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

const DEFAULT_AUTO_COMPACT_TOKENS: u32 = 475_000;

// No machine-wide flag. Windows protects the transcript and draft for this user.
fn protect(input: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    let source = CRYPT_INTEGER_BLOB {
        cbData: input.len().try_into()?,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // Both calls read the source synchronously and return a LocalAlloc buffer.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &source,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &source,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        ensure!(!out.pbData.is_null(), "Empty history data");
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(bytes)
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Chat {
    #[serde(default)]
    pub(super) fast: bool,
    #[serde(default)]
    pub(super) auto_compact: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) auto_compact_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) measurements: Vec<usage::Measurement>,
    #[serde(flatten)]
    terminal: shell::SavedLog,
    #[serde(default)]
    pub(super) project: Option<project::Project>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) applied_edits: Vec<project::AppliedEdit>,
    #[serde(default)]
    pub(super) selection: Option<Selection>,
    id: String,
    #[serde(default)]
    pub(super) name: String,
    #[serde(default)]
    pub(super) pinned: bool,
    #[serde(default)]
    last_active: Option<u64>,
    pub(super) updated: u64,
    pub(super) history: Vec<Message>,
    pub(super) draft: String,
}
impl Chat {
    pub(super) fn new() -> Self {
        Self {
            auto_compact: true,
            auto_compact_tokens: Some(DEFAULT_AUTO_COMPACT_TOKENS),
            ..Self::default()
        }
    }

    pub(super) fn activity(&self) -> u64 {
        self.last_active.unwrap_or(self.updated)
    }
    pub(super) fn empty(&self) -> bool {
        let default_compaction = matches!(
            (self.auto_compact, self.auto_compact_tokens),
            (true, Some(DEFAULT_AUTO_COMPACT_TOKENS)) | (false, None)
        );
        self.history.is_empty()
            && self.draft.is_empty()
            && self.selection.is_none()
            && default_compaction
            && self.project.is_none()
            && self.terminal.terminal_output.is_empty()
            && self.terminal.command_runs.is_empty()
    }
    fn read(path: &Path) -> Result<Self> {
        let chat: Self = serde_json::from_slice(&protect(&fs::read(path)?, false)?)?;
        ensure!(
            path.file_stem().and_then(|s| s.to_str()) == Some(chat.id.as_str()),
            "Mismatched conversation ID"
        );
        Ok(chat)
    }
    fn save(&mut self, dir: &Path) -> Result<()> {
        if self.empty() && self.id.is_empty() {
            return Ok(());
        }
        fs::create_dir_all(dir)?;
        // Serialize read/compare/write across Relay windows. A stale window
        // saves a separate copy instead of replacing another window's edits.
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("history.lock"))?;
        lock.try_lock()?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
        if !self.id.is_empty() {
            let path = dir.join(format!("{}.chat", self.id));
            let unchanged = path.try_exists()? && Self::read(&path)?.updated == self.updated;
            if self.empty() {
                ensure!(unchanged, "Conversation changed in another window");
                fs::remove_file(path)?;
                self.id.clear();
                return Ok(());
            }
            if !unchanged {
                self.id.clear();
            }
        }
        let fresh = self.id.is_empty();
        let id = if fresh {
            format!("{}-{}", now.as_nanos(), std::process::id())
        } else {
            self.id.clone()
        };
        let path = dir.join(format!("{id}.chat"));
        if fresh {
            ensure!(!path.try_exists()?, "Conversation ID already exists");
        }
        let old_id = std::mem::replace(&mut self.id, id);
        let old_time = self.updated;
        self.updated = (now.as_micros() as u64).max(old_time + 1);
        let result = (|| -> Result<()> {
            let bytes = protect(&serde_json::to_vec(self)?, true)?;
            crate::write_atomic(&path, &bytes)
        })();
        if result.is_err() {
            self.id = old_id;
            self.updated = old_time;
        }
        result
    }
}

#[derive(Default)]
pub(super) struct Archive {
    dir: Option<PathBuf>,
    due: Option<Instant>,
    pub(super) error: Option<String>,
    pub(super) unreadable: usize,
}
impl Archive {
    pub(super) fn changed(&mut self, typing: bool) {
        let now = Instant::now();
        if typing {
            self.due.get_or_insert(now + Duration::from_millis(450));
        } else {
            self.due = Some(now);
        }
    }
    fn flush(&mut self, chat: &mut Chat) -> bool {
        if self.due.is_none() {
            return true;
        }
        let Some(dir) = &self.dir else {
            return self.error.is_none();
        };
        match chat.save(dir) {
            Ok(()) => {
                self.due = None;
                self.error = None;
                true
            }
            Err(e) => {
                self.error = Some(format!("Chat not saved. {e}"));
                self.due = Some(Instant::now() + Duration::from_secs(3));
                false
            }
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Permission {
    #[default]
    Ask,
    ApproveForMe,
    FullAccess,
}

impl Room {
    pub(super) fn provider_connections(&self, root: &Path) -> Result<Vec<Agent>> {
        let file = self
            .approval_record(root, None)?
            .with_extension("connections.bin");
        let bytes = match fs::read(file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(error) => return Err(error.into()),
        };
        let (saved, providers): (PathBuf, Vec<Agent>) =
            serde_json::from_slice(&protect(&bytes, false)?)?;
        ensure!(saved == root, "Project changed");
        Ok(providers)
    }

    pub(super) fn set_provider_connections(
        &self,
        root: &Path,
        agent: Agent,
        enabled: bool,
    ) -> Result<()> {
        let file = self
            .approval_record(root, None)?
            .with_extension("connections.bin");
        let mut providers = self.provider_connections(root)?;
        providers.retain(|provider| *provider != agent);
        if enabled {
            providers.push(agent);
        }
        fs::create_dir_all(file.parent().context("Missing settings directory")?)?;
        crate::write_atomic(
            &file,
            &protect(&serde_json::to_vec(&(root, providers))?, true)?,
        )
    }

    fn mcp_record(&self, root: &Path) -> Result<PathBuf> {
        Ok(self.approval_record(root, None)?.with_extension("mcp.bin"))
    }

    pub(super) fn mcp_servers(&self, root: &Path) -> Result<Vec<mcp::Server>> {
        let file = self.mcp_record(root)?;
        let bytes = match fs::read(file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(error) => return Err(error.into()),
        };
        let (saved, servers): (PathBuf, Vec<mcp::Server>) =
            serde_json::from_slice(&protect(&bytes, false)?)?;
        ensure!(saved == root, "Project changed");
        Ok(servers)
    }

    pub(super) fn save_mcp_servers(&self, root: &Path, servers: &[mcp::Server]) -> Result<()> {
        let file = self.mcp_record(root)?;
        fs::create_dir_all(file.parent().context("Missing settings directory")?)?;
        crate::write_atomic(
            &file,
            &protect(&serde_json::to_vec(&(root, servers))?, true)?,
        )
    }

    pub(super) fn set_auto_approve(&self, enabled: bool) -> Result<()> {
        self.save_permission(
            &self
                .current
                .project
                .as_ref()
                .context("No linked project")?
                .canonical_root()?,
            self.active,
            if enabled {
                Permission::FullAccess
            } else {
                Permission::Ask
            },
        )
    }
    pub(super) fn auto_approve_enabled(&self) -> bool {
        self.current
            .project
            .as_ref()
            .and_then(|p| p.canonical_root().ok())
            .is_some_and(|p| self.permission(&p, self.active) == Permission::FullAccess)
    }
    fn approval_record(&self, root: &Path, agent: Option<Agent>) -> Result<PathBuf> {
        let dir = self
            .archive
            .dir
            .as_ref()
            .context("Local chat storage unavailable")?;
        let key = root
            .to_string_lossy()
            .to_lowercase()
            .bytes()
            .fold(14695981039346656037u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(1099511628211)
            });
        let suffix = agent.map(|a| format!("-{}", a.exe())).unwrap_or_default();
        Ok(dir.join(format!("project-approval-{key:016x}{suffix}.bin")))
    }

    pub(super) fn permission(&self, root: &Path, agent: Agent) -> Permission {
        let read = || -> Result<Permission> {
            let file = self.approval_record(root, Some(agent))?;
            let bytes = match fs::read(file) {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let legacy = fs::read(self.approval_record(root, None)?)?;
                    let saved: PathBuf = serde_json::from_slice(&protect(&legacy, false)?)?;
                    return Ok(if saved == root {
                        Permission::FullAccess
                    } else {
                        Permission::Ask
                    });
                }
                Err(e) => return Err(e.into()),
            };
            let (saved, mode): (PathBuf, Permission) =
                serde_json::from_slice(&protect(&bytes, false)?)?;
            ensure!(saved == root, "Project changed");
            Ok(mode)
        };
        read().unwrap_or_default()
    }

    pub(super) fn save_permission(
        &self,
        root: &Path,
        agent: Agent,
        mode: Permission,
    ) -> Result<()> {
        let file = self.approval_record(root, Some(agent))?;
        fs::create_dir_all(file.parent().context("Missing settings directory")?)?;
        crate::write_atomic(&file, &protect(&serde_json::to_vec(&(root, mode))?, true)?)
    }
    pub(super) fn save_default(&mut self) {
        let Some(choice) = self.current.selection.clone() else {
            return;
        };
        self.last_selected = Some(choice.clone());
        let Some(dir) = &self.archive.dir else { return };
        let save = || -> Result<()> {
            fs::create_dir_all(dir)?;
            let data = protect(&serde_json::to_vec(&choice)?, true)?;
            crate::write_atomic(&dir.join("default-model.bin"), &data)
        };
        if let Err(e) = save() {
            self.archive.error = Some(format!("Could not save model preference. {e}"));
        }
    }
    pub fn load() -> Self {
        if cfg!(test) {
            return Self::default();
        }
        if let Some(dir) = crate::data_dir() {
            Self::from_dir(dir.join("Conversations"))
        } else {
            let mut room = Self::default();
            room.archive.error =
                Some("Local history is unavailable. Changes cannot be saved.".into());
            room
        }
    }
    pub(super) fn from_dir(dir: PathBuf) -> Self {
        let mut room = Self::default();
        room.last_selected = fs::read(dir.join("default-model.bin"))
            .ok()
            .and_then(|b| protect(&b, false).ok())
            .and_then(|b| serde_json::from_slice(&b).ok());
        room.archive.dir = Some(dir.clone());
        match fs::read_dir(dir) {
            Ok(entries) => {
                for entry in entries {
                    let Ok(entry) = entry else {
                        room.archive.unreadable += 1;
                        continue;
                    };
                    let path = entry.path();
                    if path.extension().is_none_or(|s| s != "chat") {
                        continue;
                    }
                    match Chat::read(&path) {
                        Ok(chat) if !chat.empty() => room.threads.push(chat),
                        Ok(_) => (),
                        Err(_) => room.archive.unreadable += 1,
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => room.archive.error = Some(format!("History unavailable. {e}")),
        }
        room.threads
            .sort_by_key(|chat| std::cmp::Reverse(chat.activity()));
        if !room.threads.is_empty() {
            room.current = room.threads.remove(0);
            if room.last_selected.is_none() {
                room.last_selected = room.current.selection.clone();
            }
        }
        room.restore_model();
        room.terminal_log = shell::Log::from_saved(&room.current.terminal);
        room
    }
    pub(super) fn sync_terminal_output(&mut self) {
        if self.terminal_log.update_saved(&mut self.current.terminal) {
            self.archive.changed(true);
        }
    }
    pub fn autosave(&mut self) {
        if self.archive.due.is_some_and(|due| due <= Instant::now()) {
            self.archive.flush(&mut self.current);
        }
    }
    pub fn finish(&mut self) {
        self.poll();
        self.archive.flush(&mut self.current);
    }
    pub(super) fn new_chat(&mut self) -> bool {
        self.sync_terminal_output();
        if !self.archive.flush(&mut self.current) {
            return false;
        }
        let previous = std::mem::replace(&mut self.current, Chat::new());
        if !previous.empty() {
            self.threads.insert(0, previous);
        }
        self.restore_model();
        self.terminal_log = Default::default();
        self.thread_id += 1;
        true
    }
    pub(super) fn restore(&mut self, i: usize) {
        self.sync_terminal_output();
        if !self.archive.flush(&mut self.current) {
            return;
        }
        let next = self.threads.remove(i);
        self.new_chat();
        self.current = next;
        self.terminal_log = shell::Log::from_saved(&self.current.terminal);
        self.restore_model();
        self.current.last_active = None;
        self.archive.changed(false);
    }
    pub(super) fn apply_chat_action(&mut self, index: usize, action: ChatAction) {
        if index == 0 && matches!(action, ChatAction::Delete) {
            self.clear_current();
            return;
        }
        let chat = if index == 0 {
            &mut self.current
        } else {
            let Some(chat) = self.threads.get_mut(index - 1) else {
                return;
            };
            chat
        };
        let mut previous = None;
        let old = (chat.name.clone(), chat.pinned, chat.last_active);
        if index != 0 {
            chat.last_active = Some(chat.activity());
        }
        match action {
            ChatAction::Rename(name) => chat.name = name.trim().to_owned(),
            ChatAction::Pin => chat.pinned = !chat.pinned,
            ChatAction::Delete => {
                previous = Some((
                    std::mem::take(&mut chat.history),
                    std::mem::take(&mut chat.draft),
                    chat.selection.take(),
                    chat.project.take(),
                    std::mem::take(&mut chat.terminal),
                    std::mem::take(&mut chat.auto_compact),
                    chat.auto_compact_tokens.take(),
                ))
            }
        }
        if index == 0 {
            self.archive.changed(false);
            return;
        }
        if let Some(dir) = &self.archive.dir
            && let Err(e) = chat.save(dir)
        {
            (chat.name, chat.pinned, chat.last_active) = old;
            if let Some((history, draft, selection, project, terminal, enabled, tokens)) = previous
            {
                chat.terminal = terminal;
                chat.project = project;
                chat.history = history;
                chat.draft = draft;
                chat.selection = selection;
                chat.auto_compact = enabled;
                chat.auto_compact_tokens = tokens;
            }
            self.archive.error = Some(format!("Chat change failed. {e}"));
            return;
        }
        if previous.is_some() {
            self.threads.remove(index - 1);
        }
    }
    pub(super) fn clear_current(&mut self) {
        self.sync_terminal_output();
        let terminal = std::mem::take(&mut self.current.terminal);
        let project = self.current.project.take();
        let selection = self.current.selection.take();
        let old = std::mem::take(&mut self.current.history);
        let draft = std::mem::take(&mut self.current.draft);
        let enabled = std::mem::take(&mut self.current.auto_compact);
        let tokens = self.current.auto_compact_tokens.take();
        self.archive.changed(false);
        if !self.archive.flush(&mut self.current) {
            self.current.terminal = terminal;
            self.current.history = old;
            self.current.selection = selection;
            self.current.project = project;
            self.current.draft = draft;
            self.current.auto_compact = enabled;
            self.current.auto_compact_tokens = tokens;
            return;
        }
        self.current = Chat::new();
        self.restore_model();
        self.terminal_log = Default::default();
        self.thread_id += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_chat_compaction_defaults_do_not_create_empty_chats_or_change_saved_choices() {
        let dir = tempfile::tempdir().unwrap();
        let open = || Room::from_dir(dir.path().to_owned());
        let mut room = open();
        assert!(room.current.auto_compact);
        assert_eq!(
            room.current.auto_compact_tokens,
            Some(DEFAULT_AUTO_COMPACT_TOKENS)
        );
        room.new_chat();
        assert!(room.threads.is_empty());

        room.current.auto_compact = false;
        room.current.auto_compact_tokens = Some(12_000);
        room.archive.changed(false);
        room.new_chat();
        assert!(room.current.auto_compact);
        assert_eq!(
            room.current.auto_compact_tokens,
            Some(DEFAULT_AUTO_COMPACT_TOKENS)
        );
        room.restore(0);
        assert!(!room.current.auto_compact);
        assert_eq!(room.current.auto_compact_tokens, Some(12_000));
        room.new_chat();
        room.apply_chat_action(1, ChatAction::Delete);
        assert!(open().threads.is_empty());
        assert!(open().current.empty());

        room.current.auto_compact_tokens = Some(900);
        room.archive.changed(false);
        room.autosave();
        room.clear_current();
        assert!(open().current.empty());
        assert_eq!(
            room.current.auto_compact_tokens,
            Some(DEFAULT_AUTO_COMPACT_TOKENS)
        );

        let legacy = serde_json::from_value::<Chat>(json!({
            "id": "legacy", "updated": 1, "history": [], "draft": "Saved legacy draft"
        }))
        .unwrap();
        assert!(!legacy.auto_compact);
        assert_eq!(legacy.auto_compact_tokens, None);
    }

    #[test]
    fn terminal_output_survives_switch_restart_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let open = || Room::from_dir(dir.path().to_owned());
        let mut room = open();
        room.terminal_log.push("PS> first\n日本語 output\n");
        room.new_chat();
        assert!(room.terminal_log.snapshot().terminal_output.is_empty());
        room.terminal_log.push("PS> second\nunfinished output");
        let mut saved = room.terminal_log.snapshot();
        saved.command_runs.push(shell::CommandRun {
            id: 1,
            command: "cargo test".into(),
            output: "Running tests".into(),
            status: None,
            truncated: false,
        });
        room.terminal_log = shell::Log::from_saved(&saved);
        room.finish();
        drop(room);

        let mut room = open();
        assert_eq!(
            room.terminal_log.snapshot().command_runs[0]
                .status
                .as_deref(),
            Some("Interrupted")
        );
        assert_eq!(
            room.terminal_log.snapshot().terminal_output,
            "PS> second\nunfinished output"
        );
        room.restore(0);
        assert!(room.terminal_log.snapshot().command_runs.is_empty());
        assert_eq!(
            room.terminal_log.snapshot().terminal_output,
            "PS> first\n日本語 output\n"
        );
        room.terminal_log.push("[Exit 0]\n");
        room.finish();
        let mut room = open();
        assert!(
            room.terminal_log
                .snapshot()
                .terminal_output
                .ends_with("[Exit 0]\n")
        );
        room.apply_chat_action(1, ChatAction::Delete);
        room.clear_current();
        let room = open();
        assert!(room.threads.is_empty());
        assert!(room.terminal_log.snapshot().terminal_output.is_empty());
    }
    #[test]
    fn new_chat_uses_last_explicit_choice_even_after_opening_an_older_chat_and_restarting() {
        let dir = tempfile::tempdir().unwrap();
        let open = || {
            let mut r = Room::from_dir(dir.path().to_owned());
            for a in [Agent::Gemini, Agent::Claude] {
                let models = ["one", "two"]
                    .into_iter()
                    .map(|id| Choice {
                        id: id.into(),
                        name: id.into(),
                        efforts: vec!["low".into(), "high".into()],
                        ..Default::default()
                    })
                    .collect();
                r.tx.send(Event::Info(a, Auth::Connected, models)).unwrap();
            }
            r.poll();
            r
        };
        let mut r = open();
        r.select_model(Agent::Claude, 0, Some("low".into()));
        r.new_chat();
        r.select_model(Agent::Gemini, 1, Some("high".into()));
        r.restore(0);
        assert_eq!(r.active, Agent::Claude);
        r.finish();
        drop(r);
        let mut r = open();
        assert_eq!(r.active, Agent::Claude);
        assert_eq!(r.providers[1].effort, "low");
        r.new_chat();
        assert_eq!(r.active, Agent::Gemini);
        assert_eq!(r.providers[2].model(r.active).as_deref(), Some("two-high"));
        r.new_chat();
        assert_eq!(r.threads.len(), 2);
        assert!(r.current.empty());
    }
    #[test]
    fn selections_follow_each_chat_after_restart_and_catalog_reordering() {
        let dir = tempfile::tempdir().unwrap();
        let open = || Room::from_dir(dir.path().to_owned());
        let load = |room: &mut Room, agent, ids: &[&str]| {
            let models = ids
                .iter()
                .map(|id| Choice {
                    id: id.to_string(),
                    name: id.to_string(),
                    efforts: vec!["medium".into(), "high".into(), "low".into()],
                    ..Default::default()
                })
                .collect();
            room.tx
                .send(Event::Info(agent, Auth::Connected, models))
                .unwrap();
            room.poll();
        };
        let mut room = open();
        load(&mut room, Agent::Gemini, &["neon", "carbon"]);
        room.select_model(Agent::Gemini, 1, Some("high".into()));
        room.current.draft = "original".into();
        room.new_chat();
        room.select_model(Agent::Gemini, 0, Some("low".into()));
        room.new_chat();
        load(&mut room, Agent::Claude, &["sonnet"]);
        room.select_model(Agent::Claude, 0, Some(String::new()));
        room.finish();
        drop(room);
        let mut room = open();
        assert_eq!(room.active, Agent::Claude);
        assert!(!room.selection_ready());
        load(&mut room, Agent::Claude, &["opus", "sonnet"]);
        assert!(room.selection_ready());
        assert_eq!(room.providers[1].selected, 1);
        assert!(room.providers[1].effort.is_empty());
        room.restore(0);
        load(&mut room, Agent::Gemini, &["carbon", "neon"]);
        assert_eq!(
            room.providers[2].model(room.active).as_deref(),
            Some("neon-low")
        );
        room.restore(1);
        assert_eq!(room.current.draft, "original");
        assert_eq!(
            room.providers[2].model(room.active).as_deref(),
            Some("carbon-high")
        );
        load(&mut room, Agent::Gemini, &["neon"]);
        assert!(!room.selection_ready());
        room.send().unwrap();
        assert_eq!(room.current.draft, "original");
        load(&mut room, Agent::Gemini, &["neon", "carbon"]);
        assert!(room.selection_ready());
        assert_eq!(
            room.providers[2].model(room.active).as_deref(),
            Some("carbon-high")
        );
        room.clear_current();
        assert_eq!(open().threads.len(), 1);
    }
    #[test]
    fn archived_actions_survive_restart_and_leave_current_chat_alone() {
        let dir = tempfile::tempdir().unwrap();
        let open = || Room::from_dir(dir.path().to_owned());
        let mut room = open();
        room.current.draft = "original".into();
        room.archive.changed(false);
        room.new_chat();
        room.current.draft = "recent".into();
        room.archive.changed(false);
        room.apply_chat_action(0, ChatAction::Rename("Today".into()));
        room.finish();
        room.apply_chat_action(1, ChatAction::Rename("  Earlier  ".into()));
        room.apply_chat_action(1, ChatAction::Pin);
        let mut room = open();
        assert_eq!(room.current.name, "Today");
        assert_eq!(room.threads[0].name, "Earlier");
        assert!(room.threads[0].pinned);
        room.apply_chat_action(1, ChatAction::Pin);
        assert!(!open().threads[0].pinned);
        room.apply_chat_action(1, ChatAction::Delete);
        let room = open();
        assert!(room.threads.is_empty());
        assert_eq!(room.current.draft, "recent");
        let old: Chat =
            serde_json::from_str(r#"{"id":"12","updated":1,"history":[],"draft":"old"}"#).unwrap();
        assert!(!old.pinned && old.name.is_empty());
    }
    #[test]
    fn restart_restores_project_only_for_attached_chat() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("sample");
        fs::create_dir(&root).unwrap();
        let open = || Room::from_dir(dir.path().to_owned());
        let mut room = open();
        room.current.project =
            Some(project::Project::connect(root, dir.path().join("vault")).unwrap());
        room.archive.changed(false);
        assert!(room.archive.flush(&mut room.current));
        drop(room);
        let mut room = open();
        assert_eq!(room.current.project.as_ref().unwrap().name(), "sample");
        room.new_chat();
        assert!(room.current.project.is_none());
    }

    #[test]
    fn restart_restores_encrypted_replies_and_separate_unsent_drafts() {
        let dir = tempfile::tempdir().unwrap();
        let open = || Room::from_dir(dir.path().to_owned());
        let mut room = open();
        room.current.history.push(Message {
            by: "You".into(),
            text: "sample conversation".into(),
            error: false,
            speed: None,
        });
        room.current.draft = "Olá こんにちは".into();
        room.tx
            .send(Event::Reply(
                Agent::Claude,
                "Claude".into(),
                Ok(("wrapped response".into(), vec![])),
                None,
            ))
            .unwrap();
        room.poll();
        room.autosave();
        let path = dir.path().join(format!("{}.chat", room.current.id));
        let raw = fs::read(path).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("sample conversation"));
        room.new_chat();
        room.current.draft = "second draft".into();
        room.archive.changed(true);
        room.finish();
        drop(room);
        let mut reopened = open();
        assert_eq!(reopened.current.draft, "second draft");
        assert_eq!(reopened.threads.len(), 1);
        reopened.restore(0);
        assert_eq!(reopened.current.draft, "Olá こんにちは");
        assert_eq!(reopened.current.history[1].text, "wrapped response");
        reopened.finish();
        let mut last = open();
        assert_eq!(last.current.history.len(), 2);
        last.clear_current();
        last.finish();
        let remaining = open();
        assert_eq!(remaining.current.draft, "second draft");
        assert!(remaining.threads.is_empty());
    }
    #[test]
    fn damaged_file_and_conflicting_updates_are_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let open = || Room::from_dir(dir.path().to_owned());
        let bad = dir.path().join("broken.chat");
        fs::write(&bad, b"corrupt").unwrap();
        let mut a = open();
        assert_eq!(a.archive.unreadable, 1);
        a.current.draft = "one".into();
        a.archive.changed(false);
        a.finish();
        let mut b = open();
        a.current.draft = "newer".into();
        a.archive.changed(false);
        a.finish();
        b.current.draft = "fork".into();
        b.archive.changed(false);
        b.finish();
        let c = open();
        assert_eq!(c.threads.len(), 1);
        assert_ne!(c.current.draft, c.threads[0].draft);
        assert_eq!(fs::read(bad).unwrap(), b"corrupt");
    }
}
