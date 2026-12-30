// SPDX-License-Identifier: GPL-3.0-only
//! Chats: your direct messages and groups, newest first (pinned ones on top), with the latest
//! message, unread marks and mention counts; Friends at the top with waiting requests; a new
//! message or group from the top bar.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use serde_json::{Value, json};

use crate::api::types::{Channel, Message, kind};
use crate::events::{self, Kind};
use crate::i18n::{f, plural, t};
use crate::session;
use crate::store;
use crate::ui::widgets::*;
use crate::ui::window::Window;

/// A small status dot over an avatar.
pub fn with_status(avatar: &impl IsA<gtk::Widget>, user_id: &str) -> gtk::Overlay {
    let o = gtk::Overlay::new();
    o.set_child(Some(avatar));
    let dot = gtk::Box::builder().css_classes(["presence-dot"]).halign(gtk::Align::End).valign(gtk::Align::End).can_target(false).build();
    let set = {
        let (dot, uid) = (dot.clone(), user_id.to_string());
        move || {
            let st = store::with(|s| s.status_of(&uid));
            for c in ["online", "idle", "dnd", "offline"] {
                dot.remove_css_class(c);
            }
            dot.add_css_class(match st.as_str() {
                "online" => "online",
                "idle" => "idle",
                "dnd" => "dnd",
                _ => "offline",
            });
        }
    };
    set();
    events::on(Kind::Presence, &o, move |_| set());
    o.add_overlay(&dot);
    o
}

/// "You: hi", "Alex: 📷 Photo"
fn preview_text(m: &Message, group: bool) -> String {
    let me = session::me();
    let text = crate::notify::summary(m);
    if m.author.id == me {
        f("You: {text}", &[("text", &text)])
    } else if group {
        format!("{}: {text}", store::with(|s| s.name(&m.author.id, None)))
    } else {
        text
    }
}

fn badge(n: i64) -> gtk::Label {
    gtk::Label::builder().label(if n > 99 { "99+".to_string() } else { n.to_string() }).css_classes(["mention-badge"]).valign(gtk::Align::Center).build()
}

