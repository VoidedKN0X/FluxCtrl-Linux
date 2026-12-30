// SPDX-License-Identifier: GPL-3.0-only
//! The signed-in session on the main thread: the API, the Gateway connection and what it brings into
//! the store, the channel on screen (for read marks and notifications), and signing out.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{Value, json};

use crate::api::gateway::{self, Gateway, State};
use crate::api::{Api, ApiError};
use crate::data::account::{self, Account};
use crate::events::{self, Event};
use crate::store;

pub struct Session {
    pub api: Api,
    pub account: Account,
    gw: RefCell<Option<Gateway>>,
    /// The channel the window shows now (None when closed or elsewhere).
    viewing: RefCell<Option<String>>,
    /// The guild whose member list and typing FluxCtrl subscribed to last.
    subscribed: RefCell<Option<String>>,
    pub background: std::cell::Cell<bool>,
    /// The Gateway identified for the background (no typing or presence).
    gw_background: std::cell::Cell<bool>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Session>>> = const { RefCell::new(None) };
}

pub fn current() -> Option<Rc<Session>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Whether this is still the same session, for an answer that comes after signing out or another sign-in.
pub fn stays() -> impl Fn() -> bool {
    let at = current().map(|s| Rc::downgrade(&s));
    move || at.as_ref().and_then(|a| a.upgrade()).zip(current()).is_some_and(|(a, b)| Rc::ptr_eq(&a, &b))
}

pub fn api() -> Option<Api> {
    current().map(|s| s.api.clone())
}

/// Your own user id.
pub fn me() -> String {
    store::with(|s| s.me.id.clone())
}

impl Session {
    fn connect(self: &Rc<Self>, token: String, background: bool) {
        if let Some(old) = self.gw.borrow_mut().take() {
            old.stop();
        }
        self.gw_background.set(background);
        let (tx, rx) = async_channel::unbounded();
        let gw = Gateway::start(gateway::Options { url: self.account.instance.gateway.clone(), token, background, mobile: true }, tx);
        self.gw.replace(Some(gw));
        let weak = Rc::downgrade(self);
        crate::rt::spawn_local(async move {
            while let Ok(ev) = rx.recv().await {
                let Some(me) = weak.upgrade() else { break };
                on_event(&me, ev);
            }
        });
    }

    /// The window opened on a session that started in the background: connect again with typing and
    /// presence.
    pub fn foreground(self: &Rc<Self>) {
        self.background.set(false);
        if self.gw_background.get() {
            if let Some(tok) = self.api.token() {
                self.connect(tok, false);
            }
        }
    }

    pub fn gateway(&self) -> Option<Gateway> {
        self.gw.borrow().clone()
    }

    pub fn viewing(&self) -> Option<String> {
        self.viewing.borrow().clone()
    }

    /// The window shows [channel] now: marks it read and subscribes to its guild's typing and
    /// member list.
    pub fn set_viewing(&self, channel: Option<&str>) {
        self.viewing.replace(channel.map(str::to_string));
        let Some(cid) = channel else { return };
        crate::notify::withdraw_channel(cid);
        let gid = store::with(|s| s.channel(cid).and_then(|c| c.guild_id.clone()));
        if let (Some(g), Some(gw)) = (gid, self.gateway()) {
            gw.subscribe_guild(&g, Some(cid), Some(99));
            self.subscribed.replace(Some(g));
        }
    }

    /// Marks a channel read up to its last message.
    pub fn ack(&self, channel_id: &str) {
        let (last, read, mentions) = store::with(|s| (s.channels.get(channel_id).and_then(|c| c.last_message_id.clone()), s.read.get(channel_id).and_then(|r| r.last_message_id.clone()), s.mentions(channel_id)));
        let Some(last) = last else { return };
        if read.as_deref() == Some(last.as_str()) && mentions == 0 {
            return;
        }
        store::with_mut(|s| {
            let r = s.read.entry(channel_id.to_string()).or_insert_with(|| crate::api::types::ReadState { id: channel_id.to_string(), ..Default::default() });
            r.last_message_id = Some(last.clone());
            r.mention_count = 0;
        });
        events::emit(&Event::Unread);
        crate::notify::withdraw_channel(channel_id);
        let api = self.api.clone();
        let cid = channel_id.to_string();
        crate::rt::rt().spawn(async move {
            let _ = api.post("/read-states/ack", &json!({"read_states": [{"channel_id": cid, "message_id": last}]})).await;
        });
    }
}

/// Starts the session for [account] with [token]: the Gateway and the store.
pub fn start(account: Account, token: String, background: bool) -> Rc<Session> {
    stop(false);
    let api = Api::new(account.instance.clone(), Some(token.clone()));
    let s = Rc::new(Session { api, account: account.clone(), gw: RefCell::new(None), viewing: RefCell::new(None), subscribed: RefCell::new(None), background: std::cell::Cell::new(background), gw_background: std::cell::Cell::new(background) });
    CURRENT.with(|c| c.replace(Some(s.clone())));
    s.connect(token, background);
    crate::notify::push_start(&s);
    watch_network();
    events::emit(&Event::Session);
    s
}

