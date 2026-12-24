// SPDX-License-Identifier: GPL-3.0-only
//! Notifications in the Ctrl style: one per channel (new messages add lines to it), ringing for
//! incoming calls with Answer and Decline (the phone's ringtone through feedbackd), and the two ways
//! to get them with the window closed:
//!
//! - **Stay connected**: FluxCtrl keeps running with its Gateway connection (no typing or presence
//!   traffic) and notifies from the messages it receives, following your notification settings.
//! - **Push through ntfy**: Fluxer's own UnifiedPush (Web Push, RFC 8291) to an ntfy topic. FluxCtrl
//!   registers the topic's address with Fluxer as an `android_unified_push` device with its own
//!   P-256 key pair, and NtfyCtrl (or FluxCtrl's own small listener) hands it each encrypted push to
//!   open and show. Fluxer then decides what notifies, server-side.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use base64::Engine;
use gtk::prelude::*;
use gtk::{gio, glib};
use serde_json::{Value, json};

use crate::api::types::Message;
use crate::api::webpush;
use crate::data::settings;
use crate::i18n::{f, t};
use crate::ntfyctrl::{self, Note};
use crate::session::Session;
use crate::store;

thread_local! {
    /// The lines shown per channel notification.
    static LINES: RefCell<HashMap<String, Vec<String>>> = RefCell::new(HashMap::new());
    static RING_ID: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
    static RINGING: RefCell<Option<String>> = const { RefCell::new(None) };
    static LISTENER: RefCell<Option<tokio::task::JoinHandle<()>>> = const { RefCell::new(None) };
}

fn app() -> Option<adw::Application> {
    crate::app::get()
}

fn note_id(channel_id: &str) -> String {
    format!("ch-{channel_id}")
}

fn window_shows(channel_id: &str) -> bool {
    let active = crate::ui::window::Window::current().is_some_and(|w| w.widget().is_active());
    active && crate::session::current().and_then(|s| s.viewing()).as_deref() == Some(channel_id)
}

/// A one-line summary of a message for a notification or a list ("📷 Photo", "Alex: hi").
pub fn summary(m: &Message) -> String {
    let gid = m.guild_id.clone().or_else(|| store::with(|s| s.channel(&m.channel_id).and_then(|c| c.guild_id.clone())));
    let text = crate::ui::markdown::plain(&m.content, gid.as_deref());
    if !text.trim().is_empty() {
        return text;
    }
    if let Some(a) = m.attachments.first() {
        let what = if a.is_image() { t("📷 Photo") } else if a.is_video() { t("🎬 Video") } else if a.is_audio() { t("🎤 Audio") } else { t("📎 File") };
        return if m.attachments.len() > 1 { f("{what} and {n} more", &[("what", &what), ("n", &(m.attachments.len() - 1))]) } else { what.to_string() };
    }
    if !m.stickers.is_empty() {
        return t("Sticker").to_string();
    }
    if !m.embeds.is_empty() {
        return m.embeds[0].title.clone().or(m.embeds[0].url.clone()).unwrap_or_else(|| t("Link").to_string());
    }
    String::new()
}

fn icon_for(user_id: &str, avatar: Option<&str>) -> gio::Icon {
    if let Some(path) = avatar.and_then(|h| crate::ui::images::cached_avatar_path(user_id, h)) {
        return gio::FileIcon::new(&gio::File::for_path(path)).upcast();
    }
    gio::ThemedIcon::new(crate::app_icon()).upcast()
}

