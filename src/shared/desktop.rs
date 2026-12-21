use super::*;
use std::sync::Mutex;
use tauri::Manager;

struct Desktop {
    room: Room,
    query: String,
}

pub(crate) fn run() {
    let mut room = Room::load();
    room.refresh();
    tauri::Builder::default()
        .manage(Mutex::new(Desktop {
            room,
            query: String::new(),
        }))
        .invoke_handler(tauri::generate_handler![relay, provider_plugins])
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                let state = window.state::<Mutex<Desktop>>();
                if let Ok(mut app) = state.lock() {
                    app.room.finish();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("Could not start Relay");
}

#[tauri::command]
async fn provider_plugins(index: usize) -> Result<Value, String> {
    let agent = *AGENTS
        .get(index)
        .ok_or_else(|| "Choose a provider".to_owned())?;
    tauri::async_runtime::spawn_blocking(move || connections::installed(agent))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn relay(
    state: tauri::State<'_, Mutex<Desktop>>,
    action: String,
    data: Value,
) -> Result<Value, String> {
    let mut app = state
        .lock()
        .map_err(|_| "Relay is unavailable".to_string())?;
    app.handle(&action, data).map_err(|e| e.to_string())
}

impl Desktop {
    fn handle(&mut self, action: &str, data: Value) -> Result<Value> {
        let r = &mut self.room;
        r.poll();
        r.autosave();
        r.detect_selected_window();
        let busy = r.providers.iter().any(|p| p.pending);
        let index = || {
            data["index"]
                .as_u64()
                .map(|n| n as usize)
                .context("Choose an item")
        };
        let text = || data["text"].as_str().context("Missing text");
        if let Some(thread) = data["thread"].as_u64() {
            ensure!(thread as usize == r.thread_id, "The conversation changed");
        }
        if busy {
            ensure!(
                matches!(
                    action,
                    "sync"
                        | "stop"
                        | "approve"
                        | "edit_diff"
                        | "review_edits"
                        | "draft"
                        | "search"
                        | "context"
                        | "auto"
                        | "login"
                        | "install"
                        | "finish"
                        | "folder"
                ),
                "Wait for this reply to finish"
            );
        }
        match action {
            "sync" => (),
            "finish" => r.finish(),
            "refresh" => r.refresh(),
            "claude_usage_setup" => r.setup_claude_usage()?,
            "search" => self.query = text()?.trim().to_lowercase(),
            "new" => {
                r.new_chat();
                self.query.clear();
            }
            "restore" | "pin" | "delete" | "rename" => {
                let i = index()?;
                ensure!(i <= r.threads.len(), "Chat unavailable");
                match action {
                    "restore" if i > 0 => r.restore(i - 1),
                    "rename" => {
                        let name = text()?.trim();
                        ensure!(!name.is_empty(), "Choose a name");
                        r.apply_chat_action(i, ChatAction::Rename(name.to_string()));
                    }
                    "pin" => r.apply_chat_action(i, ChatAction::Pin),
                    "delete" => r.apply_chat_action(i, ChatAction::Delete),
                    _ => (),
                }
            }
            "draft" | "send" => {
                if text()? != r.current.draft {
                    r.current.draft = text()?.into();
                    if r.current.selection.is_none() && !r.current.draft.is_empty() {
                        if r.selection_ready() {
                            r.remember_model();
                        } else {
                            r.current.selection = r.last_selected.clone();
                        }
                    }
                    r.archive.changed(true);
                }
                if action == "send" {
                    ensure!(
                        r.selection_ready() && !r.current.draft.trim().is_empty(),
                        "Choose a connected model and enter a message"
                    );
                    r.send()?;
                }
            }
            "fast" => {
                ensure!(
                    r.active == Agent::ChatGpt && r.selection_ready(),
                    "Choose a ChatGPT model"
                );
                r.current.fast = data["enabled"].as_bool().context("Missing Fast setting")?;
                r.remember_model();
            }
            "auto_compact" => {
                let argument = data["text"].as_str().unwrap_or_default().trim();
                if argument.is_empty() {
                    r.current.auto_compact = data["enabled"]
                        .as_bool()
                        .context("Missing automatic compaction setting")?;
                } else {
                    r.current.auto_compact_tokens = Some(compact::parse_tokens(argument)?);
                    r.current.auto_compact = true;
                }
                r.archive.changed(false);
            }
            "model" => {
                let a = *AGENTS.get(index()?).context("Unknown provider")?;
                let p = &r.providers[a as usize];
                let i = p
                    .models
                    .iter()
                    .position(|m| Some(m.id.as_str()) == data["id"].as_str())
                    .context("Model unavailable")?;
                let effort = if data["reset"] == true {
                    Some(default_effort(a, &p.models[i]).to_owned())
                } else {
                    data["effort"].as_str().map(String::from)
                };
                if let Some(e) = &effort {
                    ensure!(
                        (data["reset"] == true && e.is_empty()) || p.models[i].efforts.contains(e),
                        "Unavailable effort"
                    );
                }
                r.select_model(a, i, effort);
                r.detect_selected_window();
            }
            "stop" => {
                r.cancel.store(true, Ordering::Relaxed);
                r.approval = None;
                r.review = None;
            }
            "edit_diff" | "review_edits" => {
                let review = r.review.as_ref().context("Edit review closed")?;
                ensure!(
                    data["id"].as_u64() == Some(review.id as u64),
                    "Edit review changed"
                );
                if action == "edit_diff" {
                    let change = review.changes.get(index()?).context("File unavailable")?;
                    return Ok(json!(change));
                }
                let apply = data["apply"].as_bool().context("Choose Apply or Reject")?;
                let review = r.review.take().unwrap();
                review
                    .decision
                    .send(apply)
                    .map_err(|_| anyhow::anyhow!("Edit review closed"))?;
            }
            "undo_edit" => {
                let i = index()?;
                let edit = r.current.applied_edits.get(i).context("Edit unavailable")?;
                ensure!(edit.change.path == text()?, "Edit changed");
                edit.undo(r.current.project.as_ref().context("Choose a project")?)?;
                r.current.applied_edits.remove(i);
                r.archive.changed(false);
            }
            "approve" => {
                let req = r.approval.as_ref().context("Request closed")?;
                ensure!(data["command"] == req.command, "Command changed");
                let decision = text()?;
                if matches!(decision, "always" | "once") {
                    let root = r
                        .current
                        .project
                        .as_ref()
                        .context("Missing project")?
                        .canonical_root()?;
                    ensure!(root == req.canonical, "Project changed");
                    if decision == "always" {
                        r.save_permission(&root, r.active, store::Permission::FullAccess)?;
                    } else if r.permission(&root, r.active) == store::Permission::ApproveForMe {
                        r.approved_commands.insert(req.command.clone());
                    }
                }
                let _ = req.decision.send(matches!(decision, "always" | "once"));
                r.approval = None;
            }
            "login" | "install" => {
                let a = *AGENTS.get(index()?).context("Choose an account")?;
                if action == "login" {
                    a.login()?;
                } else {
                    open::that_detached(a.url())?;
                }
            }
            "codex_stream_login" => {
                Agent::ChatGpt.login_in_codex_home(&codex_stream::home(true)?)?
            }
            "plugin_manager" | "plugin_install" | "provider_apps" | "provider_connections" => {
                let agent = *AGENTS.get(index()?).context("Choose an account")?;
                match action {
                    "plugin_manager" => connections::launch(agent, None)?,
                    "plugin_install" => connections::launch(agent, Some(text()?.trim()))?,
                    "provider_apps" if agent == Agent::Gemini => connections::launch(agent, None)?,
                    "provider_apps" => open::that_detached(connections::apps_url(agent))?,
                    _ => {
                        ensure!(
                            agent != Agent::Gemini,
                            "Manage Antigravity plugins in its provider profile"
                        );
                        let root = r
                            .current
                            .project
                            .as_ref()
                            .context("No linked project")?
                            .canonical_root()?;
                        let enabled = data["enabled"]
                            .as_bool()
                            .context("Missing connection setting")?;
                        r.set_provider_connections(&root, agent, enabled)?;
                    }
                }
            }
            "attach" | "open_project" => {
                if let Some(folder) = rfd::FileDialog::new()
                    .set_title("Choose shared project")
                    .pick_folder()
                {
                    let project = project::Project::connect(folder, project::vault()?)?;
                    if action == "open_project" {
                        ensure!(r.new_chat(), "Could not save the current chat");
                        self.query.clear();
                    }
                    r.current.project = Some(project);
                    r.project_ui = Default::default();
                    r.archive.changed(false);
                }
            }
            "project_session" => {
                let project = std::iter::once(&r.current)
                    .chain(&r.threads)
                    .nth(index()?)
                    .and_then(|chat| chat.project.clone())
                    .context("Project unavailable")?;
                project.canonical_root()?;
                ensure!(r.new_chat(), "Could not save the current chat");
                r.current.project = Some(project);
                r.project_ui = Default::default();
                r.archive.changed(false);
                self.query.clear();
            }
            "detach" => {
                r.current.project = None;
                r.project_ui = Default::default();
                r.archive.changed(false);
            }
            "auto" => {
                r.set_auto_approve(data["enabled"].as_bool().context("Missing preference")?)?
            }
            "permission" => {
                let agent = *AGENTS.get(index()?).context("Choose an account")?;
                let mode =
                    serde_json::from_value(data["mode"].clone()).context("Unknown permission")?;
                let root = r
                    .current
                    .project
                    .as_ref()
                    .context("No linked project")?
                    .canonical_root()?;
                r.save_permission(&root, agent, mode)?;
            }
            "antigravity_mcp_setup" => {
                let root = r
                    .current
                    .project
                    .as_ref()
                    .context("No linked project")?
                    .canonical_root()?;
                let servers = r
                    .mcp_servers(&root)?
                    .into_iter()
                    .filter(|server| server.agent == Agent::Gemini)
                    .collect::<Vec<_>>();
                let base = crate::data_dir().context("Relay data folder unavailable")?;
                let workspace = mcp::antigravity_setup_workspace(&base, &servers)?;
                Agent::Gemini
                    .open_console(&["--settings", r#"{"modelProvider":""}"#], &workspace)?;
            }
            "mcp_add" | "mcp_remove" => {
                let root = r
                    .current
                    .project
                    .as_ref()
                    .context("No linked project")?
                    .canonical_root()?;
                let agent = *AGENTS.get(index()?).context("Choose an account")?;
                let name = text()?.trim().to_owned();
                let mut servers = r.mcp_servers(&root)?;
                servers.retain(|server| server.agent != agent || server.name != name);
                if action == "mcp_add" {
                    ensure!(servers.len() < 30, "This project has too many MCP servers");
                    let server = mcp::Server {
                        agent,
                        name,
                        url: data["url"]
                            .as_str()
                            .context("Enter a server URL")?
                            .trim()
                            .to_owned(),
                    };
                    server.validate()?;
                    servers.push(server);
                }
                r.save_mcp_servers(&root, &servers)?;
            }
            "read" | "save" | "obsidian" | "folder" => {
                let p = r.current.project.as_ref().context("Choose a project")?;
                match action {
                    "folder" => p.open(None)?,
                    "obsidian" => p.open(Some(index()?))?,
                    "read" => {
                        ensure!(index()? < project::NOTES.len(), "Unknown note");
                        r.project_ui.read(p, index()?)?;
                        return Ok(json!({"text":r.project_ui.saved}));
                    }
                    _ => {
                        ensure!(
                            r.project_ui.selected == index()?
                                && data["original"] == r.project_ui.saved,
                            "Reload the note first"
                        );
                        r.project_ui.edit = text()?.into();
                        r.project_ui.save(p)?;
                    }
                }
            }
            "context" => {
                let request = r.next_request();
                let mut notes = vec![];
                let mut files = vec![];
                let (raw, history, budget, system, tools) = if let Some(p) = &r.current.project {
                    files = p.files()?;
                    notes = p.excerpts()?;
                    let empty = project::request(&[], &request.draft);
                    let overhead = project::preview(&empty, &notes, &files).0.len() - 2;
                    let (history, budget) = request.history_for(overhead);
                    let text = project::request(&history, &request.draft);
                    let (raw, system, tools) = project::preview(&text, &notes, &files);
                    (raw, history, budget, system, tools)
                } else {
                    let (raw, history, budget) = request.plain();
                    (raw, history, budget, Room::CHAT_RULES, "")
                };
                return Ok(json!({
                    "history":history,"files":files,"notes":notes,"draft":request.draft,
                    "raw":raw,"system":system,"tools":tools,"compaction":budget
                }));
            }
            _ => bail!("Unknown action"),
        }
        r.autosave();
        Ok(self.snapshot())
    }

    fn snapshot(&self) -> Value {
        let r = &self.room;
        let chats = std::iter::once(&r.current)
            .chain(&r.threads)
            .enumerate()
            .filter(|(_, c)| !c.empty())
            .filter_map(|(i, c)| {
                let title = view::title(c);
                let matches = |s: &str| s.to_lowercase().contains(&self.query);
                if !self.query.is_empty()
                    && !matches(&title)
                    && !matches(&c.draft)
                    && !c.history.iter().any(|m| matches(&m.text))
                {
                    return None;
                }
                Some(json!({
                    "index":i, "title":title, "pinned":c.pinned, "time":c.activity()/1000,
                    "project":c.project.as_ref().map(|p|p.root())
                }))
            })
            .collect::<Vec<_>>();
        let project_root = r
            .current
            .project
            .as_ref()
            .and_then(|p| p.canonical_root().ok());
        let provider_connections = project_root
            .as_ref()
            .and_then(|root| r.provider_connections(root).ok())
            .unwrap_or_default();
        let providers = AGENTS.map(|a| {
            let p = &r.providers[a as usize];
            let company = match a {
                Agent::ChatGpt => "OpenAI",
                Agent::Claude => "Anthropic",
                Agent::Gemini => "Google",
            };
            json!({
                "name":a.cli(), "company":company, "auth":p.auth.unwrap_or(Auth::Checking).label(),
                "permission":project_root.as_ref().map(|root| r.permission(root, a)),
                "profileConnections":provider_connections.contains(&a),
                "loading":p.loading, "models":p.models, "selected":p.selected,
                "liveReplies":(a == Agent::ChatGpt).then_some(p.codex_home.is_some()),
                "effort":p.effort, "limits":p.limits, "pending":p.pending, "quota_note":p.quota_note
            })
        });
        let approval = r
            .approval
            .as_ref()
            .map(|req| json!({"command":req.command,"folder":req.folder,"changed":req.changed}));
        let review = r.review.as_ref().map(|req| {
            let files: Vec<_> = req.changes.iter().map(|file| &file.path).collect();
            json!({"id":req.id,"folder":req.root,"files":files,"command":req.command})
        });
        let applied_edits: Vec<_> = r
            .current
            .applied_edits
            .iter()
            .enumerate()
            .filter(|(_, edit)| Some(&edit.root) == project_root.as_ref())
            .map(|(index, edit)| json!({"index":index,"path":edit.change.path}))
            .collect();
        let (partial, tool_running) = r.stream.snapshot();
        let terminal = r.terminal_log.snapshot();
        let mcp_servers = project_root.as_ref().and_then(|root| r.mcp_servers(root).ok())
            .unwrap_or_default().into_iter()
            .map(|server| json!({"provider":server.agent as usize,"name":server.name,"url":server.url}))
            .collect::<Vec<_>>();
        json!({"thread":r.thread_id,"chats":chats,"title":view::title(&r.current),"history":r.current.history,"draft":r.current.draft,
            "fast":r.current.fast,"autoCompact":r.current.auto_compact,"autoCompactTokens":r.current.auto_compact_tokens,
            "modelContextWindow":r.selected_context_window(),
            "modelWindowChecking":r.selected_window_probe().is_some(),
            "mcpServers":mcp_servers,
            "measurements":r.current.measurements,
            "providers":providers,"active":r.active as usize,"ready":r.selection_ready(),"project":r.current.project,"notes":project::NOTES,
            "auto":r.auto_approve_enabled(),"approval":approval,"review":review,"appliedEdits":applied_edits,
            "partial":partial,"toolRunning":tool_running,"running":r.running,
            "terminal":terminal.terminal_output,"commandRuns":terminal.command_runs,
            "error":r.archive.error,"unreadable":r.archive.unreadable,"version":env!("CARGO_PKG_VERSION")})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desktop(dir: &std::path::Path) -> Desktop {
        Desktop {
            room: Room::from_dir(dir.join("history")),
            query: String::new(),
        }
    }

    #[test]
    fn stale_actions_cannot_overwrite_another_thread() {
        let tmp = tempfile::tempdir().unwrap();
        let mut app = desktop(tmp.path());
        app.handle("draft", json!({"thread":0,"text":"first"}))
            .unwrap();
        let next = app.handle("new", json!({"thread":0})).unwrap();
        assert_eq!(next["thread"], 1);
        assert!(
            app.handle("draft", json!({"thread":0,"text":"stale"}))
                .is_err()
        );
        assert!(app.handle("delete", json!({"thread":0,"index":1})).is_err());
        app.handle("draft", json!({"thread":1,"text":"second"}))
            .unwrap();
        app.handle("finish", json!({})).unwrap();
        let mut restored = desktop(tmp.path());
        assert_eq!(restored.snapshot()["draft"], "second");
        let found = restored.handle("search", json!({"text":"FIRST"})).unwrap();
        assert_eq!(found["chats"][0]["index"], 1);
        let first = restored.handle("restore", json!({"index":1})).unwrap();
        assert_eq!(first["draft"], "first");
    }

    #[test]
    fn auto_compact_persists_per_chat_and_only_changes_the_request() {
        let tmp = tempfile::tempdir().unwrap();
        let mut app = desktop(tmp.path());
        app.room.current = store::Chat::default();
        let older = format!(
            "Earlier requirement {} Decision retained",
            "🧭".repeat(15_000)
        );
        for (by, text) in [("You", older.as_str()), ("ChatGPT", "Recent answer")] {
            app.room.current.history.push(Message {
                by: by.into(),
                text: text.into(),
                error: false,
                speed: None,
            });
        }
        app.room.current.draft = "Latest request".into();
        let before = app.handle("context", json!({})).unwrap();
        assert_eq!(before["history"][0]["text"], older);

        let enabled = app.handle("auto_compact", json!({"enabled":true})).unwrap();
        assert_eq!(enabled["autoCompact"], true);
        assert_eq!(enabled["history"][0]["text"], older);
        let mut reopened = desktop(tmp.path());
        assert_eq!(reopened.snapshot()["autoCompact"], true);
        let preview = reopened.handle("context", json!({})).unwrap();
        let history = preview["history"].as_array().unwrap();
        assert_eq!(history[0]["author"], "Relay");
        let extract = history[1]["text"].as_str().unwrap();
        assert!(extract.starts_with("Earlier requirement"));
        assert!(extract.ends_with("Decision retained"));
        assert_eq!(history[2]["text"], "Recent answer");
        let raw = preview["raw"].as_str().unwrap();
        assert_eq!(raw, reopened.room.prompt());
        assert!(raw.len() < 48 * 1024);
        assert!(raw.ends_with("Latest request"));

        let fresh = reopened.handle("new", json!({})).unwrap();
        assert_eq!(fresh["autoCompact"], true);
        assert_eq!(fresh["autoCompactTokens"], 475_000);
        reopened.handle("restore", json!({"index":1})).unwrap();
        reopened
            .handle("auto_compact", json!({"enabled":false}))
            .unwrap();
        let restored = reopened.handle("context", json!({})).unwrap();
        assert_eq!(restored["history"], before["history"]);

        let configured = reopened
            .handle("auto_compact", json!({"text":"400k","enabled":false}))
            .unwrap();
        assert_eq!(configured["autoCompact"], true);
        assert_eq!(configured["autoCompactTokens"], 400_000);
        let mut reopened = desktop(tmp.path());
        assert_eq!(reopened.snapshot()["autoCompactTokens"], 400_000);
        let below_threshold = reopened.handle("context", json!({})).unwrap();
        assert_eq!(below_threshold["history"], before["history"]);

        assert!(
            reopened
                .handle("auto_compact", json!({"text":"0k"}))
                .is_err()
        );
        assert!(
            reopened
                .handle("auto_compact", json!({"text":"4294968k"}))
                .is_err()
        );
        assert_eq!(reopened.snapshot()["autoCompactTokens"], 400_000);
        let lowered = reopened
            .handle("auto_compact", json!({"text":"10000"}))
            .unwrap();
        assert_eq!(lowered["autoCompactTokens"], 10_000);
        let above_threshold = reopened.handle("context", json!({})).unwrap();
        assert_eq!(above_threshold["history"][0]["author"], "Relay");
        assert!(above_threshold["history"].to_string().len() <= 30_000);
        assert_eq!(lowered["history"][0]["text"], older);
    }

    #[test]
    fn adaptive_compaction_uses_the_selected_window_and_current_draft() {
        let tmp = tempfile::tempdir().unwrap();
        let mut app = desktop(tmp.path());
        app.room.providers[0].models = vec![
            Choice {
                id: "small".into(),
                context_window: Some(5_000),
                ..Default::default()
            },
            Choice {
                id: "large".into(),
                context_window: Some(1_000_000),
                ..Default::default()
            },
            Choice {
                id: "unknown".into(),
                ..Default::default()
            },
        ];
        let original = "Test history ".repeat(1_000);
        app.room.current.history.push(Message {
            by: "You".into(),
            text: original.clone(),
            error: false,
            speed: None,
        });
        let before = app.handle("context", json!({})).unwrap();
        assert_eq!(before["compaction"]["chosenTokens"], 475_000);
        assert_eq!(before["compaction"]["modelWindow"], 5_000);
        assert_eq!(before["history"][0]["text"], original);
        let effective = before["compaction"]["effectiveTokens"].as_u64().unwrap();

        app.room.current.draft = "abcdefgh".repeat(1_000);
        let after = app.handle("context", json!({})).unwrap();
        assert_eq!(after["compaction"]["effectiveTokens"], effective - 2_000);
        assert_eq!(after["history"][0]["author"], "Relay");
        assert_eq!(after["raw"], app.room.prompt());
        assert_eq!(app.room.current.history[0].text, original);

        app.room.providers[0].selected = 1;
        let large = app.handle("context", json!({})).unwrap();
        assert_eq!(large["compaction"]["effectiveTokens"], 475_000);
        assert_eq!(large["history"][0]["text"], original);
        app.room.providers[0].selected = 2;
        let unknown = app.handle("context", json!({})).unwrap();
        assert_eq!(unknown["compaction"]["effectiveTokens"], 475_000);
        assert!(unknown["compaction"]["modelWindow"].is_null());

        app.room.current.measurements.push(usage::Measurement {
            model: "unknown".into(),
            input: 0,
            output: 0,
            cached: None,
            thinking: None,
            window: Some(6_000),
            tier: None,
        });
        let measured = app.handle("context", json!({})).unwrap();
        assert_eq!(measured["compaction"]["modelWindow"], 6_000);
        app.room.providers[0]
            .context_windows
            .insert("unknown".into(), Some(8_000));
        let detected = app.handle("context", json!({})).unwrap();
        assert_eq!(detected["compaction"]["modelWindow"], 8_000);
        assert_eq!(detected["compaction"]["chosenTokens"], 475_000);
        app.handle("auto_compact", json!({"text":"1k"})).unwrap();
        let custom = app.handle("context", json!({})).unwrap();
        assert_eq!(custom["compaction"]["effectiveTokens"], 1_000);
        app.handle("auto_compact", json!({"enabled":false}))
            .unwrap();
        let off = app.handle("context", json!({})).unwrap();
        assert!(off["compaction"].is_null());
        assert_eq!(off["history"][0]["text"], original);
    }

    #[test]
    fn project_compaction_budgets_for_tool_results_in_later_rounds() {
        let tmp = tempfile::tempdir().unwrap();
        let mut app = desktop(tmp.path());
        let root = tmp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("fixture.txt"), "A".repeat(10_000)).unwrap();
        let project = project::Project::connect(root, tmp.path().join("notes")).unwrap();
        app.room.current.project = Some(project.clone());
        app.room.providers[0].models = vec![Choice {
            id: "small".into(),
            context_window: Some(5_000),
            ..Default::default()
        }];
        for n in 0..3 {
            app.room.current.history.push(Message {
                by: "You".into(),
                text: format!("Message {n} {}", "test ".repeat(600)),
                error: false,
                speed: None,
            });
        }
        let preview = app.handle("context", json!({})).unwrap();
        assert_eq!(preview["history"].as_array().unwrap().len(), 3);
        let request = app.room.next_request();
        let mut rounds = 0;
        project
            .run(
                "Fixture",
                |notes, envelope_bytes| request.project(notes, envelope_bytes),
                |_, _, _| bail!("Unexpected command"),
                |prompt| {
                    rounds += 1;
                    if rounds == 1 {
                        assert_eq!(preview["raw"], prompt);
                        return Ok((r#"RELAY_READ ["fixture.txt"]"#.into(), vec![]));
                    }
                    assert!(prompt.contains("Earlier conversation context was compacted"));
                    assert!(prompt.contains(&"A".repeat(10_000)));
                    Ok(("Done".into(), vec![]))
                },
                |_, _, _| bail!("Unexpected review"),
                |_, _| {},
            )
            .unwrap();
        assert_eq!(rounds, 2);
    }

    #[test]
    fn project_edit_review_round_trips_through_the_bridge_and_encrypted_history() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        let file = root.join("value.txt");
        std::fs::write(&file, "before").unwrap();
        let mut app = desktop(tmp.path());
        let project = project::Project::connect(root, tmp.path().join("notes")).unwrap();
        app.room.current.project = Some(project.clone());
        app.room.providers[0].pending = true;
        let tx = app.room.tx.clone();
        let cancel = app.room.cancel.clone();
        let worker = thread::spawn(move || {
            let mut first = true;
            let response = project.run(
                "Fixture",
                |_, _| "Edit the value".into(),
                |_, _, _| bail!("Unexpected command"),
                |_| {
                    let answer = if first {
                        "RELAY_READ [\"value.txt\"]"
                    } else {
                        "Done\nRELAY_EDIT [{\"path\":\"value.txt\",\"content\":\"after\"}]"
                    };
                    first = false;
                    Ok((answer.into(), vec![]))
                },
                |root, changes, command| project::review(root, changes, command, &tx, &cancel),
                |root, change| {
                    tx.send(Event::AppliedEdit(project::AppliedEdit {
                        root: root.into(),
                        change: change.clone(),
                    }))
                    .unwrap();
                },
            );
            tx.send(Event::Reply(
                Agent::ChatGpt,
                "Fixture".into(),
                response,
                None,
            ))
            .unwrap();
        });
        let start = Instant::now();
        let id = loop {
            let state = app.handle("sync", json!({})).unwrap();
            if let Some(id) = state["review"]["id"].as_u64() {
                assert_eq!(state["review"]["files"], json!(["value.txt"]));
                break id;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "before");
        let diff = app.handle("edit_diff", json!({"id":id,"index":0})).unwrap();
        assert_eq!(diff["before"], "before");
        assert_eq!(diff["after"], "after");
        assert!(
            app.handle("review_edits", json!({"id":id + 1,"apply":true}))
                .is_err()
        );
        app.handle("review_edits", json!({"id":id,"apply":true}))
            .unwrap();
        worker.join().unwrap();
        app.handle("finish", json!({})).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "after");
        let mut restored = desktop(tmp.path());
        assert_eq!(
            restored.snapshot()["appliedEdits"],
            json!([{"index":0,"path":"value.txt"}])
        );
        restored
            .handle("undo_edit", json!({"index":0,"text":"value.txt"}))
            .unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "before");
        assert_eq!(restored.snapshot()["appliedEdits"], json!([]));
    }

    #[test]
    fn stop_preserves_visible_partial_reply_and_clears_live_state() {
        let tmp = tempfile::tempdir().unwrap();
        let mut app = desktop(tmp.path());
        app.room.providers[2].pending = true;
        app.room.stream = stream::Preview::new(true);
        let event = json!({"event":"step_update","step_update":{
            "step_type":"agent_response","state":"ACTIVE","text_delta":"Partial reply\nRELAY_NOTE hidden"
        }});
        stream::read(
            event.to_string().as_bytes(),
            Agent::Gemini,
            "gemini",
            &app.room.stream,
        );
        assert_eq!(
            app.handle("sync", json!({})).unwrap()["partial"],
            "Partial reply"
        );
        app.handle("stop", json!({})).unwrap();
        app.room
            .tx
            .send(Event::Reply(
                Agent::Gemini,
                "Fixture".into(),
                Err(anyhow::anyhow!("Stopped")),
                None,
            ))
            .unwrap();
        let stopped = app.handle("finish", json!({})).unwrap();
        assert_eq!(stopped["partial"], "");
        assert_eq!(stopped["history"][0]["text"], "Partial reply");
        assert_eq!(stopped["history"][1]["text"], "Stopped");
        let restored = desktop(tmp.path()).snapshot();
        assert_eq!(restored["history"][0]["text"], "Partial reply");
    }

    #[test]
    fn new_session_preserves_project_and_keeps_drafts_separate() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("demo");
        std::fs::create_dir(&root).unwrap();
        let mut app = desktop(tmp.path());
        app.room.current.project =
            Some(project::Project::connect(root.clone(), tmp.path().join("notes")).unwrap());
        app.handle("draft", json!({"text":"first draft"})).unwrap();
        app.handle("new", json!({})).unwrap();
        let next = app.handle("project_session", json!({"index":1})).unwrap();
        assert_eq!(next["draft"], "");
        assert_eq!(next["fast"], false);
        assert_eq!(next["chats"][0]["project"], json!(root));
        assert_eq!(next["chats"][1]["project"], json!(root));
        app.handle("finish", json!({})).unwrap();
        let mut reopened = desktop(tmp.path());
        let next = reopened.snapshot();
        assert_eq!(next["project"]["root"], json!(root));
        let first = reopened.handle("restore", json!({"index":1})).unwrap();
        assert_eq!(first["draft"], "first draft");
        assert_eq!(first["project"], next["project"]);
    }

    #[test]
    fn bridge_rejects_unsupported_effort_and_reports_context() {
        let tmp = tempfile::tempdir().unwrap();
        let mut app = desktop(tmp.path());
        app.room.providers[0].models.push(Choice {
            id: "example".into(),
            name: "Example".into(),
            efforts: vec!["low".into(), "high".into()],
            context_window: Some(12345),
        });
        assert!(
            app.handle("model", json!({"index":0,"id":"example","effort":"max"}))
                .is_err()
        );
        let chosen = app
            .handle("model", json!({"index":0,"id":"example","effort":"high"}))
            .unwrap();
        assert_eq!(chosen["providers"][0]["effort"], "high");
        assert_eq!(chosen["providers"][0]["models"][0]["context_window"], 12345);
        assert_eq!(chosen["ready"], true);
        let fast = app.handle("fast", json!({"enabled":true})).unwrap();
        assert_eq!(fast["fast"], true);
        assert_eq!(fast["providers"][0]["effort"], "high");
        let reset = app
            .handle("model", json!({"index":0,"id":"example","reset":true}))
            .unwrap();
        assert_eq!(reset["providers"][0]["effort"], "");
        app.room.providers[0].models[0]
            .efforts
            .push("medium".into());
        let reset = app
            .handle("model", json!({"index":0,"id":"example","reset":true}))
            .unwrap();
        assert_eq!(reset["providers"][0]["effort"], "medium");
        for n in 0..20 {
            app.room.current.history.push(Message {
                by: "You".into(),
                text: n.to_string(),
                error: n == 19,
                speed: None,
            });
        }
        let plain = app.handle("context", json!({})).unwrap();
        assert_eq!(plain["raw"], app.room.prompt());
        assert_eq!(plain["history"].as_array().unwrap().len(), 19);
        let root = tmp.path().join("demo");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("demo.rs"), "fn main() {}").unwrap();
        app.room.current.project =
            Some(project::Project::connect(root, tmp.path().join("notes")).unwrap());
        let ctx = app.handle("context", json!({})).unwrap();
        assert_eq!(ctx["history"].as_array().unwrap().len(), 16);
        assert_eq!(ctx["history"][0]["text"], "3");
        assert_eq!(ctx["notes"].as_array().unwrap().len(), 8);
        assert_eq!(ctx["files"], json!(["demo.rs"]));
        assert!(ctx["raw"].as_str().unwrap().contains("demo.rs"));
        assert!(ctx["tools"].as_str().unwrap().contains("RELAY_RUN"));
    }

    #[test]
    fn provider_connections_are_saved_per_project_and_provider() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("demo");
        std::fs::create_dir(&root).unwrap();
        let mut app = desktop(tmp.path());
        app.room.current.project =
            Some(project::Project::connect(root.clone(), tmp.path().join("notes")).unwrap());
        let next = app
            .handle("provider_connections", json!({"index":0,"enabled":true}))
            .unwrap();
        assert_eq!(next["providers"][0]["profileConnections"], true);
        assert_eq!(next["providers"][1]["profileConnections"], false);
        app.handle("draft", json!({"text":"test"})).unwrap();
        app.handle("finish", json!({})).unwrap();
        let mut reopened = desktop(tmp.path());
        assert_eq!(
            reopened.snapshot()["providers"][0]["profileConnections"],
            true
        );
        assert_eq!(
            reopened.handle("new", json!({})).unwrap()["providers"][0]["profileConnections"],
            false
        );
    }

    #[test]
    fn mcp_servers_are_scoped_by_project_and_provider() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("demo");
        std::fs::create_dir(&root).unwrap();
        let mut app = desktop(tmp.path());
        app.room.current.project =
            Some(project::Project::connect(root.clone(), tmp.path().join("notes")).unwrap());
        for index in 0..3 {
            app.handle(
                "mcp_add",
                json!({"index":index,"text":"docs","url":"https://example.com/mcp"}),
            )
            .unwrap();
        }
        assert!(
            app.handle(
                "mcp_add",
                json!({"index":1,"text":"docs","url":"file:///tmp/mcp"})
            )
            .is_err()
        );
        assert_eq!(app.snapshot()["mcpServers"].as_array().unwrap().len(), 3);
        app.handle("mcp_remove", json!({"index":1,"text":"docs"}))
            .unwrap();
        app.handle("draft", json!({"text":"test"})).unwrap();
        app.handle("finish", json!({})).unwrap();
        let mut reopened = desktop(tmp.path());
        let saved = reopened.snapshot();
        assert_eq!(saved["mcpServers"][0]["provider"], 0);
        assert_eq!(saved["mcpServers"][1]["provider"], 2);
        assert_eq!(saved["mcpServers"].as_array().unwrap().len(), 2);
        assert_eq!(
            reopened.handle("new", json!({})).unwrap()["mcpServers"],
            json!([])
        );
    }

    #[test]
    fn provider_permissions_follow_model_switches_and_survive_restart() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("demo");
        std::fs::create_dir(&root).unwrap();
        let canonical = root.canonicalize().unwrap();
        let mut app = desktop(tmp.path());
        app.room.current.project =
            Some(project::Project::connect(root.clone(), tmp.path().join("notes")).unwrap());
        let modes = ["ask", "approve_for_me", "full_access"];
        for (index, mode) in modes.iter().enumerate() {
            app.handle("permission", json!({"index":index,"mode":mode}))
                .unwrap();
        }
        let load_models = |app: &mut Desktop| {
            for agent in AGENTS {
                let models = ["first", "second"]
                    .into_iter()
                    .map(|name| Choice {
                        id: name.into(),
                        name: name.into(),
                        ..Default::default()
                    })
                    .collect();
                app.room
                    .tx
                    .send(Event::Info(agent, Auth::Connected, models))
                    .unwrap();
            }
        };
        let check_switches = |app: &mut Desktop| {
            load_models(app);
            for (index, model) in [
                (0, "first"),
                (1, "first"),
                (2, "first"),
                (1, "second"),
                (0, "second"),
                (2, "second"),
            ] {
                let snapshot = app
                    .handle("model", json!({"index":index,"id":model}))
                    .unwrap();
                assert_eq!(snapshot["active"], index);
                for (provider, mode) in modes.iter().enumerate() {
                    assert_eq!(snapshot["providers"][provider]["permission"], *mode);
                }
                let request = |app: &mut Desktop| {
                    let (decision, rx) = std::sync::mpsc::channel();
                    app.room.review_command(shell::Approval {
                        canonical: canonical.clone(),
                        folder: root.display().to_string(),
                        command: "Get-Date".into(),
                        changed: vec![],
                        decision,
                    });
                    rx
                };
                let initial = request(app);
                if modes[index] == "full_access" {
                    assert!(initial.try_recv().unwrap());
                    assert!(app.room.approval.is_none());
                } else {
                    assert!(initial.try_recv().is_err());
                    app.handle("approve", json!({"command":"Get-Date","text":"once"}))
                        .unwrap();
                    assert!(initial.try_recv().unwrap());
                    let repeat = request(app);
                    if modes[index] == "approve_for_me" {
                        assert!(repeat.try_recv().unwrap());
                    } else {
                        assert!(repeat.try_recv().is_err());
                        app.handle("approve", json!({"command":"Get-Date","text":"decline"}))
                            .unwrap();
                        assert!(!repeat.try_recv().unwrap());
                    }
                }
                app.room.approved_commands.clear();
            }
        };
        check_switches(&mut app);
        app.handle("finish", json!({})).unwrap();
        check_switches(&mut desktop(tmp.path()));
    }

    #[test]
    fn approve_for_me_remembers_only_approved_commands_for_the_reply() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("demo");
        std::fs::create_dir(&root).unwrap();
        let mut app = desktop(tmp.path());
        app.room.current.project =
            Some(project::Project::connect(root.clone(), tmp.path().join("notes")).unwrap());
        let snapshot = app
            .handle("permission", json!({"index":0,"mode":"approve_for_me"}))
            .unwrap();
        assert_eq!(snapshot["providers"][0]["permission"], "approve_for_me");
        assert_eq!(snapshot["providers"][1]["permission"], "ask");
        app.room.providers[0].pending = true;
        let request = |app: &mut Desktop, command: &str| {
            let (decision, rx) = std::sync::mpsc::channel();
            app.room.review_command(shell::Approval {
                canonical: root.canonicalize().unwrap(),
                folder: root.display().to_string(),
                command: command.into(),
                changed: vec![],
                decision,
            });
            rx
        };
        let first = request(&mut app, "Get-Date");
        assert!(first.try_recv().is_err());
        app.handle("approve", json!({"command":"Get-Date","text":"once"}))
            .unwrap();
        assert!(first.try_recv().unwrap());
        assert!(request(&mut app, "Get-Date").try_recv().unwrap());
        assert!(request(&mut app, "Get-Location").try_recv().is_err());
        assert!(
            app.handle("permission", json!({"index":0,"mode":"full_access"}))
                .is_err()
        );
        app.handle("draft", json!({"text":"saved"})).unwrap();
        app.handle("finish", json!({})).unwrap();
        let mut reopened = desktop(tmp.path());
        assert_eq!(
            reopened.snapshot()["providers"][0]["permission"],
            "approve_for_me"
        );
        assert!(request(&mut reopened, "Get-Date").try_recv().is_err());
    }

    #[test]
    fn command_approval_checks_the_prompt_and_persists_only_by_choice() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("demo");
        std::fs::create_dir(&root).unwrap();
        let mut app = desktop(tmp.path());
        app.room.current.project =
            Some(project::Project::connect(root.clone(), tmp.path().join("notes")).unwrap());
        app.room.providers[0].pending = true;
        for answer in ["decline", "once", "always"] {
            let (decision, rx) = std::sync::mpsc::channel();
            app.room.review_command(shell::Approval {
                canonical: root.canonicalize().unwrap(),
                folder: root.display().to_string(),
                command: "Get-Date".into(),
                changed: vec!["example.txt".into()],
                decision,
            });
            assert!(
                app.handle("approve", json!({"command":"different","text":"always"}))
                    .is_err()
            );
            assert!(app.handle("new", json!({})).is_err());
            let result = app
                .handle("approve", json!({"command":"Get-Date","text":answer}))
                .unwrap();
            assert_eq!(rx.try_recv().unwrap(), answer != "decline");
            assert_eq!(result["auto"], answer == "always");
            assert!(result["approval"].is_null());
        }
        app.handle("draft", json!({"text":"saved"})).unwrap();
        app.handle("finish", json!({})).unwrap();
        let mut next = desktop(tmp.path());
        assert_eq!(next.snapshot()["auto"], true);
        assert_eq!(
            next.handle("auto", json!({"enabled":false})).unwrap()["auto"],
            false
        );
        assert_eq!(desktop(tmp.path()).snapshot()["auto"], false);
    }
}
