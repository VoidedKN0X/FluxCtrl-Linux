// SPDX-License-Identifier: GPL-3.0-only
//! Threads: a channel's active and archived threads, starting one (from a message or on its own),
//! joining and leaving; and forum channels, whose posts are threads with a first message.

use adw::prelude::*;
use serde_json::{Value, json};

use crate::api::types::{Channel, Message};
use crate::i18n::{f, plural, t};
use crate::session;
use crate::store;
use crate::ui::widgets::*;
use crate::ui::window::Window;

fn remember(list: &[Channel]) {
    store::with_mut(|s| {
        for c in list {
            let mut c = c.clone();
            if c.last_message_id.is_none() {
                c.last_message_id = s.channels.get(&c.id).and_then(|o| o.last_message_id.clone());
            }
            if let Some(g) = c.guild_id.as_ref().and_then(|g| s.guilds.get_mut(g)) {
                if !g.channels.contains(&c.id) {
                    g.channels.push(c.id.clone());
                }
            }
            s.channels.insert(c.id.clone(), c);
        }
    });
}

fn tag_name(t: &crate::api::types::ForumTag) -> String {
    match t.emoji_name.as_deref().filter(|e| !e.is_empty() && t.emoji_id.is_none()) {
        Some(e) => format!("{e} {}", t.name),
        None => t.name.clone(),
    }
}

fn thread_row(win: &Window, c: &Channel, first: Option<&Message>) -> gtk::Widget {
    let col = vbox(4);
    col.add_css_class("msg-card");
    let head = hbox(8);
    head.append(&icon("fluxctrl-thread-symbolic", 16, &["accent-icon"]));
    head.append(&gtk::Label::builder().label(c.name.clone().unwrap_or_default()).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["thread-name"]).build());
    if c.thread_metadata.as_ref().is_some_and(|m| m.archived) {
        head.append(&gtk::Label::builder().label(t("Archived")).css_classes(["chip", "muted"]).build());
    }
    if store::with(|s| s.unread(&c.id)) {
        head.append(&gtk::Box::builder().css_classes(["unread-dot"]).valign(gtk::Align::Center).build());
    }
    col.append(&head);
    // A post's tags.
    let tags: Vec<String> = store::with(|s| {
        let all = c.parent_id.as_deref().and_then(|p| s.channel(p)).and_then(|p| p.available_tags.clone()).unwrap_or_default();
        c.applied_tags.iter().flatten().filter_map(|id| all.iter().find(|t| t.id == *id)).map(tag_name).collect()
    });
    if !tags.is_empty() {
        let w = adw::WrapBox::builder().child_spacing(6).line_spacing(6).build();
        for n in &tags {
            w.append(&gtk::Label::builder().label(n).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["chip"]).build());
        }
        col.append(&w);
    }
    if let Some(m) = first {
        col.append(&gtk::Label::builder().label(crate::notify::summary(m)).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(3).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["chat-preview"]).build());
    }
    let mut meta = vec![];
    if let Some(n) = c.message_count {
        meta.push(plural(n, "{n} message", "{n} messages", &[]));
    }
    if let Some(o) = &c.owner_id {
        meta.push(f("by {name}", &[("name", &store::with(|s| s.name(o, c.guild_id.as_deref())))]));
    }
    if let Some(l) = c.last_message_id.as_deref() {
        meta.push(crate::ui::util::short(crate::api::snowflake_ms(l) / 1000));
    }
    col.append(&gtk::Label::builder().label(meta.join(" · ")).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(3).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["msg-time"]).build());
    let b = gtk::Button::builder().child(&col).css_classes(["flat", "card-button"]).build();
    let (w, id) = (win.clone(), c.id.clone());
    b.connect_clicked(move |_| crate::ui::chat::open(&w, &id, false));
    let (w, c2, b2) = (win.clone(), c.clone(), b.clone());
    let lp = gtk::GestureLongPress::new();
    lp.connect_pressed(move |g, _, _| {
        crate::haptic::haptic(crate::app_id(), crate::haptic::FIRM);
        g.set_state(gtk::EventSequenceState::Claimed);
        let joined = c2.member_count.is_some() && store::with(|s| s.read.contains_key(&c2.id));
        let mut items: Vec<(String, &'static str, bool, Box<dyn Fn()>)> = vec![];
        let (w2, id) = (w.clone(), c2.id.clone());
        items.push((if joined { t("Leave thread") } else { t("Join thread") }.into(), "fluxctrl-thread-symbolic", false, Box::new(move || {
            let (w2, id) = (w2.clone(), id.clone());
            crate::rt::spawn_local(async move {
                let path = format!("/channels/{id}/thread-members/@me");
                let r = session::call(move |a| async move { if joined { a.delete(&path).await } else { a.put(&path, None).await } }).await;
                w2.toast(&match r {
                    Ok(_) => if joined { t("Left the thread") } else { t("Joined the thread") }.to_string(),
                    Err(e) => e.text(),
                });
            });
        })));
        crate::ui::chats::menu(&b2, items);
    });
    b.add_controller(lp);
    b.upcast()
}

