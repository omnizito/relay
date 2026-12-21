use super::*;
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
};
use windows_sys::Win32::System::JobObjects::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct SavedLog {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) terminal_output: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) command_runs: Vec<CommandRun>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct CommandRun {
    pub(super) id: u64,
    pub(super) command: String,
    pub(super) output: String,
    pub(super) status: Option<String>,
    #[serde(default)]
    pub(super) truncated: bool,
}

#[derive(Clone, Default)]
pub(super) struct Log {
    data: Arc<std::sync::Mutex<SavedLog>>,
    run: Option<u64>,
}

impl Log {
    pub(super) fn from_saved(saved: &SavedLog) -> Self {
        let mut saved = saved.clone();
        for run in &mut saved.command_runs {
            run.status.get_or_insert_with(|| "Interrupted".into());
        }
        Self {
            data: Arc::new(std::sync::Mutex::new(saved)),
            run: None,
        }
    }

    pub(super) fn update_saved(&self, saved: &mut SavedLog) -> bool {
        let log = self.data.lock().unwrap();
        if *log == *saved {
            return false;
        }
        saved.clone_from(&log);
        true
    }

    fn start(&self, command: &str) -> Self {
        let mut log = self.data.lock().unwrap();
        let id = log.command_runs.last().map_or(1, |run| run.id + 1);
        if log.command_runs.len() >= 16 {
            log.command_runs.remove(0);
        }
        log.command_runs.push(CommandRun {
            id,
            command: command.into(),
            output: String::new(),
            status: None,
            truncated: false,
        });
        Self {
            data: self.data.clone(),
            run: Some(id),
        }
    }

    fn finish(&self, status: String) {
        if let Some(run) = self
            .data
            .lock()
            .unwrap()
            .command_runs
            .iter_mut()
            .find(|run| Some(run.id) == self.run)
        {
            run.status = Some(status);
        }
    }

    pub(super) fn push(&self, text: &str) {
        let mut log = self.data.lock().unwrap();
        if let Some(id) = self.run {
            let Some(run) = log.command_runs.iter_mut().find(|run| run.id == id) else {
                return;
            };
            run.truncated |= append_tail(&mut run.output, text, 6000);
        } else {
            append_tail(&mut log.terminal_output, text, 96000);
        }
    }

    pub(super) fn snapshot(&self) -> SavedLog {
        self.data.lock().unwrap().clone()
    }
}

