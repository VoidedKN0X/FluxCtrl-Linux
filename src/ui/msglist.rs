// SPDX-License-Identifier: GPL-3.0-only
//! Messages out of their channel (Inbox, pins, search results): a card with where it was said, who
//! said it and when, and the text; a tap opens the channel at that message.

use adw::prelude::*;

use crate::api::types::Message;
use crate::store;
use crate::ui::widgets::*;
use crate::ui::window::Window;

/// "#general · Community" or the conversation's name.
pub fn place(channel_id: &str) -> String {
    store::with(|s| match s.channel(channel_id) {
        Some(c) if c.is_private() => s.channel_title(c),
        Some(c) => format!("#{} · {}", c.name.clone().unwrap_or_default(), c.guild_id.as_deref().map(|g| s.guild_name(g)).unwrap_or_default()),
        None => String::new(),
    })
}

pub fn card(win: &Window, m: &Message, show_place: bool) -> gtk::Widget {
    let gid = m.guild_id.clone().or_else(|| store::with(|s| s.channel(&m.channel_id).and_then(|c| c.guild_id.clone())));
    let col = vbox(6);
    col.add_css_class("msg-card");
    if show_place {
        col.append(&gtk::Label::builder().label(place(&m.channel_id)).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["ctrl-label"]).build());
    }
    let head = hbox(8);
    head.append(&crate::ui::images::user_avatar(&m.author.id, gid.as_deref(), 28));
    head.append(&gtk::Label::builder().label(store::with(|s| s.name(&m.author.id, gid.as_deref()))).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["msg-author"]).build());
    let ts = crate::ui::util::parse_iso(&m.timestamp).unwrap_or(m.ms() / 1000);
    head.append(&gtk::Label::builder().label({
        // Today `short` is the time itself: once, not "13:32 13:32".
        let (day, time) = (crate::ui::util::short(ts), crate::ui::util::clock(ts));
        if day == time { time } else { format!("{day} {time}") }
    }).css_classes(["msg-time"]).build());
    col.append(&head);
    let text = crate::notify::summary(m);
    let l = gtk::Label::builder().label(&text).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(6).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["msg-text"]).build();
    col.append(&l);
    let b = gtk::Button::builder().child(&col).css_classes(["flat", "card-button"]).build();
    let (w, cid, mid) = (win.clone(), m.channel_id.clone(), m.id.clone());
    b.connect_clicked(move |_| crate::ui::chat::open_at(&w, &cid, &mid));
    b.upcast()
}
