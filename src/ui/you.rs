// SPDX-License-Identifier: GPL-3.0-only
//! You, opened from your picture: your account (picture, names, status and custom status), the
//! server you're on, Settings, signing out, the About section every Ctrl app ends with, and Support.

use adw::prelude::*;
use serde_json::json;

use crate::events::{self, Kind};
use crate::i18n::{f, t};
use crate::session;
use crate::store;
use crate::ui::widgets::*;
use crate::ui::window::Window;

const SPONSOR_URL: &str = "https://github.com/sponsors/VoidedKN0X";
const REPO_URL: &str = "https://github.com/VoidedKN0X/FluxCtrl-Linux";
const ISSUES_URL: &str = "https://github.com/VoidedKN0X/FluxCtrl-Linux/issues";
const LICENCE_URL: &str = "https://www.gnu.org/licenses/gpl-3.0.html";
const FLUXER_URL: &str = "https://github.com/fluxerapp/fluxer";

/// For checking screens on a device (FLUXCTRL_PAGE): steps like `you`, `settings`, `friends`,
/// `guild:<id>`, `chat:<id>`, `members:<guild>`, `profile:<user>`, `pins:<channel>`,
/// `search:<guild>`, `threads:<channel>`, `emoji`, `newdm`, `join`, `lockon`.
pub fn open_named(w: &Window, name: &str) {
    match name {
        "you" => w.push(&page(w)),
        "settings" => w.push(&crate::ui::settings::page(w)),
        "settings:end" => {
            let p = crate::ui::settings::page(w);
            w.push(&p);
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || {
                let mut c = p.child();
                while let Some(x) = c {
                    if let Ok(s) = x.clone().downcast::<gtk::ScrolledWindow>() {
                        let a = s.vadjustment();
                        a.set_value(a.upper());
                        break;
                    }
                    c = x.first_child().or_else(|| x.last_child());
                }
            });
        }
        "friends" => w.push(&crate::ui::friends::page(w)),
        "newdm" => crate::ui::friends::new_message(w),
        "join" => crate::ui::guilds::join_dialog(w),
        "emoji" => crate::ui::emoji::pick(w, w.widget().upcast_ref(), None, |_| {}),
        n if n.starts_with("tab:") => crate::ui::home::select_tab(&n[4..]),
        n if n.starts_with("guild:") => w.push(&crate::ui::guilds::guild_page(w, &n[6..])),
        n if n.starts_with("chat:") => crate::ui::chat::open(w, &n[5..], false),
        n if n.starts_with("members:") => w.push(&crate::ui::members::guild_page(w, &n[8..], None)),
        n if n.starts_with("profile:") => crate::ui::profile::show(w, &n[8..], None),
        n if n.starts_with("pins:") => w.push(&crate::ui::pins::page(w, &n[5..])),
        n if n.starts_with("threads:") => w.push(&crate::ui::threads::list_page(w, &n[8..])),
        n if n.starts_with("search:") => w.push(&crate::ui::search::page(w, Some(n[7..].to_string()), None)),
        n if n.starts_with("notif:") => crate::ui::notif::guild_sheet(w, &n[6..]),
        n if n.starts_with("viewer:") => crate::ui::viewer::open(w, &n[7..], "picture.png"),
        n if n.starts_with("send:") => {
            if let Some((c, text)) = n[5..].split_once(':') {
                crate::ui::chat::test_send(c, text);
            }
        }
        n if n.starts_with("menu:") => crate::ui::chat::test_menu(&n[5..]),
        n if ["react:", "upload:", "edit:", "delete:"].iter().any(|p| n.starts_with(p)) => {
            let (kind, rest) = n.split_once(':').unwrap_or_default();
            let (c, arg) = rest.split_once(':').unwrap_or((rest, ""));
            crate::ui::chat::test_action(kind, c, arg);
        }
        n if n.starts_with("chansheet:") => {
            if let Some(c) = store::with(|s| s.channel(&n[10..]).cloned()) {
                crate::ui::notif::channel_sheet(w, &c);
            }
        }
        "lockon" => crate::ui::lock::enable(w),
        "lockoff" => crate::ui::lock::disable(w),
        "lockchange" => crate::ui::lock::change(w),
        _ => {}
    }
}