/// A new message from the Gateway.
pub fn on_message(_s: &Rc<Session>, d: &Value) {
    let st = settings::load();
    if !st.notifications {
        return;
    }
    let Ok(m) = serde_json::from_value::<Message>(d.clone()) else { return };
    if m.is_system() && m.kind != crate::api::types::mtype::CALL {
        return;
    }
    if !store::with(|s| s.should_notify(&m)) || window_shows(&m.channel_id) {
        return;
    }
    let (title, author) = store::with(|s| {
        let author = s.name(&m.author.id, m.guild_id.as_deref());
        let c = s.channel(&m.channel_id).cloned();
        let title = match &c {
            Some(c) if c.kind == crate::api::types::kind::DM => author.clone(),
            Some(c) if c.is_private() => s.channel_title(c),
            Some(c) => {
                let g = c.guild_id.as_deref().map(|g| s.guild_name(g)).unwrap_or_default();
                format!("#{} · {g}", c.name.clone().unwrap_or_default())
            }
            None => author.clone(),
        };
        (title, author)
    });
    let dm = store::with(|s| s.channel(&m.channel_id).is_some_and(|c| c.kind == crate::api::types::kind::DM));
    let line = if st.previews {
        let text = summary(&m);
        if dm { text } else { format!("{author}: {text}") }
    } else {
        t("New message").to_string()
    };
    let lines = LINES.with(|l| {
        let mut l = l.borrow_mut();
        let v = l.entry(m.channel_id.clone()).or_default();
        v.push(line);
        if v.len() > 5 {
            v.remove(0);
        }
        v.clone()
    });
    let mention = store::with(|s| s.mentions_me(&m));
    show_message(&m.channel_id, &title, &lines.join("\n"), icon_for(&m.author.id, m.author.avatar.as_deref()), mention);
}

fn show_message(channel_id: &str, title: &str, body: &str, icon: gio::Icon, mention: bool) {
    let Some(app) = app() else { return };
    let mut n = Note::new(title);
    n.set_body(Some(body));
    n.set_icon(&icon);
    n.set_category(Some("im.received"));
    n.set_priority(if mention { gio::NotificationPriority::High } else { gio::NotificationPriority::Normal });
    let target = channel_id.to_variant();
    n.set_default_action_and_target_value("app.open-channel", Some(&target));
    n.add_button_with_target_value(t("Mark as read"), "app.mark-read", Some(&target));
    // Phosh has no inline reply: Reply opens the chat with the keyboard ready (never while the app
    // lock is on, so nobody answers as you without the PIN).
    if !crate::data::lock::enabled() {
        n.add_button_with_target_value(t("Reply"), "app.reply", Some(&target));
    }
    ntfyctrl::send(&app, Some(&note_id(channel_id)), &n);
}

/// Removes a channel's notification (it was read, here or elsewhere).
pub fn withdraw_channel(channel_id: &str) {
    let had = LINES.with(|l| l.borrow_mut().remove(channel_id).is_some());
    if had {
        if let Some(app) = app() {
            ntfyctrl::withdraw(&app, &note_id(channel_id));
        }
    }
}

pub fn signed_out() {
    let Some(app) = app() else { return };
    let mut n = Note::new(t("FluxCtrl"));
    n.set_body(Some(t("You were signed out. Open FluxCtrl to sign in again.")));
    n.set_icon(&gio::ThemedIcon::new(crate::app_icon()));
    n.set_default_action("app.activate");
    ntfyctrl::send(&app, Some("signed-out"), &n);
}

// ------------------------------------------------------------------ calls

/// A call started or changed in a direct message: ring when it rings you.
pub fn on_call(_s: &Rc<Session>, d: &Value) {
    let cid = d["channel_id"].as_str().unwrap_or_default().to_string();
    let me = crate::session::me();
    let rings_me = d["ringing"].as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(me.as_str())));
    if !rings_me {
        if RINGING.with(|r| r.borrow().as_deref() == Some(cid.as_str())) {
            call_ended(&cid);
        }
        return;
    }
    if RINGING.with(|r| r.borrow().as_deref() == Some(cid.as_str())) {
        return;
    }
    let st = settings::load();
    if !st.notifications || !st.ring || crate::ui::call::active_in(&cid) {
        return;
    }
    let caller = d["voice_states"].as_array().and_then(|v| v.iter().find_map(|x| x["user_id"].as_str().map(str::to_string)));
    let name = caller.as_deref().map(|c| store::with(|s| s.name(c, None))).unwrap_or_else(|| store::with(|s| s.channel(&cid).map(|c| s.channel_title(c)).unwrap_or_default()));
    ring(&cid, &name);
}

