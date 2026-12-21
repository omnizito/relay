use anyhow::{Context, Result};
use serde_json::{Value, json};

pub(super) fn parse_tokens(value: &str) -> Result<u32> {
    let value = value.trim();
    let (digits, scale) = match value.strip_suffix(['k', 'K']) {
        Some(digits) => (digits, 1_000),
        None => (value, 1),
    };
    digits
        .parse::<u32>()
        .ok()
        .and_then(|amount| amount.checked_mul(scale))
        .filter(|amount| *amount > 0)
        .context("Enter a positive token threshold, for example /autocompact 400k")
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Budget {
    pub(super) chosen_tokens: u64,
    pub(super) effective_tokens: u64,
    model_window: Option<u64>,
}

impl Budget {
    pub(super) fn new(
        chosen_tokens: u64,
        model_window: Option<u64>,
        overhead_bytes: usize,
    ) -> Self {
        let effective_tokens = model_window.map_or(chosen_tokens, |window| {
            // Reserve ten percent for the reply and context outside Relay's request.
            let reserve = window.div_ceil(10);
            let overhead = overhead_bytes.div_ceil(4) as u64;
            chosen_tokens.min(window.saturating_sub(reserve).saturating_sub(overhead))
        });
        Self {
            chosen_tokens,
            effective_tokens,
            model_window,
        }
    }
}

fn encoded_size(message: &Value) -> usize {
    message.to_string().len() + 1
}

fn excerpt(mut message: Value, bytes: usize) -> Value {
    let text = message["text"].as_str().unwrap_or_default();
    if text.len() > bytes {
        let half = bytes.saturating_sub(" … ".len()) / 2;
        let start = text.floor_char_boundary(half);
        let end = text.ceil_char_boundary(text.len() - half);
        message["text"] = json!(format!("{} … {}", &text[..start], &text[end..]));
    }
    message
}

/// Keep recent messages and bounded excerpts from older messages in chronological order.
/// The byte limit applies to the serialized history, independently of the prompt's draft.
pub(super) fn history(
    messages: Vec<Value>,
    default_bytes: usize,
    threshold_tokens: Option<u64>,
) -> Vec<Value> {
    // Drop the final comma and account for the array brackets.
    let size = messages
        .iter()
        .map(encoded_size)
        .sum::<usize>()
        .saturating_sub(1)
        + 2;
    let limit = if let Some(tokens) = threshold_tokens {
        let tokens = tokens as usize;
        if size.div_ceil(4) < tokens {
            return messages;
        }
        tokens.saturating_mul(3) // Reduce the estimated history to 75% of the trigger.
    } else if size <= default_bytes {
        return messages;
    } else {
        default_bytes
    };

    let marker = json!({
        "author": "Relay",
        "text": "Earlier conversation context was compacted. Some messages are excerpts or omitted."
    });
    let Some(budget) = limit.checked_sub(encoded_size(&marker) + 2) else {
        return vec![];
    };
    let mut recent = budget - budget / 4;
    let mut older = budget - recent;
    let mut compacted = Vec::new();
    for message in messages.into_iter().rev() {
        let size = encoded_size(&message);
        if size <= recent {
            recent -= size;
            compacted.push(message);
            continue;
        }
        let text_limit = if compacted.is_empty() {
            recent / 6
        } else {
            640
        };
        older += std::mem::take(&mut recent);
        let message = excerpt(message, text_limit);
        let size = encoded_size(&message);
        if size > older {
            break;
        }
        older -= size;
        compacted.push(message);
    }
    compacted.push(marker);
    compacted.reverse();
    compacted
}
