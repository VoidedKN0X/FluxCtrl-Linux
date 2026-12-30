// SPDX-License-Identifier: GPL-3.0-only
//! Settings: the look, privacy and security with the app lock, the service, permissions, and backing
//! up and restoring the settings.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::data::backup::{self, BackupError};
use crate::data::lock;
use crate::data::settings::{self, LOCK_TIMEOUTS};
use crate::events::{self, Event, Kind};
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::widgets::*;
use crate::ui::window::Window;

pub fn sub_page(title: &str, _tag: &str, child: &impl IsA<gtk::Widget>) -> adw::NavigationPage {
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&BackBar::new(title, None, None).hb);
    tv.set_content(Some(child));
    adw::NavigationPage::builder().title(title).child(&tv).build()
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let col = column();
    build(win, &col);
    let page = sub_page(t("Settings"), "settings", &scrolled(&col));
    for e in [Kind::Settings, Kind::Lock] {
        let (w, c) = (win.clone(), col.clone());
        events::on(e, &col, move |_| rebuild_keeping_scroll(&w, &c));
    }
    // Back from the app PIN's pages: the lock's own rows, and the switch as it really is.
    let (w, c, first) = (win.clone(), col.downgrade(), std::cell::Cell::new(true));
    page.connect_showing(move |_| {
        if !first.replace(false) {
            if let Some(c) = c.upgrade() {
                rebuild_keeping_scroll(&w, &c);
            }
        }
    });
    page
}

fn rebuild_keeping_scroll(win: &Window, c: &gtk::Box) {
    let sc = c.ancestor(gtk::ScrolledWindow::static_type()).and_then(|s| s.downcast::<gtk::ScrolledWindow>().ok());
    let v = sc.as_ref().map(|s| s.vadjustment().value());
    clear(c);
    build(win, c);
    if let (Some(s), Some(v)) = (sc, v) {
        glib::idle_add_local_once(move || s.vadjustment().set_value(v));
    }
}

/// A row that shows its current choice and picks another in a bottom sheet.
fn choice<T: Clone + PartialEq + 'static>(win: &Window, title: &str, icon_name: &str, options: Vec<(T, String)>, selected: T, on: impl Fn(T) + 'static) -> adw::ActionRow {
    let current = options.iter().find(|(v, _)| *v == selected).map(|(_, n)| n.clone()).unwrap_or_default();
    let (w, title2) = (win.clone(), title.to_string());
    let on = Rc::new(on);
    nav_row(title, Some(&current), Some(icon_name), move || {
        let on = on.clone();
        choice_sheet(w.widget(), &title2, options.clone(), Some(selected.clone()), move |v| on(v));
    })
}

pub fn theme_name(k: &str) -> &'static str {
    match k {
        "light" => t("Light"),
        "dark" => t("Dark"),
        "black" => t("Pure black"),
        _ => t("Follow system"),
    }
}

pub fn lock_timeout_label(s: i64) -> &'static str {
    match s {
        0 => t("As soon as you leave the app"),
        60 => t("After 1 minute away"),
        300 => t("After 5 minutes away"),
        900 => t("After 15 minutes away"),
        3600 => t("After 1 hour away"),
        _ => t("Only when the app restarts"),
    }
}

