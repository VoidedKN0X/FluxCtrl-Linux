// SPDX-License-Identifier: GPL-3.0-only
//! Inbox: where you were mentioned in your communities (newest first), and the messages you saved.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use serde_json::Value;

use crate::api::types::Message;
use crate::events::{self, Kind};
use crate::i18n::t;
use crate::session;
use crate::store;
use crate::ui::widgets::*;
use crate::ui::window::Window;

fn load(win: &Window, list: &gtk::Box, saved: bool, turn: &Rc<Cell<u32>>) {
    // (An answer to an earlier choice or refresh is dropped.)
    turn.set(turn.get().wrapping_add(1));
    let (turn, asked) = (turn.clone(), turn.get());
    clear(list);
    if session::current().is_none() {
        return;
    }
    if !store::with(|s| s.ready) {
        list.append(&crate::ui::chats::not_ready());
        return;
    }
    list.append(&adw::Spinner::builder().halign(gtk::Align::Center).margin_top(32).width_request(28).height_request(28).build());
    let (w, l) = (win.clone(), list.clone());
    crate::rt::spawn_local(async move {
        let path = if saved { "/users/@me/saved-messages?limit=50" } else { "/users/@me/mentions?limit=50" }.to_string();
        let r = session::get(path).await;
        if turn.get() != asked {
            return;
        }
        clear(&l);
        let items: Vec<Message> = match r {
            Ok(Value::Array(a)) => a.into_iter().filter_map(|v| serde_json::from_value::<Message>(if saved { v["message"].clone() } else { v }).ok()).filter(|m| !m.id.is_empty()).collect(),
            Ok(_) => vec![],
            Err(e) => {
                l.append(&message_view("dialog-error-symbolic", t("Couldn't load this"), Some(&e.text()), None));
                return;
            }
        };
        if items.is_empty() {
            l.append(&message_view(if saved { "document-save-symbolic" } else { "fluxctrl-at-symbolic" }, if saved { t("No saved messages") } else { t("No mentions") }, Some(if saved { t("Save a message from its menu to keep it here.") } else { t("When someone mentions you in a community, it shows up here.") }), None));
            return;
        }
        for m in items {
            l.append(&crate::ui::msglist::card(&w, &m, true));
        }
    });
}

pub fn view(win: &Window) -> gtk::Widget {
    let col = column();
    // (Large text: below each other, or the two make the page wider than the screen.)
    let switch = if gtk::Settings::default().is_some_and(|s| s.gtk_xft_dpi() > 98304 * 5 / 4) { vbox(8) } else { hbox(8) };
    let mentions = gtk::ToggleButton::builder().label(t("Mentions")).active(true).css_classes(["chip-toggle"]).build();
    let saved = gtk::ToggleButton::builder().label(t("Saved")).group(&mentions).css_classes(["chip-toggle"]).build();
    switch.append(&mentions);
    switch.append(&saved);
    col.append(&switch);
    let list = vbox(10);
    col.append(&list);
    let refresh = gtk::Button::builder().icon_name("view-refresh-symbolic").css_classes(["square-button", "small"]).tooltip_text(t("Refresh")).valign(gtk::Align::Center).build();
    let root = crate::ui::home::tab(win, t("Inbox"), &col, &[refresh.clone().upcast()]);
    let is_saved = Rc::new(Cell::new(false));
    let reload = {
        let (w, l, s) = (win.clone(), list.clone(), is_saved.clone());
        let turn = Rc::default();
        Rc::new(move || load(&w, &l, s.get(), &turn))
    };
    let (r, s) = (reload.clone(), is_saved.clone());
    saved.connect_toggled(move |b| {
        s.set(b.is_active());
        r();
    });
    let r = reload.clone();
    refresh.connect_clicked(move |_| r());
    // Loaded when the tab is first shown, and again after a reconnect.
    let loaded = Rc::new(Cell::new(false));
    let (r, l2) = (reload.clone(), loaded.clone());
    root.connect_map(move |_| {
        if !l2.replace(true) {
            r();
        }
    });
    // Nothing from the server yet and it can't be reached: said here too.
    let (r, l2) = (reload.clone(), loaded.clone());
    events::on(Kind::Connection, &col, move |_| {
        if l2.get() && !store::with(|s| s.ready) && crate::ui::home::offline() {
            r();
        }
    });
    let (r, l2) = (reload.clone(), loaded.clone());
    events::on(Kind::Session, &col, move |_| {
        if l2.get() {
            r();
        }
    });
    root.upcast()
}
