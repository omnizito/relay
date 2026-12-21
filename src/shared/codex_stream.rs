use super::*;
use std::{
    io::Read,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Child, ChildStdin},
};

const RPC_TIMEOUT: Duration = Duration::from_secs(30);
const TURN_TIMEOUT: Duration = Duration::from_secs(305);

pub(super) fn home(create: bool) -> Result<PathBuf> {
    let path = crate::data_dir()
        .context("Relay data folder unavailable")?
        .join("Codex Streaming");
    if create {
        std::fs::create_dir_all(&path)?;
    }
    let metadata = std::fs::symlink_metadata(&path)?;
    ensure!(
        metadata.is_dir() && metadata.file_attributes() & 0x400 == 0,
        "The Relay Codex profile must be a local directory"
    );
    let shared = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|directory| directory.join(".codex")));
    let canonical = path.canonicalize()?;
    if let Some(shared) = shared.and_then(|directory| directory.canonicalize().ok()) {
        ensure!(canonical != shared, "Choose a separate Relay Codex profile");
    }
    Ok(canonical)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deltas_are_scoped_and_completed_text_is_authoritative() {
        let preview = stream::Preview::new(true);
        let mut turn = Turn::default();
        let start =
            json!({"method":"turn/started","params":{"threadId":"relay","turn":{"id":"a"}}});
        assert!(!turn.event(&start, "relay", &preview).unwrap());
        let delta = |thread, id, text| {
            json!({"method":"item/agentMessage/delta","params":{
                "threadId":thread,"turnId":"a","itemId":id,"delta":text
            }})
        };
        turn.event(
            &delta("elsewhere", "item", "Ignore this"),
            "relay",
            &preview,
        )
        .unwrap();
        assert_eq!(preview.snapshot().0, "");
        turn.event(&delta("relay", "item", "Hello "), "relay", &preview)
            .unwrap();
        assert_eq!(preview.snapshot().0, "Hello");
        turn.event(&delta("relay", "item", "world\nRELAY_"), "relay", &preview)
            .unwrap();
        assert_eq!(preview.snapshot().0, "Hello world");
        let item = json!({"method":"item/completed","params":{"threadId":"relay","turnId":"a",
            "item":{"type":"agentMessage","id":"item","text":"Hello world!"}
        }});
        turn.event(&item, "relay", &preview).unwrap();
        assert_eq!(preview.snapshot().0, "Hello world!");
        assert_eq!(turn.text, "Hello world!");
    }

    #[test]
    fn usage_counts_cumulative_updates_and_compaction_resets_once() {
        let mut tokens = Tokens::default();
        let first = json!({"total":{"inputTokens":12,"cachedInputTokens":5,"cacheWriteInputTokens":2,
            "outputTokens":6,"reasoningOutputTokens":3,"totalTokens":20},"modelContextWindow":1000});
        tokens.observe(&first);
        tokens.observe(&first);
        tokens.observe(
            &json!({"total":{"inputTokens":10,"cachedInputTokens":2,"outputTokens":3,
            "reasoningOutputTokens":1,"totalTokens":13}}),
        );
        let usage = tokens.finish("test").unwrap();
        assert_eq!(
            (
                usage.input,
                usage.cached,
                usage.output,
                usage.thinking,
                usage.window
            ),
            (24, Some(7), 9, Some(4), Some(1000))
        );
        assert!(Tokens::default().finish("test").is_none());
    }
}

pub(super) fn connected_home() -> Option<PathBuf> {
    let home = home(false).ok()?;
    (Agent::ChatGpt.probe_in_codex_home(&home) == Auth::Connected).then_some(home)
}

struct Rpc {
    child: Child,
    input: Option<ChildStdin>,
    output: mpsc::Receiver<Value>,
}

