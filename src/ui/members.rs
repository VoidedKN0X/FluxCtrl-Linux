// SPDX-License-Identifier: GPL-3.0-only
//! Members: a community's member list as the Gateway keeps it (grouped by hoisted role, then online
//! and offline, more as you scroll), with search; and a group's people.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::api::types::Member;
use crate::events::{self, Event, Kind};
use crate::i18n::{f, t};
use crate::session;
use crate::store;
use crate::ui::widgets::*;
use crate::ui::window::Window;

fn member_row(win: &Window, uid: &str, guild: Option<&str>) -> gtk::Widget {
    let row = hbox(12);
    row.add_css_class("member-row");
    row.append(&crate::ui::chats::with_status(&crate::ui::images::user_avatar(uid, guild, 36), uid));
    let col = vbox(0);
    col.set_valign(gtk::Align::Center);
    let (name, colour, custom, owner, bot) = store::with(|s| {
        let c = guild.and_then(|g| s.role_colour(g, uid));
        let cs = s.presences.get(uid).and_then(|p| p.custom_status.clone()).map(|c| format!("{} {}", c.emoji_name.unwrap_or_default(), c.text.unwrap_or_default()).trim().to_string()).filter(|x| !x.is_empty());
        let owner = guild.and_then(|g| s.guilds.get(g)).and_then(|g| g.props.owner_id.clone()).as_deref() == Some(uid);
        (s.name(uid, guild), c, cs, owner, s.user(uid).is_some_and(|u| u.bot))
    });
    let top = hbox(6);
    let n = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["member-name"]).build();
    match colour {
        Some(c) => n.set_markup(&format!("<span foreground=\"#{:06X}\">{}</span>", c, glib::markup_escape_text(&name))),
        None => n.set_label(&name),
    }
    top.append(&n);
    if owner {
        top.append(&icon("fluxctrl-crown-symbolic", 12, &["owner-crown"]));
    }
    if bot {
        top.append(&gtk::Label::builder().label("BOT").css_classes(["bot-tag"]).build());
    }
    col.append(&top);
    if let Some(c) = custom {
        col.append(&gtk::Label::builder().label(&c).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["chat-preview"]).build());
    }
    row.append(&col);
    let b = gtk::Button::builder().child(&row).css_classes(["flat", "row-button"]).build();
    let (w, u, g) = (win.clone(), uid.to_string(), guild.map(str::to_string));
    b.connect_clicked(move |_| crate::ui::profile::show(&w, &u, g.as_deref()));
    b.upcast()
}

fn group_title(guild: &str, id: &str, count: i64) -> String {
    let name = match id {
        "online" => t("Online").to_string(),
        "offline" => t("Offline").to_string(),
        r => store::with(|s| s.guilds.get(guild).and_then(|g| g.roles.iter().find(|x| x.id == r)).map(|x| x.name.clone())).unwrap_or_default(),
    };
    format!("{name} — {count}")
}

