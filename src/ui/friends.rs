// SPDX-License-Identifier: GPL-3.0-only
//! Friends: requests to answer, your friends (online first), the ones you're waiting on and the
//! people you blocked; adding a friend by username; new direct messages and groups.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use serde_json::json;

use crate::events::{self, Kind};
use crate::i18n::{f, plural, t};
use crate::session;
use crate::store;
use crate::ui::profile::relationship_action;
use crate::ui::widgets::*;
use crate::ui::window::Window;

fn person_row(win: &Window, uid: &str, sub: &str) -> adw::ActionRow {
    let name = store::with(|s| s.name(uid, None));
    let r = adw::ActionRow::builder().title(glib_esc(&name)).subtitle(glib_esc(sub)).activatable(true).build();
    r.add_prefix(&crate::ui::chats::with_status(&crate::ui::images::user_avatar(uid, None, 40), uid));
    let (w, u) = (win.clone(), uid.to_string());
    r.connect_activated(move |_| crate::ui::profile::show(&w, &u, None));
    r
}

fn glib_esc(s: &str) -> String {
    gtk::glib::markup_escape_text(s).to_string()
}

fn small(icon_name: &str, tip: &str, on: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::builder().icon_name(icon_name).css_classes(["square-button", "small"]).tooltip_text(tip).valign(gtk::Align::Center).build();
    b.connect_clicked(move |_| on());
    b
}

fn fill(win: &Window, col: &gtk::Box) {
    clear(col);
    let rels: Vec<(String, i64)> = store::with(|s| {
        let mut v: Vec<(String, i64, String, bool)> = s.relationships.values().map(|r| (r.id.clone(), r.kind, s.name(&r.id, None).to_lowercase(), s.status_of(&r.id) != "offline")).collect();
        v.sort_by(|a, b| b.3.cmp(&a.3).then(a.2.cmp(&b.2)));
        v.into_iter().map(|(i, k, _, _)| (i, k)).collect()
    });
    let sections = [(3, t("Friend requests")), (1, t("Friends")), (4, t("Waiting for an answer")), (2, t("Blocked"))];
    let mut any = false;
    for (k, title) in sections {
        let list: Vec<&String> = rels.iter().filter(|(_, kk)| *kk == k).map(|(i, _)| i).collect();
        if list.is_empty() {
            continue;
        }
        any = true;
        let g = group(Some(&format!("{title} · {}", list.len())), None);
        for uid in list {
            let sub = match k {
                1 => crate::ui::chat::status_text(&store::with(|s| s.status_of(uid))),
                3 => t("Wants to be your friend").to_string(),
                4 => t("Request sent").to_string(),
                _ => t("Blocked").to_string(),
            };
            let r = person_row(win, uid, &sub);
            let (w, u) = (win.clone(), uid.clone());
            match k {
                1 => {
                    r.add_suffix(&small("fluxctrl-chat-symbolic", t("Message"), move || crate::ui::profile::message(&w, &u)));
                }
                3 => {
                    let (w2, u2) = (w.clone(), u.clone());
                    r.add_suffix(&small("window-close-symbolic", t("Decline"), move || relationship_action(&w2, &u2, "DELETE", None, t("Request declined"))));
                    r.add_suffix(&small("object-select-symbolic", t("Accept"), move || relationship_action(&w, &u, "PUT", None, t("You're friends now"))));
                }
                4 => {
                    r.add_suffix(&small("window-close-symbolic", t("Cancel request"), move || relationship_action(&w, &u, "DELETE", None, t("Request cancelled"))));
                }
                _ => {
                    r.add_suffix(&small("edit-undo-symbolic", t("Unblock"), move || relationship_action(&w, &u, "DELETE", None, t("Unblocked"))));
                }
            }
            g.add(&r);
        }
        col.append(&g);
    }
    if !any {
        let w = win.clone();
        col.append(&message_view("fluxctrl-friends-symbolic", t("No friends yet"), Some(t("Add someone by their username.")), Some((t("Add a friend"), Box::new(move || add_friend(&w))))));
    }
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let col = column();
    fill(win, &col);
    let (w, c) = (win.clone(), col.clone());
    events::on(Kind::Relationships, &col, move |_| fill(&w, &c));
    let (w, c) = (win.clone(), col.clone());
    // (Friends come online while a finger is on a row: it stays until then.)
    let draw: Rc<dyn Fn()> = Rc::new(move || fill(&w, &c));
    events::on(Kind::Presence, &col, move |_| crate::ui::chats::after_menu(&draw));
    let bar = BackBar::new(t("Friends"), None, None);
    let w = win.clone();
    bar.hb.pack_end(&small("list-add-symbolic", t("Add a friend"), move || add_friend(&w)));
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(&scrolled(&col)));
    adw::NavigationPage::builder().title(t("Friends")).child(&tv).build()
}

