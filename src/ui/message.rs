// SPDX-License-Identifier: GPL-3.0-only
//! One message in a channel: the author's picture and name (in their role colour), the time, the
//! reply it answers, the text with markdown, pictures and files, link previews and rich embeds,
//! stickers, reactions, the thread started from it, and system messages (joins, pins, calls).

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::api::types::{Attachment, Embed, Message, Reaction, mtype};
use crate::i18n::{f, t};
use crate::store;
use crate::ui::images;
use crate::ui::links;
use crate::ui::markdown;
use crate::ui::unsent::State;
use crate::ui::widgets::*;

/// What a row needs from its chat.
pub trait Host {
    fn guild(&self) -> Option<String>;
    fn open_link(&self, uri: &str, msg: &Message);
    fn jump_to(&self, message_id: &str);
    fn react(&self, msg: &Message, emoji: &crate::api::types::Emoji, add: bool);
    fn menu(&self, anchor: &gtk::Widget, msg: &Message);
    fn pick_reaction(&self, anchor: &gtk::Widget, msg: &Message);
    fn open_image(&self, msg: &Message, url: String, name: String);
    /// A GIF that came as a video: plays round and round.
    fn open_gif(&self, url: String);
    fn open_thread(&self, thread_id: &str);
    fn open_profile(&self, user_id: &str);
    fn width(&self) -> i32;
}

fn colour_css(c: u32) -> String {
    format!("#{:06X}", c & 0xFFFFFF)
}

/// The author line: name (role colour), BOT tag, time, edited.
fn header(host: &dyn Host, m: &Message) -> gtk::Box {
    let g = host.guild();
    let (name, colour) = store::with(|s| (if m.webhook_id.is_some() { m.author.display() } else { s.name(&m.author.id, g.as_deref()) }, g.as_deref().and_then(|g| s.role_colour(g, &m.author.id))));
    let row = hbox(6);
    let n = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["msg-author"]).build();
    match colour {
        Some(c) => n.set_markup(&format!("<span foreground=\"{}\">{}</span>", colour_css(c), glib::markup_escape_text(&name))),
        None => n.set_label(&name),
    }
    row.append(&n);
    if m.author.bot || m.webhook_id.is_some() {
        row.append(&gtk::Label::builder().label(if m.webhook_id.is_some() { "WEBHOOK" } else { "BOT" }).css_classes(["bot-tag"]).valign(gtk::Align::Center).build());
    }
    let ts = crate::ui::util::parse_iso(&m.timestamp).unwrap_or(m.ms() / 1000);
    row.append(&gtk::Label::builder().label(crate::ui::util::clock(ts)).css_classes(["msg-time"]).build());
    if m.edited_timestamp.is_some() {
        row.append(&gtk::Label::builder().label(t("(edited)")).css_classes(["msg-time"]).build());
    }
    row
}

/// The message a reply answers, small, above it (tap: go there).
fn reply_quote(host: &Rc<dyn Host>, m: &Message) -> Option<gtk::Widget> {
    let r = m.message_reference.as_ref()?;
    if m.kind != mtype::REPLY && r.kind != 0 {
        return None;
    }
    if m.kind != mtype::REPLY {
        return None;
    }
    let g = host.guild();
    let b = hbox(6);
    b.add_css_class("reply-quote");
    b.append(&icon("fluxctrl-reply-symbolic", 12, &["dim-label"]));
    match &m.referenced_message {
        Some(rm) => {
            b.append(&images::user_avatar(&rm.author.id, g.as_deref(), 16));
            b.append(&gtk::Label::builder().label(store::with(|s| s.name(&rm.author.id, g.as_deref()))).css_classes(["reply-name"]).ellipsize(gtk::pango::EllipsizeMode::End).build());
            let text = crate::notify::summary(rm);
            b.append(&gtk::Label::builder().label(text.replace('\n', " ")).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).hexpand(true).css_classes(["reply-text"]).build());
        }
        None => {
            b.append(&gtk::Label::builder().label(t("The original message was deleted")).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["reply-text"]).build());
        }
    }
    let btn = gtk::Button::builder().child(&b).css_classes(["flat", "reply-button"]).build();
    if let Some(id) = r.message_id.clone() {
        let h = host.clone();
        btn.connect_clicked(move |_| h.jump_to(&id));
    }
    Some(btn.upcast())
}