async fn search(channel_id: String, archived: bool) -> Result<(Vec<Channel>, Vec<Message>), crate::api::ApiError> {
    let v: Value = session::get(format!("/channels/{channel_id}/threads/search?archived={archived}&limit=25")).await?;
    let threads: Vec<Channel> = serde_json::from_value(v["threads"].clone()).unwrap_or_default();
    let firsts: Vec<Message> = serde_json::from_value(v["first_messages"].clone()).unwrap_or_default();
    Ok((threads, firsts))
}

fn fill_list(win: &Window, col: &gtk::Box, channel_id: &str, forum: bool) {
    clear(col);
    col.append(&adw::Spinner::builder().halign(gtk::Align::Center).margin_top(32).width_request(28).height_request(28).build());
    let (w, c, id) = (win.clone(), col.clone(), channel_id.to_string());
    crate::rt::spawn_local(async move {
        let active = search(id.clone(), false).await;
        let archived = search(id.clone(), true).await;
        clear(&c);
        let (mut threads, mut firsts) = match active {
            Ok(x) => x,
            Err(e) => {
                c.append(&message_view("dialog-error-symbolic", t("Couldn't load the threads"), Some(&e.text()), None));
                return;
            }
        };
        let (old, old_firsts) = archived.unwrap_or_default();
        remember(&threads);
        remember(&old);
        firsts.extend(old_firsts);
        if threads.is_empty() && old.is_empty() {
            c.append(&message_view("fluxctrl-thread-symbolic", if forum { t("No posts yet") } else { t("No threads yet") }, Some(if forum { t("Start the first post.") } else { t("Start one from a message's menu or with the + button.") }), None));
            return;
        }
        threads.sort_by_key(|t| std::cmp::Reverse(crate::api::sf(t.last_message_id.as_deref().unwrap_or(&t.id))));
        if !threads.is_empty() {
            c.append(&ctrl_label(if forum { t("Posts") } else { t("Active") }));
        }
        for th in &threads {
            let first = firsts.iter().find(|m| m.channel_id == th.id);
            c.append(&thread_row(&w, th, first));
        }
        if !old.is_empty() {
            c.append(&ctrl_label(t("Archived")));
            for th in &old {
                let first = firsts.iter().find(|m| m.channel_id == th.id);
                c.append(&thread_row(&w, th, first));
            }
        }
    });
}

fn shell(win: &Window, title: &str, sub: &str, col: &gtk::Box, on_new: impl Fn() + 'static) -> adw::NavigationPage {
    let bar = BackBar::new(title, Some(sub), None);
    let add = gtk::Button::builder().icon_name("list-add-symbolic").css_classes(["square-button", "small"]).tooltip_text(t("New")).valign(gtk::Align::Center).build();
    add.connect_clicked(move |_| on_new());
    bar.hb.pack_end(&add);
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(&scrolled(col)));
    let _ = win;
    adw::NavigationPage::builder().title(title).child(&tv).build()
}

pub fn list_page(win: &Window, channel_id: &str) -> adw::NavigationPage {
    let col = column();
    fill_list(win, &col, channel_id, false);
    let (w, id) = (win.clone(), channel_id.to_string());
    shell(win, t("Threads"), &crate::ui::msglist::place(channel_id), &col, move || new_thread(&w, &id, None))
}

pub fn forum_page(win: &Window, channel_id: &str) -> adw::NavigationPage {
    let col = column();
    let topic = store::with(|s| s.channel(channel_id).and_then(|c| c.topic.clone())).unwrap_or_default();
    let guild = store::with(|s| s.channel(channel_id).and_then(|c| c.guild_id.clone()));
    let topic = crate::ui::markdown::plain(&topic, guild.as_deref());
    fill_list(win, &col, channel_id, true);
    let (w, id) = (win.clone(), channel_id.to_string());
    let name = store::with(|s| s.channel(channel_id).and_then(|c| c.name.clone())).unwrap_or_default();
    shell(win, &name, &topic, &col, move || new_post(&w, &id))
}

/// Asks for a name and starts a thread (from [message], or on its own).
pub fn new_thread(win: &Window, channel_id: &str, message: Option<&Message>) {
    let d = adw::AlertDialog::new(Some(t("Start a thread")), None);
    let e = gtk::Entry::builder().placeholder_text(t("Thread name")).text(message.map(|m| crate::ui::markdown::plain(&m.content, None).chars().take(60).collect::<String>()).unwrap_or_default()).build();
    crate::ui::hint::fits(&e);
    d.set_extra_child(Some(&e));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", t("Start"))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    let (w, cid, mid, field) = (win.clone(), channel_id.to_string(), message.map(|m| m.id.clone()), e.clone());
    d.connect_response(None, move |_, r| {
        let name = e.text().trim().to_string();
        if r != "ok" || name.is_empty() {
            return;
        }
        let (w, cid, mid) = (w.clone(), cid.clone(), mid.clone());
        crate::rt::spawn_local(async move {
            let (path, body) = match &mid {
                Some(m) => (format!("/channels/{cid}/messages/{m}/threads"), json!({"name": name})),
                None => (format!("/channels/{cid}/threads"), json!({"name": name, "type": 11})),
            };
            match session::call(move |a| async move { a.post(&path, &body).await }).await {
                Ok(v) => {
                    if let Ok(c) = serde_json::from_value::<Channel>(v) {
                        remember(std::slice::from_ref(&c));
                        crate::ui::chat::open(&w, &c.id, true);
                    }
                }
                Err(e) => w.toast(&e.text()),
            }
        });
    });
    d.present(Some(win.widget()));
    field.grab_focus();
}

