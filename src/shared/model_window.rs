use super::*;
use std::process::ChildStdin;

const TIMEOUT: Duration = Duration::from_secs(8);

struct Protocol {
    input: ChildStdin,
    output: mpsc::Receiver<Value>,
    deadline: Instant,
}

impl Protocol {
    fn send(&mut self, value: Value) -> Result<()> {
        writeln!(self.input, "{value}")?;
        Ok(())
    }

    fn next(&self) -> Result<Value> {
        let remaining = self
            .deadline
            .checked_duration_since(Instant::now())
            .context("Model window check timed out")?;
        Ok(self.output.recv_timeout(remaining)?)
    }

    fn acp_response(&self, id: u64) -> Result<Value> {
        loop {
            let event = self.next()?;
            if event["id"].as_u64() == Some(id) && event.get("method").is_none() {
                return event.get("result").cloned().context("ACP request rejected");
            }
        }
    }

    fn acp_call(&mut self, id: u64, method: &str, params: Value) -> Result<Value> {
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))?;
        self.acp_response(id)
    }

    fn claude_call(&mut self, id: &str, request: Value) -> Result<Value> {
        self.send(json!({"type":"control_request","request_id":id,"request":request}))?;
        loop {
            let message = self.next()?;
            let response = &message["response"];
            if message["type"] == "control_response" && response["request_id"] == id {
                ensure!(
                    response["subtype"] == "success",
                    "Claude control request rejected"
                );
                return Ok(response["response"].clone());
            }
        }
    }
}

pub(super) fn detect(agent: Agent, model: &str) -> Option<u64> {
    query(agent, model).ok()
}

fn query(agent: Agent, model: &str) -> Result<u64> {
    let workspace = tempfile::tempdir()?;
    let mut command = Command::new(agent.locate().context("Provider CLI unavailable")?);
    command
        .current_dir(workspace.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x08000000);
    for key in API_ENV.iter().copied().chain(["CLAUDECODE"]) {
        command.env_remove(key);
    }
    match agent {
        Agent::Claude => {
            command.args([
                "--print",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--no-session-persistence",
                "--safe-mode",
                "--strict-mcp-config",
                "--tools",
                "",
                "--model",
                model,
            ]);
        }
        Agent::Gemini => {
            command
                .args([
                    "acp",
                    "--stdio",
                    "--include-default-customizations=false",
                    "--gemini-dir",
                ])
                .arg(workspace.path().join("gemini"));
        }
        Agent::ChatGpt => bail!("Codex supplies model windows in its catalog"),
    }

    let mut child = command.spawn()?;
    let out = child.stdout.take().unwrap();
    let (tx, output) = mpsc::sync_channel(16);
    let mut protocol = Protocol {
        input: child.stdin.take().unwrap(),
        output,
        deadline: Instant::now() + TIMEOUT,
    };
    thread::spawn(move || {
        let mut reader = BufReader::new(out);
        let mut line = Vec::new();
        loop {
            line.clear();
            if reader
                .by_ref()
                .take(2 * 1024 * 1024)
                .read_until(b'\n', &mut line)
                .is_err()
                || !line.ends_with(b"\n")
            {
                break;
            }
            if let Ok(event) = serde_json::from_slice(&line)
                && tx.send(event).is_err()
            {
                break;
            }
        }
    });

    let result = if agent == Agent::Claude {
        claude_window(&mut protocol, model)
    } else {
        gemini_window(&mut protocol, workspace.path(), model)
    };
    drop(protocol);
    let _ = child.kill();
    let _ = child.wait();
    result
}

fn claude_window(protocol: &mut Protocol, model: &str) -> Result<u64> {
    protocol.claude_call("initialize", json!({"subtype":"initialize"}))?;
    // Summary uses local estimates and does not issue token-count requests.
    let context = protocol.claude_call(
        "window",
        json!({"subtype":"get_context_usage","detail":"summary"}),
    )?;
    let reported_model = context["model"]
        .as_str()
        .context("Missing Claude model ID")?;
    ensure!(
        reported_model == model
            || (model == "haiku" && reported_model.starts_with("claude-haiku-")),
        "Claude reported a different model"
    );
    context["maxTokens"]
        .as_u64()
        .filter(|tokens| *tokens > 0)
        .context("Unknown Claude window")
}

fn gemini_window(protocol: &mut Protocol, workspace: &Path, model: &str) -> Result<u64> {
    let info = protocol.acp_call(
        1,
        "initialize",
        json!({"protocolVersion":1,"clientCapabilities":{}}),
    )?;
    let session = protocol.acp_call(2, "session/new", json!({"cwd":workspace,"mcpServers":[]}))?;
    let id = session["sessionId"]
        .as_str()
        .context("Missing Antigravity session ID")?;
    protocol.acp_call(
        3,
        "session/set_model",
        json!({"sessionId":id,"modelId":model}),
    )?;
    let window = gemini_usage(protocol, id);
    if info["agentCapabilities"]["sessionCapabilities"]["close"].is_object() {
        let _ = protocol.acp_call(5, "session/close", json!({"sessionId":id}));
    }
    window
}

fn gemini_usage(protocol: &mut Protocol, session: &str) -> Result<u64> {
    // /usage is handled locally by Antigravity ACP. Only dispatch it after
    // the selected session advertises support for the built-in command.
    loop {
        let event = protocol.next()?;
        if let Some(update) = session_update(&event, session)
            && update["sessionUpdate"] == "available_commands_update"
            && update["availableCommands"]
                .as_array()
                .is_some_and(|commands| commands.iter().any(|command| command["name"] == "usage"))
        {
            break;
        }
    }
    protocol.send(json!({
        "jsonrpc":"2.0","id":4,"method":"session/prompt","params":{
            "sessionId":session,"prompt":[{"type":"text","text":"/usage"}]
        }
    }))?;
    let mut text = String::new();
    loop {
        let event = protocol.next()?;
        if event["id"] == 4 && event.get("method").is_none() {
            ensure!(
                event["result"]["stopReason"] == "end_turn",
                "Antigravity usage check failed"
            );
            return usage_window(&text).context("Unknown Antigravity window");
        }
        if let Some(update) = session_update(&event, session)
            && update["sessionUpdate"] == "agent_message_chunk"
            && let Some(chunk) = update["content"]["text"].as_str()
        {
            ensure!(
                text.len() + chunk.len() <= 16 * 1024,
                "Unexpected Antigravity usage output"
            );
            text.push_str(chunk);
        }
    }
}

fn session_update<'a>(event: &'a Value, session: &str) -> Option<&'a Value> {
    (event["method"] == "session/update" && event["params"]["sessionId"] == session)
        .then(|| &event["params"]["update"])
}

fn usage_window(text: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix("- Context: ")?.split_once(" / "))
        .and_then(|(_, size)| size.split_once(" tokens"))
        .and_then(|(size, _)| size.replace(',', "").parse().ok())
        .filter(|tokens| *tokens > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antigravity_session_capacity_ignores_quota_and_missing_windows() {
        assert_eq!(
            usage_window("### Session\n- Context: 0 / 1,048,576 tokens (0%)\n- Total tokens: 0"),
            Some(1_048_576)
        );
        assert_eq!(usage_window("- Context: 0 / 0 tokens (0%)"), None);
        assert_eq!(
            usage_window("### Quota\n- Weekly Limit Remaining: 76%"),
            None
        );
    }
}