pub fn text_label(host: &Rc<dyn Host>, m: &Message, reveal: bool) -> gtk::Label {
    let g = host.guild();
    let mut ctx = markdown::Ctx::new(g.as_deref(), reveal);
    let markup = markdown::to_markup(&m.content, &mut ctx);
    let l = gtk::Label::builder().wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).xalign(0.0).css_classes(["msg-text"]).build();
    l.set_markup(&markup);
    if markdown::is_only_emoji(&m.content) {
        l.add_css_class("jumbo");
    }
    let (h, msg) = (host.clone(), m.clone());
    opens(&l, &m.content, g, move |uri| {
        h.open_link(uri, &msg);
        glib::Propagation::Stop
    });
    l
}

/// The links of a text with markdown: a tap on a hidden part shows [text] whole, the rest goes to [open].
pub fn opens(l: &gtk::Label, text: &str, guild: Option<String>, open: impl Fn(&str) -> glib::Propagation + 'static) {
    let text = text.to_string();
    l.connect_activate_link(move |lbl, uri| {
        if !uri.starts_with("spoiler:") {
            return open(uri);
        }
        let mut ctx = markdown::Ctx::new(guild.as_deref(), true);
        // (Not from here: new text ends the label's own gestures, and one of them may still be at work.)
        let (lbl, markup) = (lbl.downgrade(), markdown::to_markup(&text, &mut ctx));
        glib::idle_add_local_once(move || {
            if let Some(lbl) = lbl.upgrade() {
                lbl.set_markup(&markup);
            }
        });
        glib::Propagation::Stop
    });
    links::free(l);
}

fn attachment_widget(host: &Rc<dyn Host>, m: &Message, a: &Attachment) -> gtk::Widget {
    let api = crate::session::api();
    let url = a.proxy_url.clone().or(a.url.clone()).unwrap_or_default();
    // (One of ours that isn't on the server yet has no address.)
    if a.url.as_deref() == Some("") && !a.expired {
        return file_row("mail-attachment-symbolic", &a.filename, &crate::ui::util::size(a.size)).upcast();
    }
    if a.expired || url.is_empty() {
        return file_row("mail-attachment-symbolic", &a.filename, t("This file has expired")).upcast();
    }
    let reveal = crate::data::settings::load().reveal_spoilers;
    if a.is_image() {
        let (w, h) = (a.width.unwrap_or(400), a.height.unwrap_or(300));
        let max_w = host.width().clamp(160, 420);
        let preview = api.as_ref().map(|api| api.preview_url(&url, (max_w as u32 * 2).min(w.max(1)), a.content_type.as_deref() == Some("image/png"))).unwrap_or(url.clone());
        let cover = match (reveal, a.spoiler(), a.flags & (1 << 4) != 0) {
            (false, true, _) => Some(t("Spoiler · tap to show")),
            (false, _, true) => Some(t("Sensitive · tap to show")),
            _ => None,
        };
        let (hs, msg, u, n) = (host.clone(), m.clone(), url.clone(), a.filename.clone());
        return images::message_picture(preview, w, h, max_w, cover, move || hs.open_image(&msg, u.clone(), n.clone())).upcast();
    }
    if a.is_video() || a.is_audio() {
        let row = file_row(if a.is_video() { "camera-video-symbolic" } else { "audio-volume-high-symbolic" }, &a.filename, &crate::ui::util::size(a.size));
        let b = gtk::Button::builder().child(&row).css_classes(["flat", "file-button"]).build();
        let (h, msg, u, n) = (host.clone(), m.clone(), url.clone(), a.filename.clone());
        b.connect_clicked(move |_| h.open_image(&msg, u.clone(), n.clone()));
        return b.upcast();
    }
    let row = file_row("text-x-generic-symbolic", &a.filename, &crate::ui::util::size(a.size));
    let b = gtk::Button::builder().child(&row).css_classes(["flat", "file-button"]).build();
    let (n, u, msg) = (a.filename.clone(), url, m.clone());
    let h = host.clone();
    b.connect_clicked(move |_| {
        let _ = &msg;
        crate::ui::viewer::save_file(h.as_ref(), &u, &n);
    });
    b.upcast()
}

