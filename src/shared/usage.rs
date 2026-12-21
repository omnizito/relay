use super::*;
use std::{path::PathBuf, process::Child};

pub(super) fn configure_tier_trace(
    cmd: &mut Command,
    home: &std::path::Path,
    fast: bool,
) -> Option<PathBuf> {
    let trace = fast.then(|| home.join("trace"));
    if let Some(root) = &trace {
        cmd.env("CODEX_ROLLOUT_TRACE_ROOT", root)
            .env(
                "RUST_LOG",
                "off,codex_api::sse::responses=trace,tungstenite::protocol=trace",
            )
            .stderr(Stdio::piped());
    }
    trace
}

type CompletionReader = thread::JoinHandle<Vec<(String, String)>>;

pub(super) fn capture_completions(child: &mut Child) -> Option<CompletionReader> {
    child.stderr.take().map(|stderr| {
        thread::spawn(move || {
            // Keep only matched event fields in memory. Never store or display stderr.
            let mut seen = Vec::new();
            let mut reader = BufReader::new(stderr);
            let mut line = Vec::new();
            while reader.read_until(b'\n', &mut line).unwrap_or(0) > 0 {
                seen.extend(completion(&String::from_utf8_lossy(&line)));
                line.clear();
            }
            seen
        })
    })
}

pub(super) fn finish_tier(
    trace: Option<PathBuf>,
    completions: Option<CompletionReader>,
) -> Option<Tier> {
    trace.map(|root| {
        let seen = completions
            .and_then(|worker| worker.join().ok())
            .unwrap_or_default();
        match_tier("priority", &traced_responses(&root), &seen)
    })
}

// Only final CLI events are counted. Streaming deltas may repeat these counters.
#[derive(serde::Serialize, serde::Deserialize, Debug)]
pub(super) struct Measurement {
    pub model: String,
    pub input: u64,
    pub cached: Option<u64>,
    pub output: u64,
    pub thinking: Option<u64>,
    pub window: Option<u64>,
    // Set only for requests that asked for a tier (Fast). Absent on legacy chats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<Tier>,
}

// The requested tier proves nothing about delivery: `delivered` holds only tiers
// read from server completion events matched to this client's response IDs.
#[derive(Clone, serde::Serialize, serde::Deserialize, Debug, PartialEq)]
pub(super) struct Tier {
    pub requested: String,
    pub delivered: Vec<String>,
    // Completed inference calls in this client run; more than `delivered` means unverified.
    pub responses: usize,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Speed {
    Fast,
    Downgraded,
    Unverified,
}

pub(super) fn speed<'a>(tiers: impl IntoIterator<Item = &'a Tier>) -> Option<Speed> {
    let mut result = None;
    for t in tiers {
        let s = if t.delivered.iter().any(|d| *d != t.requested) {
            Speed::Downgraded
        } else if t.responses == 0 || t.delivered.len() < t.responses {
            Speed::Unverified
        } else {
            Speed::Fast
        };
        result = Some(match (result, s) {
            (Some(Speed::Downgraded), _) | (_, Speed::Downgraded) => Speed::Downgraded,
            (Some(Speed::Unverified), _) | (_, Speed::Unverified) => Speed::Unverified,
            _ => Speed::Fast,
        });
    }
    result
}

// Codex logs each server event at trace level, as plain text or JSON (`fields.message`).
// Returns (response ID, service tier) for a `response.completed` event only.
pub(super) fn completion(line: &str) -> Option<(String, String)> {
    if !line.contains("response.completed") {
        return None;
    }
    let logged = serde_json::from_str::<Value>(line).ok();
    let message = logged
        .as_ref()
        .and_then(|v| v["fields"]["message"].as_str())
        .unwrap_or(line);
    let start = ["SSE event: {", "Received message {"]
        .iter()
        .find_map(|m| message.find(m).map(|i| i + m.len() - 1))?;
    let event: Value = serde_json::Deserializer::from_str(&message[start..])
        .into_iter()
        .next()?
        .ok()?;
    if event["type"] != "response.completed" {
        return None;
    }
    let r = &event["response"];
    Some((r["id"].as_str()?.into(), r["service_tier"].as_str()?.into()))
}

