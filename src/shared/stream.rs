use super::*;
use std::{collections::HashSet, sync::Mutex};

const PREVIEW_LIMIT: usize = 256 * 1024;
const OUTPUT_LIMIT: u64 = 16 * 1024 * 1024;
const PROJECT_MARKERS: [&str; 4] = ["RELAY_READ", "RELAY_EDIT", "RELAY_RUN", "RELAY_NOTE"];

#[derive(Clone, Default)]
pub(super) struct Preview {
    project: bool,
    data: Arc<Mutex<Content>>,
}

#[derive(Default)]
struct Content {
    text: String,
    tools: HashSet<String>,
}

impl Preview {
    pub(super) fn new(project: bool) -> Self {
        Self {
            project,
            ..Self::default()
        }
    }

    pub(super) fn reset(&self) {
        *self.data.lock().unwrap() = Content::default();
    }

    pub(super) fn codex_delta(&self, delta: &str, new_item: bool) {
        let mut content = self.data.lock().unwrap();
        if new_item {
            content.text.clear();
        }
        content.append(delta);
    }

    pub(super) fn codex_message(&self, text: &str) {
        self.data.lock().unwrap().replace(text);
    }

    pub(super) fn codex_tool(&self, id: &str, running: bool) {
        self.data.lock().unwrap().tool(id, running);
    }

    pub(super) fn snapshot(&self) -> (String, bool) {
        let content = self.data.lock().unwrap();
        let mut length = 0;
        if self.project {
            for line in content.text.split_inclusive('\n') {
                let start = line.trim_start();
                if PROJECT_MARKERS.iter().any(|marker| {
                    start.starts_with(marker)
                        || (!line.ends_with('\n') && marker.starts_with(start))
                }) {
                    break;
                }
                length += line.len();
            }
        } else {
            length = content.text.len();
        }
        (
            content.text[..length].trim().into(),
            !content.tools.is_empty(),
        )
    }
}

impl Content {
    fn append(&mut self, text: &str) {
        let end = text.floor_char_boundary((PREVIEW_LIMIT - self.text.len()).min(text.len()));
        self.text.push_str(&text[..end]);
    }

    fn replace(&mut self, text: &str) {
        self.text.clear();
        self.append(text);
    }

    fn tool(&mut self, id: &str, active: bool) {
        if active {
            self.tools.insert(id.to_owned());
        } else {
            self.tools.remove(id);
        }
    }

    fn receive(&mut self, agent: Agent, event: &Value) {
        match agent {
            Agent::ChatGpt => {
                let kind = event["type"].as_str().unwrap_or_default();
                let item = &event["item"];
                match item["type"].as_str() {
                    Some("agent_message") if kind != "item.started" => {
                        if let Some(text) = item["text"].as_str() {
                            self.replace(text);
                        }
                    }
                    Some("mcp_tool_call" | "command_execution" | "tool_call" | "web_search")
                        if let Some(id) = item["id"].as_str() =>
                    {
                        self.tool(id, kind != "item.completed");
                    }
                    _ => {}
                }
            }
            Agent::Claude => match event["type"].as_str() {
                Some("stream_event") => {
                    let event = &event["event"];
                    let block = &event["content_block"];
                    match event["type"].as_str() {
                        Some("message_start") => self.text.clear(),
                        Some("content_block_delta") if event["delta"]["type"] == "text_delta" => {
                            if let Some(text) = event["delta"]["text"].as_str() {
                                self.append(text);
                            }
                        }
                        Some("content_block_start") if block["type"] == "text" => {
                            if let Some(text) = block["text"].as_str() {
                                self.append(text);
                            }
                        }
                        Some("content_block_start") if block["type"] == "tool_use" => {
                            if let Some(id) = block["id"].as_str() {
                                self.tool(id, true);
                            }
                        }
                        _ => {}
                    }
                }
                Some("assistant") if let Some(blocks) = event["message"]["content"].as_array() => {
                    let mut text = String::new();
                    for block in blocks {
                        if block["type"] == "text" {
                            text.push_str(block["text"].as_str().unwrap_or_default());
                        } else if block["type"] == "tool_use"
                            && let Some(id) = block["id"].as_str()
                        {
                            self.tool(id, true);
                        }
                    }
                    if !text.is_empty() {
                        self.replace(&text);
                    }
                }
                Some("user") if let Some(blocks) = event["message"]["content"].as_array() => {
                    for block in blocks {
                        if block["type"] == "tool_result"
                            && let Some(id) = block["tool_use_id"].as_str()
                        {
                            self.tool(id, false);
                        }
                    }
                }
                _ => {}
            },
            Agent::Gemini if event["event"] == "step_update" => {
                let step = &event["step_update"];
                match step["step_type"].as_str() {
                    Some("agent_response") if let Some(text) = step["text_delta"].as_str() => {
                        self.append(text);
                    }
                    Some("tool") if let Some(id) = step["step_index"].as_u64() => {
                        self.tool(&id.to_string(), step["state"] == "ACTIVE");
                    }
                    _ => {}
                }
            }
            Agent::Gemini if event["event"] == "result" => self.tools.clear(),
            Agent::Gemini => {}
        }
    }
}