pub fn guild_page(win: &Window, guild_id: &str, channel_id: Option<&str>) -> adw::NavigationPage {
    let channel = channel_id.map(str::to_string).or_else(|| store::with(|s| s.guild_layout(guild_id).into_iter().flat_map(|(_, v)| v).find(|c| c.has_messages()).map(|c| c.id)));
    let col = column();
    col.set_spacing(2);
    let search = gtk::SearchEntry::builder().placeholder_text(t("Search members")).build();
    crate::ui::hint::fits(&search);
    let list = vbox(2);
    let outer = vbox(8);
    outer.append(&search);
    outer.append(&list);
    col.append(&outer);
    let upto = Rc::new(Cell::new(99u32));
    let fill: Rc<dyn Fn()> = {
        let (w, g, ch, l, s) = (win.clone(), guild_id.to_string(), channel.clone(), list.clone(), search.clone());
        Rc::new(move || {
            clear(&l);
            let q = s.text().to_lowercase();
            if !q.is_empty() {
                // Search: the members FluxCtrl knows (the Gateway is asked for more as you type).
                let mut found: Vec<(String, String)> = store::with(|st| st.guilds.get(&g).map(|gd| gd.members.keys().map(|u| (u.clone(), st.name(u, Some(&g)))).filter(|(u, n)| n.to_lowercase().contains(&q) || st.user(u).is_some_and(|x| x.username.to_lowercase().contains(&q))).collect()).unwrap_or_default());
                found.sort_by_key(|(_, n)| n.to_lowercase());
                if found.is_empty() {
                    l.append(&label(t("Nobody found"), &["dim-label"]));
                }
                for (u, _) in found.into_iter().take(100) {
                    l.append(&member_row(&w, &u, Some(&g)));
                }
                return;
            }
            let data = ch.as_ref().and_then(|c| store::with(|st| st.member_lists.get(c).cloned()));
            match data {
                Some((_, items)) if !items.is_empty() => {
                    for it in items {
                        if let Some(gr) = it.get("group") {
                            l.append(&ctrl_label(&group_title(&g, gr["id"].as_str().unwrap_or_default(), gr["count"].as_i64().unwrap_or(0))));
                        } else if let Some(m) = it.get("member") {
                            if let Some(uid) = m["user"]["id"].as_str() {
                                l.append(&member_row(&w, uid, Some(&g)));
                            }
                        }
                    }
                }
                _ => {
                    // No list from the Gateway (yet): the members FluxCtrl has seen.
                    let mut known: Vec<(String, String)> = store::with(|st| st.guilds.get(&g).map(|gd| gd.members.keys().map(|u| (u.clone(), st.name(u, Some(&g)))).collect()).unwrap_or_default());
                    known.sort_by_key(|(_, n)| n.to_lowercase());
                    for (u, _) in known {
                        l.append(&member_row(&w, &u, Some(&g)));
                    }
                }
            }
        })
    };
    fill();
    let pending = Rc::new(Cell::new(false));
    for k in [Kind::Members, Kind::Presence] {
        let (f2, p) = (fill.clone(), pending.clone());
        events::on(k, &col, move |_| {
            if p.replace(true) {
                return;
            }
            let (f2, p) = (f2.clone(), p.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                p.set(false);
                crate::ui::chats::after_menu(&f2);
            });
        });
    }
    let (f2, g) = (fill.clone(), guild_id.to_string());
    search.connect_search_changed(move |e| {
        let q = e.text().to_string();
        if q.len() >= 2 {
            if let Some(gw) = session::current().and_then(|s| s.gateway()) {
                gw.request_members(&g, &q, &[], "members");
            }
        }
        f2();
    });
    let sc = scrolled(&col);
    // Subscribe to the list and ask for more as you scroll.
    let subscribe = {
        let (g, ch, upto) = (guild_id.to_string(), channel.clone(), upto.clone());
        Rc::new(move || {
            if let (Some(gw), Some(c)) = (session::current().and_then(|s| s.gateway()), ch.as_ref()) {
                gw.subscribe_guild(&g, Some(c), Some(upto.get()));
            }
        })
    };
    subscribe();
    let (s2, upto2) = (subscribe.clone(), upto.clone());
    sc.vadjustment().connect_value_changed(move |a| {
        if a.upper() - a.page_size() - a.value() < 300.0 && upto2.get() < 900 {
            upto2.set(upto2.get() + 100);
            s2();
        }
    });
    let (count, online) = store::with(|s| s.guilds.get(guild_id).map(|g| (g.member_count, g.online_count)).unwrap_or_default());
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&BackBar::new(t("Members"), Some(&f("{n} members · {o} online", &[("n", &count), ("o", &online)])), None).hb);
    tv.set_content(Some(&sc));
    let _ = Event::Unread;
    let _: Option<Member> = None;
    adw::NavigationPage::builder().title(t("Members")).child(&tv).build()
}

pub fn group_page(win: &Window, channel_id: &str) -> adw::NavigationPage {
    let col = column();
    col.set_spacing(2);
    let ids: Vec<String> = store::with(|s| {
        let mut v: Vec<String> = s.channel(channel_id).map(|c| c.recipients.iter().map(|u| u.id.clone()).collect()).unwrap_or_default();
        v.push(s.me.id.clone());
        v
    });
    let owner = store::with(|s| s.channel(channel_id).and_then(|c| c.owner_id.clone()));
    for id in &ids {
        let r = member_row(win, id, None);
        if owner.as_deref() == Some(id.as_str()) {
            r.add_css_class("owner");
        }
        col.append(&r);
    }
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&BackBar::new(t("Members"), Some(&crate::i18n::plural(ids.len() as i64, "{n} member", "{n} members", &[])), None).hb);
    tv.set_content(Some(&scrolled(&col)));
    adw::NavigationPage::builder().title(t("Members")).child(&tv).build()
}
