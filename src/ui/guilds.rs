// SPDX-License-Identifier: GPL-3.0-only
//! Communities: your guilds with unread marks and mention counts, each one's channels by category
//! (text, announcements, voice with who's in it, forums, links, the threads you joined), and joining
//! a community from an invite.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use serde_json::json;

use crate::api::types::{Channel, kind};
use crate::events::{self, Kind};
use crate::i18n::{f, plural, t};
use crate::session;
use crate::store;
use crate::ui::chats::menu;
use crate::ui::widgets::*;
use crate::ui::window::Window;

fn badge(n: i64) -> gtk::Label {
    gtk::Label::builder().label(if n > 99 { "99+".to_string() } else { n.to_string() }).css_classes(["mention-badge"]).valign(gtk::Align::Center).build()
}

fn guild_row(win: &Window, gid: &str) -> gtk::Widget {
    let (name, unread, mentions, muted, members) = store::with(|s| {
        let g = s.guilds.get(gid);
        let (u, m) = s.guild_unread(gid);
        (g.map(|g| g.props.name.clone()).unwrap_or_default(), u, m, s.guild_muted(Some(gid)), g.map(|g| g.member_count).unwrap_or(0))
    });
    let row = hbox(14);
    row.add_css_class("chat-row");
    row.append(&crate::ui::images::guild_icon(gid, 48));
    let mid = vbox(2);
    mid.set_hexpand(true);
    mid.set_valign(gtk::Align::Center);
    mid.append(&gtk::Label::builder().label(&name).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes([if unread { "chat-name-unread" } else { "chat-name" }]).build());
    mid.append(&gtk::Label::builder().label(plural(members, "{n} member", "{n} members", &[])).xalign(0.0).css_classes(["chat-preview"]).build());
    row.append(&mid);
    if muted {
        row.append(&icon("notifications-disabled-symbolic", 14, &["dim-label"]));
    }
    if mentions > 0 {
        row.append(&badge(mentions));
    } else if unread {
        row.append(&gtk::Box::builder().css_classes(["unread-dot"]).valign(gtk::Align::Center).build());
    }
    let b = gtk::Button::builder().child(&row).css_classes(["flat", "row-button"]).build();
    let (w, id) = (win.clone(), gid.to_string());
    b.connect_clicked(move |_| w.push(&guild_page(&w, &id)));
    let (w, id, b2) = (win.clone(), gid.to_string(), b.clone());
    let lp = gtk::GestureLongPress::new();
    lp.connect_pressed(move |g, _, _| {
        crate::haptic::haptic(crate::app_id(), crate::haptic::FIRM);
        g.set_state(gtk::EventSequenceState::Claimed);
        guild_menu(&w, &b2, &id);
    });
    b.add_controller(lp);
    b.upcast()
}

fn fill(win: &Window, col: &gtk::Box) {
    clear(col);
    if !store::with(|s| s.ready) {
        col.append(&crate::ui::chats::not_ready());
        return;
    }
    let ids = store::with(|s| s.ordered_guilds().into_iter().filter(|g| s.guilds.get(g).is_some_and(|x| !x.unavailable)).collect::<Vec<_>>());
    if ids.is_empty() {
        let w = win.clone();
        col.append(&message_view("fluxctrl-groups-symbolic", t("No communities yet"), Some(t("Join one with an invite link from a friend or a website.")), Some((t("Join with an invite"), Box::new(move || join_dialog(&w))))));
        return;
    }
    let lb = vbox(0);
    lb.add_css_class("chat-list");
    for g in ids {
        lb.append(&guild_row(win, &g));
    }
    col.append(&lb);
}

pub fn view(win: &Window) -> gtk::Widget {
    let col = column();
    let w = win.clone();
    let join = gtk::Button::builder().icon_name("list-add-symbolic").css_classes(["square-button", "small"]).tooltip_text(t("Join a community")).valign(gtk::Align::Center).build();
    join.connect_clicked(move |_| join_dialog(&w));
    let root = crate::ui::home::tab(win, t("Communities"), &col, &[join.upcast()]);
    fill(win, &col);
    let pending = Rc::new(std::cell::Cell::new(false));
    let (w, c) = (win.clone(), col.clone());
    let draw: Rc<dyn Fn()> = Rc::new(move || fill(&w, &c));
    for k in [Kind::Guilds, Kind::Unread, Kind::Session, Kind::Connection] {
        let (draw, p) = (draw.clone(), pending.clone());
        events::on(k, &col, move |_| {
            // (The connection counts only while nothing came from the server yet.)
            if k == Kind::Connection && (store::with(|s| s.ready) || !crate::ui::home::offline()) {
                return;
            }
            if p.replace(true) {
                return;
            }
            let (draw, p) = (draw.clone(), p.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
                p.set(false);
                crate::ui::chats::after_menu(&draw);
            });
        });
    }
    root.upcast()
}