pub fn start_from(win: &Window, m: &Message) {
    new_thread(win, &m.channel_id, Some(m));
}

fn new_post(win: &Window, forum_id: &str) {
    let d = adw::AlertDialog::new(Some(t("New post")), None);
    let b = vbox(8);
    let title = gtk::Entry::builder().placeholder_text(t("Title")).build();
    crate::ui::hint::fits(&title);
    let field = title.clone();
    let text = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).height_request(120).css_classes(["text-area"]).top_margin(10).bottom_margin(10).left_margin(12).right_margin(12).build();
    let hint = gtk::Label::builder().label(t("Message")).css_classes(["dim-label"]).halign(gtk::Align::Start).valign(gtk::Align::Start).margin_top(10).margin_start(12).can_target(false).build();
    crate::ui::util::follows_cursor(&text);
    let area = gtk::Overlay::builder().child(&text).build();
    area.add_overlay(&hint);
    b.append(&title);
    b.append(&area);
    // Tags: at most five; the ones only moderators may use show for them alone.
    let (tags, required) = store::with(|s| {
        let c = s.channel(forum_id);
        let staff = s.can(forum_id, store::perm::MANAGE_THREADS);
        let tags: Vec<_> = c.and_then(|c| c.available_tags.clone()).unwrap_or_default().into_iter().filter(|t| staff || !t.moderated).collect();
        (tags, c.is_some_and(|c| c.flags & crate::api::types::REQUIRE_TAG != 0))
    });
    let required = required && !tags.is_empty();
    let chips: Vec<(String, gtk::ToggleButton)> = tags.iter().map(|t| (t.id.clone(), gtk::ToggleButton::builder().label(tag_name(t)).css_classes(["chip-toggle"]).build())).collect();
    if !chips.is_empty() {
        b.append(&label(t("Tags"), &["caption", "dim-label"]));
        let w = adw::WrapBox::builder().child_spacing(6).line_spacing(6).build();
        for (_, c) in &chips {
            w.append(c);
        }
        b.append(&w);
    }
    d.set_extra_child(Some(&b));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", t("Post"))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    // "Post" once there's a title and a message (and a tag where the forum asks for one).
    let check = {
        let (d, title, buf) = (d.downgrade(), title.clone(), text.buffer());
        let buttons: Vec<gtk::ToggleButton> = chips.iter().map(|c| c.1.clone()).collect();
        std::rc::Rc::new(move || {
            let on = buttons.iter().filter(|b| b.is_active()).count();
            for b in &buttons {
                b.set_sensitive(b.is_active() || on < 5);
            }
            if let Some(d) = d.upgrade() {
                let filled = !title.text().trim().is_empty() && !buf.text(&buf.start_iter(), &buf.end_iter(), false).trim().is_empty();
                d.set_response_enabled("ok", filled && (!required || on > 0));
            }
        })
    };
    check();
    let c2 = check.clone();
    title.connect_changed(move |_| c2());
    let c2 = check.clone();
    text.buffer().connect_changed(move |b| {
        hint.set_visible(b.char_count() == 0);
        c2();
    });
    for (_, b) in &chips {
        let c2 = check.clone();
        b.connect_toggled(move |_| c2());
    }
    let (w, fid) = (win.clone(), forum_id.to_string());
    d.connect_response(None, move |_, r| {
        let name = title.text().trim().to_string();
        let buf = text.buffer();
        let content = buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string();
        if r != "ok" || name.is_empty() || content.trim().is_empty() {
            return;
        }
        let (w, fid) = (w.clone(), fid.clone());
        let applied: Vec<String> = chips.iter().filter(|(_, b)| b.is_active()).map(|(id, _)| id.clone()).collect();
        crate::rt::spawn_local(async move {
            let path = format!("/channels/{fid}/threads");
            let mut body = json!({"name": name, "message": {"content": content}});
            if !applied.is_empty() {
                body["applied_tags"] = json!(applied);
            }
            match session::call(move |a| async move { a.post(&path, &body).await }).await {
                Ok(v) => {
                    if let Ok(c) = serde_json::from_value::<Channel>(v) {
                        remember(std::slice::from_ref(&c));
                        crate::ui::chat::open(&w, &c.id, false);
                    }
                }
                Err(e) => w.toast(&e.text()),
            }
        });
    });
    d.present(Some(win.widget()));
    field.grab_focus();
}
