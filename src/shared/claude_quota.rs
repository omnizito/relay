use super::*;
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::os::windows::fs::MetadataExt;
use std::path::PathBuf;

pub(super) fn workspace() -> Result<PathBuf> {
    let path = crate::data_dir()
        .context("Relay data folder unavailable")?
        .join("Claude Usage");
    std::fs::create_dir_all(&path)?;
    ensure!(
        std::fs::symlink_metadata(&path)?.file_attributes() & 0x400 == 0,
        "Claude Usage folder must be a regular directory"
    );
    ensure!(
        path.read_dir()?.next().is_none(),
        "Claude Usage folder must be empty"
    );
    Ok(path)
}

pub(super) fn read(setup: bool) -> Result<Option<Vec<Limit>>> {
    let path = workspace()?;
    let pair = native_pty_system().openpty(PtySize {
        rows: 35,
        cols: 120,
        pixel_width: 0,
        pixel_height: 0,
    })?;
    let mut command =
        CommandBuilder::new(Agent::Claude.locate().context("Claude Code unavailable")?);
    command.cwd(path);
    command.args(["--safe-mode", "--tools", ""]);
    for key in API_ENV.iter().copied().chain(["CLAUDECODE"]) {
        command.env_remove(key);
    }
    let mut output = pair.master.try_clone_reader()?;
    let mut input = pair.master.take_writer()?;
    let mut child = pair.slave.spawn_command(command)?;
    drop(pair.slave);
    let (tx, rx) = mpsc::sync_channel(16);
    thread::spawn(move || {
        let mut bytes = [0; 4096];
        while let Ok(count) = output.read(&mut bytes) {
            if count == 0 || tx.send(bytes[..count].to_vec()).is_err() {
                break;
            }
        }
    });
    let result = (|| {
        let mut terminal = vt100::Parser::new(35, 120, 0);
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut trust_selected = false;
        let mut trust_confirmed = false;
        let mut typed = false;
        let mut requested = false;
        let mut latest = vec![];
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            let Ok(bytes) = rx.recv_timeout(remaining) else {
                break;
            };
            terminal.process(&bytes);
            let screen = terminal.screen().contents();
            if !requested && screen.contains("Trust this folder?") {
                if !setup {
                    return Ok(None);
                }
                if !trust_selected && screen.lines().any(|line| line.trim() == "> No, exit") {
                    thread::sleep(Duration::from_millis(450));
                    input.write_all(b"\x1b[B")?;
                    input.flush()?;
                    trust_selected = true;
                } else if !trust_confirmed
                    && screen
                        .lines()
                        .any(|line| line.trim() == "> Yes, I trust this folder")
                {
                    input.write_all(b"\r")?;
                    input.flush()?;
                    trust_confirmed = true;
                }
                continue;
            }
            if !typed && is_ready(&screen) {
                thread::sleep(Duration::from_millis(350));
                input.write_all(b"/usage")?;
                input.flush()?;
                typed = true;
            } else if typed && !requested && screen.matches("/usage").count() >= 2 {
                input.write_all(b"\r")?;
                input.flush()?;
                requested = true;
            } else if requested && !screen.contains("Refreshing usage") {
                let limits = parse(&screen);
                if !limits.is_empty() {
                    latest = limits;
                    if latest.len() >= 2 {
                        break;
                    }
                }
            }
        }
        ensure!(!latest.is_empty(), "Claude Code did not report quota");
        Ok(Some(latest))
    })();
    drop(rx);
    let _ = child.kill();
    let _ = child.wait();
    result
}

fn is_ready(screen: &str) -> bool {
    screen.contains("Safe mode:") && screen.contains("0 tokens")
}

fn parse(screen: &str) -> Vec<Limit> {
    let mut window = None;
    let mut limits: Vec<Limit> = vec![];
    for line in screen.lines().map(str::trim) {
        match line {
            "Current session" | "Session limit" | "5-hour limit" => {
                window = Some("5 hours");
            }
            "Current week (all models)" | "Weekly limit (all models)" => {
                window = Some("Weekly");
            }
            _ if line.starts_with("Current week") || line.starts_with("Weekly limit") => {
                window = None
            }
            _ => {
                if let Some(window_name) = window
                    && let Some((bar, _)) = line.split_once("% used")
                    && let Some(used) = bar
                        .split_whitespace()
                        .last()
                        .and_then(|n| n.parse::<u8>().ok())
                        .filter(|n| *n <= 100)
                {
                    limits.push(Limit {
                        group: None,
                        window: window_name.into(),
                        remaining: f32::from(100 - used),
                        reset: None,
                        reset_label: None,
                    });
                    window = None;
                } else if line.starts_with("Resets ")
                    && window.is_none()
                    && let Some(limit) = limits.last_mut()
                    && limit.reset_label.is_none()
                {
                    limit.reset_label = Some(line.split(" · ").next().unwrap_or(line).to_owned());
                }
            }
        }
    }
    limits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_account_wide_limits_from_the_usage_panel() {
        let limits = parse(
            "Current session\n████ 19% used\nResets 3pm\nCurrent week (all models)\n██ 8% used\nCurrent week (Sonnet only)\n██ 50% used",
        );
        assert_eq!(limits.len(), 2);
        assert_eq!(limits[0].remaining, 81.);
        assert_eq!(limits[1].remaining, 92.);
        assert!(!is_ready("Trust this folder?\n❯ Yes"));
    }

    #[test]
    #[ignore = "Checks startup and refresh through the signed-in CLI without model prompts"]
    fn refresh_current_account() {
        assert!(
            crate::profile_dir().is_some(),
            "Set a disposable RELAY_DATA_DIR first"
        );
        if read(false).unwrap().is_none() {
            assert!(read(true).unwrap().is_some(), "Claude usage setup failed");
        }
        let mut room = Room::default();
        for _ in 0..2 {
            room.refresh();
            let deadline = Instant::now() + Duration::from_secs(30);
            while room.providers.iter().any(|provider| provider.loading) {
                room.poll();
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(50));
            }
            let claude = &room.providers[Agent::Claude as usize];
            assert!(claude.quota_note.is_none(), "{:?}", claude.quota_note);
            assert!(claude.limits.iter().any(|limit| limit.window == "5 hours"));
            assert!(claude.limits.iter().any(|limit| limit.window == "Weekly"));
            assert!(
                claude
                    .limits
                    .iter()
                    .any(|limit| limit.reset_label.is_some())
            );
        }
    }
}
