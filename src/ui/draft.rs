// SPDX-License-Identifier: GPL-3.0-only
//! What is being written per account and channel, kept while FluxCtrl runs (never on the disk): leaving a chat or an edit in
//! between doesn't cost your text. Gone when you sign out. (A message that couldn't be sent stays in the chat: [super::unsent].)

use std::cell::RefCell;
use std::collections::HashMap;

use crate::api::types::Message;

#[derive(Clone, Default)]
pub struct Attach {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
    pub spoiler: bool,
}

#[derive(Clone, Default)]
pub struct Draft {
    pub text: String,
    pub reply: Option<Message>,
    /// The reply doesn't mention its author.
    pub quiet_reply: bool,
    pub files: Vec<Attach>,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.reply.is_none() && self.files.is_empty()
    }

    /// This one and what was written after it.
    pub fn then(self, later: Draft) -> Draft {
        let text = match (self.text.trim().is_empty(), later.text.trim().is_empty()) {
            (true, _) => later.text,
            (false, true) => self.text,
            _ => format!("{}\n{}", self.text, later.text),
        };
        let (reply, quiet_reply) = if later.reply.is_some() { (later.reply, later.quiet_reply) } else { (self.reply, self.quiet_reply) };
        Draft { text, reply, quiet_reply, files: self.files.into_iter().chain(later.files).collect() }
    }
}

/// What a channel's page had when it was closed: the new message, and the edit that was open.
#[derive(Default)]
pub struct Left {
    pub draft: Draft,
    pub editing: Option<(Message, String)>,
}

pub type Key = (String, String);

thread_local! {
    /// By account and channel.
    static LEFT: RefCell<HashMap<Key, Left>> = RefCell::new(HashMap::new());
    /// By account and message: edits the server didn't take, for the next "Edit" on that message.
    static EDITS: RefCell<HashMap<Key, String>> = RefCell::new(HashMap::new());
}

/// Nothing is kept for nobody (signed out meanwhile), nor for another account than the one signed in now.
pub fn key(account: &str, id: &str) -> Option<Key> {
    (!account.is_empty() && account == crate::session::me()).then(|| (account.to_string(), id.to_string()))
}

fn put(left: &mut HashMap<Key, Left>, k: Key, l: Left) {
    if l.draft.is_empty() && l.editing.is_none() {
        return;
    }
    let old = left.remove(&k).unwrap_or_default();
    left.insert(k, Left { draft: old.draft.then(l.draft), editing: l.editing.or(old.editing) });
}

pub fn leave(account: &str, channel: &str, l: Left) {
    if let Some(k) = key(account, channel) {
        LEFT.with(|m| put(&mut m.borrow_mut(), k, l));
    }
}

pub fn take(account: &str, channel: &str) -> Left {
    key(account, channel).and_then(|k| LEFT.with(|m| m.borrow_mut().remove(&k))).unwrap_or_default()
}

pub fn keep_edit(account: &str, message: &str, text: String) {
    if let Some(k) = key(account, message) {
        EDITS.with(|m| m.borrow_mut().insert(k, text));
    }
}

pub fn take_edit(account: &str, message: &str) -> Option<String> {
    key(account, message).and_then(|k| EDITS.with(|m| m.borrow_mut().remove(&k)))
}

/// Signed out.
pub fn forget() {
    LEFT.with(|m| m.borrow_mut().clear());
    EDITS.with(|m| m.borrow_mut().clear());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str, files: usize) -> Draft {
        Draft { text: text.into(), files: vec![Attach::default(); files], ..Default::default() }
    }

    #[test]
    fn nothing_written_is_lost() {
        let msg = |id: &str| Message { id: id.into(), ..Default::default() };
        // What was left first stands in front of what was left later.
        let both = Draft { reply: Some(msg("1")), quiet_reply: true, ..d("first", 1) }.then(d("second", 2));
        assert_eq!((both.text.as_str(), both.files.len(), both.quiet_reply), ("first\nsecond", 3, true));
        assert_eq!(both.reply.unwrap().id, "1");
        assert_eq!(d("first", 0).then(d(" ", 0)).text, "first");
        assert_eq!(d("", 0).then(d("second", 0)).text, "second");
        // The same channel left twice, the second time with nothing, and an edit in between.
        let k = |a: &str| (a.to_string(), "c".to_string());
        let mut m = HashMap::new();
        put(&mut m, k("a"), Left { draft: d("one", 0), editing: None });
        put(&mut m, k("a"), Left::default());
        put(&mut m, k("a"), Left { draft: d("", 0), editing: Some((msg("7"), "edited".into())) });
        put(&mut m, k("b"), Left { draft: d("other account", 0), editing: None });
        let l = m.remove(&k("a")).unwrap();
        assert_eq!((l.draft.text.as_str(), l.editing.unwrap().1.as_str()), ("one", "edited"));
        assert_eq!(m.remove(&k("b")).unwrap().draft.text, "other account");
    }
}
