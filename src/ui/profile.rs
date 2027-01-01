// SPDX-License-Identifier: GPL-3.0-only
//! Someone's profile as a sheet: picture, names, status, pronouns, bio, their roles in this
//! community, when they joined, mutual communities and friends, your private note, and what you can
//! do: message, call, add as a friend, accept, remove, block.

use adw::prelude::*;
use gtk::glib;
use serde_json::{Value, json};

use crate::i18n::{f, t};
use crate::session;
use crate::store;
use crate::ui::widgets::*;
use crate::ui::window::Window;

/// Opens (or creates) the direct message with a user.
pub fn message(win: &Window, user_id: &str) {
    let existing = store::with(|s| s.private.iter().filter_map(|id| s.channel(id)).find(|c| c.kind == crate::api::types::kind::DM && c.recipients.first().is_some_and(|u| u.id == user_id)).map(|c| c.id.clone()));
    if let Some(id) = existing {
        crate::ui::chat::open(win, &id, true);
        return;
    }
    let (w, uid) = (win.clone(), user_id.to_string());
    crate::rt::spawn_local(async move {
        let r = session::call(move |a| async move { a.post("/users/@me/channels", &json!({"recipient_id": uid})).await }).await;
        match r.and_then(|v| serde_json::from_value::<crate::api::types::Channel>(v).map_err(|e| crate::api::ApiError::Decode(e.to_string()))) {
            Ok(c) => {
                let id = c.id.clone();
                store::with_mut(|s| {
                    s.channels.insert(c.id.clone(), c.clone());
                    if !s.private.contains(&c.id) {
                        s.private.push(c.id.clone());
                    }
                });
                crate::ui::chat::open(&w, &id, true);
            }
            Err(e) => w.toast(&e.text()),
        }
    });
}

pub fn relationship_action(win: &Window, user_id: &str, method: &'static str, body: Option<Value>, done: &'static str) {
    let (w, uid) = (win.clone(), user_id.to_string());
    crate::rt::spawn_local(async move {
        let path = format!("/users/@me/relationships/{uid}");
        let r = session::call(move |a| async move {
            match method {
                "POST" => a.post(&path, &body.unwrap_or(json!({}))).await,
                "PUT" => a.put(&path, body).await,
                _ => a.delete(&path).await,
            }
        })
        .await;
        w.toast(&match r {
            Ok(_) => t(done).to_string(),
            Err(e) => e.text(),
        });
    });
}