fn set_status(win: &Window, status: &str) {
    if let Some(gw) = session::current().and_then(|s| s.gateway()) {
        gw.presence(status, None);
    }
    store::with_mut(|s| s.status = status.to_string());
    events::emit(&events::Event::Me);
    let (w, st) = (win.clone(), status.to_string());
    crate::rt::spawn_local(async move {
        if let Err(e) = session::call(move |a| async move { a.patch("/users/@me/settings", &json!({"status": st})).await }).await {
            w.toast(&e.text());
        }
    });
}

fn custom_status_dialog(win: &Window) {
    let cur = store::with(|s| s.user_settings["custom_status"]["text"].as_str().map(str::to_string)).unwrap_or_default();
    let d = adw::AlertDialog::new(Some(t("Custom status")), Some(t("A short line under your name. Leave it empty to clear it.")));
    let e = gtk::Entry::builder().text(&cur).max_length(128).build();
    d.set_extra_child(Some(&e));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", t("Save"))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    let w = win.clone();
    d.connect_response(None, move |_, r| {
        if r != "ok" {
            return;
        }
        let text = e.text().trim().to_string();
        let custom = if text.is_empty() { serde_json::Value::Null } else { json!({"text": text}) };
        if let Some(gw) = session::current().and_then(|s| s.gateway()) {
            let st = store::with(|s| s.status_of(&s.me.id));
            gw.presence(&st, Some(custom.clone()));
        }
        let w = w.clone();
        crate::rt::spawn_local(async move {
            if let Err(e) = session::call(move |a| async move { a.patch("/users/@me/settings", &json!({"custom_status": custom})).await }).await {
                w.toast(&e.text());
            }
        });
    });
    d.present(Some(win.widget()));
}

fn status_name(s: &str) -> &'static str {
    match s {
        "idle" => t("Away"),
        "dnd" => t("Do not disturb"),
        "invisible" => t("Invisible"),
        _ => t("Online"),
    }
}

