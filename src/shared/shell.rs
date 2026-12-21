use super::*;
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
};
use windows_sys::Win32::System::JobObjects::*;

#[derive(Clone, Default)]
pub(super) struct Log(Arc<std::sync::Mutex<String>>);

impl Log {
    pub(super) fn from_saved(text: &str) -> Self {
        Self(Arc::new(std::sync::Mutex::new(text.to_owned())))
    }

    pub(super) fn update_saved(&self, saved: &mut String) -> bool {
        let log = self.0.lock().unwrap();
        if *log == *saved {
            return false;
        }
        saved.clone_from(&log);
        true
    }

    pub(super) fn push(&self, text: &str) {
        let mut log = self.0.lock().unwrap();
        log.push_str(text);
        if log.len() > 96000 {
            let cut = log.ceil_char_boundary(log.len() - 96000);
            log.drain(..cut);
        }
    }

    pub(super) fn snapshot(&self) -> String {
        self.0.lock().unwrap().clone()
    }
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
            let text = log.snapshot();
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
        assert!(observed, "{}", log.snapshot());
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
            let task = thread::spawn(move || {
                ask(
                    &root,
                    "Set-Content approved.txt ok",
                    &[],
                    &tx,
                    &AtomicBool::new(false),
                    &Log::default(),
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
            Ok(false) => return Ok(("Declined".into(), "User declined. Do not retry.".into())),
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("Closed"),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    ensure!(
        root.canonicalize()? == canonical,
        "Project folder changed during approval"
    );
    let _ = tx.send(Event::Running(Some(command.into())));
    log.push(&format!("\n{}\nPS> {command}\n", root.display()));
    let result = execute_stream(
        root,
        command,
        cancel,
        Duration::from_secs(600),
        Some(log.clone()),
    );
    let status = result
        .as_ref()
        .map(|(s, _)| s.clone())
        .unwrap_or_else(|e| e.to_string());
    log.push(&format!("\n[{status}]\n"));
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