impl Rpc {
    fn spawn(command: &mut Command) -> Result<Self> {
        let mut child = command.spawn()?;
        let input = child.stdin.take();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (tx, output) = mpsc::sync_channel(32);
        thread::spawn(move || {
            let mut line = Vec::new();
            loop {
                line.clear();
                let mut limited = (&mut stdout).take(16 * 1024 * 1024);
                if !limited
                    .read_until(b'\n', &mut line)
                    .is_ok_and(|bytes| bytes > 0)
                {
                    break;
                }
                if !line.ends_with(b"\n") {
                    // Closing this pipe also handles oversized messages without parsing fragments.
                    break;
                }
                if let Ok(value) = serde_json::from_slice::<Value>(&line)
                    && tx.send(value).is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            input,
            output,
        })
    }

    fn send(&mut self, value: Value) -> Result<()> {
        let input = self.input.as_mut().context("Codex App Server has closed")?;
        writeln!(input, "{value}")?;
        Ok(())
    }

    fn initialize(&mut self, cancel: &AtomicBool) -> Result<()> {
        self.request(
            1,
            "initialize",
            json!({"clientInfo":{
                "name":"relay","title":"Relay","version":env!("CARGO_PKG_VERSION")
            }}),
            cancel,
        )?;
        self.send(json!({"method":"initialized"}))
    }

    fn next(&mut self, cancel: &AtomicBool, deadline: Instant) -> Result<Value> {
        loop {
            ensure!(!cancel.load(Ordering::Relaxed), "Stopped");
            ensure!(Instant::now() < deadline, "Codex App Server timed out");
            match self.output.recv_timeout(Duration::from_millis(100)) {
                Ok(value) if value["method"].is_string() && !value["id"].is_null() => {
                    self.answer_request(&value)?;
                }
                Ok(value) => return Ok(value),
                Err(mpsc::RecvTimeoutError::Disconnected) => bail!("Codex App Server closed"),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn answer_request(&mut self, request: &Value) -> Result<()> {
        let id = &request["id"];
        let response = match request["method"].as_str().unwrap_or_default() {
            "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                json!({"id":id,"result":{"decision":"decline"}})
            }
            "mcpServer/elicitation/request" => json!({"id":id,"result":{"action":"cancel"}}),
            _ => json!({"id":id,"error":{"code":-32601,"message":"Unsupported by Relay"}}),
        };
        self.send(response)
    }

    fn request(
        &mut self,
        id: u64,
        method: &str,
        params: Value,
        cancel: &AtomicBool,
    ) -> Result<Value> {
        ensure!(!cancel.load(Ordering::Relaxed), "Stopped");
        self.send(json!({"id":id,"method":method,"params":params}))?;
        let deadline = Instant::now() + RPC_TIMEOUT;
        loop {
            let response = self.next(cancel, deadline)?;
            if response["id"].as_u64() == Some(id) {
                ensure!(
                    response["error"].is_null(),
                    "Codex App Server rejected {method}"
                );
                return Ok(response["result"].clone());
            }
        }
    }

    fn close(&mut self, graceful: bool) {
        self.input = None;
        if graceful {
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                while self.output.try_recv().is_ok() {}
                if self.child.try_wait().ok().flatten().is_some() {
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(super) fn installed_plugins() -> Result<Value> {
    let temp = tempfile::tempdir()?;
    let mut cmd = command(Agent::ChatGpt)?;
    cmd.current_dir(temp.path())
        .env("CODEX_SQLITE_HOME", temp.path())
        .args(["app-server", "--stdio"]);
    let mut rpc = Rpc::spawn(&mut cmd)?;
    let cancel = AtomicBool::new(false);
    let result = rpc
        .initialize(&cancel)
        .and_then(|()| rpc.request(2, "plugin/installed", json!({}), &cancel));
    rpc.close(result.is_ok());
    result
}

#[derive(Default)]
struct Tokens {
    total: [Option<u64>; 4],
    last: [Option<u64>; 4],
    window: Option<u64>,
}

impl Tokens {
    fn observe(&mut self, update: &Value) {
        let totals = &update["total"];
        let output = totals["outputTokens"].as_u64();
        let input = totals["inputTokens"].as_u64().map(|input| {
            let writes = totals["cacheWriteInputTokens"].as_u64().unwrap_or(0);
            let including_writes = input.saturating_add(writes);
            if totals["totalTokens"]
                .as_u64()
                .zip(output)
                .is_some_and(|(total, output)| input.checked_add(output) == Some(total))
            {
                input
            } else {
                including_writes
            }
        });
        for (index, current) in [
            input,
            totals["cachedInputTokens"].as_u64(),
            output,
            totals["reasoningOutputTokens"].as_u64(),
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(current) = current {
                let previous = self.last[index].replace(current).unwrap_or_default();
                self.total[index] = Some(
                    self.total[index]
                        .unwrap_or_default()
                        .saturating_add(current.checked_sub(previous).unwrap_or(current)),
                );
            }
        }
        self.window = update["modelContextWindow"]
            .as_u64()
            .filter(|n| *n > 0)
            .or(self.window);
    }

    fn finish(self, model: &str) -> Option<usage::Measurement> {
        let [input, cached, output, thinking] = self.total;
        let (input, output) = (input?, output?);
        Some(usage::Measurement {
            model: model.into(),
            input,
            cached: cached.filter(|n| *n <= input),
            output,
            thinking: thinking.filter(|n| *n <= output),
            window: self.window,
            tier: None,
        })
    }
}

#[derive(Default)]
struct Turn {
    id: String,
    message_id: String,
    text: String,
    tokens: Tokens,
}

impl Turn {
    fn event(&mut self, event: &Value, thread: &str, preview: &stream::Preview) -> Result<bool> {
        let method = event["method"].as_str().unwrap_or_default();
        let params = &event["params"];
        if params["threadId"] != thread {
            return Ok(false);
        }
        if method == "turn/started" {
            self.id = params["turn"]["id"]
                .as_str()
                .context("Missing Codex turn ID")?
                .into();
            return Ok(false);
        }
        if method == "turn/completed" && params["turn"]["id"] == self.id {
            ensure!(
                params["turn"]["status"] == "completed",
                "Codex did not complete the turn"
            );
            if let Some(item) = params["turn"]["items"].as_array().and_then(|items| {
                items
                    .iter()
                    .rev()
                    .find(|item| item["type"] == "agentMessage")
            }) && let Some(text) = item["text"].as_str()
            {
                self.text = text.trim().into();
            }
            return Ok(true);
        }
        if self.id.is_empty() || params["turnId"] != self.id {
            return Ok(false);
        }
        match method {
            "item/agentMessage/delta" => {
                if let (Some(id), Some(delta)) =
                    (params["itemId"].as_str(), params["delta"].as_str())
                {
                    preview.codex_delta(delta, self.message_id != id);
                    self.message_id = id.into();
                }
            }
            "item/started" | "item/completed" => {
                let item = &params["item"];
                let complete = method == "item/completed";
                match item["type"].as_str() {
                    Some("agentMessage") if complete => {
                        if let Some(text) = item["text"].as_str() {
                            self.text = text.trim().into();
                            self.message_id = item["id"].as_str().unwrap_or_default().into();
                            preview.codex_message(text);
                        }
                    }
                    Some("mcpToolCall" | "commandExecution" | "dynamicToolCall" | "webSearch")
                        if let Some(id) = item["id"].as_str() =>
                    {
                        preview.codex_tool(id, !complete)
                    }
                    _ => {}
                }
            }
            "thread/tokenUsage/updated" => self.tokens.observe(&params["tokenUsage"]),
            _ => {}
        }
        Ok(false)
    }
}

pub(super) fn run(
    cmd: &mut Command,
    cwd: &Path,
    model: &str,
    fast: bool,
    prompt: &str,
    cancel: &AtomicBool,
    preview: &stream::Preview,
    trace: Option<PathBuf>,
) -> Result<stream::Output> {
    let mut rpc = Rpc::spawn(cmd)?;
    let capture = usage::capture_completions(&mut rpc.child);
    let result = (|| {
        rpc.initialize(cancel)?;
        let started = rpc.request(
            2,
            "thread/start",
            json!({
                "cwd":cwd,"model":model,"modelProvider":"openai","ephemeral":true,
                "sandbox":"read-only","approvalPolicy":"never"
            }),
            cancel,
        )?;
        ensure!(
            started["thread"]["ephemeral"] == true
                && started["modelProvider"] == "openai"
                && started["sandbox"]["type"] == "readOnly"
                && started["approvalPolicy"] == "never",
            "Codex did not accept the requested session protections"
        );
        let thread = started["thread"]["id"]
            .as_str()
            .context("Missing Codex thread ID")?;
        let mut params = json!({"threadId":thread,"input":[{"type":"text","text":prompt}]});
        if fast {
            params["serviceTier"] = json!("priority");
        }
        ensure!(!cancel.load(Ordering::Relaxed), "Stopped");
        rpc.send(json!({"id":3,"method":"turn/start","params":params}))?;
        let deadline = Instant::now() + TURN_TIMEOUT;
        let mut turn = Turn::default();
        loop {
            let event = rpc.next(cancel, deadline)?;
            if event["id"] == 3 {
                ensure!(
                    event["error"].is_null(),
                    "Codex App Server rejected the turn"
                );
                if turn.id.is_empty() {
                    turn.id = event["result"]["turn"]["id"]
                        .as_str()
                        .context("Missing Codex turn ID")?
                        .into();
                }
            }
            if turn.event(&event, thread, preview)? {
                ensure!(!turn.text.is_empty(), "Codex returned no reply");
                return Ok(stream::Output {
                    text: turn.text,
                    usage: turn.tokens.finish(model),
                    limits: vec![],
                    failure: None,
                });
            }
        }
    })();
    rpc.close(result.is_ok());
    result.map(|mut outcome| {
        if let Some(record) = &mut outcome.usage {
            record.tier = usage::finish_tier(trace, capture);
        }
        outcome
    })
}