fn file_row(icon_name: &str, name: &str, sub: &str) -> gtk::Box {
    let r = hbox(10);
    r.add_css_class("file-card");
    r.append(&icon(icon_name, 22, &["accent-icon"]));
    let v = vbox(0);
    v.append(&gtk::Label::builder().label(name).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::Middle).css_classes(["file-name"]).build());
    v.append(&gtk::Label::builder().label(sub).xalign(0.0).css_classes(["msg-time"]).build());
    r.append(&v);
    r
}

fn embed_widget(host: &Rc<dyn Host>, m: &Message, e: &Embed) -> Option<gtk::Widget> {
    let api = crate::session::api()?;
    let max_w = host.width().clamp(160, 420);
    // A bare image or video link: just the picture.
    if matches!(e.kind.as_str(), "image" | "gifv") && e.title.is_none() {
        let media = e.thumbnail.as_ref().or(e.image.as_ref())?;
        let src = api.instance.preview_source(media.proxy_url.as_deref(), &media.url)?;
        // (A GIF comes as a video: its still picture here, moving when opened.)
        let gif = (e.kind == "gifv").then(|| e.video.as_ref().and_then(|v| api.instance.preview_source(v.proxy_url.as_deref(), &v.url))).flatten();
        let (h, msg, u, is_gif) = (host.clone(), m.clone(), src.clone(), gif.is_some());
        let pic = images::message_picture(api.preview_url(&src, (max_w * 2) as u32, false), media.width.unwrap_or(400), media.height.unwrap_or(300), max_w, None, move || match &gif {
            Some(v) => h.open_gif(v.clone()),
            None => h.open_image(&msg, u.clone(), String::from("image")),
        });
        if is_gif {
            pic.add_overlay(&gtk::Label::builder().label("GIF").css_classes(["chip", "media-tag"]).halign(gtk::Align::Start).valign(gtk::Align::End).can_target(false).build());
        }
        return Some(pic.upcast());
    }
    let card = vbox(4);
    card.add_css_class("embed");
    if let Some(c) = e.color.filter(|c| *c != 0) {
        let p = gtk::CssProvider::new();
        p.load_from_string(&format!(".embed {{ border-left-color: {}; }}", colour_css(c)));
        #[allow(deprecated)]
        card.style_context().add_provider(&p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    }
    let g = host.guild();
    if let Some(p) = e.provider.as_ref().and_then(|p| p.name.clone()) {
        card.append(&gtk::Label::builder().label(&p).xalign(0.0).css_classes(["embed-provider"]).ellipsize(gtk::pango::EllipsizeMode::End).build());
    }
    if let Some(a) = e.author.as_ref().and_then(|a| a.name.clone()) {
        card.append(&gtk::Label::builder().label(&a).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["embed-author"]).build());
    }
    if let Some(title) = &e.title {
        let l = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["embed-title"]).build();
        match e.url.as_deref().filter(|u| u.starts_with("http")) {
            Some(u) => l.set_markup(&format!("<a href=\"{}\">{}</a>", glib::markup_escape_text(u), glib::markup_escape_text(title))),
            None => l.set_label(title),
        }
        let (h, msg) = (host.clone(), m.clone());
        l.connect_activate_link(move |_, uri| {
            h.open_link(uri, &msg);
            glib::Propagation::Stop
        });
        links::free(&l);
        card.append(&l);
    }
    if let Some(d) = &e.description {
        let mut ctx = markdown::Ctx::new(g.as_deref(), false);
        let l = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(8).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["embed-text"]).build();
        l.set_markup(&markdown::to_markup(d, &mut ctx));
        let (h, msg) = (host.clone(), m.clone());
        opens(&l, d, g.clone(), move |uri| {
            h.open_link(uri, &msg);
            glib::Propagation::Stop
        });
        card.append(&l);
    }
    for fld in e.fields.iter().take(10) {
        let v = vbox(0);
        v.append(&gtk::Label::builder().label(fld.name.clone().unwrap_or_default()).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["embed-field-name"]).build());
        let mut ctx = markdown::Ctx::new(g.as_deref(), false);
        let l = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["embed-text"]).build();
        let text = fld.value.as_deref().unwrap_or_default();
        l.set_markup(&markdown::to_markup(text, &mut ctx));
        let (h, msg) = (host.clone(), m.clone());
        opens(&l, text, g.clone(), move |uri| {
            h.open_link(uri, &msg);
            glib::Propagation::Stop
        });
        v.append(&l);
        card.append(&v);
    }
    let media = e.image.as_ref().or(e.thumbnail.as_ref().filter(|_| e.kind == "article" || e.kind == "video" || e.description.is_none()));
    if let Some(mi) = media {
        let src = api.instance.preview_source(mi.proxy_url.as_deref(), &mi.url).unwrap_or_default();
        if !src.is_empty() {
            let (h, msg, u) = (host.clone(), m.clone(), src.clone());
            let pic = images::message_picture(api.preview_url(&src, (max_w * 2) as u32, false), mi.width.unwrap_or(400), mi.height.unwrap_or(225), max_w - 24, None, move || h.open_image(&msg, u.clone(), String::from("image")));
            card.append(&pic);
        }
    }
    if let Some(ft) = e.footer.as_ref().and_then(|f| f.text.clone()) {
        card.append(&gtk::Label::builder().label(&ft).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["embed-provider"]).build());
    }
    Some(card.upcast())
}