fn build(win: &Window, col: &gtk::Box) {
    clear(col);
    let head = ctrl_label(t("Profile"));
    head.set_margin_start(8);
    col.append(&head);
    let (me, status, custom, server) = store::with(|s| (s.me.clone(), s.status_of(&s.me.id), s.user_settings["custom_status"]["text"].as_str().map(str::to_string), session::current().map(|x| crate::ui::util::host(&x.account.instance.origin)).unwrap_or_default()));
    let card = hbox(16);
    card.set_margin_top(10);
    card.set_margin_bottom(14);
    card.set_margin_start(4);
    if me.id.is_empty() {
        card.append(&gtk::Box::builder().css_classes(["avatar-tile"]).build());
    } else {
        card.append(&crate::ui::chats::with_status(&crate::ui::images::user_avatar(&me.id, None, 68), &me.id));
    }
    let who = vbox(4);
    who.set_valign(gtk::Align::Center);
    who.append(&gtk::Label::builder().label(me.display()).xalign(0.0).wrap(true).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["title-2"]).build());
    who.append(&label(&[me.tag(), server.clone()].join(" · "), &["mono", "dim-label"]));
    if let Some(c) = &custom {
        who.append(&label(c, &["caption"]));
    }
    card.append(&who);
    col.append(&card);

    let g = group(Some(t("Account")), None);
    let w = win.clone();
    let st = status.clone();
    g.add(&nav_row(t("Status"), Some(status_name(&status)), Some("user-available-symbolic"), move || {
        let w2 = w.clone();
        choice_sheet(w.widget(), t("Status"), ["online", "idle", "dnd", "invisible"].iter().map(|s| (s.to_string(), status_name(s).to_string())).collect(), Some(st.clone()), move |s| set_status(&w2, &s));
    }));
    let w = win.clone();
    g.add(&nav_row(t("Custom status"), Some(custom.as_deref().unwrap_or(t("None"))), Some("document-edit-symbolic"), move || custom_status_dialog(&w)));
    let w = win.clone();
    g.add(&nav_row(t("Friends"), None, Some("fluxctrl-friends-symbolic"), move || w.push(&crate::ui::friends::page(&w))));
    let w = win.clone();
    g.add(&nav_row(t("Edit profile on the web"), Some(t("Picture, banner, bio and account security")), Some("web-browser-symbolic"), move || {
        if let Some(a) = session::api() {
            open_uri(w.widget(), &format!("{}/channels/@me", a.instance.webapp));
        }
    }));
    let w = win.clone();
    let out = action_row(t("Sign out"), Some(&f("Ends this session on {server}", &[("server", &server)])), Some("system-log-out-symbolic"), move || {
        let w2 = w.clone();
        confirm(w.widget(), t("Sign out?"), t("FluxCtrl forgets this account on this phone and ends its session on the server."), t("Sign out"), true, move || {
            session::sign_out();
            crate::background_changed();
            w2.show_main();
        });
    });
    g.add(&out);
    col.append(&g);

    let g = group(Some(t("App")), None);
    let w = win.clone();
    g.add(&nav_row(t("Settings"), Some(t("Appearance, chats, notifications, privacy and security, backups")), Some("fluxctrl-tune-symbolic"), move || w.push(&crate::ui::settings::page(&w))));
    col.append(&g);

    let g = group(Some(t("About")), Some(t("FluxCtrl is an independent client written from Fluxer's public API documentation. Fluxer itself is free software by its own authors under the AGPL 3.0; FluxCtrl contains none of its code.")));
    let w = win.clone();
    g.add(&nav_row(t("Report a bug"), Some(t("Found a problem or have an idea? Open an issue on GitHub")), Some("fluxctrl-bug-symbolic"), move || open_uri(w.widget(), ISSUES_URL)));
    let w = win.clone();
    g.add(&nav_row(t("Source code"), Some("github.com/VoidedKN0X/FluxCtrl-Linux"), Some("fluxctrl-code-symbolic"), move || open_uri(w.widget(), REPO_URL)));
    let w = win.clone();
    let lic = action_row(t("Licence"), Some(t("GNU General Public License v3.0")), Some("fluxctrl-gavel-symbolic"), move || open_uri(w.widget(), LICENCE_URL));
    lic.add_suffix(&gtk::Label::builder().label("GPL-3.0").css_classes(["mono", "dim-label"]).build());
    g.add(&lic);
    let w = win.clone();
    g.add(&nav_row(t("Fluxer"), Some("github.com/fluxerapp/fluxer · AGPL-3.0"), Some("fluxctrl-chat-symbolic"), move || open_uri(w.widget(), FLUXER_URL)));
    col.append(&g);

    let foot = vbox(12);
    foot.set_margin_top(18);
    let w = win.clone();
    foot.append(&wide_button("fluxctrl-heart-symbolic", t("Support FluxCtrl"), true, move || open_uri(w.widget(), SPONSOR_URL)));
    foot.append(&gtk::Label::builder().label(t("FluxCtrl is free and open source. Sponsor development on GitHub")).justify(gtk::Justification::Center).wrap(true).css_classes(["dim-label", "caption"]).build());
    foot.append(&gtk::Label::builder().label("GOOGLE-FREE · TELEMETRY-FREE · ARM64").justify(gtk::Justification::Center).wrap(true).css_classes(["footer-badges"]).build());
    foot.append(&gtk::Label::builder().label(f("FluxCtrl {version} · VKNXWorks", &[("version", &env!("CARGO_PKG_VERSION"))])).css_classes(["mono", "dim-label"]).build());
    col.append(&foot);
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let col = column();
    build(win, &col);
    let (w, c) = (win.clone(), col.clone());
    events::on(Kind::Me, &col, move |_| build(&w, &c));
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&BackBar::with_icon("", None, "window-close-symbolic", t("Close"), None).hb);
    tv.set_content(Some(&scrolled(&col)));
    adw::NavigationPage::builder().title(t("You")).tag("you").child(&tv).build()
}
