// SPDX-License-Identifier: GPL-3.0-only
//! A channel's pinned messages, newest pin first; a tap opens the message in the channel.

use adw::prelude::*;
use serde_json::Value;

use crate::api::types::Message;
use crate::i18n::t;
use crate::session;
use crate::ui::widgets::*;
use crate::ui::window::Window;

pub fn page(win: &Window, channel_id: &str) -> adw::NavigationPage {
    let col = column();
    col.append(&gtk::Spinner::builder().spinning(true).halign(gtk::Align::Center).margin_top(32).width_request(28).height_request(28).build());
    let (w, c, id) = (win.clone(), col.clone(), channel_id.to_string());
    crate::rt::spawn_local(async move {
        let r = session::get(format!("/channels/{id}/messages/pins?limit=50")).await;
        clear(&c);
        match r {
            Ok(v) => {
                let items: Vec<Message> = v["items"].as_array().cloned().or(v.as_array().cloned()).unwrap_or_default().into_iter().filter_map(|p: Value| serde_json::from_value::<Message>(if p.get("message").is_some() { p["message"].clone() } else { p }).ok()).collect();
                if items.is_empty() {
                    c.append(&message_view("view-pin-symbolic", t("No pinned messages"), Some(t("Pin important messages from their menu.")), None));
                }
                for m in items {
                    c.append(&crate::ui::msglist::card(&w, &m, false));
                }
                // Seen: the pins are read.
                let _ = session::call(move |a| async move { a.post(&format!("/channels/{id}/pins/ack"), &serde_json::json!({})).await }).await;
            }
            Err(e) => c.append(&message_view("dialog-error-symbolic", t("Couldn't load the pins"), Some(&e.text()), None)),
        }
    });
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&BackBar::new(t("Pinned messages"), Some(&crate::ui::msglist::place(channel_id)), None).hb);
    tv.set_content(Some(&scrolled(&col)));
    adw::NavigationPage::builder().title(t("Pinned messages")).tag("pins").child(&tv).build()
}