fn ring(channel_id: &str, caller: &str) {
    let Some(app) = app() else { return };
    RINGING.with(|r| r.replace(Some(channel_id.to_string())));
    let mut n = Note::new(&f("{name} is calling", &[("name", &caller)]));
    n.set_body(Some(t("Voice call")));
    n.set_icon(&gio::ThemedIcon::new("call-start-symbolic"));
    n.set_priority(gio::NotificationPriority::Urgent);
    n.set_category(Some("call.incoming"));
    let target = channel_id.to_variant();
    n.set_default_action_and_target_value("app.open-channel", Some(&target));
    n.add_button_with_target_value(t("Decline"), "app.decline-call", Some(&target));
    n.add_button_with_target_value(t("Answer"), "app.answer-call", Some(&target));
    ntfyctrl::send(&app, Some(&format!("call-{channel_id}")), &n);
    ring_start();
    // A ring lasts a minute at most.
    let cid = channel_id.to_string();
    glib::timeout_add_seconds_local_once(60, move || {
        if RINGING.with(|r| r.borrow().as_deref() == Some(cid.as_str())) {
            call_ended(&cid);
        }
    });
}

pub fn call_ended(channel_id: &str) {
    let was = RINGING.with(|r| {
        let mut r = r.borrow_mut();
        if r.as_deref() == Some(channel_id) {
            r.take();
            true
        } else {
            false
        }
    });
    if was {
        ring_stop();
        if let Some(app) = app() {
            ntfyctrl::withdraw(&app, &format!("call-{channel_id}"));
        }
    }
}

fn feedback_proxy() -> Option<gio::DBusProxy> {
    gio::DBusProxy::for_bus_sync(gio::BusType::Session, gio::DBusProxyFlags::DO_NOT_LOAD_PROPERTIES, None, "org.sigxcpu.Feedback", "/org/sigxcpu/Feedback", "org.sigxcpu.Feedback", gio::Cancellable::NONE).ok()
}

fn ring_start() {
    ring_stop();
    let Some(p) = feedback_proxy() else { return };
    let hints = glib::VariantDict::new(None).end();
    let args = (crate::app_id(), "phone-incoming-call", hints, 60i32).to_variant();
    p.call("TriggerFeedback", Some(&args), gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE, |r| {
        if let Ok(v) = r {
            if let Some((id,)) = v.get::<(u32,)>() {
                RING_ID.with(|c| c.set(Some(id)));
            }
        }
    });
}

pub fn ring_stop() {
    let Some(id) = RING_ID.with(|c| c.take()) else { return };
    if let Some(p) = feedback_proxy() {
        p.call("EndFeedback", Some(&(id,).to_variant()), gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE, |_| {});
    }
}

// ------------------------------------------------------------------ push through ntfy

/// The ntfy address Fluxer posts to (UnifiedPush style, `?up=1` keeps ntfy from treating the
/// encrypted body as text).
fn endpoint(st: &settings::Settings) -> String {
    format!("{}/{}?up=1", st.ntfy_server.trim().trim_end_matches('/'), st.ntfy_topic)
}

/// A new random topic name (`fx` and 22 letters and digits): only Fluxer and this phone know it.
pub fn new_topic() -> String {
    use rand::Rng;
    const C: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut r = rand::thread_rng();
    format!("fx{}", (0..22).map(|_| C[r.gen_range(0..C.len())] as char).collect::<String>())
}