/// One row of the list: picture, name, last message, time and marks.
pub fn channel_row(win: &Window, c: &Channel) -> gtk::Widget {
    let (title, unread, mentions, muted, preview, pinned) = store::with(|s| (s.channel_title(c), s.unread(&c.id), s.mentions(&c.id), s.channel_muted(&c.id), s.previews.get(&c.id).cloned(), s.pinned_dms.contains(&c.id)));
    let row = hbox(12);
    row.add_css_class("chat-row");
    let pic: gtk::Widget = match c.kind {
        kind::DM => {
            let uid = c.recipients.first().map(|u| u.id.clone()).unwrap_or_default();
            with_status(&crate::ui::images::user_avatar(&uid, None, 48), &uid).upcast()
        }
        _ => {
            let a = adw::Avatar::new(48, Some(&title), true);
            if let (Some(icon), Some(api)) = (c.icon.clone(), session::api()) {
                let weak = a.downgrade();
                crate::ui::images::load(&format!("{}/channel-icons/{}/{icon}.png?size=128", api.instance.media, c.id), move |t| {
                    if let (Some(a), Some(t)) = (weak.upgrade(), t) {
                        a.set_custom_image(Some(&t));
                    }
                });
            }
            a.upcast()
        }
    };
    row.append(&pic);
    let mid = vbox(2);
    mid.set_hexpand(true);
    mid.set_valign(gtk::Align::Center);
    let top = hbox(6);
    let name = gtk::Label::builder().label(&title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).hexpand(true).css_classes([if unread { "chat-name-unread" } else { "chat-name" }]).build();
    top.append(&name);
    if pinned {
        top.append(&icon("view-pin-symbolic", 12, &["dim-label"]));
    }
    if muted {
        top.append(&icon("notifications-disabled-symbolic", 12, &["dim-label"]));
    }
    let when = preview.as_ref().map(|m| m.ms() / 1000).or_else(|| c.last_message_id.as_deref().map(|id| crate::api::snowflake_ms(id) / 1000));
    if let Some(ts) = when {
        top.append(&gtk::Label::builder().label(crate::ui::util::short(ts)).css_classes(["chat-time"]).build());
    }
    mid.append(&top);
    let bottom = hbox(6);
    let typing = store::with(|s| s.typing_in(&c.id));
    let sub = if !typing.is_empty() {
        t("typing…").to_string()
    } else {
        preview.as_ref().map(|m| preview_text(m, c.kind == kind::GROUP_DM)).unwrap_or_else(|| if c.kind == kind::GROUP_DM { plural(c.recipients.len() as i64 + 1, "{n} member", "{n} members", &[]) } else { String::new() })
    };
    bottom.append(&gtk::Label::builder().label(&sub).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).hexpand(true).css_classes([if unread { "chat-preview-unread" } else { "chat-preview" }]).build());
    if mentions > 0 {
        bottom.append(&badge(mentions));
    } else if unread && !muted {
        bottom.append(&gtk::Box::builder().css_classes(["unread-dot"]).valign(gtk::Align::Center).build());
    }
    mid.append(&bottom);
    row.append(&mid);
    let b = gtk::Button::builder().child(&row).css_classes(["flat", "row-button"]).build();
    let (w, id) = (win.clone(), c.id.clone());
    b.connect_clicked(move |_| crate::ui::chat::open(&w, &id, false));
    // Long press or right click: the chat's menu.
    let (w, c2) = (win.clone(), c.clone());
    let gesture = gtk::GestureLongPress::new();
    let b2 = b.clone();
    gesture.connect_pressed(move |g, _, _| {
        crate::haptic::haptic(crate::app_id(), crate::haptic::FIRM);
        g.set_state(gtk::EventSequenceState::Claimed);
        chat_menu(&w, &b2, &c2);
    });
    b.add_controller(gesture);
    let (w, c3, b3) = (win.clone(), c.clone(), b.clone());
    let click = gtk::GestureClick::builder().button(3).build();
    click.connect_pressed(move |_, _, _, _| chat_menu(&w, &b3, &c3));
    b.add_controller(click);
    b.upcast()
}

