// SPDX-License-Identifier: GPL-3.0-only
//! Your messages the server hasn't confirmed, per account and channel, kept while FluxCtrl runs (never on the disk): on
//! their way, refused, or without an answer. They stand under the chat, whole, until they arrive, or you try again or
//! delete them. The field is never touched. Gone when you sign out.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::api::types::Message;
use crate::api::ApiError;
use crate::ui::draft::{key, Draft, Key};

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Sending,
    /// Not sent, and why.
    Refused(String),
    /// No answer came: it may be on the server after all.
    Maybe,
}

impl State {
    pub fn of(e: &ApiError) -> State {
        match e {
            // (A proxy's answer when the server took too long.)
            ApiError::NoAnswer | ApiError::Decode(_) => State::Maybe,
            ApiError::Http { status: 502..=504, code, .. } if code.is_empty() => State::Maybe,
            _ => State::Refused(e.text()),
        }
    }
}

#[derive(Clone)]
pub struct Unsent {
    /// As the chat shows it; its ID is the name (nonce) it is sent under.
    pub shown: Message,
    /// The same text, files and reply for the next try.
    pub draft: Draft,
    pub state: State,
    /// The newest message on the server when it was sent, and the time.
    pub after: Option<String>,
    pub at_ms: i64,
}

#[derive(Default)]
struct Waiting {
    list: Vec<Unsent>,
    /// Messages of ours that did arrive (the newest ones): none of them stands for one that is still waiting.
    arrived: Vec<String>,
}

thread_local! {
    static ALL: RefCell<HashMap<Key, Waiting>> = RefCell::new(HashMap::new());
}

fn with<R: Default>(account: &str, channel: &str, f: impl FnOnce(&mut Waiting) -> R) -> R {
    key(account, channel).map(|k| ALL.with(|m| f(m.borrow_mut().entry(k).or_default()))).unwrap_or_default()
}

fn older(a: &str, b: &str) -> bool {
    (a.len(), a) < (b.len(), b)
}

pub fn nonce_of(m: &Message) -> Option<String> {
    m.nonce.as_ref().and_then(|n| n.as_str().map(str::to_string).or(n.as_i64().map(|i| i.to_string())))
}

impl Waiting {
    fn came(&mut self, nonce: &str, id: &str) -> bool {
        let before = self.list.len();
        self.list.retain(|u| u.shown.id != nonce);
        let ours = self.list.len() != before;
        if ours && !id.is_empty() {
            self.arrived.push(id.to_string());
            let over = self.arrived.len().saturating_sub(50);
            self.arrived.drain(..over);
        }
        ours
    }

    /// Those among [fetched] did arrive. The history doesn't always carry the name: then it is a message of ours with the
    /// same text and files that came after ours was sent (the clocks may differ a minute). Never one known as refused.
    fn seen_in(&mut self, me: &str, fetched: &[Message]) {
        let mut mine: Vec<&Message> = fetched.iter().filter(|m| m.author.id == me && !self.arrived.contains(&m.id)).collect();
        mine.sort_by(|a, b| (a.id.len(), &a.id).cmp(&(b.id.len(), &b.id)));
        for u in self.list.clone() {
            let names = |m: &Message| m.attachments.iter().map(|a| a.filename.clone()).collect::<Vec<_>>();
            let same = |m: &Message| {
                nonce_of(m).is_none()
                    && !matches!(u.state, State::Refused(_))
                    && m.content.trim() == u.shown.content.trim()
                    && names(m) == names(&u.shown)
                    && u.after.as_ref().is_none_or(|a| older(a, &m.id))
                    && m.ms() + 60_000 >= u.at_ms
            };
            let at = mine.iter().position(|m| nonce_of(m).as_ref() == Some(&u.shown.id)).or_else(|| mine.iter().position(|m| same(m)));
            // (Each one on the server stands for one of ours.)
            if let Some(m) = at.map(|i| mine.remove(i)) {
                self.came(&u.shown.id, &m.id);
            }
        }
    }

    /// Once more: at the end, on its way. One refused gets a new name; one without an answer keeps its own, so a server
    /// that has it knows it. None while it is on its way already (a second tap).
    fn again(&mut self, nonce: &str, new: String) -> Option<(String, State)> {
        let i = self.list.iter().position(|u| u.shown.id == nonce && u.state != State::Sending)?;
        let mut u = self.list.remove(i);
        let was = std::mem::replace(&mut u.state, State::Sending);
        if was != State::Maybe {
            u.shown.id = new;
        }
        let name = u.shown.id.clone();
        self.list.push(u);
        Some((name, was))
    }
}

pub fn add(account: &str, channel: &str, u: Unsent) {
    with(account, channel, |w| w.list.push(u));
}

/// What stands under the chat.
pub fn list(account: &str, channel: &str) -> Vec<(Message, State)> {
    with(account, channel, |w| w.list.iter().map(|u| (u.shown.clone(), u.state.clone())).collect())
}

pub fn draft(account: &str, channel: &str, nonce: &str) -> Option<Draft> {
    with(account, channel, |w| w.list.iter().find(|u| u.shown.id == nonce).map(|u| u.draft.clone()))
}

pub fn state(account: &str, channel: &str, nonce: &str) -> Option<State> {
    with(account, channel, |w| w.list.iter().find(|u| u.shown.id == nonce).map(|u| u.state.clone()))
}