fn push_keys(acc: &crate::data::account::Account, create: bool) -> Option<webpush::Keys> {
    let key = acc.key();
    // Without an answer from the keyring no new keys: the old ones may well be there.
    let stored = crate::data::keyring::get("webpush", &key).ok()?;
    if let Some(k) = stored.as_deref().and_then(webpush::Keys::from_secret) {
        return Some(k);
    }
    if !create {
        return None;
    }
    let k = webpush::Keys::generate();
    if stored.is_none() {
        return crate::data::keyring::put_new("webpush", &key, "FluxCtrl push keys", &k.to_secret()).and_then(|v| webpush::Keys::from_secret(&v));
    }
    crate::data::keyring::put("webpush", &key, "FluxCtrl push keys", &k.to_secret()).then_some(k)
}

#[derive(Clone, Debug, PartialEq)]
pub enum PushStatus {
    Off,
    Registering,
    Active,
    Failed(String),
}

thread_local! {
    static STATUS: RefCell<PushStatus> = const { RefCell::new(PushStatus::Off) };
}

pub fn push_status() -> PushStatus {
    STATUS.with(|s| s.borrow().clone())
}

fn set_status(p: PushStatus) {
    STATUS.with(|s| s.replace(p));
    crate::events::emit(&crate::events::Event::Settings);
}

/// At sign-in and start: registers this phone for push when it's on, and listens (or hands the
/// topic to NtfyCtrl).
pub fn push_start(s: &Rc<Session>) {
    let st = settings::load();
    if !st.push || !st.notifications || !st.run_in_background || st.ntfy_topic.is_empty() {
        ntfyctrl::unregister();
        stop_listener();
        set_status(PushStatus::Off);
        return;
    }
    set_status(PushStatus::Registering);
    let s2 = s.clone();
    crate::rt::spawn_local(async move {
        let keys = {
            let acc = s2.account.clone();
            crate::rt::thread(move || push_keys(&acc, true).map(|k| k.to_secret())).await
        };
        let Some(keys) = keys.and_then(|k| webpush::Keys::from_secret(&k)) else {
            set_status(PushStatus::Failed(t("The keyring isn't available.").into()));
            return;
        };
        let body = json!({
            "platform": "android_unified_push",
            "token": endpoint(&st),
            "encryption_key": keys.public_b64(),
            "auth_secret": keys.auth_b64(),
            "app_id": "stable",
            "user_agent": crate::api::USER_AGENT,
        });
        let api = s2.api.clone();
        match crate::rt::run(async move { api.post("/users/@me/mobile-devices", &body).await }).await {
            Ok(_) => {
                set_status(PushStatus::Active);
                listen(&st);
            }
            Err(e) => set_status(PushStatus::Failed(e.text())),
        }
    });
}

/// Push is turned off or you sign out: Fluxer forgets this phone.
pub fn push_stop(s: &Session, _revoke: bool) {
    stop_listener();
    ntfyctrl::unregister();
    let st = settings::load();
    if st.ntfy_topic.is_empty() {
        return;
    }
    let body = json!({"platform": "android_unified_push", "token": endpoint(&st), "app_id": "stable"});
    let api = s.api.clone();
    crate::rt::rt().spawn(async move {
        let _ = api.post("/users/@me/mobile-devices/unregister", &body).await;
    });
    set_status(PushStatus::Off);
}

fn stop_listener() {
    if let Some(h) = LISTENER.with(|l| l.borrow_mut().take()) {
        h.abort();
    }
}