fn reaction_chip(host: &Rc<dyn Host>, m: &Message, r: &Reaction) -> gtk::Widget {
    let inner = hbox(4);
    match &r.emoji.id {
        Some(id) => inner.append(&images::emoji_image(id, 18)),
        None => inner.append(&gtk::Label::builder().label(&r.emoji.name).css_classes(["reaction-emoji"]).build()),
    }
    inner.append(&gtk::Label::builder().label(r.count.to_string()).css_classes(["reaction-count"]).build());
    let b = gtk::Button::builder().child(&inner).css_classes(["reaction"]).tooltip_text(format!(":{}:", r.emoji.name)).build();
    if r.me {
        b.add_css_class("mine");
    }
    let (h, msg, e, me) = (host.clone(), m.clone(), r.emoji.clone(), r.me);
    b.connect_clicked(move |_| {
        crate::app::haptic(crate::haptic::TOUCH);
        h.react(&msg, &e, !me);
    });
    b.upcast()
}

fn system_text(m: &Message, guild: Option<&str>) -> Option<(String, &'static str)> {
    let who = store::with(|s| s.name(&m.author.id, guild));
    let other = m.mentions.first().map(|u| store::with(|s| s.name(&u.id, guild))).unwrap_or_default();
    Some(match m.kind {
        mtype::RECIPIENT_ADD => (f("{who} added {other} to the group", &[("who", &who), ("other", &other)]), "contact-new-symbolic"),
        mtype::RECIPIENT_REMOVE => {
            if m.mentions.first().is_none_or(|u| u.id == m.author.id) {
                (f("{who} left the group", &[("who", &who)]), "system-log-out-symbolic")
            } else {
                (f("{who} removed {other} from the group", &[("who", &who), ("other", &other)]), "system-log-out-symbolic")
            }
        }
        mtype::CALL => (f("{who} started a call", &[("who", &who)]), "call-start-symbolic"),
        mtype::NAME_CHANGE => (f("{who} renamed the group to {name}", &[("who", &who), ("name", &m.content)]), "document-edit-symbolic"),
        mtype::ICON_CHANGE => (f("{who} changed the group's picture", &[("who", &who)]), "image-x-generic-symbolic"),
        mtype::PINNED => (f("{who} pinned a message", &[("who", &who)]), "view-pin-symbolic"),
        mtype::USER_JOIN => (f("{who} joined the community", &[("who", &who)]), "fluxctrl-groups-symbolic"),
        mtype::THREAD_CREATED => (f("{who} started a thread: {name}", &[("who", &who), ("name", &m.content)]), "fluxctrl-thread-symbolic"),
        12 => (f("{who} followed an announcement channel", &[("who", &who)]), "fluxctrl-megaphone-symbolic"),
        8..=11 => (f("{who} boosted the community!", &[("who", &who)]), "starred-symbolic"),
        24 => (t("AutoMod blocked a message.").to_string(), "dialog-warning-symbolic"),
        46 => (t("A poll ended").to_string(), "object-select-symbolic"),
        // Commands: messages with a text of their own.
        20 | 23 => return None,
        _ => (t("A system message FluxCtrl can't show.").to_string(), "dialog-information-symbolic"),
    })
}

