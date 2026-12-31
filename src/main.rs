// SPDX-License-Identifier: GPL-3.0-only
//! FluxCtrl for Linux phones: a native client for Fluxer, the free and open chat platform
//! (GTK4/libadwaita, Fluxer's HTTP API and Gateway). Written from Fluxer's public API documentation;
//! it contains no code from Fluxer.
//!
//!   fluxctrl                  the window
//!   fluxctrl --background     no window: stays connected for notifications (or listens for push)
//!   fluxctrl --channel ID     the window at a channel (a tapped notification)
//!   fluxctrl --tab NAME       the window at a tab: chats, communities or inbox
//!   fluxctrl --invite LINK    the window, joining a community from an invite link

/// A test or debug hook from the environment (`<APP>_TAB`, …): only in builds with the
/// `testhooks` feature; release builds don't read (or contain) them.
#[macro_export]
macro_rules! hook {
    ($name:literal) => {{
        #[cfg(feature = "testhooks")]
        let v = std::env::var($name);
        #[cfg(not(feature = "testhooks"))]
        let v: Result<String, std::env::VarError> = Err(std::env::VarError::NotPresent);
        v
    }};
}

mod plain;
mod api;
mod app;
mod data;
mod events;
mod feedback;
mod haptic;
mod i18n;
mod intact;
mod notify;
mod ntfyctrl;
mod picsize;
mod rt;
mod saved;
mod session;
mod store;
mod theme;
mod ui;

use std::cell::RefCell;

use adw::prelude::*;
use gtk::{gio, glib};

use ui::window::{Pending, Window};

pub fn test_mode() -> bool {
    if !cfg!(feature = "testhooks") {
        return false;
    }
    crate::hook!("FLUXCTRL_TEST").is_ok_and(|v| v == "1")
}

/// The app id (and the keyring items' "application"); test runs (FLUXCTRL_TEST=1) have their own.
pub fn app_id() -> &'static str {
    if test_mode() { "com.vknxworks.FluxCtrl.Test" } else { "com.vknxworks.FluxCtrl" }
}

pub fn app_icon() -> &'static str {
    "com.vknxworks.FluxCtrl"
}

const HELP: &str = "Usage: fluxctrl [--background | --channel ID | --tab NAME | --invite LINK]

  --background     no window: stay connected for notifications (or listen for push)
  --channel ID     open the window at a channel
  --tab NAME       open the window at a tab: chats, communities or inbox
  --invite LINK    open the window and join a community from an invite link
";

thread_local! {
    static HOLD: RefCell<Option<gio::ApplicationHoldGuard>> = const { RefCell::new(None) };
}

/// FluxCtrl keeps running with the window closed: for its notifications (staying connected, or its
/// own push listener while NtfyCtrl doesn't hold the topic).
fn keep_running() -> bool {
    let s = data::settings::load();
    data::account::load().is_some() && s.run_in_background && s.notifications && (s.background || (s.push && !ntfyctrl::in_use()))
}

/// This program's path for desktop entries (autostart, push): never the " (deleted)" that
/// /proc/self/exe shows while an update replaces the running file.
pub fn exe_path() -> String {
    let p = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let p = p.strip_suffix(" (deleted)").unwrap_or(&p).to_string();
    if p.is_empty() { "fluxctrl".to_string() } else { p }
}

/// The login autostart entry that starts FluxCtrl in the background (no window).
fn set_autostart(on: bool) {
    // Test instances only with FLUXCTRL_TEST_AUTOSTART (and a temporary HOME).
    if test_mode() && crate::hook!("FLUXCTRL_TEST_AUTOSTART").is_err() {
        return;
    }
    let dir = glib::user_config_dir().join("autostart");
    let file = dir.join("com.vknxworks.FluxCtrl.Background.desktop");
    if !on {
        let _ = std::fs::remove_file(file);
        return;
    }
    let exe = exe_path();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(file, format!("[Desktop Entry]\nType=Application\nName=FluxCtrl (background)\nComment=Receives FluxCtrl notifications\nExec={exe} --background\nIcon=com.vknxworks.FluxCtrl\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"));
}

/// Settings or sign-in changed what runs in the background.
pub fn background_changed() {
    let keep = keep_running();
    set_autostart(keep);
    let Some(app) = app::get() else { return };
    HOLD.with(|h| {
        let mut h = h.borrow_mut();
        if keep && h.is_none() {
            *h = Some(app.hold());
        } else if !keep {
            h.take();
        }
    });
}

/// The window closed: stay (background) or go.
pub fn window_closed() {
    let s = data::settings::load();
    if keep_running() && !s.background {
        // Push mode: only the ntfy listener stays; the Gateway rests.
        session::stop(false);
    }
    if let Some(sess) = session::current() {
        sess.background.set(true);
    }
}

