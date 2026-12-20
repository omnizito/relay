//! Chat helpers shared by the desktop bridge.
use super::*;

pub(super) fn title(chat: &store::Chat) -> String {
    if !chat.name.is_empty() {
        return chat.name.clone();
    }
    let history = &chat.history;
    let draft = chat.draft.as_str();
    let s = history
        .first()
        .map_or(draft, |m| m.text.as_str())
        .trim()
        .lines()
        .next()
        .unwrap_or("");
    if s.is_empty() {
        chat.project
            .as_ref()
            .map(|p| p.name())
            .unwrap_or_else(|| "New chat".into())
    } else {
        crate::clip(s, 36)
    }
}
impl Room {
    pub(super) fn select_model(&mut self, a: Agent, index: usize, effort: Option<String>) {
        let provider = &mut self.providers[a as usize];
        if index >= provider.models.len() {
            return;
        }
        if index != provider.selected {
            provider.choose(a, index);
        }
        if let Some(e) = effort {
            provider.effort = e;
        }
        self.active = a;
        self.remember_model();
        self.save_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drafts_and_replies_stay_in_their_own_thread() {
        let mut room = Room::default();
        room.current.history.push(Message {
            by: "Claude".into(),
            text: "prior reply".into(),
            error: false,
            speed: None,
        });
        room.current.draft = "original draft".into();
        room.new_chat();
        room.current.draft = "other draft".into();
        assert!(!room.prompt().contains("prior reply"));
        room.restore(0);
        assert!(room.prompt().contains("prior reply"));
        assert_eq!(room.current.draft, "original draft");
        room.restore(0);
        assert_eq!(room.current.draft, "other draft");
        assert!(room.current.history.is_empty());
    }
}