/// NtfyCtrl holds the topic when it's in use; otherwise FluxCtrl listens itself while it runs in
/// the background.
fn listen(st: &settings::Settings) {
    stop_listener();
    let server = st.ntfy_server.trim().trim_end_matches('/').to_string();
    let topic = st.ntfy_topic.clone();
    if ntfyctrl::in_use() {
        ntfyctrl::register(&ntfyctrl::Registration {
            name: "FluxCtrl",
            enabled: true,
            topics: vec![(server, topic)],
            check_every_min: 0,
            first_check_after_s: 0,
            push_min_gap_s: 0,
            extra_checks: vec![],
            resident: false,
            background_args: vec![],
            categories: vec![],
            settings_action: String::new(),
        });
        return;
    }
    ntfyctrl::unregister();
    let (tx, rx) = async_channel::unbounded::<String>();
    let handle = crate::rt::rt().spawn(async move {
        let http = reqwest::Client::builder().user_agent(crate::api::USER_AGENT).build().unwrap_or_default();
        let mut backoff = 2u64;
        let mut since = "10s".to_string();
        loop {
            let url = format!("{server}/{topic}/json?since={since}");
            if let Ok(mut resp) = http.get(&url).send().await {
                if resp.status().is_success() {
                    backoff = 2;
                    let mut buf = Vec::<u8>::new();
                    while let Ok(Some(chunk)) = resp.chunk().await {
                        buf.extend_from_slice(&chunk);
                        while let Some(i) = buf.iter().position(|b| *b == b'\n') {
                            let line: Vec<u8> = buf.drain(..=i).collect();
                            let text = String::from_utf8_lossy(&line).to_string();
                            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                                if v["event"] == "message" {
                                    if let Some(id) = v["id"].as_str() {
                                        since = id.to_string();
                                    }
                                    let _ = tx.send(text).await;
                                }
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(backoff)).await;
            backoff = (backoff * 2).min(300);
        }
    });
    LISTENER.with(|l| l.replace(Some(handle)));
    crate::rt::spawn_local(async move {
        while let Ok(raw) = rx.recv().await {
            pushed(&raw);
        }
    });
}

/// One ntfy message (its JSON) for FluxCtrl: decrypt and show. False when it couldn't be opened.
pub fn pushed(raw: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(raw) else { return false };
    let msg = v["message"].as_str().unwrap_or_default();
    let body = if v["encoding"] == "base64" { base64::engine::general_purpose::STANDARD.decode(msg.trim()).unwrap_or_default() } else { msg.as_bytes().to_vec() };
    let Some(acc) = crate::data::account::load() else { return false };
    let Some(keys) = crate::data::keyring::get("webpush", &acc.key()).ok().flatten().and_then(|k| webpush::Keys::from_secret(&k)) else { return false };
    let Some(plain) = webpush::decrypt(&keys, &body) else { return false };
    let Ok(p) = serde_json::from_slice::<Value>(&plain) else { return false };
    handle_push(&p);
    true
}

fn handle_push(p: &Value) {
    let data = &p["data"];
    let cid = data["channel_id"].as_str().unwrap_or_default().to_string();
    let kind = p["type"].as_str().or(data["type"].as_str()).unwrap_or_default();
    match kind {
        "notification_clear" => withdraw_channel(&cid),
        "call_ring" => {
            if settings::load().ring && !cid.is_empty() {
                let name = data["caller_name"].as_str().map(str::to_string).unwrap_or_else(|| t("Someone").to_string());
                ring(&cid, &name);
            }
        }
        _ => {
            // While connected, the Gateway already brought it.
            let connected = store::with(|s| s.ready && s.conn == Some(crate::api::gateway::State::Connected));
            if connected || cid.is_empty() || !settings::load().notifications {
                return;
            }
            let title = p["title"].as_str().unwrap_or("Fluxer").to_string();
            let body = if settings::load().previews { p["body"].as_str().unwrap_or_default().to_string() } else { t("New message").to_string() };
            let lines = LINES.with(|l| {
                let mut l = l.borrow_mut();
                let v = l.entry(cid.clone()).or_default();
                v.push(body);
                if v.len() > 5 {
                    v.remove(0);
                }
                v.clone()
            });
            show_message(&cid, &title, &lines.join("\n"), gio::ThemedIcon::new(crate::app_icon()).upcast(), false);
        }
    }
}