thread_local!(static ASKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// The keyring is being asked for the sign-in: nobody knows yet whether you're signed in.
pub(crate) fn asking() -> bool {
    ASKING.with(|a| a.get())
}

/// Starts the session from the saved account (the token comes from the keyring).
pub(crate) fn ensure_session(background: bool) {
    if session::current().is_some() {
        return;
    }
    let Some(acc) = data::account::load() else { return };
    if ASKING.with(|a| a.replace(true)) {
        return;
    }
    rt::spawn_local(async move {
        // The keyring takes longer than two seconds: the window says so (never the sign-in page).
        let answered = std::rc::Rc::new(std::cell::Cell::new(false));
        let a = answered.clone();
        glib::timeout_add_seconds_local_once(2, move || {
            if !a.get() && session::current().is_none() && !data::lock::is_locked() {
                data::account::set_silent(true);
                if let Some(w) = Window::current() {
                    w.show_main();
                }
            }
        });
        let mut pause = 5;
        let token = loop {
            let a2 = acc.clone();
            let r = rt::thread(move || data::account::token(&a2)).await;
            if let Ok(token) = r {
                break token;
            }
            // Asked again after 5 seconds, then ever less often, up to once a minute.
            data::account::set_silent(true);
            rt::run(data::account::pause(pause)).await;
            pause = (pause * 2).min(60);
        };
        answered.set(true);
        data::account::set_silent(false);
        ASKING.with(|a| a.set(false));
        // (Signed out meanwhile, or another account.)
        if session::current().is_some() || data::account::load().map(|a| a.key()) != Some(acc.key()) {
            if let Some(w) = Window::current().filter(|_| session::current().is_none()) {
                w.show_main();
            }
            return;
        }
        let waiting = token.is_none() && data::account::waiting();
        data::account::set_unreadable(token.is_none() && !waiting);
        if let Some(tok) = token {
            session::start(acc, tok, background);
        }
        // Sealed with the app lock's key: the session starts once FluxCtrl is unlocked.
        if waiting {
            return;
        }
        if let Some(w) = Window::current() {
            w.show_main();
        }
    });
}

/// Marks a channel read from a notification, with or without a running session.
fn mark_read_remote(api: api::Api, id: String) {
    rt::rt().spawn(async move {
        if let Ok(v) = api.get_value(&format!("/channels/{id}")).await {
            if let Some(last) = v["last_message_id"].as_str() {
                let _ = api.post("/read-states/ack", &serde_json::json!({"read_states": [{"channel_id": id, "message_id": last}]})).await;
            }
        }
    });
}

fn install_actions(app: &adw::Application) {
    let ty = Some(glib::VariantTy::STRING);
    let add = |name: &str, f: Box<dyn Fn(String)>| {
        let a = gio::SimpleAction::new(name, ty);
        a.connect_activate(move |_, p| {
            if let Some(s) = p.and_then(|v| v.str().map(str::to_owned)) {
                f(s);
            }
        });
        app.add_action(&a);
    };
    let a2 = app.clone();
    add("open-channel", Box::new(move |id| activate(&a2, Some(Pending::Channel(id)))));
    let a2 = app.clone();
    add("reply", Box::new(move |id| activate(&a2, Some(Pending::Reply(id)))));
    let a2 = app.clone();
    add("answer-call", Box::new(move |id| activate(&a2, Some(Pending::Answer(id)))));
    add("decline-call", Box::new(|id| ui::call::decline(&id)));
    add("mark-read", Box::new(|id| {
        notify::withdraw_channel(&id);
        if let Some(s) = session::current() {
            if store::with(|x| x.channels.contains_key(&id)) {
                s.ack(&id);
            } else {
                mark_read_remote(s.api.clone(), id);
            }
            return;
        }
        // Push mode without a session: a one-off request with the saved token.
        let Some(acc) = data::account::load() else { return };
        rt::spawn_local(async move {
            let a2 = acc.clone();
            let Ok(Some(tok)) = rt::thread(move || data::account::token(&a2)).await else { return };
            mark_read_remote(api::Api::new(acc.instance.clone(), Some(tok)), id);
        });
    }));
    let quit = gio::SimpleAction::new("quit", None);
    quit.connect_activate(|_, _| {
        if let Some(a) = app::get() {
            ui::call::leave();
            a.quit();
        }
    });
    app.add_action(&quit);
    app.set_accels_for_action("app.quit", &["<Ctrl>q"]);
}

/// Films play in software here. The phone's video chip stands still for good when a film of some sizes jumps, also to
/// start over, and GTK's player lets nobody choose. (A choice that is there already counts.)
fn films_in_software() {
    const NAME: &str = "GST_PLUGIN_FEATURE_RANK";
    const NONE: &str = "v4l2h264dec:NONE,v4l2h265dec:NONE,v4l2vp9dec:NONE";
    let there = std::env::var(NAME).unwrap_or_default();
    if !there.contains("v4l2") {
        // SAFETY: called first in main, when there is no other thread yet.
        unsafe { std::env::set_var(NAME, if there.is_empty() { NONE.into() } else { format!("{there},{NONE}") }) };
    }
}

fn main() -> glib::ExitCode {
    films_in_software();
    // The main thread owns the main context from here on: a thread that is ready before run() starts would take it otherwise, and the app wouldn't open.
    let context = gtk::glib::MainContext::default();
    let _main = context.acquire();
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--help") | Some("-h") => {
            print!("{HELP}");
            return glib::ExitCode::SUCCESS;
        }
        Some("--version") => {
            println!("fluxctrl {}", env!("CARGO_PKG_VERSION"));
            return glib::ExitCode::SUCCESS;
        }
        // Test runs only: removes the test instance's keyring items (app lock, session, push keys).
        Some("--test-forget-keys") if test_mode() => {
            rt::rt().block_on(data::lock::forget_test_items());
            if let Some(a) = data::account::load() {
                data::account::forget(&a);
            }
            return glib::ExitCode::SUCCESS;
        }
        _ => {}
    }
    data::guard::harden_process();
    let _ = rt::rt();
    // How the lock's file is, before anything is written.
    data::lock::init();
    // "Forgot PIN?": what it started is finished before anything shows.
    data::reset::finish();
    // The app lock's state in the keyring and in the app's files are brought in line, off the start
    // path (it asks the keyring). A lock that was taken off by deleting a file comes back on.
    std::thread::spawn(|| {
        let turned_on = data::lock::reconcile();
        gtk::glib::MainContext::default().invoke(move || ui::lock::settled(turned_on));
    });
    gio::resources_register_include!("fluxctrl.gresource").expect("bundled resources");
    glib::set_application_name("FluxCtrl");
    let app = adw::Application::builder().application_id(app_id()).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    app.connect_startup(|app| {
        // The phone locks its screen or goes to sleep: FluxCtrl locks with it.
        data::guard::on_screen_lock(|| {
            if data::lock::enabled() {
                match ui::window::Window::current() {
                    Some(w) => w.show_lock(),
                    None => data::lock::lock(),
                }
            }
        });
        app::set(app);
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::IconTheme::for_display(&display).add_resource_path("/com/vknxworks/FluxCtrl/icons");
        }
        let s = data::settings::load();
        let theme = crate::hook!("FLUXCTRL_THEME").unwrap_or(s.theme.clone());
        theme::init("/com/vknxworks/FluxCtrl", &theme, s.wallpaper_colour, s.reduce_transparency);
        #[cfg(feature = "testhooks")]
        ui::soak::font("FLUXCTRL_TEST_FONT");
        install_actions(app);
        ui::images::tidy();
        background_changed();
    });
    // NtfyCtrl wakes FluxCtrl with each push on its topic.
    ntfyctrl::install_action(&app, |trigger, work| {
        if let ntfyctrl::Trigger::Push { raw, .. } = trigger {
            notify::pushed(&raw);
        }
        work.finish();
    });
    app.connect_command_line(|app, cl| {
        let args: Vec<String> = cl.arguments().iter().skip(1).map(|a| a.to_string_lossy().to_string()).collect();
        let arg = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
        if args.iter().any(|a| a == "--background") {
            if Window::current().is_none() {
                ensure_session(true);
                // Push mode: the session only registers the push device; then only the listener runs.
                let s = data::settings::load();
                if s.push && !s.background {
                    glib::timeout_add_seconds_local_once(20, || {
                        if Window::current().is_none() {
                            session::stop(false);
                        }
                    });
                }
                background_changed();
            }
            return glib::ExitCode::SUCCESS;
        }
        let pending = if let Some(id) = arg("--channel") {
            Some(Pending::Channel(id))
        } else if let Some(tab) = arg("--tab").filter(|t| ["chats", "communities", "inbox"].contains(&t.as_str())) {
            Some(Pending::Tab(tab))
        } else {
            arg("--invite").map(Pending::Invite)
        };
        activate(app, pending);
        glib::ExitCode::SUCCESS
    });
    let code = app.run_with_args(&args);
    ui::call::leave();
    code
}

pub fn activate(app: &adw::Application, pending: Option<Pending>) {
    ensure_session(false);
    if let Some(s) = session::current() {
        s.foreground();
    }
    let w = match Window::current() {
        Some(w) => w,
        None => {
            let w = Window::new(app);
            if let Some(p) = pending {
                w.queue(p);
            }
            w.start();
            w.present();
            // FLUXCTRL_TEST_CLOSE=<s>: closes the window after <s> seconds, as the close button would.
            #[cfg(feature = "testhooks")]
            if let Some(secs) = crate::hook!("FLUXCTRL_TEST_CLOSE").ok().and_then(|v| v.parse::<u32>().ok()) {
                let win = w.widget().clone();
                glib::timeout_add_seconds_local_once(secs, move || win.close());
            }
            return;
        }
    };
    w.present();
    if let Some(p) = pending {
        w.open(p);
    }
}