fn build(win: &Window, col: &gtk::Box) {
    let s = settings::load();

    // ----- Appearance -----
    let g = group(Some(t("Appearance")), None);
    g.add(&choice(win, t("Theme"), "weather-clear-night-symbolic", crate::theme::CHOICES.iter().map(|(k, _)| (k.to_string(), theme_name(k).to_string())).collect(), s.theme.clone(), |c| {
        settings::update(|s| s.theme = c.clone());
        crate::theme::apply(&c);
    }));
    g.add(&switch_row(t("Compact messages"), Some(t("No pictures next to messages")), Some("view-list-symbolic"), s.compact, |on| {
        settings::update(|s| s.compact = on);
    }));
    g.add(&switch_row(t("24-hour clock"), None, Some("alarm-symbolic"), s.clock_24h, |on| {
        settings::update(|s| s.clock_24h = on);
    }));
    col.append(&g);

    // ----- Chats -----
    let g = group(Some(t("Chats")), None);
    g.add(&switch_row(t("Enter sends"), Some(t("Otherwise Enter starts a new line and the arrow sends")), Some("document-send-symbolic"), s.enter_sends, |on| {
        settings::update(|s| s.enter_sends = on);
    }));
    g.add(&switch_row(t("Show when you're typing"), None, Some("document-edit-symbolic"), s.send_typing, |on| {
        settings::update(|s| s.send_typing = on);
    }));
    g.add(&switch_row(t("Link previews"), Some(t("Previews and rich embeds under messages")), Some("fluxctrl-link-symbolic"), s.embeds, |on| {
        settings::update(|s| s.embeds = on);
    }));
    g.add(&choice(win, t("Load pictures"), "image-x-generic-symbolic", vec![("always", t("Always").to_string()), ("wifi", t("Not on mobile data").to_string()), ("tap", t("Only when tapped").to_string())], s.media(), |c| {
        settings::update(|s| s.set_media(c));
    }));
    g.add(&switch_row(t("Show spoilers and sensitive media"), Some(t("Without tapping them first")), Some("view-reveal-symbolic"), s.reveal_spoilers, |on| {
        settings::update(|s| s.reveal_spoilers = on);
    }));
    col.append(&g);

    notifications_group(win, col, &s);
    privacy_group(win, col, &s);

    // ----- Permissions -----
    let g = group(Some(t("Permissions")), None);
    g.add(&row(t("Notifications"), Some(t("Allowed: Phosh shows FluxCtrl's notifications on the lock screen and in the drawer")), Some("preferences-system-notifications-symbolic")));
    g.add(&row(t("Microphone and camera"), Some(t("Asked for by the call window when a call starts")), Some("audio-input-microphone-symbolic")));
    col.append(&g);

    backup_group(win, col);
}

fn notifications_group(win: &Window, col: &gtk::Box, s: &settings::Settings) {
    let g = group(Some(t("Notifications")), Some(t("What notifies follows your notification settings on the server: per community, channel and conversation, from their menus.")));
    g.add(&switch_row(t("Notifications"), None, Some("preferences-system-notifications-symbolic"), s.notifications, |on| {
        settings::update(|s| s.notifications = on);
        crate::background_changed();
    }));
    if s.notifications {
        g.add(&switch_row(t("Show message text"), Some(t("Otherwise notifications only say there's a new message")), Some("view-reveal-symbolic"), s.previews, |on| {
            settings::update(|s| s.previews = on);
        }));
        g.add(&switch_row(t("Ring for calls"), Some(t("Incoming calls ring with the phone's ringtone")), Some("call-start-symbolic"), s.ring, |on| {
            settings::update(|s| s.ring = on);
        }));
        let w = win.clone();
        g.add(&nav_row(t("Direct messages"), Some(t("Mute all direct messages")), Some("fluxctrl-chat-symbolic"), move || crate::ui::notif::dm_sheet(&w)));
    }
    col.append(&g);
    if !s.notifications {
        return;
    }
    let handed = crate::ntfyctrl::in_use();
    let g = group(Some(t("With FluxCtrl closed")), Some(if handed { t("NtfyCtrl holds the push topic: FluxCtrl doesn't stay running.") } else { t("Staying connected keeps FluxCtrl running in the background (about as much as an open app). Push through ntfy needs a public ntfy server the Fluxer server can reach, and Fluxer's push service on that server.") }));
    g.add(&switch_row(t("Run in the background"), Some(t("Notifications while FluxCtrl is closed. Off: nothing runs and nothing notifies until you open it again")), Some("preferences-system-time-symbolic"), s.run_in_background, |on| {
        let s = settings::update(|s| s.run_in_background = on);
        if let Some(sess) = crate::session::current() {
            if on && s.push {
                crate::notify::push_start(&sess);
            } else if !on {
                crate::notify::push_stop(&sess, false);
            }
        }
        crate::background_changed();
    }));
    g.add(&switch_row(t("Stay connected"), Some(t("FluxCtrl keeps its connection to Fluxer and notifies right away")), Some("network-transmit-receive-symbolic"), s.background && !s.push, |on| {
        settings::update(|s| {
            s.background = on;
            if on {
                s.push = false;
            }
        });
        crate::background_changed();
    }));
    let w = win.clone();
    let push = switch_row(t("Push through ntfy"), Some(t("Fluxer sends encrypted notifications to an ntfy topic only this phone knows (UnifiedPush)")), Some("fluxctrl-bell-symbolic"), s.push, move |on| {
        settings::update(|s| {
            s.push = on;
            if on {
                s.background = false;
                if s.ntfy_topic.is_empty() {
                    s.ntfy_topic = crate::notify::new_topic();
                }
            }
        });
        if let Some(sess) = crate::session::current() {
            if on {
                crate::notify::push_start(&sess);
            } else {
                crate::notify::push_stop(&sess, false);
            }
        }
        crate::background_changed();
        let _ = &w;
    });
    g.add(&push);
    if s.push {
        let server = adw::EntryRow::builder().title(t("ntfy server")).text(&s.ntfy_server).show_apply_button(true).build();
        crate::ui::hint::fits(&server);
        server.add_prefix(&row_tile("network-server-symbolic"));
        let w = win.clone();
        server.connect_apply(move |e| {
            let v = e.text().trim().trim_end_matches('/').to_string();
            if v.starts_with("https://") {
                settings::update(|s| s.ntfy_server = v.clone());
                if let Some(sess) = crate::session::current() {
                    crate::notify::push_start(&sess);
                }
            } else {
                w.toast(t("The address has to start with https://"));
            }
        });
        g.add(&server);
        let status = match crate::notify::push_status() {
            crate::notify::PushStatus::Active => t("Registered with Fluxer").to_string(),
            crate::notify::PushStatus::Registering => t("Registering…").to_string(),
            crate::notify::PushStatus::Failed(e) => f("Not registered: {e}", &[("e", &e)]),
            crate::notify::PushStatus::Off => t("Off").to_string(),
        };
        g.add(&row(t("Status"), Some(&status), Some("dialog-information-symbolic")));
    }
    col.append(&g);
}