#[derive(Default)]
pub(super) struct Output {
    pub(super) text: String,
    pub(super) limits: Vec<Limit>,
    pub(super) usage: Option<usage::Measurement>,
    pub(super) failure: Option<&'static str>,
}

pub(super) fn read(pipe: impl Read, agent: Agent, model: &str, preview: &Preview) -> Output {
    let mut pipe = BufReader::new(pipe);
    let mut limited = (&mut pipe).take(OUTPUT_LIMIT);
    let mut output = Output::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        if !limited
            .read_until(b'\n', &mut line)
            .is_ok_and(|bytes| bytes > 0)
        {
            break;
        }
        let Ok(event) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        preview.data.lock().unwrap().receive(agent, &event);
        if agent == Agent::Gemini && event["event"] == "result" {
            output.failure = match event["result"]["status"].as_str() {
                Some("SUCCESS") => None,
                Some("TIMEOUT" | "TIMED_OUT" | "DEADLINE_EXCEEDED") => {
                    Some("Antigravity timed out before finishing the reply.")
                }
                Some("CANCELLED" | "CANCELED") => Some("Antigravity cancelled the reply."),
                Some("RATE_LIMITED" | "RESOURCE_EXHAUSTED") => Some(
                    "Antigravity reported a usage or rate limit. Check Usage before trying again.",
                ),
                _ => Some(
                    "Antigravity returned an error. Check sign-in, model availability, and any connected MCP servers.",
                ),
            };
        }
        if let Some(record) = usage::parse(agent, model, &event) {
            // Each process accepts exactly one provider turn.
            output.usage = Some(record);
        }
        let text = match agent {
            Agent::ChatGpt
                if event["type"] == "item.completed"
                    && event["item"]["type"] == "agent_message" =>
            {
                event["item"]["text"].as_str()
            }
            Agent::Claude if event["type"] == "result" && event["is_error"] != true => {
                event["result"].as_str()
            }
            Agent::Gemini
                if event["event"] == "result" && event["result"]["status"] == "SUCCESS" =>
            {
                event["result"]["response"].as_str()
            }
            _ => None,
        };
        if let Some(text) = text {
            output.text = text.trim().into();
        }
        if event["type"] == "rate_limit_event" {
            output.limits = parse_limits(agent, &event);
        }
    }
    // Keep draining even when the parsing limit is reached so the child can exit.
    let _ = std::io::copy(&mut pipe, &mut std::io::sink());
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antigravity_failure_clears_active_tools_and_hides_provider_diagnostics() {
        let preview = Preview::default();
        let fixture = concat!(
            r#"{"event":"step_update","step_update":{"step_type":"tool","step_index":1,"state":"ACTIVE"}}"#,
            "\n",
            r#"{"event":"result","result":{"status":"TIMEOUT","error":"private provider diagnostic"}}"#,
            "\n"
        );
        let output = read(fixture.as_bytes(), Agent::Gemini, "gemini", &preview);
        assert_eq!(
            output.failure,
            Some("Antigravity timed out before finishing the reply.")
        );
        assert_eq!(preview.snapshot(), (String::new(), false));
        assert!(output.text.is_empty());
    }

    #[test]
    fn provider_updates_show_text_and_tools_without_reasoning_or_arguments() {
        let preview = Preview::new(true);
        let receive = |agent, event| preview.data.lock().unwrap().receive(agent, &event);
        receive(
            Agent::Claude,
            json!({"type":"stream_event","event":{
                "type":"content_block_delta","delta":{"type":"text_delta","text":"Hello\nREL"}
            }}),
        );
        assert_eq!(preview.snapshot(), ("Hello".into(), false));
        receive(
            Agent::Claude,
            json!({"type":"stream_event","event":{
                "type":"content_block_delta","delta":{"type":"text_delta","text":"AY_EDIT hidden"}
            }}),
        );
        receive(
            Agent::Claude,
            json!({"type":"stream_event","event":{
                "type":"content_block_start","content_block":{"type":"tool_use","id":"a","input":{"private":"hidden"}}
            }}),
        );
        assert_eq!(preview.snapshot(), ("Hello".into(), true));
        receive(
            Agent::Claude,
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a"}]}}),
        );
        assert_eq!(preview.snapshot(), ("Hello".into(), false));

        preview.reset();
        receive(
            Agent::Gemini,
            json!({"event":"step_update","step_update":{
                "step_type":"tool","step_index":1,"state":"ACTIVE"
            }}),
        );
        receive(
            Agent::Gemini,
            json!({"event":"step_update","step_update":{
                "step_type":"agent_response","state":"ACTIVE","text_delta":"Part"
            }}),
        );
        assert_eq!(preview.snapshot(), ("Part".into(), true));
        receive(
            Agent::Gemini,
            json!({"event":"step_update","step_update":{
                "step_type":"tool","step_index":1,"state":"DONE"
            }}),
        );
        receive(
            Agent::Gemini,
            json!({"event":"step_update","step_update":{
                "step_type":"agent_response","state":"DONE","text_delta":"ial"
            }}),
        );
        assert_eq!(preview.snapshot(), ("Partial".into(), false));

        preview.reset();
        receive(
            Agent::ChatGpt,
            json!({"type":"item.started","item":{"type":"mcp_tool_call","id":"x"}}),
        );
        assert_eq!(preview.snapshot(), (String::new(), true));
        receive(
            Agent::ChatGpt,
            json!({"type":"item.completed","item":{"type":"mcp_tool_call","id":"x","result":"hidden"}}),
        );
        receive(
            Agent::ChatGpt,
            json!({"type":"item.completed","item":{"type":"reasoning","text":"hidden"}}),
        );
        receive(
            Agent::ChatGpt,
            json!({"type":"item.completed","item":{"type":"agent_message","text":"Reply"}}),
        );
        assert_eq!(preview.snapshot(), ("Reply".into(), false));
    }

    #[test]
    fn final_reply_and_usage_win_over_partial_events() {
        let preview = Preview::default();
        let fixture = r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Par"},"usage":{"input_tokens":999,"output_tokens":999}}}
{"type":"result","result":"Partial","usage":{"input_tokens":8,"output_tokens":3}}
{"type":"result","result":"Partial","usage":{"input_tokens":8,"output_tokens":3}}
"#;
        let output = read(fixture.as_bytes(), Agent::Claude, "sonnet", &preview);
        assert_eq!(preview.snapshot().0, "Par");
        assert_eq!(output.text, "Partial");
        let usage = output.usage.unwrap();
        assert_eq!((usage.input, usage.output), (8, 3));
    }

    #[test]
    fn preview_updates_while_the_provider_pipe_is_still_open() {
        let (reader, mut writer) = std::io::pipe().unwrap();
        let preview = Preview::default();
        let streamed = preview.clone();
        let worker = thread::spawn(move || read(reader, Agent::Gemini, "gemini", &streamed));
        writeln!(
            writer,
            "{}",
            json!({"event":"step_update","step_update":{
                "step_type":"agent_response","state":"ACTIVE","text_delta":"First part"
            }})
        )
        .unwrap();
        let start = Instant::now();
        while preview.snapshot().0.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(preview.snapshot().0, "First part");
        assert!(!worker.is_finished());
        writeln!(writer, "{}", json!({"event":"result","result":{"status":"SUCCESS","response":"First part and the rest"}})).unwrap();
        drop(writer);
        assert_eq!(worker.join().unwrap().text, "First part and the rest");
    }
}