// ------------------------------------------------------------------ one guild

pub fn channel_icon(c: &Channel) -> &'static str {
    match c.kind {
        kind::VOICE => "fluxctrl-voice-symbolic",
        kind::ANNOUNCEMENT => "fluxctrl-megaphone-symbolic",
        kind::FORUM | kind::MEDIA => "fluxctrl-forum-symbolic",
        kind::LINK => "fluxctrl-link-symbolic",
        kind::PUBLIC_THREAD | kind::PRIVATE_THREAD | kind::ANNOUNCEMENT_THREAD => "fluxctrl-thread-symbolic",
        _ => "fluxctrl-hash-symbolic",
    }
}

/// Opens a channel the way its type wants.
pub fn open_channel(win: &Window, c: &Channel) {
    match c.kind {
        kind::FORUM | kind::MEDIA => win.push(&crate::ui::threads::forum_page(win, &c.id)),
        kind::LINK => {
            if let Some(u) = c.url.as_deref().filter(|u| u.starts_with("https://") || u.starts_with("http://")) {
                open_uri(win.widget(), u);
            }
        }
        _ => crate::ui::chat::open(win, &c.id, false),
    }
}

fn channel_row(win: &Window, c: &Channel, indent: bool) -> gtk::Widget {
    let (unread, mentions, muted) = store::with(|s| (s.unread(&c.id), s.mentions(&c.id), s.channel_muted(&c.id)));
    let row = hbox(10);
    row.add_css_class("channel-row");
    if indent {
        row.set_margin_start(22);
    }
    let i = icon(channel_icon(c), 16, &[]);
    row.append(&i);
    let name = gtk::Label::builder().label(c.name.clone().unwrap_or_default()).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).hexpand(true).build();
    if unread && !muted {
        name.add_css_class("channel-unread");
    } else {
        name.add_css_class("channel-read");
        i.add_css_class("dim-label");
    }
    row.append(&name);
    if muted {
        row.append(&icon("notifications-disabled-symbolic", 12, &["dim-label"]));
    }
    if mentions > 0 {
        row.append(&badge(mentions));
    }
    let b = gtk::Button::builder().child(&row).css_classes(["flat", "row-button", "channel-button"]).build();
    let (w, c2) = (win.clone(), c.clone());
    b.connect_clicked(move |_| open_channel(&w, &c2));
    let (w, c3, b2) = (win.clone(), c.clone(), b.clone());
    let lp = gtk::GestureLongPress::new();
    lp.connect_pressed(move |g, _, _| {
        crate::haptic::haptic(crate::app_id(), crate::haptic::FIRM);
        g.set_state(gtk::EventSequenceState::Claimed);
        channel_menu(&w, &b2, &c3);
    });
    b.add_controller(lp);
    let wrap = vbox(0);
    wrap.append(&b);
    // Who's in a voice channel.
    if c.kind == kind::VOICE {
        let people: Vec<String> = store::with(|s| s.voice.get(&c.id).map(|v| v.iter().filter_map(|x| x.user_id.clone()).collect()).unwrap_or_default());
        let mut seen = HashSet::new();
        for uid in people.into_iter().filter(|u| seen.insert(u.clone())) {
            let r = hbox(8);
            r.set_margin_start(if indent { 52 } else { 30 });
            r.set_margin_top(2);
            r.set_margin_bottom(2);
            r.append(&crate::ui::images::user_avatar(&uid, c.guild_id.as_deref(), 22));
            r.append(&gtk::Label::builder().label(store::with(|s| s.name(&uid, c.guild_id.as_deref()))).xalign(0.0).css_classes(["caption"]).ellipsize(gtk::pango::EllipsizeMode::End).build());
            wrap.append(&r);
        }
    }
    wrap.upcast()
}

