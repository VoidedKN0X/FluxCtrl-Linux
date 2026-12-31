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
    let before = store::with_mut(|s| std::mem::replace(&mut s.status, status.to_string()));
    events::emit(&events::Event::Me);
    let (w, st) = (win.clone(), status.to_string());
    let (new, stays) = (st.clone(), session::stays());
    crate::rt::spawn_local(async move {
        if let Err(e) = session::call(move |a| async move { a.patch("/users/@me/settings", &json!({"status": st})).await }).await {
            // Not taken: the one from before again, unless it was changed once more meanwhile.
            if stays() && store::with(|s| s.status == new) {
                if let Some(gw) = session::current().and_then(|s| s.gateway()) {
                    gw.presence(&before, None);
                }
                store::with_mut(|s| s.status = before);
                events::emit(&events::Event::Me);
            }
            w.toast(&e.text());
        }
    });
}

fn my_custom_status() -> crate::api::types::CustomStatus {
    store::with(|s| serde_json::from_value(s.user_settings["custom_status"].clone()).unwrap_or_default())
}

/// When an own status goes away by itself.
#[derive(Clone, Copy, PartialEq)]
enum Ends {
    /// As it was set before.
    Kept,
    Never,
    Minutes(i64),
    Midnight,
}

/// The end in seconds since 1970, chosen at `now`; `before`: the one it had.
fn status_end(ends: Ends, now: i64, before: Option<i64>, zone: &gtk::glib::TimeZone) -> Option<i64> {
    match ends {
        Ends::Kept => before,
        Ends::Never => None,
        Ends::Minutes(m) => Some(now + m * 60),
        Ends::Midnight => {
            let d = gtk::glib::DateTime::from_unix_utc(now).and_then(|d| d.to_timezone(zone)?.add_days(1));
            d.and_then(|d| gtk::glib::DateTime::new(zone, d.year(), d.month(), d.day_of_month(), 0, 0, 0.0)).ok().map(|d| d.to_unix())
        }
    }
}