fn append_tail(output: &mut String, text: &str, limit: usize) -> bool {
    output.push_str(text);
    if output.len() <= limit {
        return false;
    }
    let cut = output.ceil_char_boundary(output.len() - limit);
    output.drain(..cut);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_streams_before_command_exits() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path().to_owned();
        let log = Log::default();
        let stream = log.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let worker = thread::spawn(move || {
            execute_stream(
                &root,
                "[Console]::WriteLine('stdout marker'); [Console]::Error.WriteLine('stderr marker'); Start-Sleep 30",
                &stop,
                Duration::from_secs(8),
                Some(stream),
            )
        });
        let start = Instant::now();
        let observed = loop {
            let text = log.snapshot().terminal_output;
            if text.contains("stdout marker") && text.contains("[stderr] stderr marker") {
                break !worker.is_finished();
            }
            if worker.is_finished() || start.elapsed() > Duration::from_secs(5) {
                break false;
            }
            thread::sleep(Duration::from_millis(20));
        };
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(worker.join().unwrap().unwrap_err().to_string(), "Stopped");
        assert!(observed, "{}", log.snapshot().terminal_output);
    }
    #[test]
    fn auto_approval_is_scoped_and_revocable() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        let mut room = Room::from_dir(tmp.path().join("chats"));
        room.current.project =
            Some(project::Project::connect(root.clone(), tmp.path().join("vault")).unwrap());
        let request = |room: &mut Room, path: &Path| {
            let (decision, rx) = mpsc::channel();
            room.tx
                .send(Event::Approve(Approval {
                    canonical: path.canonicalize().unwrap(),
                    folder: path.display().to_string(),
                    command: "Get-Date".into(),
                    changed: vec![],
                    decision,
                }))
                .unwrap();
            room.poll();
            rx.try_recv().ok()
        };
        assert_eq!(request(&mut room, &root), None);
        assert!(room.approval.take().is_some());
        room.set_auto_approve(true).unwrap();
        for model in AGENTS {
            room.active = model;
            let approved = model == Agent::ChatGpt;
            assert_eq!(request(&mut room, &root), approved.then_some(true));
            room.approval.take();
        }
        room.new_chat();
        assert!(!room.auto_approve_enabled());
        let mut room = Room::from_dir(tmp.path().join("chats"));
        room.current.project =
            Some(project::Project::connect(root.clone(), tmp.path().join("vault")).unwrap());
        assert_eq!(request(&mut room, &root), Some(true));
        assert_eq!(request(&mut room, tmp.path()), None);
        room.approval.take();
        room.set_auto_approve(false).unwrap();
        assert_eq!(request(&mut room, &root), None);
    }

    #[test]
    fn command_requires_explicit_approval() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("approved.txt");
        for approved in [false, true] {
            let (tx, rx) = mpsc::channel();
            let root = dir.path().to_owned();
            let log = Log::default();
            let shared = log.clone();
            let task = thread::spawn(move || {
                ask(
                    &root,
                    "Set-Content approved.txt ok",
                    &[],
                    &tx,
                    &AtomicBool::new(false),
                    &shared,
                )
            });
            let Event::Approve(request) = rx.recv_timeout(Duration::from_secs(5)).unwrap() else {
                panic!()
            };
            assert_eq!(request.command, "Set-Content approved.txt ok");
            assert!(!file.exists());
            request.decision.send(approved).unwrap();
            let (status, _) = task.join().unwrap().unwrap();
            assert_eq!(status, if approved { "Exit 0" } else { "Declined" });
            let activity = log.snapshot();
            assert_eq!(activity.command_runs.len(), 1);
            assert_eq!(
                activity.command_runs[0].status.as_deref(),
                Some(status.as_str())
            );
            assert_eq!(file.exists(), approved);
        }
    }

    #[test]
    fn shell_timeout_cancellation_and_error_output() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let (status, out) = execute(
            dir.path(),
            "throw 'test failed'",
            &cancel,
            Duration::from_secs(10),
        )
        .unwrap();
        assert_ne!(status, "Exit 0");
        assert!(out.contains("test failed"));
        let (status, _) = execute(
            dir.path(),
            "Start-Sleep 30",
            &cancel,
            Duration::from_millis(250),
        )
        .unwrap();
        assert_eq!(status, "Timed out");
        let stop = cancel.clone();
        let task = thread::spawn(move || {
            thread::sleep(Duration::from_millis(400));
            stop.store(true, Ordering::Relaxed);
        });
        let r = execute(
            dir.path(),
            "Start-Sleep 30",
            &cancel,
            Duration::from_secs(5),
        );
        task.join().unwrap();
        assert_eq!(r.unwrap_err().to_string(), "Stopped");
    }
}

pub(super) struct Approval {
    pub(super) canonical: std::path::PathBuf,
    pub(super) folder: String,
    pub(super) command: String,
    pub(super) changed: Vec<String>,
    pub(super) decision: mpsc::Sender<bool>,
}

impl Room {
    pub(super) fn review_command(&mut self, req: Approval) {
        if self.cancel.load(Ordering::Relaxed) {
            return;
        }
        if self
            .current
            .project
            .as_ref()
            .and_then(|p| p.canonical_root().ok())
            .as_ref()
            == Some(&req.canonical)
            && match self.permission(&req.canonical, self.active) {
                store::Permission::FullAccess => true,
                store::Permission::ApproveForMe => self.approved_commands.contains(&req.command),
                store::Permission::Ask => false,
            }
        {
            let _ = req.decision.send(true);
        } else {
            self.approval = Some(req);
        }
    }
}

pub(super) fn ask(
    root: &Path,
    command: &str,
    changed: &[String],
    tx: &mpsc::Sender<Event>,
    cancel: &AtomicBool,
    log: &Log,
) -> Result<(String, String)> {
    let canonical = root.canonicalize()?;
    let (decision, rx) = mpsc::channel();
    tx.send(Event::Approve(Approval {
        canonical: canonical.clone(),
        folder: root.display().to_string(),
        command: command.into(),
        changed: changed.to_vec(),
        decision,
    }))
    .map_err(|_| anyhow::anyhow!("Closed"))?;
    loop {
        ensure!(!cancel.load(Ordering::Relaxed), "Stopped");
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(true) => break,
            Ok(false) => {
                log.start(command).finish("Declined".into());
                return Ok(("Declined".into(), "User declined. Do not retry.".into()));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("Closed"),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    ensure!(
        root.canonicalize()? == canonical,
        "Project folder changed during approval"
    );
    let _ = tx.send(Event::Running(Some(command.into())));
    let run = log.start(command);
    let result = execute_stream(
        root,
        command,
        cancel,
        Duration::from_secs(600),
        Some(run.clone()),
    );
    let status = match &result {
        Ok((status, _)) => status.clone(),
        Err(_) if cancel.load(Ordering::Relaxed) => "Stopped".into(),
        Err(error) => {
            run.push(&format!("\n{error}\n"));
            "Failed".into()
        }
    };
    run.finish(status);
    let _ = tx.send(Event::Running(None));
    result
}

// The shell waits on stdin until its process tree belongs to our kill-on-close job.
fn job() -> Result<OwnedHandle> {
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        ensure!(
            !raw.is_null(),
            "Cannot create command job: {}",
            std::io::Error::last_os_error()
        );
        let handle = OwnedHandle::from_raw_handle(raw);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        ensure!(
            SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32
            ) != 0,
            "Cannot configure command job: {}",
            std::io::Error::last_os_error()
        );
        Ok(handle)
    }
}