fn privacy_group(win: &Window, col: &gtk::Box, s: &settings::Settings) {
    let g = group(Some(t("Privacy and security")), Some(t("FluxCtrl has no analytics or tracking. It only connects to your Fluxer server (and your ntfy server for push).")));
    let w = win.clone();
    g.add(&switch_row(t("App lock"), Some(t("Ask for an app PIN (and optionally your fingerprint) when opening FluxCtrl. Notifications keep arriving while it's locked, without message text.")), Some("system-lock-screen-symbolic"), lock::enabled(), move |on| {
        if on {
            crate::ui::lock::enable(&w);
        } else {
            crate::ui::lock::disable(&w);
        }
    }));
    if lock::enabled() {
        let w = win.clone();
        g.add(&nav_row(t("Change app PIN"), Some(&f("At least {n} digits, separate from your phone's PIN", &[("n", &lock::PIN_MIN)])), Some("dialog-password-symbolic"), move || crate::ui::lock::change(&w)));
        let fp_on = lock::fingerprint_enabled();
        let fp = switch_row(t("Unlock with fingerprint"), Some(t("Your fingerprint, checked by the phone itself. The PIN is still needed after a restart and every 72 hours.")), Some("auth-fingerprint-symbolic"), fp_on, {
            let w = win.clone();
            move |on| {
                if !on {
                    rt::spawn_local(async { rt::run(lock::disable_fingerprint()).await });
                    return;
                }
                // (Left without the PIN: this page is built again, with the row off.)
                let w2 = w.clone();
                crate::ui::lock::before_fingerprint(&w, Rc::new(move |at| {
                    if lock::locks() != at {
                        return;
                    }
                    // Confirm your fingerprint once before it can unlock.
                    let w = w2.clone();
                    w.toast(t("Touch the fingerprint sensor"));
                    rt::spawn_local(async move {
                        let ok = crate::ui::lock::turn_on_fingerprint(&w, at).await;
                        if lock::locks() != at {
                            return;
                        }
                        if !ok {
                            w.toast(t("Couldn't set up fingerprint unlock"));
                        }
                        events::emit(&Event::Settings);
                    });
                }));
            }
        });
        if !fp_on {
            let fp2 = fp.clone();
            fp.set_sensitive(false);
            rt::spawn_local(async move {
                let have = crate::data::fprint::available().await;
                fp2.set_sensitive(have);
                if !have {
                    fp2.set_subtitle(t("Set up a fingerprint on this phone first"));
                }
            });
        }
        g.add(&fp);
        g.add(&choice(win, t("Lock again"), "alarm-symbolic", LOCK_TIMEOUTS.iter().map(|s| (*s, lock_timeout_label(*s).to_string())).collect(), s.lock_timeout, |v| {
            settings::update(|s| s.lock_timeout = v);
        }));
    }
    // As on Android, the look's two switches sit at the end of this group.
    g.add(&switch_row(t("Colour from wallpaper"), Some(t("Use your wallpaper's colour as the accent instead of this app's own")), Some("preferences-color-symbolic"), s.wallpaper_colour, |on| {
        let s = settings::update(|s| s.wallpaper_colour = on);
        crate::theme::set_options(s.wallpaper_colour, s.reduce_transparency);
    }));
    g.add(&switch_row(t("Reduce transparency"), Some(t("Solid panels instead of glass, nothing blurred")), Some("view-restore-symbolic"), s.reduce_transparency, |on| {
        let s = settings::update(|s| s.reduce_transparency = on);
        crate::theme::set_options(s.wallpaper_colour, s.reduce_transparency);
    }));
    col.append(&g);
}