fn channel_menu(win: &Window, anchor: &gtk::Button, c: &Channel) {
    let muted = store::with(|s| s.channel_muted(&c.id));
    let gid = c.guild_id.clone();
    let mut items: Vec<(String, &'static str, bool, Box<dyn Fn()>)> = vec![];
    let id = c.id.clone();
    items.push((t("Mark as read").into(), "object-select-symbolic", false, Box::new(move || {
        if let Some(s) = session::current() {
            s.ack(&id);
        }
    })));
    let (w, id, g) = (win.clone(), c.id.clone(), gid.clone());
    items.push((if muted { t("Unmute") } else { t("Mute") }.into(), "notifications-disabled-symbolic", false, Box::new(move || crate::ui::notif::set_channel_mute(&w, g.as_deref(), &id, !muted))));
    let (w, c2) = (win.clone(), c.clone());
    items.push((t("Notification settings").into(), "preferences-system-notifications-symbolic", false, Box::new(move || crate::ui::notif::channel_sheet(&w, &c2))));
    let (w, id) = (win.clone(), c.id.clone());
    items.push((t("Invite people").into(), "contact-new-symbolic", false, Box::new(move || create_invite(&w, &id))));
    menu(anchor, items);
}

fn guild_menu(win: &Window, anchor: &impl IsA<gtk::Widget>, gid: &str) {
    let mut items: Vec<(String, &'static str, bool, Box<dyn Fn()>)> = vec![];
    let id = gid.to_string();
    items.push((t("Mark all as read").into(), "object-select-symbolic", false, Box::new(move || mark_guild_read(&id))));
    let (w, id) = (win.clone(), gid.to_string());
    items.push((t("Notification settings").into(), "preferences-system-notifications-symbolic", false, Box::new(move || crate::ui::notif::guild_sheet(&w, &id))));
    let (w, id) = (win.clone(), gid.to_string());
    items.push((t("Invite people").into(), "contact-new-symbolic", false, Box::new(move || {
        let ch = store::with(|s| s.guild_layout(&id).into_iter().flat_map(|(_, v)| v).find(|c| c.kind == kind::TEXT).map(|c| c.id));
        if let Some(c) = ch {
            create_invite(&w, &c);
        }
    })));
    let (w, id) = (win.clone(), gid.to_string());
    items.push((t("Members").into(), "system-users-symbolic", false, Box::new(move || w.push(&crate::ui::members::guild_page(&w, &id, None)))));
    let owner = store::with(|s| s.guilds.get(gid).and_then(|g| g.props.owner_id.clone()) == Some(s.me.id.clone()));
    if !owner {
        let (w, id) = (win.clone(), gid.to_string());
        items.push((t("Leave community").into(), "system-log-out-symbolic", true, Box::new(move || leave(&w, &id))));
    }
    menu(anchor, items);
}

fn mark_guild_read(gid: &str) {
    let list: Vec<serde_json::Value> = store::with(|s| {
        s.guilds.get(gid).map(|g| g.channels.iter().filter(|c| s.unread(c) || s.mentions(c) > 0).filter_map(|c| s.channels.get(c)).filter_map(|c| c.last_message_id.clone().map(|m| json!({"channel_id": c.id, "message_id": m}))).collect()).unwrap_or_default()
    });
    if list.is_empty() {
        return;
    }
    store::with_mut(|s| {
        for e in &list {
            let cid = e["channel_id"].as_str().unwrap_or_default().to_string();
            let r = s.read.entry(cid.clone()).or_insert_with(|| crate::api::types::ReadState { id: cid, ..Default::default() });
            r.last_message_id = e["message_id"].as_str().map(str::to_string);
            r.mention_count = 0;
        }
    });
    events::emit(&events::Event::Unread);
    crate::rt::spawn_local(async move {
        let _ = session::call(move |a| async move { a.post("/read-states/ack-bulk", &json!({"read_states": list})).await }).await;
    });
}

fn leave(win: &Window, gid: &str) {
    let name = store::with(|s| s.guild_name(gid));
    let (w, id) = (win.clone(), gid.to_string());
    confirm(win.widget(), &f("Leave {name}?", &[("name", &name)]), t("You can only come back with a new invite."), t("Leave"), true, move || {
        let (w, id) = (w.clone(), id.clone());
        crate::rt::spawn_local(async move {
            let path = format!("/users/@me/guilds/{id}");
            match session::call(move |a| async move { a.delete(&path).await }).await {
                Ok(_) => {
                    if let Some(h) = w.nav().find_page("home") {
                        w.nav().pop_to_page(&h);
                    }
                }
                Err(e) => w.toast(&e.text()),
            }
        });
    });
}

fn create_invite(win: &Window, channel_id: &str) {
    let (w, id) = (win.clone(), channel_id.to_string());
    crate::rt::spawn_local(async move {
        let path = format!("/channels/{id}/invites");
        match session::call(move |a| async move { a.post(&path, &json!({"max_age": 604800})).await }).await {
            Ok(v) => {
                let code = v["code"].as_str().unwrap_or_default();
                let base = session::api().map(|a| a.instance.invite.clone()).unwrap_or_default();
                let link = format!("{base}/{code}");
                w.widget().clipboard().set_text(&link);
                w.toast(&f("Invite link copied: {link}", &[("link", &link)]));
            }
            Err(e) => w.toast(&e.text()),
        }
    });
}

pub fn guild_page(win: &Window, gid: &str) -> adw::NavigationPage {
    let (name, count, online) = store::with(|s| s.guilds.get(gid).map(|g| (g.props.name.clone(), g.member_count, g.online_count)).unwrap_or_default());
    let bar = BackBar::new(&name, Some(&f("{n} members · {o} online", &[("n", &count), ("o", &online)])), None);
    let more = gtk::Button::builder().icon_name("view-more-symbolic").css_classes(["square-button", "small"]).tooltip_text(t("More")).valign(gtk::Align::Center).build();
    let (w, id, m2) = (win.clone(), gid.to_string(), more.clone());
    more.connect_clicked(move |_| guild_menu(&w, &m2, &id));
    bar.hb.pack_end(&more);
    let search = gtk::Button::builder().icon_name("system-search-symbolic").css_classes(["square-button", "small"]).tooltip_text(t("Search")).valign(gtk::Align::Center).build();
    let (w, id) = (win.clone(), gid.to_string());
    search.connect_clicked(move |_| w.push(&crate::ui::search::page(&w, Some(id.clone()), None)));
    bar.hb.pack_end(&search);
    let col = column();
    col.set_spacing(2);
    let collapsed: Rc<RefCell<HashSet<String>>> = Rc::new(RefCell::new(store::with(|s| s.guild_layout(gid).iter().filter_map(|(c, _)| c.as_ref()).filter(|c| s.category_collapsed(gid, &c.id)).map(|c| c.id.clone()).collect())));
    let fill = {
        let (w, id, col, collapsed) = (win.clone(), gid.to_string(), col.clone(), collapsed.clone());
        Rc::new(move || {
            clear(&col);
            let layout = store::with(|s| s.guild_layout(&id));
            if layout.iter().all(|(_, v)| v.is_empty()) {
                col.append(&message_view("fluxctrl-hash-symbolic", t("No channels you can see"), None, None));
            }
            for (cat, chans) in layout {
                if let Some(cat) = &cat {
                    let open = !collapsed.borrow().contains(&cat.id);
                    let head = hbox(6);
                    head.append(&icon(if open { "go-down-symbolic" } else { "go-next-symbolic" }, 12, &["dim-label"]));
                    let name = ctrl_label(cat.name.as_deref().unwrap_or_default());
                    name.set_wrap_mode(gtk::pango::WrapMode::WordChar);
                    name.set_lines(2);
                    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    name.set_tooltip_text(cat.name.as_deref());
                    head.append(&name);
                    let hb = gtk::Button::builder().child(&head).css_classes(["flat", "category-button"]).build();
                    let (c2, cid, gid2) = (collapsed.clone(), cat.id.clone(), id.clone());
                    hb.connect_clicked(move |_| {
                        {
                            let mut set = c2.borrow_mut();
                            if !set.remove(&cid) {
                                set.insert(cid.clone());
                            }
                        }
                        events::emit(&events::Event::Channels(gid2.clone()));
                    });
                    col.append(&hb);
                    if !open {
                        // Collapsed: only channels with something new.
                        for c in chans.iter().filter(|c| store::with(|s| s.unread(&c.id) || s.mentions(&c.id) > 0)) {
                            col.append(&channel_row(&w, c, false));
                        }
                        continue;
                    }
                }
                for c in &chans {
                    col.append(&channel_row(&w, c, false));
                    // The threads you joined, under their channel.
                    for th in store::with(|s| s.threads_of(&c.id)).into_iter().filter(|t| t.member_count.is_some() || store::with(|s| s.read.contains_key(&t.id))) {
                        col.append(&channel_row(&w, &th, true));
                    }
                }
            }
        })
    };
    fill();
    let pending = Rc::new(std::cell::Cell::new(false));
    let fill: Rc<dyn Fn()> = fill;
    for k in [Kind::Channels, Kind::Unread, Kind::Voice] {
        let (f2, p) = (fill.clone(), pending.clone());
        events::on(k, &col, move |_| {
            if p.replace(true) {
                return;
            }
            let (f2, p) = (f2.clone(), p.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || {
                p.set(false);
                crate::ui::chats::after_menu(&f2);
            });
        });
    }
    let (b2, id) = (bar.clone(), gid.to_string());
    events::on(Kind::Guilds, &col, move |_| {
        let (n, c, o) = store::with(|s| s.guilds.get(&id).map(|g| (g.props.name.clone(), g.member_count, g.online_count)).unwrap_or_default());
        b2.set_title(&n);
        b2.set_subtitle(&f("{n} members · {o} online", &[("n", &c), ("o", &o)]));
    });
    // The guild's events (typing, member list) while it's open.
    if let Some(gw) = session::current().and_then(|s| s.gateway()) {
        gw.subscribe_guild(gid, None, None);
    }
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(&scrolled(&col)));
    adw::NavigationPage::builder().title(&name).child(&tv).build()
}

// ------------------------------------------------------------------ invites

/// "https://fluxer.gg/abc", "fluxer.gg/abc" or "abc" → "abc"
pub fn invite_code(s: &str) -> String {
    let s = s.trim().trim_end_matches('/');
    s.rsplit('/').next().unwrap_or(s).split('?').next().unwrap_or_default().to_string()
}

pub fn join_dialog(win: &Window) {
    let d = adw::AlertDialog::new(Some(t("Join a community")), Some(t("Paste an invite link or code.")));
    let e = gtk::Entry::builder().placeholder_text("fluxer.gg/…").activates_default(true).build();
    crate::ui::hint::fits(&e);
    d.set_extra_child(Some(&e));
    let e2 = e.clone();
    gtk::glib::idle_add_local_once(move || {
        e2.grab_focus();
    });
    d.add_responses(&[("cancel", t("Cancel")), ("ok", t("Continue"))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("ok"));
    d.set_close_response("cancel");
    let w = win.clone();
    d.connect_response(None, move |_, r| {
        if r == "ok" {
            let code = invite_code(&e.text());
            if !code.is_empty() {
                invite(&w, &code);
            }
        }
    });
    d.present(Some(win.widget()));
}

/// Shows what an invite leads to and joins.
pub fn invite(win: &Window, code: &str) {
    let (w, code) = (win.clone(), invite_code(code));
    crate::rt::spawn_local(async move {
        let path = format!("/invites/{}", crate::api::enc(&code));
        let r = session::call(move |a| async move { a.get_value(&path).await }).await;
        let v = match r {
            Ok(v) => v,
            Err(e) => {
                w.toast(&e.text());
                return;
            }
        };
        let gname = v["guild"]["name"].as_str().or(v["channel"]["name"].as_str()).unwrap_or("?").to_string();
        let members = v["member_count"].as_i64().or(v["approximate_member_count"].as_i64());
        let body = match members {
            Some(n) => plural(n, "{n} member", "{n} members", &[]),
            None => String::new(),
        };
        let w2 = w.clone();
        confirm(w.widget(), &f("Join {name}?", &[("name", &gname)]), &body, t("Join"), false, move || {
            let (w, code) = (w2.clone(), code.clone());
            crate::rt::spawn_local(async move {
                let path = format!("/invites/{}", crate::api::enc(&code));
                match session::call(move |a| async move { a.post(&path, &json!({})).await }).await {
                    Ok(v) => {
                        w.toast(t("Joined."));
                        if let Some(g) = v["guild"]["id"].as_str().or(v["guild_id"].as_str()) {
                            let g = g.to_string();
                            let w3 = w.clone();
                            glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || {
                                if store::with(|s| s.guilds.contains_key(&g)) {
                                    w3.push(&guild_page(&w3, &g));
                                }
                            });
                        }
                    }
                    Err(e) => w.toast(&e.text()),
                }
            });
        });
    });
}