/// An emoji, a short line and when it goes away by itself.
fn custom_status_dialog(win: &Window) {
    let cur = my_custom_status();
    let cur = if cur.shown().is_some() { cur } else { Default::default() };
    let d = adw::AlertDialog::new(Some(t("Custom status")), None);
    let col = vbox(12);
    let line = hbox(8);
    let emoji = gtk::Entry::builder().text(cur.emoji_name.as_deref().unwrap_or_default()).max_length(if cur.emoji_id.is_some() { 64 } else { 8 }).width_chars(3).max_width_chars(3).placeholder_text("🙂").tooltip_text(t("Emoji")).input_hints(gtk::InputHints::EMOJI).build();
    crate::ui::hint::fits(&emoji);
    let text = gtk::Entry::builder().text(cur.text.as_deref().unwrap_or_default()).max_length(128).hexpand(true).placeholder_text(t("What's up?")).build();
    crate::ui::hint::fits(&text);
    line.append(&emoji);
    line.append(&text);
    col.append(&line);
    // One that ends keeps its end until another one is chosen.
    let before = cur.expires_at.as_deref().and_then(crate::ui::util::parse_iso).filter(|e| *e > crate::data::now());
    let kept = before.map(|e| (crate::ui::util::until(e), Ends::Kept));
    let others = [(t("Don't clear"), Ends::Never), (t("30 minutes"), Ends::Minutes(30)), (t("1 hour"), Ends::Minutes(60)), (t("4 hours"), Ends::Minutes(240)), (t("Today"), Ends::Midnight)];
    let ends: Vec<(String, Ends)> = kept.into_iter().chain(others.map(|(n, e)| (n.to_string(), e))).collect();
    let chosen = std::rc::Rc::new(std::cell::Cell::new(ends[0].1));
    let chips = adw::WrapBox::builder().child_spacing(6).line_spacing(6).build();
    let mut first: Option<gtk::ToggleButton> = None;
    for (name, end) in ends {
        let b = gtk::ToggleButton::builder().label(&name).css_classes(["chip-toggle"]).build();
        match &first {
            Some(g) => b.set_group(Some(g)),
            None => {
                b.set_active(true);
                first = Some(b.clone());
            }
        }
        let c = chosen.clone();
        b.connect_toggled(move |b| {
            if b.is_active() {
                c.set(end);
            }
        });
        chips.append(&b);
    }
    col.append(&chips);
    d.set_extra_child(Some(&col));
    d.set_focus(Some(&text));
    d.add_response("cancel", t("Cancel"));
    if cur.shown().is_some() {
        d.add_response("clear", t("Clear status"));
        d.set_response_appearance("clear", adw::ResponseAppearance::Destructive);
    }
    d.add_response("ok", t("Save"));
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    let w = win.clone();
    d.connect_response(None, move |_, r| {
        if r != "ok" && r != "clear" {
            return;
        }
        let (mut tx, mut em) = (text.text().trim().to_string(), emoji.text().trim().to_string());
        // Words typed in the emoji's place are the text (a custom emoji set elsewhere has a name in letters).
        if cur.emoji_name.as_deref() != Some(em.as_str()) && em.chars().any(char::is_alphabetic) {
            tx = format!("{em} {tx}").trim().to_string();
            em.clear();
        }
        let custom = if r == "clear" || (tx.is_empty() && em.is_empty()) {
            serde_json::Value::Null
        } else {
            let at = status_end(chosen.get(), crate::data::now(), before, &gtk::glib::TimeZone::local());
            let ends = at.and_then(|s| gtk::glib::DateTime::from_unix_utc(s).ok()?.format("%Y-%m-%dT%H:%M:%SZ").ok()).map(|s| s.to_string());
            // (A custom emoji set elsewhere stays when you leave it.)
            let id = cur.emoji_id.clone().filter(|_| cur.emoji_name.as_deref() == Some(em.as_str()));
            json!({"text": (!tx.is_empty()).then_some(tx), "emoji_name": (!em.is_empty()).then_some(em), "emoji_id": id, "expires_at": ends})
        };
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
    let (me, status, custom, server) = store::with(|s| (s.me.clone(), s.status_of(&s.me.id), serde_json::from_value::<crate::api::types::CustomStatus>(s.user_settings["custom_status"].clone()).ok().and_then(|c| c.shown()), session::current().map(|x| crate::ui::util::host(&x.account.instance.origin)).unwrap_or_default()));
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
    foot.append(&gtk::Label::builder().label(t("GOOGLE-FREE · TELEMETRY-FREE · ARM64")).justify(gtk::Justification::Center).wrap(true).css_classes(["footer-badges"]).build());
    foot.append(&gtk::Label::builder().label(f("FluxCtrl {version} · VKNXWorks", &[("version", &env!("CARGO_PKG_VERSION"))])).justify(gtk::Justification::Center).wrap(true).css_classes(["mono", "dim-label"]).build());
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
    adw::NavigationPage::builder().title(t("You")).child(&tv).build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn when_a_status_goes_away() {
        let zone = gtk::glib::TimeZone::from_identifier(Some("+01:00")).unwrap();
        // 28 March 2026, 20:15.
        let now = 1_774_725_300;
        assert_eq!(status_end(Ends::Never, now, Some(5), &zone), None);
        assert_eq!(status_end(Ends::Kept, now, Some(5), &zone), Some(5));
        assert_eq!(status_end(Ends::Minutes(30), now, Some(5), &zone), Some(now + 1800));
        assert_eq!(status_end(Ends::Midnight, now, None, &zone), Some(now + 3 * 3600 + 45 * 60));
        // At midnight itself: the whole day.
        let night = now + 3 * 3600 + 45 * 60;
        assert_eq!(status_end(Ends::Midnight, night, None, &zone), Some(night + 86400));
    }
}