fn capture(
    mut pipe: impl Read + Send + 'static,
    stream: Option<Log>,
    stderr: bool,
) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut tail = Vec::new();
        let mut buf = [0; 8192];
        let mut truncated = false;
        let mut pending = Vec::new();
        while let Ok(n) = pipe.read(&mut buf) {
            if n == 0 {
                break;
            }
            tail.extend_from_slice(&buf[..n]);
            if let Some(log) = &stream {
                pending.extend_from_slice(&buf[..n]);
                let end = match std::str::from_utf8(&pending) {
                    Err(e) if e.error_len().is_none() => e.valid_up_to(),
                    _ => pending.len(),
                };
                if end > 0 {
                    let text = String::from_utf8_lossy(&pending[..end]);
                    if stderr {
                        log.push(&format!("[stderr] {text}"));
                    } else {
                        log.push(&text);
                    }
                    pending.drain(..end);
                }
            }
            if tail.len() > 12000 {
                tail.drain(..tail.len() - 12000);
                truncated = true;
            }
        }
        if let Some(log) = &stream
            && !pending.is_empty()
        {
            log.push(&String::from_utf8_lossy(&pending));
        }
        let prefix = if truncated {
            "[earlier output omitted]\n"
        } else {
            ""
        };
        format!("{prefix}{}", String::from_utf8_lossy(&tail))
    })
}

#[cfg(test)]
pub(super) fn execute(
    root: &Path,
    command: &str,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<(String, String)> {
    execute_stream(root, command, cancel, timeout, None)
}

fn execute_stream(
    root: &Path,
    command: &str,
    cancel: &AtomicBool,
    timeout: Duration,
    stream: Option<Log>,
) -> Result<(String, String)> {
    ensure!(!cancel.load(Ordering::Relaxed), "Stopped");
    let group = job()?;
    let ps = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").context("Missing Windows directory")?,
    )
    .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut cmd = Command::new(ps);
    for key in API_ENV {
        cmd.env_remove(key);
    }
    let wrapper = r#"[Console]::InputEncoding=[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
$ErrorActionPreference='Stop'
$global:LASTEXITCODE=0
$source=[Console]::In.ReadToEnd()
& ([scriptblock]::Create($source))
$ok=$?
if($LASTEXITCODE -ne 0){exit $LASTEXITCODE}
if(!$ok){exit 1}"#;
    let mut child = cmd
        .current_dir(root)
        .creation_flags(0x08000000)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            wrapper,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if unsafe { AssignProcessToJobObject(group.as_raw_handle(), child.as_raw_handle()) } == 0 {
        let e = std::io::Error::last_os_error();
        let _ = child.kill();
        let _ = child.wait();
        bail!("Could not supervise PowerShell: {e}");
    }
    let out = capture(child.stdout.take().unwrap(), stream.clone(), false);
    let err = capture(child.stderr.take().unwrap(), stream, true);
    let mut input = child.stdin.take().unwrap();
    ensure!(!cancel.load(Ordering::Relaxed), "Stopped");
    input.write_all(command.as_bytes())?;
    drop(input);
    let start = Instant::now();
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            break "Stopped".to_string();
        }
        if let Some(status) = child.try_wait()? {
            break format!("Exit {}", status.code().unwrap_or(-1));
        }
        if start.elapsed() >= timeout {
            break "Timed out".to_string();
        }
        thread::sleep(Duration::from_millis(60));
    };
    drop(group);
    let _ = child.wait();
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    ensure!(status != "Stopped", "Stopped");
    Ok((status, format!("stdout:\n{stdout}\nstderr:\n{stderr}")))
}