pub fn show(win: &Window, user_id: &str, guild_id: Option<&str>) {
    let col = vbox(12);
    col.set_margin_start(20);
    col.set_margin_end(20);
    col.set_margin_bottom(24);
    let head = hbox(14);
    let av = crate::ui::images::user_avatar(user_id, guild_id, 72);
    head.append(&crate::ui::chats::with_status(&av, user_id));
    let names = vbox(2);
    names.set_valign(gtk::Align::Center);
    let (display, tag, status, custom, bot) = store::with(|s| {
        let u = s.user(user_id).cloned().unwrap_or_default();
        let p = s.presences.get(user_id).cloned().unwrap_or_default();
        (s.name(user_id, guild_id), u.tag(), s.status_of(user_id), p, u.bot)
    });
    names.append(&gtk::Label::builder().label(&display).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(3).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["title-2"]).build());
    names.append(&gtk::Label::builder().label(if bot { format!("{tag} · BOT") } else { tag.clone() }).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(3).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["mono", "dim-label"]).build());
    let mut st = crate::ui::chat::status_text(&status);
    if let Some(text) = custom.custom_status.as_ref().and_then(|c| c.shown()) {
        st = format!("{st} · {text}");
    }
    names.append(&gtk::Label::builder().label(&st).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["caption"]).build());
    head.append(&names);
    col.append(&head);
    // What they're doing now.
    for a in custom.activities.iter().flatten().filter(|a| !a.name.is_empty()) {
        let line = match a.kind {
            0 => f("Playing {name}", &[("name", &a.name)]),
            1 => f("Streaming {name}", &[("name", &a.name)]),
            2 => f("Listening to {name}", &[("name", &a.name)]),
            3 => f("Watching {name}", &[("name", &a.name)]),
            5 => f("Competing in {name}", &[("name", &a.name)]),
            _ => continue,
        };
        let v = vbox(0);
        v.append(&label(&line, &["thread-name"]));
        let more = [a.details.as_deref(), a.state.as_deref()].into_iter().flatten().filter(|s| !s.trim().is_empty()).collect::<Vec<_>>().join(" · ");
        if !more.is_empty() {
            v.append(&label(&more, &["caption", "dim-label"]));
        }
        col.append(&v);
    }
    let details = vbox(12);
    col.append(&details);
    let since = crate::api::snowflake_ms(user_id) / 1000;
    if since > 0 {
        col.append(&label(&f("On Fluxer since {date}", &[("date", &crate::ui::util::day(since))]), &["caption", "dim-label"]));
    }
    let me = session::me();
    let mine = user_id == me;
    // Actions.
    // (Large text: one above the other, beside each other their words broke.)
    let actions = if gtk::Settings::default().is_some_and(|s| s.gtk_xft_dpi() > 98304 * 5 / 4) { vbox(8) } else { hbox(8) };
    actions.set_homogeneous(true);
    if !mine {
        let (w, uid) = (win.clone(), user_id.to_string());
        actions.append(&wide_button("fluxctrl-chat-symbolic", t("Message"), true, move || {
            if let Some(d) = w.widget().visible_dialog() {
                d.close();
            }
            message(&w, &uid);
        }));
        // (Another one after each change.)
        let other = gtk::Box::new(gtk::Orientation::Vertical, 0);
        actions.append(&other);
        let fill = {
            let (w, uid, other) = (win.clone(), user_id.to_string(), other.clone());
            move || {
                clear(&other);
                let rel = store::with(|s| s.relationships.get(&uid).map(|r| r.kind));
                let (label_txt, icon_name, method, done): (&str, &str, &'static str, &'static str) = match rel {
                    Some(1) => (t("Remove friend"), "user-trash-symbolic", "DELETE", t("Friend removed")),
                    Some(3) => (t("Accept request"), "object-select-symbolic", "PUT", t("You're friends now")),
                    Some(4) => (t("Cancel request"), "window-close-symbolic", "DELETE", t("Request cancelled")),
                    Some(2) => (t("Unblock"), "object-select-symbolic", "DELETE", t("Unblocked")),
                    _ => (t("Add friend"), "fluxctrl-friends-symbolic", "POST", t("Friend request sent")),
                };
                let (w, uid) = (w.clone(), uid.clone());
                let b = wide_button(icon_name, label_txt, false, move || {
                    if rel != Some(1) {
                        return relationship_action(&w, &uid, method, None, done);
                    }
                    let (w2, uid) = (w.clone(), uid.clone());
                    confirm(w.widget(), t("Remove this friend?"), t("To be friends again, one of you has to send a new friend request."), t("Remove friend"), true, move || relationship_action(&w2, &uid, method, None, done));
                });
                b.set_hexpand(true);
                other.append(&b);
            }
        };
        fill();
        crate::events::on(crate::events::Kind::Relationships, &other, move |_| fill());
        col.append(&actions);
    }
    let note_group = group(Some(t("Note")), Some(t("Only you can see this.")));
    let note = adw::EntryRow::builder().title(t("A note about this person")).text(store::with(|s| s.notes.get(user_id).cloned().unwrap_or_default())).show_apply_button(true).build();
    crate::ui::hint::fits(&note);
    let uid = user_id.to_string();
    let w = win.clone();
    note.connect_apply(move |e| {
        let (text, uid, w) = (e.text().to_string(), uid.clone(), w.clone());
        crate::rt::spawn_local(async move {
            let path = format!("/users/@me/notes/{uid}");
            if let Err(e) = session::call(move |a| async move { a.put(&path, Some(json!({"note": (!text.is_empty()).then_some(text)}))).await }).await {
                w.toast(&e.text());
            }
        });
    });
    note_group.add(&note);
    if !mine {
        col.append(&note_group);
        {
            let (w, uid) = (win.clone(), user_id.to_string());
            let b = gtk::Button::builder().label(t("Block")).css_classes(["flat", "destructive-action"]).halign(gtk::Align::Center).build();
            b.connect_clicked(move |_| {
                let (w2, uid) = (w.clone(), uid.clone());
                confirm(w.widget(), t("Block this person?"), t("They can't message you or send friend requests, and their messages stay hidden."), t("Block"), true, move || relationship_action(&w2, &uid, "PUT", Some(json!({"type": 2})), t("Blocked")));
            });
            let (b2, uid) = (b.clone(), user_id.to_string());
            let show = move || b2.set_visible(store::with(|s| s.relationships.get(&uid).map(|r| r.kind)) != Some(2));
            show();
            crate::events::on(crate::events::Kind::Relationships, &b, move |_| show());
            col.append(&b);
        }
    }
    let d = sheet(win.widget(), &display, &col);
    // Bio, roles, mutuals from the API.
    let (uid, gid, w) = (user_id.to_string(), guild_id.map(str::to_string), win.clone());
    let dw = d.downgrade();
    crate::rt::spawn_local(async move {
        let q = match &gid {
            Some(g) => format!("/users/{uid}/profile?guild_id={g}&with_mutual_guilds=true&with_mutual_friends=true"),
            None => format!("/users/{uid}/profile?with_mutual_guilds=true&with_mutual_friends=true"),
        };
        let Ok(v) = session::get(q).await else { return };
        if dw.upgrade().is_none() {
            return;
        }
        let up = &v["user_profile"];
        let gp = &v["guild_member_profile"];
        let pick = |k: &str| gp[k].as_str().filter(|s| !s.is_empty()).or(up[k].as_str()).map(str::to_string);
        if let Some(p) = pick("pronouns") {
            details.append(&label(&p, &["dim-label"]));
        }
        if let Some(bio) = pick("bio") {
            let g = group(Some(t("About me")), None);
            let mut ctx = crate::ui::markdown::Ctx::new(gid.as_deref(), false);
            let l = gtk::Label::builder().wrap(true).xalign(0.0).margin_start(16).margin_end(16).margin_top(12).margin_bottom(12).build();
            l.set_markup(&crate::ui::markdown::to_markup(&bio, &mut ctx));
            let (w, g2, d) = (w.clone(), gid.clone(), dw.clone());
            crate::ui::message::opens(&l, &bio, gid.clone(), move |uri| {
                // (A channel opens in the window, below this sheet.)
                if let (true, Some(d)) = (uri.starts_with("channel:"), d.upgrade()) {
                    d.close();
                }
                crate::ui::chat::open_link(&w, g2.as_deref(), uri);
                glib::Propagation::Stop
            });
            let card = gtk::Box::builder().css_classes(["card"]).build();
            card.append(&l);
            g.add(&card);
            details.append(&g);
        }
        if let Some(g) = &gid {
            let roles: Vec<(String, u32)> = store::with(|s| {
                let mine: Vec<String> = v["guild_member"]["roles"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).or_else(|| s.member(g, &uid).map(|m| m.roles.clone())).unwrap_or_default();
                let mut r: Vec<_> = s.guilds.get(g).map(|gd| gd.roles.iter().filter(|r| mine.contains(&r.id)).map(|r| (r.position, r.name.clone(), r.color)).collect()).unwrap_or_default();
                r.sort_by_key(|x| std::cmp::Reverse(x.0));
                r.into_iter().map(|(_, n, c)| (n, c)).collect()
            });
            if !roles.is_empty() {
                let grp = group(Some(t("Roles")), None);
                let fb = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).column_spacing(6).row_spacing(6).build();
                for (n, c) in roles {
                    let chip = gtk::Label::builder().css_classes(["role-chip"]).ellipsize(gtk::pango::EllipsizeMode::End).tooltip_text(&n).build();
                    chip.set_markup(&format!("<span foreground=\"{}\">●</span> {}", if c == 0 { "#99AAB5".into() } else { format!("#{:06X}", c) }, glib::markup_escape_text(&n)));
                    fb.insert(&chip, -1);
                }
                grp.add(&fb);
                details.append(&grp);
            }
            if let Some(j) = v["guild_member"]["joined_at"].as_str().and_then(crate::ui::util::parse_iso) {
                details.append(&label(&f("Member since {date}", &[("date", &crate::ui::util::day(j))]), &["caption", "dim-label"]));
            }
        }
        let mutual: Vec<String> = v["mutual_guilds"].as_array().into_iter().flatten().filter_map(|g| g["id"].as_str()).map(|g| store::with(|s| s.guild_name(g))).filter(|n| !n.is_empty()).collect();
        if !mutual.is_empty() {
            details.append(&label(&f("Communities you share: {list}", &[("list", &mutual.join(", "))]), &["caption", "dim-label"]));
        }
        let _ = &w;
    });
}