pub fn add_friend(win: &Window) {
    let d = adw::AlertDialog::new(Some(t("Add a friend")), Some(t("Type their username (with #0000 when this server uses tags).")));
    d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
    let e = gtk::Entry::builder().placeholder_text(t("username")).build();
    crate::ui::hint::fits(&e);
    d.set_extra_child(Some(&e));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", t("Send request"))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    let w = win.clone();
    d.connect_response(None, move |_, r| {
        if r != "ok" {
            return;
        }
        let text = e.text().trim().trim_start_matches('@').to_string();
        if text.is_empty() {
            return;
        }
        let (name, disc) = match text.split_once('#') {
            Some((n, d)) => (n.to_string(), Some(d.to_string())),
            None => (text.clone(), None),
        };
        let mut body = json!({"username": name});
        if let Some(d) = disc {
            body["discriminator"] = json!(d);
        }
        let w = w.clone();
        crate::rt::spawn_local(async move {
            let r = session::call(move |a| async move { a.post("/users/@me/relationships", &body).await }).await;
            w.toast(&match r {
                Ok(_) => t("Friend request sent").to_string(),
                Err(e) if e.code() == "NO_USERS_WITH_FLUXERTAG_EXIST" => t("Nobody has that username here.").to_string(),
                Err(e) => e.text(),
            });
        });
    });
    d.present(Some(win.widget()));
}

/// Picks people (friends, then people from your groups and communities FluxCtrl knows).
fn pick_people(win: &Window, title: &str, button: &str, exclude: Vec<String>, on: impl Fn(Vec<String>) + 'static) {
    let chosen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(vec![]));
    let col = vbox(8);
    col.set_margin_start(12);
    col.set_margin_end(12);
    col.set_margin_bottom(12);
    let search = gtk::SearchEntry::builder().placeholder_text(t("Search")).build();
    crate::ui::hint::fits(&search);
    col.append(&search);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    col.append(&list);
    let go = gtk::Button::builder().label(button).css_classes(["accent-button"]).sensitive(false).build();
    col.append(&go);
    let people: Vec<(String, String)> = store::with(|s| {
        let me = s.me.id.clone();
        let mut v: Vec<(String, String)> = s.relationships.values().filter(|r| r.kind == 1).map(|r| (r.id.clone(), s.name(&r.id, None))).collect();
        let mut extra: Vec<(String, String)> = s.users.keys().filter(|id| **id != me && !v.iter().any(|(x, _)| x == *id)).map(|id| (id.clone(), s.name(id, None))).collect();
        v.sort_by_key(|(_, n)| n.to_lowercase());
        extra.sort_by_key(|(_, n)| n.to_lowercase());
        v.extend(extra);
        v.into_iter().filter(|(id, _)| !exclude.contains(id)).take(300).collect()
    });
    let rows: Rc<Vec<(String, String, adw::ActionRow)>> = Rc::new(
        people
            .into_iter()
            .map(|(id, name)| {
                let r = adw::ActionRow::builder().title(glib_esc(&name)).activatable(true).build();
                r.add_prefix(&crate::ui::images::user_avatar(&id, None, 32));
                let check = gtk::CheckButton::new();
                r.add_suffix(&check);
                crate::ui::widgets::activates(&r, &check);
                let (c2, id2, g2) = (chosen.clone(), id.clone(), go.clone());
                check.connect_toggled(move |cb| {
                    let mut c = c2.borrow_mut();
                    c.retain(|x| *x != id2);
                    if cb.is_active() {
                        c.push(id2.clone());
                    }
                    g2.set_sensitive(!c.is_empty());
                });
                list.append(&r);
                (id, name.to_lowercase(), r)
            })
            .collect(),
    );
    let r2 = rows.clone();
    search.connect_search_changed(move |e| {
        let q = e.text().to_lowercase();
        for (_, n, r) in r2.iter() {
            r.set_visible(q.is_empty() || n.contains(&q));
        }
    });
    let d = sheet(win.widget(), title, &col);
    go.connect_clicked(move |_| {
        d.close();
        on(chosen.borrow().clone());
    });
}

/// A new direct message (one person) or group (several).
pub fn new_message(win: &Window) {
    let w = win.clone();
    pick_people(win, t("New message"), t("Start"), vec![], move |ids| {
        if ids.len() == 1 {
            crate::ui::profile::message(&w, &ids[0]);
            return;
        }
        let w = w.clone();
        crate::rt::spawn_local(async move {
            let r = session::call(move |a| async move { a.post("/users/@me/channels", &json!({"recipients": ids})).await }).await;
            match r {
                Ok(v) => {
                    if let Ok(c) = serde_json::from_value::<crate::api::types::Channel>(v) {
                        let id = c.id.clone();
                        store::with_mut(|s| {
                            s.channels.insert(c.id.clone(), c.clone());
                            if !s.private.contains(&c.id) {
                                s.private.push(c.id.clone());
                            }
                        });
                        crate::ui::chat::open(&w, &id, true);
                    }
                }
                Err(e) => w.toast(&e.text()),
            }
        });
    });
}

pub fn add_to_group(win: &Window, channel_id: &str) {
    let exclude: Vec<String> = store::with(|s| s.channel(channel_id).map(|c| c.recipients.iter().map(|u| u.id.clone()).collect()).unwrap_or_default());
    let (w, cid) = (win.clone(), channel_id.to_string());
    pick_people(win, t("Add people"), t("Add"), exclude, move |ids| {
        let (w, cid) = (w.clone(), cid.clone());
        crate::rt::spawn_local(async move {
            let n = ids.len();
            for uid in ids {
                let path = format!("/channels/{cid}/recipients/{uid}");
                if let Err(e) = session::call(move |a| async move { a.put(&path, None).await }).await {
                    w.toast(&e.text());
                    return;
                }
            }
            w.toast(&plural(n as i64, "{n} person added", "{n} people added", &[]));
        });
    });
    let _ = f;
}