/// The phone woke from suspend or the network came back: reconnect at once instead of waiting out
/// the back-off (logind's PrepareForSleep, NetworkManager's StateChanged).
#[allow(deprecated)]
fn watch_network() {
    thread_local! {
        static WATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if WATCHING.with(|w| w.replace(true)) {
        return;
    }
    let Ok(bus) = gtk::gio::bus_get_sync(gtk::gio::BusType::System, gtk::gio::Cancellable::NONE) else { return };
    let kick = || {
        if let Some(gw) = current().and_then(|s| s.gateway()) {
            gw.reconnect();
        }
    };
    bus.signal_subscribe(Some("org.freedesktop.login1"), Some("org.freedesktop.login1.Manager"), Some("PrepareForSleep"), Some("/org/freedesktop/login1"), None, gtk::gio::DBusSignalFlags::NONE, move |_, _, _, _, _, args| {
        if args.child_value(0).get::<bool>() == Some(false) {
            kick();
        }
    });
    bus.signal_subscribe(Some("org.freedesktop.NetworkManager"), Some("org.freedesktop.NetworkManager"), Some("StateChanged"), Some("/org/freedesktop/NetworkManager"), None, gtk::gio::DBusSignalFlags::NONE, move |_, _, _, _, _, args| {
        // 70: connected to the internet.
        if args.child_value(0).get::<u32>() == Some(70) {
            kick();
        }
    });
}

/// Ends the session here; [revoke] also signs out on the server (the token stops working).
pub fn stop(revoke: bool) {
    let Some(s) = CURRENT.with(|c| c.borrow_mut().take()) else { return };
    if let Some(gw) = s.gw.borrow_mut().take() {
        gw.stop();
    }
    if revoke {
        crate::notify::push_stop(&s, true);
        let api = s.api.clone();
        let acc = s.account.clone();
        crate::rt::rt().spawn(async move {
            let _ = api.post("/auth/logout", &json!({})).await;
            let _ = tokio::task::spawn_blocking(move || account::forget_in_turn(&acc)).await;
        });
    }
    store::reset();
    crate::ui::draft::forget();
    crate::ui::unsent::forget();
    events::emit(&Event::Session);
}

/// Signs out: ends the session on the server and forgets the account here.
pub fn sign_out() {
    if current().is_some() {
        stop(true);
    } else if let Some(a) = account::load() {
        account::forget(&a);
    }
    crate::notify::ring_stop();
}

fn on_event(s: &Rc<Session>, ev: gateway::Event) {
    match ev {
        gateway::Event::Dispatch(t, d) => {
            let note = if t == "MESSAGE_CREATE" { Some(d.clone()) } else { None };
            let ring = if t == "CALL_CREATE" || t == "CALL_UPDATE" { Some(d.clone()) } else { None };
            store::dispatch(&t, &d);
            if t == "READY" {
                ready(s);
            }
            if let Some(d) = note {
                crate::notify::on_message(s, &d);
            }
            if let Some(d) = ring {
                crate::notify::on_call(s, &d);
            }
            if t == "CALL_DELETE" {
                crate::notify::call_ended(d["channel_id"].as_str().unwrap_or_default());
            }
            if t == "MESSAGE_ACK" {
                if let Some(c) = d["channel_id"].as_str() {
                    crate::notify::withdraw_channel(c);
                }
            }
            if t.starts_with("VOICE_") {
                crate::ui::call::on_dispatch(&t, &d);
            }
        }
        gateway::Event::State(st) => {
            let signed_out = st == State::SignedOut;
            store::with_mut(|x| x.conn = Some(st));
            events::emit(&Event::Connection);
            if signed_out {
                // The token no longer works (revoked elsewhere): back to sign-in.
                let acc = s.account.clone();
                stop(false);
                account::forget(&acc);
                crate::notify::signed_out();
                if let Some(w) = crate::ui::window::Window::current() {
                    w.show_main();
                    w.toast(crate::i18n::t("You were signed out. Sign in again."));
                }
            }
        }
        gateway::Event::Error(code, msg) => crate::ui::call::on_gateway_error(&code, &msg),
    }
}

fn ready(s: &Rc<Session>) {
    // Keep the account file's name current.
    let (name, username) = store::with(|x| (x.me.display(), x.me.username.clone()));
    if name != s.account.display || username != s.account.username {
        let mut a = s.account.clone();
        a.display = name;
        a.username = username;
        account::save(&a);
    }
    // After a reconnect, the channel on screen subscribes again.
    if let Some(c) = s.viewing() {
        s.set_viewing(Some(&c));
    }
}

/// Runs an API call on Tokio and hands the result back to the main loop.
pub async fn call<T, F, Fut>(f: F) -> Result<T, ApiError>
where
    F: FnOnce(Api) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<T, ApiError>> + Send + 'static,
    T: Send + 'static,
{
    let Some(api) = api() else { return Err(ApiError::Network("signed out".into())) };
    crate::rt::run(async move { f(api).await }).await
}

/// The same, for a JSON answer.
pub async fn get(path: String) -> Result<Value, ApiError> {
    call(move |a| async move { a.get_value(&path).await }).await
}