/// It is on the server, as [id]. True when it was waiting here.
pub fn came(account: &str, channel: &str, nonce: &str, id: &str) -> bool {
    with(account, channel, |w| w.came(nonce, id))
}

pub fn seen_in(account: &str, channel: &str, fetched: &[Message]) {
    with(account, channel, |w| w.seen_in(account, fetched));
}

/// It wasn't sent, or nobody knows. False when it isn't waiting any more (it did arrive).
pub fn failed(account: &str, channel: &str, nonce: &str, state: State) -> bool {
    with(account, channel, |w| w.list.iter_mut().find(|u| u.shown.id == nonce).map(|u| u.state = state).is_some())
}

pub fn again(account: &str, channel: &str, nonce: &str, new: String) -> Option<(String, State)> {
    with(account, channel, |w| w.again(nonce, new))
}

/// Thrown away by you.
pub fn delete(account: &str, channel: &str, nonce: &str) {
    with(account, channel, |w| w.list.retain(|u| u.shown.id != nonce || u.state == State::Sending));
}

/// Signed out.
pub fn forget() {
    ALL.with(|m| m.borrow_mut().clear());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const AT: i64 = 1_800_000_000_000;

    fn id(ms: i64) -> String {
        (((ms - crate::api::FLUXER_EPOCH_MS) as u64) << 22).to_string()
    }

    fn on_server(ms: i64, text: &str, nonce: Option<&str>) -> Message {
        let mut m = Message { id: id(ms), content: text.into(), nonce: nonce.map(|n| json!(n)), ..Default::default() };
        m.author.id = "7".into();
        m
    }

    fn ours(nonce: &str, text: &str, state: State) -> Unsent {
        Unsent { shown: Message { id: nonce.into(), content: text.into(), ..Default::default() }, draft: Draft { text: text.into(), ..Default::default() }, state, after: None, at_ms: AT }
    }

    fn names(w: &Waiting) -> Vec<&str> {
        w.list.iter().map(|u| u.shown.id.as_str()).collect()
    }

    #[test]
    fn found_in_the_history() {
        let mut w = Waiting { list: vec![ours("1", "ok", State::Maybe), ours("2", "ok", State::Maybe), ours("3", "no", State::Refused("why".into()))], ..Default::default() };
        // Older than ours, somebody else's, or the text of a refused one: none of them.
        let mut other = on_server(AT + 5, "ok", None);
        other.author.id = "8".into();
        w.seen_in("7", &[on_server(AT - 61_000, "ok", None), other, on_server(AT + 9, "no", None)]);
        assert_eq!(names(&w), ["1", "2", "3"]);
        // One on the server stands for one of ours, also when it is seen again.
        let one = on_server(AT + 10, "ok", None);
        w.seen_in("7", &[one.clone()]);
        w.seen_in("7", &[one]);
        assert_eq!(names(&w), ["2", "3"]);
        // By its name, whatever its state.
        w.seen_in("7", &[on_server(AT + 20, "no", Some("3"))]);
        assert_eq!(names(&w), ["2"]);
        // Not one that was there before it was sent.
        w.list[0].after = Some(id(AT + 30));
        w.seen_in("7", &[on_server(AT + 30, "ok", None)]);
        assert_eq!(names(&w), ["2"]);
        w.seen_in("7", &[on_server(AT + 31, "ok", None)]);
        assert!(w.list.is_empty());
    }

    #[test]
    fn files_count_too() {
        let mut u = ours("1", "", State::Maybe);
        let file = |n: &str| crate::api::types::Attachment { filename: n.into(), ..Default::default() };
        u.shown.attachments = vec![file("a.png")];
        let mut w = Waiting { list: vec![u], ..Default::default() };
        let mut m = on_server(AT + 1, "", None);
        m.attachments = vec![file("b.png")];
        w.seen_in("7", &[m.clone()]);
        assert_eq!(names(&w), ["1"]);
        m.attachments = vec![file("a.png")];
        w.seen_in("7", &[m]);
        assert!(w.list.is_empty());
    }

    #[test]
    fn once_per_try() {
        let mut w = Waiting { list: vec![ours("1", "a", State::Refused("why".into())), ours("2", "b", State::Maybe)], ..Default::default() };
        assert_eq!(w.again("1", "9".into()), Some(("9".into(), State::Refused("why".into()))));
        // A second tap, on the old or the new name.
        assert_eq!((w.again("1", "10".into()), w.again("9", "10".into())), (None, None));
        assert_eq!(w.again("2", "11".into()), Some(("2".into(), State::Maybe)));
        assert_eq!(names(&w), ["9", "2"]);
        assert!(w.came("9", "100") && !w.came("9", "100"));
        assert_eq!(w.arrived, ["100"]);
    }

    #[test]
    fn what_an_answer_means() {
        let http = |status, code: &str| ApiError::Http { status, code: code.into(), message: "no".into(), body: serde_json::Value::Null };
        assert_eq!(State::of(&ApiError::NoAnswer), State::Maybe);
        assert_eq!(State::of(&http(504, "")), State::Maybe);
        for e in [http(400, "X"), http(403, ""), http(500, ""), http(503, "MAINTENANCE"), ApiError::Network("dns".into())] {
            assert!(matches!(State::of(&e), State::Refused(_)), "{e}");
        }
    }
}