/// Mark read, mute, pin, close or leave.
fn chat_menu(win: &Window, anchor: &gtk::Button, c: &Channel) {
    let (unread, muted, pinned) = store::with(|s| (s.unread(&c.id) || s.mentions(&c.id) > 0, s.channel_muted(&c.id), s.pinned_dms.contains(&c.id)));
    let mut items: Vec<(String, &'static str, bool, Box<dyn Fn()>)> = vec![];
    let id = c.id.clone();
    if unread {
        let id = id.clone();
        items.push((t("Mark as read").into(), "object-select-symbolic", false, Box::new(move || {
            if let Some(s) = session::current() {
                s.ack(&id);
            }
        })));
    }
    {
        let w = win.clone();
        let id = id.clone();
        items.push((if muted { t("Unmute") } else { t("Mute") }.into(), "notifications-disabled-symbolic", false, Box::new(move || crate::ui::notif::set_channel_mute(&w, None, &id, !muted))));
    }
    {
        let (w, id) = (win.clone(), id.clone());
        items.push((if pinned { t("Unpin") } else { t("Pin to the top") }.into(), "view-pin-symbolic", false, Box::new(move || {
            let (w, id) = (w.clone(), id.clone());
            crate::rt::spawn_local(async move {
                let path = format!("/users/@me/channels/{id}/pin");
                let r = session::call(move |a| async move { if pinned { a.delete(&path).await } else { a.put(&path, None).await } }).await;
                if let Err(e) = r {
                    w.toast(&e.text());
                }
            });
        })));
    }
    {
        let (w, c2) = (win.clone(), c.clone());
        let group = c.kind == kind::GROUP_DM;
        items.push((if group { t("Leave group") } else { t("Close conversation") }.into(), if group { "system-log-out-symbolic" } else { "window-close-symbolic" }, true, Box::new(move || {
            let (w2, id) = (w.clone(), c2.id.clone());
            let go = move || {
                let (w, id) = (w2.clone(), id.clone());
                crate::rt::spawn_local(async move {
                    let path = format!("/channels/{id}");
                    if let Err(e) = session::call(move |a| async move { a.delete(&path).await }).await {
                        w.toast(&e.text());
                    }
                });
            };
            if group {
                confirm(w.widget(), t("Leave this group?"), t("You won't get its messages any more unless someone adds you again."), t("Leave"), true, go);
            } else {
                go();
            }
        })));
    }
    menu(anchor, items);
}

thread_local! {
    static MENU: RefCell<glib::WeakRef<gtk::Popover>> = RefCell::new(glib::WeakRef::new());
    static AFTER_MENU: RefCell<Vec<std::rc::Weak<dyn Fn()>>> = const { RefCell::new(vec![]) };
    static PRESSED: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    static ASKS_AGAIN: Cell<bool> = const { Cell::new(false) };
}

/// Sees when a finger or a mouse button goes down on the window and up again, and takes nothing.
pub fn watch_press(win: &impl IsA<gtk::Widget>) {
    use gtk::gdk::EventType::*;
    let c = gtk::EventControllerLegacy::new();
    c.set_propagation_phase(gtk::PropagationPhase::Capture);
    c.connect_event(|_, e| {
        match e.event_type() {
            ButtonPress | TouchBegin => PRESSED.set(Some(std::time::Instant::now())),
            ButtonRelease | TouchEnd | TouchCancel => {
                PRESSED.set(None);
                draw_waiting();
            }
            _ => {}
        }
        glib::Propagation::Proceed
    });
    win.add_controller(c);
}

/// What waited for the menu or the finger, once the click itself is dealt with. That takes a moment: a switch slides over
/// first and only then says that it was tapped, and one that is gone by then says nothing. 300 ms are enough for that.
fn draw_waiting() {
    glib::timeout_add_local_once(std::time::Duration::from_millis(300), || {
        for draw in AFTER_MENU.with(|l| l.take()) {
            if let Some(draw) = draw.upgrade() {
                after_menu(&draw);
            }
        }
    });
}

/// Runs `draw`, which makes a list's rows anew: now, or as soon as the open menu is gone and no finger is down.
/// (The menu would go with its row, and so would the button under the finger: that tap did nothing.)
pub fn after_menu(draw: &Rc<dyn Fn()>) {
    // (Asked of the menu itself: nothing that could stay set when it goes with its page or under the lock.)
    // (A finger that never went up, as far as the window saw, doesn't hold the page for longer than 15 s.)
    let pressed = PRESSED.get().is_some_and(|t| t.elapsed().as_secs() < 15);
    if !pressed && !MENU.with(|m| m.borrow().upgrade()).is_some_and(|p| p.is_visible() && p.is_mapped()) {
        return draw();
    }
    // (Its end missed, and nothing else to ask again: once more when the 15 s are over.)
    if pressed && !ASKS_AGAIN.replace(true) {
        glib::timeout_add_local_once(std::time::Duration::from_secs(15), || {
            ASKS_AGAIN.set(false);
            draw_waiting();
        });
    }
    let draw = Rc::downgrade(draw);
    AFTER_MENU.with(|l| {
        let mut l = l.borrow_mut();
        if !l.iter().any(|d| d.ptr_eq(&draw)) {
            l.push(draw);
        }
    });
}

/// Says that `pop` is the menu to wait for (after_menu).
pub fn note_menu(pop: &gtk::Popover) {
    pop.connect_map(|p| MENU.with(|m| m.borrow().set(Some(p))));
    // (The finger that held the menu open went up on the menu: the window never heard of it.)
    pop.connect_unmap(|_| {
        PRESSED.set(None);
        draw_waiting();
    });
}

/// A popover menu of (label, icon, danger, action).
pub fn menu(anchor: &impl IsA<gtk::Widget>, items: Vec<(String, &'static str, bool, Box<dyn Fn()>)>) {
    let pop = gtk::Popover::builder().has_arrow(false).css_classes(["ctrl-menu"]).build();
    note_menu(&pop);
    let col = vbox(0);
    for (text, icon_name, danger, action) in items {
        let content = hbox(12);
        content.append(&gtk::Image::from_icon_name(icon_name));
        let name = gtk::Label::builder().label(&text).xalign(0.0).hexpand(true).build();
        crate::ui::widgets::menu_text(&name);
        content.append(&name);
        let b = gtk::Button::builder().child(&content).css_classes(["flat", "menu-entry"]).build();
        if danger {
            b.add_css_class("danger");
        }
        let p = pop.clone();
        b.connect_clicked(move |_| {
            p.popdown();
            action();
        });
        col.append(&b);
    }
    crate::ui::menus::fill(&pop, &col);
    pop.set_parent(anchor);
    pop.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    pop.popup();
}

fn friends_row(win: &Window) -> gtk::Widget {
    let incoming = store::with(|s| s.relationships.values().filter(|r| r.kind == 3).count());
    let online = store::with(|s| s.relationships.values().filter(|r| r.kind == 1 && s.status_of(&r.id) != "offline").count());
    let sub = if incoming > 0 { plural(incoming as i64, "{n} friend request", "{n} friend requests", &[]) } else { plural(online as i64, "{n} friend online", "{n} friends online", &[]) };
    let g = group(None, None);
    let w = win.clone();
    let r = nav_row(t("Friends"), Some(&sub), Some("fluxctrl-friends-symbolic"), move || w.push(&crate::ui::friends::page(&w)));
    if incoming > 0 {
        r.add_suffix(&badge(incoming as i64));
    }
    g.add(&r);
    g.upcast()
}

fn fill(win: &Window, col: &gtk::Box) {
    clear(col);
    if !store::with(|s| s.ready) {
        col.append(&not_ready());
        return;
    }
    col.append(&friends_row(win));
    let list = store::with(|s| s.private_sorted());
    let list: Vec<Channel> = list.into_iter().filter(|c| c.kind != kind::NOTES).collect();
    if list.is_empty() {
        let w = win.clone();
        col.append(&message_view("fluxctrl-chat-symbolic", t("No conversations yet"), Some(t("Start one with a friend, or with someone from a community.")), Some((t("New message"), Box::new(move || crate::ui::friends::new_message(&w))))));
        return;
    }
    let lb = vbox(0);
    lb.add_css_class("chat-list");
    lb.set_margin_top(8);
    for c in &list {
        lb.append(&channel_row(win, c));
    }
    col.append(&lb);
}

thread_local! {
    static PRELOADED: Cell<bool> = const { Cell::new(false) };
}

/// What stands on a tab until the first list from the server is there: a spinner, or that the server can't be reached.
pub fn not_ready() -> gtk::Widget {
    if crate::ui::home::offline() {
        let v = message_view("network-offline-symbolic", t("Can't reach the server. Check your connection."), None, Some((t("Try again"), Box::new(|| {
            if let Some(gw) = crate::session::current().and_then(|s| s.gateway()) {
                gw.reconnect();
            }
        }))));
        v.set_margin_top(48);
        return v.upcast();
    }
    adw::Spinner::builder().halign(gtk::Align::Center).margin_top(48).width_request(32).height_request(32).build().upcast()
}

/// The latest message of each conversation, once per connection.
fn preload() {
    let ids: Vec<String> = store::with(|s| s.private_sorted().iter().take(100).map(|c| c.id.clone()).collect());
    if ids.is_empty() {
        return;
    }
    crate::rt::spawn_local(async move {
        let r = session::call(move |a| async move { a.post("/users/@me/preload-messages", &json!({"channels": ids})).await }).await;
        let Ok(Value::Object(map)) = r else { return };
        store::with_mut(|s| {
            for (cid, m) in map {
                if let Ok(m) = serde_json::from_value::<Message>(m) {
                    if !m.id.is_empty() {
                        s.previews.insert(cid, m);
                    }
                }
            }
        });
        events::emit(&events::Event::Channels(String::new()));
    });
}

/// Draws the list again once nobody has typed for the time "typing…" stays.
fn typing_ends(draw: Rc<impl Fn() + 'static>, ends: Rc<Cell<Option<std::time::Instant>>>) {
    let left = ends.get().map(|e| e.saturating_duration_since(std::time::Instant::now())).unwrap_or_default();
    glib::timeout_add_local_once(left, move || {
        draw();
        if ends.get().is_some_and(|e| e > std::time::Instant::now()) {
            typing_ends(draw, ends);
        } else {
            ends.set(None);
        }
    });
}

pub fn view(win: &Window) -> gtk::Widget {
    let col = column();
    col.set_spacing(4);
    let w = win.clone();
    let new = gtk::Button::builder().icon_name("document-edit-symbolic").css_classes(["square-button", "small"]).tooltip_text(t("New message")).valign(gtk::Align::Center).build();
    new.connect_clicked(move |_| crate::ui::friends::new_message(&w));
    let root = crate::ui::home::tab(win, t("Chats"), &col, &[new.upcast()]);
    fill(win, &col);
    let pending = Rc::new(Cell::new(false));
    let refresh = {
        let (w, c, pending) = (win.clone(), col.clone(), pending.clone());
        let draw: Rc<dyn Fn()> = Rc::new(move || fill(&w, &c));
        move || {
            // Many events in a row redraw once.
            if pending.replace(true) {
                return;
            }
            let (draw, pending) = (draw.clone(), pending.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
                pending.set(false);
                after_menu(&draw);
            });
        }
    };
    let r = Rc::new(refresh);
    for k in [Kind::Unread, Kind::Channels, Kind::Relationships, Kind::Typing, Kind::Me] {
        let r = r.clone();
        events::on(k, &col, move |_| r());
    }
    // A friend came online or left: the number at the top (at most once a second).
    let (r2, waiting) = (r.clone(), Rc::new(Cell::new(false)));
    events::on(Kind::Presence, &col, move |e| {
        if let events::Event::Presence(id) = e {
            if store::with(|s| s.relationships.get(id).is_some_and(|r| r.kind == 1)) && !waiting.replace(true) {
                let (r2, waiting) = (r2.clone(), waiting.clone());
                glib::timeout_add_local_once(std::time::Duration::from_secs(1), move || {
                    waiting.set(false);
                    r2();
                });
            }
        }
    });
    // "typing…" ends by itself: one timer, moved on by whoever types later.
    let (r2, ends) = (r.clone(), Rc::new(Cell::new(None::<std::time::Instant>)));
    events::on(Kind::Typing, &col, move |_| {
        let running = ends.replace(Some(std::time::Instant::now() + std::time::Duration::from_millis(10_500))).is_some();
        if !running {
            typing_ends(r2.clone(), ends.clone());
        }
    });
    // Nothing from the server yet and it can't be reached: said on the page (and not taken away by the next try).
    let r2 = r.clone();
    events::on(Kind::Connection, &col, move |_| {
        if !store::with(|s| s.ready) && crate::ui::home::offline() {
            r2();
        }
    });
    let r2 = r.clone();
    events::on(Kind::Session, &col, move |_| {
        PRELOADED.with(|p| p.set(false));
        r2();
    });
    // After Ready: the previews.
    events::on(Kind::Unread, &col, move |_| {
        if store::with(|s| s.ready) && !PRELOADED.with(|p| p.replace(true)) {
            preload();
        }
    });
    root.upcast()
}