/// Builds a message row. [first]: starts a new run (picture and name shown).
pub fn row(host: &Rc<dyn Host>, m: &Message, first: bool, unsent: Option<&State>) -> gtk::Widget {
    let g = host.guild();
    let outer = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    outer.add_css_class("msg-row");
    if first {
        outer.add_css_class("first");
    }
    let pending = unsent == Some(&State::Sending);
    if pending {
        outer.add_css_class("pending");
    }
    if store::with(|s| s.mentions_me(m)) && m.author.id != crate::session::me() {
        outer.add_css_class("mentioned");
    }
    if m.is_system() && m.kind != mtype::THREAD_STARTER {
        if let Some((text, icon_name)) = system_text(m, g.as_deref()) {
            outer.add_css_class("system");
            let i = icon(icon_name, 16, &["dim-label"]);
            i.set_size_request(36, -1);
            outer.append(&i);
            outer.append(&gtk::Label::builder().label(&text).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).hexpand(true).css_classes(["system-text"]).build());
            let ts = crate::ui::util::parse_iso(&m.timestamp).unwrap_or(0);
            outer.append(&gtk::Label::builder().label(crate::ui::util::clock(ts)).css_classes(["msg-time"]).valign(gtk::Align::Start).build());
            return outer.upcast();
        }
    }
    // The picture column (or the time on hover-less continuation rows: empty space).
    let compact = crate::data::settings::load().compact;
    if compact {
        // No pictures: every message says who wrote it instead.
    } else if first {
        let av = images::user_avatar(&m.author.id, g.as_deref(), 36);
        av.set_valign(gtk::Align::Start);
        let b = gtk::Button::builder().child(&av).css_classes(["flat", "avatar-button"]).valign(gtk::Align::Start).build();
        let (h, uid) = (host.clone(), m.author.id.clone());
        b.connect_clicked(move |_| h.open_profile(&uid));
        outer.append(&b);
    } else {
        outer.append(&gtk::Box::builder().width_request(36).build());
    }
    let col = vbox(3);
    col.set_hexpand(true);
    if let Some(q) = reply_quote(host, m) {
        col.append(&q);
    }
    if first || compact || m.kind == mtype::REPLY {
        col.append(&header(host.as_ref(), m));
    }
    // Custom emoji only: shown as pictures.
    let (custom, only_custom) = markdown::custom_emoji(&m.content);
    if only_custom {
        let fb = hbox(4);
        for (id, _) in &custom {
            fb.append(&images::emoji_image(id, 44));
        }
        col.append(&fb);
    } else if !m.content.trim().is_empty() {
        col.append(&text_label(host, m, crate::data::settings::load().reveal_spoilers));
    }
    for a in &m.attachments {
        col.append(&attachment_widget(host, m, a));
    }
    for s in &m.stickers {
        if let Some(api) = crate::session::api() {
            let p = images::picture(api.sticker_url(&s.id), 160, 160, 160);
            p.set_halign(gtk::Align::Start);
            col.append(&p);
        }
    }
    // Forwarded messages: their content.
    for snap in &m.message_snapshots {
        if let Some(inner) = snap.get("message") {
            if let Ok(fm) = serde_json::from_value::<Message>(inner.clone()) {
                let fwd = vbox(2);
                fwd.add_css_class("forward");
                fwd.append(&gtk::Label::builder().label(t("Forwarded")).xalign(0.0).css_classes(["msg-time"]).build());
                if !fm.content.is_empty() {
                    fwd.append(&text_label(host, &fm, false));
                }
                for a in &fm.attachments {
                    fwd.append(&attachment_widget(host, &fm, a));
                }
                col.append(&fwd);
            }
        }
    }
    if crate::data::settings::load().embeds && m.flags & (1 << 2) == 0 {
        for e in m.embeds.iter().take(4) {
            if let Some(w) = embed_widget(host, m, e) {
                col.append(&w);
            }
        }
    }
    if m.poll.is_some() {
        col.append(&crate::ui::chat::poll_widget(host, m));
    }
    if let Some(th) = &m.thread {
        let chip = hbox(6);
        chip.append(&icon("fluxctrl-thread-symbolic", 14, &["accent-icon"]));
        chip.append(&gtk::Label::builder().label(th.name.clone().unwrap_or_default()).css_classes(["thread-name"]).ellipsize(gtk::pango::EllipsizeMode::End).build());
        if let Some(n) = th.message_count {
            chip.append(&gtk::Label::builder().label(crate::i18n::plural(n, "{n} message", "{n} messages", &[])).css_classes(["msg-time"]).build());
        }
        let b = gtk::Button::builder().child(&chip).css_classes(["thread-chip"]).halign(gtk::Align::Start).build();
        let (h, id) = (host.clone(), th.id.clone());
        b.connect_clicked(move |_| h.open_thread(&id));
        col.append(&b);
    }
    if !m.reactions.is_empty() {
        let fb = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).column_spacing(4).row_spacing(4).max_children_per_line(8).homogeneous(false).css_classes(["reactions"]).build();
        for r in &m.reactions {
            fb.insert(&reaction_chip(host, m, r), -1);
        }
        let add = gtk::Button::builder().icon_name("fluxctrl-smile-symbolic").css_classes(["reaction", "add"]).tooltip_text(t("Add reaction")).build();
        let (h, msg) = (host.clone(), m.clone());
        add.connect_clicked(move |b| h.pick_reaction(b.upcast_ref(), &msg));
        fb.insert(&add, -1);
        col.append(&fb);
    }
    let why = match unsent {
        Some(State::Refused(e)) => Some(f("Couldn't send: {a0} Long-press to retry or delete.", &[("a0", &format!("{e}{}", if e.ends_with(['.', '!', '?']) { "" } else { "." }))])),
        Some(State::Maybe) => Some(t("The server didn't answer, so it isn't known whether this was sent. Long-press to retry or delete.").to_string()),
        _ => None,
    };
    if let Some(why) = why {
        col.append(&gtk::Label::builder().label(why).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["error", "caption"]).build());
    }
    outer.append(&col);
    // Long press or right click: the message's menu.
    if !pending {
        let (h, msg) = (host.clone(), m.clone());
        // (Before the pictures and buttons in it.)
        let lp = gtk::GestureLongPress::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        lp.connect_pressed(move |g, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            crate::haptic::haptic(crate::app_id(), crate::haptic::FIRM);
            if let Some(row) = g.widget() {
                h.menu(&row, &msg);
            }
        });
        outer.add_controller(lp);
        let rc = gtk::GestureClick::builder().button(3).build();
        let (h, msg, o2) = (host.clone(), m.clone(), outer.clone());
        rc.connect_pressed(move |_, _, _, _| h.menu(o2.upcast_ref(), &msg));
        outer.add_controller(rc);
    }
    outer.upcast()
}

/// "Today", "14 Dec 2026" between days.
pub fn day_separator(ts: i64) -> gtk::Widget {
    let b = hbox(10);
    b.add_css_class("day-sep");
    b.append(&gtk::Separator::builder().hexpand(true).valign(gtk::Align::Center).build());
    b.append(&gtk::Label::builder().label(crate::ui::util::day(ts)).css_classes(["day-label"]).build());
    b.append(&gtk::Separator::builder().hexpand(true).valign(gtk::Align::Center).build());
    b.upcast()
}

/// The line above the first message you haven't read.
pub fn new_separator() -> gtk::Widget {
    let b = hbox(10);
    b.add_css_class("new-sep");
    b.append(&gtk::Separator::builder().hexpand(true).valign(gtk::Align::Center).build());
    b.append(&gtk::Label::builder().label(t("NEW")).css_classes(["new-label"]).build());
    b.upcast()
}
