// SPDX-License-Identifier: GPL-3.0-only
//! Changes the screens follow: settings, the app lock, and what the Gateway brings (guilds,
//! channels, unread counts, messages, typing, presence, members, calls). Listeners live as long as
//! their widget (main thread only).

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Settings,
    Lock,
    /// Signed in, signed out, Ready.
    Session,
    /// The connection's state changed.
    Connection,
    /// Guilds joined, left, renamed or reordered.
    Guilds,
    /// Channels of a guild or the private channels changed (data: guild id or "").
    Channels,
    /// Read states, mention counts, last messages, mutes.
    Unread,
    /// A message event (data: the raw dispatch).
    Messages,
    Typing,
    Presence,
    /// Members of a guild changed (data: guild id).
    Members,
    Relationships,
    /// Calls and voice states.
    Voice,
    /// Your account changed (name, avatar, status, notes).
    Me,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub enum Event {
    Settings,
    Lock,
    Session,
    Connection,
    Guilds,
    Channels(String),
    Unread,
    /// (event name, channel id, payload)
    Messages(Rc<(String, String, Value)>),
    Typing(String),
    Presence(String),
    Members(String),
    Relationships,
    Voice(String),
    Me,
}

impl Event {
    pub fn kind(&self) -> Kind {
        match self {
            Event::Settings => Kind::Settings,
            Event::Lock => Kind::Lock,
            Event::Session => Kind::Session,
            Event::Connection => Kind::Connection,
            Event::Guilds => Kind::Guilds,
            Event::Channels(_) => Kind::Channels,
            Event::Unread => Kind::Unread,
            Event::Messages(_) => Kind::Messages,
            Event::Typing(_) => Kind::Typing,
            Event::Presence(_) => Kind::Presence,
            Event::Members(_) => Kind::Members,
            Event::Relationships => Kind::Relationships,
            Event::Voice(_) => Kind::Voice,
            Event::Me => Kind::Me,
        }
    }
}

/// Weak: [on]'s widget keeps the closure (release::tie), so a closed screen goes with it.
type Listener = (Kind, std::rc::Weak<dyn Fn(&Event)>);

thread_local! {
    static LISTENERS: RefCell<Vec<Listener>> = const { RefCell::new(vec![]) };
}

/// [f] runs on every event of [k] while [w] is alive: [w] keeps [f], the list only a weak
/// reference, so [f] holding [w]'s screen doesn't keep a closed screen alive.
pub fn on(k: Kind, w: &impl IsA<gtk::Widget>, f: impl Fn(&Event) + 'static) {
    let f: Rc<dyn Fn(&Event)> = Rc::new(f);
    let weak = crate::ui::release::tie(w, f);
    LISTENERS.with(|l| l.borrow_mut().push((k, weak)));
}

pub fn emit(e: &Event) {
    let k = e.kind();
    let list = LISTENERS.with(|l| std::mem::take(&mut *l.borrow_mut()));
    let mut kept = Vec::with_capacity(list.len());
    for (kind, f) in list {
        if kind != k {
            kept.push((kind, f));
        } else if let Some(g) = f.upgrade() {
            // No borrow is held while it runs (it may close its own screen).
            g(e);
            kept.push((kind, f));
        }
    }
    LISTENERS.with(|l| {
        let mut cur = l.borrow_mut();
        kept.append(&mut cur);
        *cur = kept;
    });
}