fn backup_group(win: &Window, col: &gtk::Box) {
    let g = group(Some(t("Back up and restore")), Some(t("Never in the file: your sign-in, the push keys, the app PIN or your messages.")));
    let w = win.clone();
    g.add(&action_row(t("Save settings to a file"), Some(t("The look, chats, notifications, the app lock's timing and your server")), Some("document-save-symbolic"), move || export(&w)));
    let w = win.clone();
    g.add(&action_row(t("Restore settings from a file"), Some(t("Shows what's in the file first")), Some("document-open-symbolic"), move || {
        lock::expect_return();
        let d = gtk::FileDialog::builder().modal(true).build();
        let w2 = w.clone();
        d.open(Some(w.widget()), gio::Cancellable::NONE, move |res| {
            let Ok(file) = res else { return };
            let w3 = w2.clone();
            rt::spawn_local(async move {
                let r = rt::thread(move || -> Result<String, BackupError> {
                    let s = file.read(gio::Cancellable::NONE).map_err(|_| BackupError::NotValid)?;
                    let mut out = vec![];
                    loop {
                        let b = s.read_bytes(16384, gio::Cancellable::NONE).map_err(|_| BackupError::NotValid)?;
                        if b.is_empty() {
                            break;
                        }
                        out.extend_from_slice(&b);
                        if out.len() > backup::MAX_BYTES {
                            return Err(BackupError::NotValid);
                        }
                    }
                    Ok(String::from_utf8_lossy(&out).to_string())
                })
                .await;
                let Ok(text) = r else {
                    w3.toast(t("Couldn't read the file"));
                    return;
                };
                match backup::parse(&text) {
                    Err(BackupError::TooNew) => w3.toast(t("This file is from a newer FluxCtrl. Update the app first.")),
                    Err(BackupError::NotValid) => w3.toast(t("This isn't a FluxCtrl settings file")),
                    Ok(c) => restore_question(&w3, c),
                }
            });
        });
    }));
    col.append(&g);
}

fn export(win: &Window) {
    lock::expect_return();
    let fd = gtk::FileDialog::builder().initial_name(format!("fluxctrl-settings-{}.json", crate::ui::util::today_iso())).modal(true).build();
    let w = win.clone();
    fd.save(Some(win.widget()), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        let w2 = w.clone();
        rt::spawn_local(async move {
            let ok = rt::thread(move || {
                let now = glib::DateTime::now_local().ok().and_then(|d| d.format_iso8601().ok()).map(|s| s.to_string()).unwrap_or_default();
                let text = backup::export(&now);
                file.replace_contents(text.as_bytes(), None, false, gio::FileCreateFlags::REPLACE_DESTINATION, gio::Cancellable::NONE).is_ok()
            })
            .await;
            w2.toast(if ok { t("Settings saved") } else { t("Couldn't save the file") });
        });
    });
}

fn restore_question(win: &Window, c: backup::Contents) {
    let when = if c.created_at.is_empty() { "?".to_string() } else { c.created_at.clone() };
    let body = f("Saved on {date}.\n\nYour settings are replaced; the app lock never waits longer than now.", &[("date", &when)]);
    let w = win.clone();
    let c = std::sync::Arc::new(c);
    confirm(win.widget(), t("Restore these settings?"), &body, t("Restore"), false, move || {
        let (w, c) = (w.clone(), c.clone());
        rt::spawn_local(async move {
            let c2 = c.clone();
            rt::thread(move || backup::restore(&c2)).await;
            let s = settings::load();
            crate::theme::apply(&s.theme);
            crate::theme::set_options(s.wallpaper_colour, s.reduce_transparency);
            events::emit(&Event::Settings);
            w.toast(t("Settings restored."));
        });
    });
}