// Response IDs of inference calls that completed in a rollout trace. Warm-ups and
// cancelled calls never appear as `inference_completed`.
pub(super) fn traced_responses(root: &std::path::Path) -> Vec<String> {
    let mut ids = vec![];
    for dir in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let Ok(text) = std::fs::read_to_string(dir.path().join("trace.jsonl")) else {
            continue;
        };
        for v in text
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        {
            if v["payload"]["type"] == "inference_completed"
                && let Some(id) = v["payload"]["response_id"].as_str()
            {
                ids.push(id.to_owned());
            }
        }
    }
    ids
}

pub(super) fn match_tier(requested: &str, responses: &[String], seen: &[(String, String)]) -> Tier {
    Tier {
        requested: requested.into(),
        delivered: responses
            .iter()
            .filter_map(|id| {
                let mut hits = seen.iter().filter(|(r, _)| r == id);
                // Exactly one completion per response ID, or the tier stays unverified.
                match (hits.next(), hits.next()) {
                    (Some((_, tier)), None) => Some(tier.clone()),
                    _ => None,
                }
            })
            .collect(),
        responses: responses.len(),
    }
}

pub(super) fn parse(agent: Agent, model: &str, event: &Value) -> Option<Measurement> {
    let u = match agent {
        Agent::ChatGpt if event["type"] == "turn.completed" => &event["usage"],
        Agent::Claude if event["type"] == "result" => &event["usage"],
        Agent::Gemini if event["event"] == "result" => &event["result"]["usage"],
        _ => return None,
    };
    let output = u["output_tokens"].as_u64()?;
    let mut input = u["input_tokens"].as_u64()?;
    let mut window = None;
    let (cached, thinking) = match agent {
        Agent::ChatGpt => (
            u["cached_input_tokens"].as_u64(),
            u["reasoning_output_tokens"].as_u64(),
        ),
        Agent::Claude => {
            // Anthropic reports new input separately from reads and writes.
            let reads = u["cache_read_input_tokens"].as_u64();
            input = input
                .checked_add(reads.unwrap_or(0))?
                .checked_add(u["cache_creation_input_tokens"].as_u64().unwrap_or(0))?;
            window = event["modelUsage"][model]["contextWindow"]
                .as_u64()
                .filter(|v| *v > 0);
            (
                reads,
                u["output_tokens_details"]["thinking_tokens"].as_u64(),
            )
        }
        Agent::Gemini => {
            let reads = u["cache_read_tokens"].as_u64();
            if let Some(total) = u["total_tokens"]
                .as_u64()
                .and_then(|n| n.checked_sub(output))
                && Some(total) == input.checked_add(reads.unwrap_or(0))
            {
                input = total;
            }
            (reads, u["thinking_tokens"].as_u64())
        }
    };
    Some(Measurement {
        model: model.into(),
        input,
        output,
        cached: cached.filter(|n| *n <= input),
        thinking: thinking.filter(|n| *n <= output),
        window,
        tier: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalize_final_client_events() {
        let codex = json!({"type":"turn.completed","usage":{"input_tokens":16822,"cached_input_tokens":11520,"output_tokens":6,"reasoning_output_tokens":0}});
        let claude = json!({"type":"result","usage":{"input_tokens":2,"cache_read_input_tokens":1635,"cache_creation_input_tokens":640,"output_tokens":6,"output_tokens_details":{"thinking_tokens":0}},"modelUsage":{"sonnet":{"contextWindow":1000000}}});
        let agy = json!({"event":"result","result":{"usage":{"input_tokens":12642,"cache_read_tokens":0,"output_tokens":32,"thinking_tokens":29,"total_tokens":12674}}});
        for (a, event, input, cached, thinking, window) in [
            (Agent::ChatGpt, codex, 16822, 11520, 0, None),
            (Agent::Claude, claude, 2277, 1635, 0, Some(1000000)),
            (Agent::Gemini, agy, 12642, 0, 29, None),
        ] {
            let record = parse(a, "sonnet", &event).unwrap();
            assert_eq!(
                (record.input, record.cached, record.thinking, record.window),
                (input, Some(cached), Some(thinking), window)
            );
        }
        assert!(
            parse(
                Agent::Claude,
                "a",
                &json!({"type":"assistant","usage":{"input_tokens":4,"output_tokens":1}})
            )
            .is_none()
        );
        let unknown = parse(
            Agent::ChatGpt,
            "a",
            &json!({"type":"turn.completed","usage":{"input_tokens":10,"output_tokens":1}}),
        )
        .unwrap();
        assert_eq!(unknown.cached, None);
    }
    #[test]
    fn delivered_tier_comes_from_matched_completions() {
        let event = |id: &str, tier: &str| json!({"type":"response.completed","response":{"id":id,"service_tier":tier,"reasoning":{"effort":"high"}}});
        // Plain SSE log line, JSON-wrapped WebSocket log line, and unrelated noise.
        let sse = format!(
            "TRACE codex_api::sse::responses: SSE event: {}",
            event("resp_a", "default")
        );
        let ws = json!({"level":"TRACE","fields":{"message":format!("Received message {}", event("resp_b", "priority"))}}).to_string();
        assert_eq!(completion(&sse), Some(("resp_a".into(), "default".into())));
        assert_eq!(completion(&ws), Some(("resp_b".into(), "priority".into())));
        assert_eq!(
            completion("SSE event: {\"type\":\"response.created\"} response.completed"),
            None
        );
        assert_eq!(completion("plain stderr"), None);

        let tmp = tempfile::tempdir().unwrap();
        let run = tmp.path().join("trace-1");
        std::fs::create_dir(&run).unwrap();
        std::fs::write(
            run.join("trace.jsonl"),
            [
                json!({"payload":{"type":"inference_started","inference_call_id":"1"}}),
                json!({"payload":{"type":"inference_completed","response_id":"resp_a"}}),
                json!({"payload":{"type":"inference_cancelled","inference_call_id":"2"}}),
                json!({"payload":{"type":"inference_completed","response_id":"resp_c"}}),
            ]
            .map(|v| v.to_string())
            .join("\n"),
        )
        .unwrap();
        let responses = traced_responses(tmp.path());
        assert_eq!(responses, ["resp_a", "resp_c"]);

        // resp_b is a warm-up (not traced); resp_c never reported a completion.
        let seen = [
            ("resp_a".to_string(), "default".to_string()),
            ("resp_b".into(), "priority".into()),
        ];
        let tier = match_tier("priority", &responses, &seen);
        assert_eq!(tier.delivered, ["default"]);
        assert_eq!(tier.responses, 2);
        assert_eq!(speed([&tier]), Some(Speed::Downgraded));

        let fast = match_tier("priority", &["resp_b".into()], &seen);
        assert_eq!(speed([&fast]), Some(Speed::Fast));
        let unseen = match_tier("priority", &["resp_x".into()], &seen);
        assert_eq!(speed([&unseen]), Some(Speed::Unverified));
        assert_eq!(speed([&fast, &unseen]), Some(Speed::Unverified));
        assert_eq!(speed([&unseen, &tier, &fast]), Some(Speed::Downgraded));
        // A duplicated response ID is ambiguous and stays unverified.
        let twice = [seen[1].clone(), seen[1].clone()];
        assert_eq!(
            speed([&match_tier("priority", &["resp_b".into()], &twice)]),
            Some(Speed::Unverified)
        );
        assert_eq!(speed(std::iter::empty()), None);

        // Legacy measurements deserialize without a tier.
        let old: Measurement = serde_json::from_value(
            json!({"model":"m","input":1,"cached":null,"output":1,"thinking":null,"window":null}),
        )
        .unwrap();
        assert_eq!(old.tier, None);
    }
    #[test]
    fn measurements_are_local_to_each_chat() {
        let tmp = tempfile::tempdir().unwrap();
        let load = || Room::from_dir(tmp.path().to_owned());
        let mut room = load();
        room.current.draft = "draft".into();
        room.tx
            .send(Event::Usage(Measurement {
                model: "demo".into(),
                input: 111,
                cached: Some(10),
                output: 1,
                thinking: None,
                window: None,
                tier: None,
            }))
            .unwrap();
        room.finish();
        room.new_chat();
        assert!(room.current.measurements.is_empty());
        let restored = load();
        assert_eq!(restored.current.measurements[0].cached, Some(10));
        assert!(!restored.prompt().contains("cached"));
    }
}
