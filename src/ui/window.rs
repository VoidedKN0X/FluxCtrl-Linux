// SPDX-License-Identifier: GPL-3.0-only
//! The window: navigation, toasts, the app lock, signing in, and what a notification or the command
//! line asked for.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::data::lock;

/// Something to do once FluxCtrl is unlocked and signed in.
#[derive(Clone, Debug)]
pub enum Pending {
    /// A channel (a tapped notification).
    Channel(String),
    /// A channel with the keyboard ready (Reply on a notification).
    Reply(String),
    /// A tab ("chats", "communities", "inbox").
    Tab(String),
    /// Answer the call ringing in a channel.
    Answer(String),
    /// An invite link or code.
    Invite(String),
}

#[derive(Clone)]
pub struct Window(Rc<Inner>);

struct Inner {
    win: adw::ApplicationWindow,
    nav: adw::NavigationView,
    toasts: adw::ToastOverlay,
    /// The last message shown.
    said: RefCell<Option<(String, adw::Toast)>>,
    pending: RefCell<Vec<Pending>>,
    /// The channel on screen when the lock came.
    viewing: RefCell<Option<String>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Window>> = const { RefCell::new(None) };
}

impl Window {
    pub fn new(app: &adw::Application) -> Self {
        let nav = adw::NavigationView::new();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&nav));
        let win = adw::ApplicationWindow::builder().application(app).title("FluxCtrl").default_width(400).default_height(800).width_request(360).height_request(120).build();
        crate::ui::cover::install(&win, &toasts);
        crate::ui::chats::watch_press(&win);
        if crate::test_mode() {
            win.set_title(Some("FluxCtrl (test)"));
        }
        win.connect_close_request(|_| {
            lock::left_app();
            if let Some(s) = crate::session::current() {
                s.set_viewing(None);
            }
            CURRENT.with(|c| c.replace(None));
            crate::window_closed();
            glib::Propagation::Proceed
        });
        win.connect_is_active_notify(|w| {
            let Some(me) = Window::current() else { return };
            if !w.is_active() {
                lock::left_app();
            } else {
                crate::data::account::try_now();
                if lock::needs_unlock() {
                    me.show_lock();
                }
                crate::data::away::here();
                // Back in the window: the channel on screen is read now.
                if let Some(s) = crate::session::current() {
                    if let Some(c) = s.viewing() {
                        s.ack(&c);
                    }
                }
            }
        });
        // Typing in a question goes on when the window gets lower or is turned (calm.rs).
        crate::ui::calm::dialogs(&win);
        crate::ui::inview::pages(&win);
        crate::ui::release::watch(&win, &nav);
        let this = Self(Rc::new(Inner { win, nav, toasts, said: RefCell::default(), pending: RefCell::new(vec![]), viewing: RefCell::default() }));
        CURRENT.with(|c| c.replace(Some(this.clone())));
        this.snapshots();
        this
    }

    /// Development aid: FLUXCTRL_SNAPSHOT="file.png:ms;…" saves what the window shows at those times
    /// (rendered by FluxCtrl itself, so it works on any display backend).
    fn snapshots(&self) {
        let Ok(spec) = crate::hook!("FLUXCTRL_SNAPSHOT") else { return };
        for part in spec.split(';') {
            let Some((file, ms)) = part.rsplit_once(':') else { continue };
            let Ok(ms) = ms.parse::<u64>() else { continue };
            let (win, file) = (self.0.win.clone(), file.to_string());
            glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || {
                let paintable = gtk::WidgetPaintable::new(Some(&win));
                let (w, h) = (win.width().max(1), win.height().max(1));
                let snap = gtk::Snapshot::new();
                paintable.snapshot(&snap, w as f64, h as f64);
                let Some(node) = snap.to_node() else { return };
                let r = gtk::gsk::CairoRenderer::new();
                if r.realize(None::<&gtk::gdk::Surface>).is_err() {
                    return;
                }
                let tex = r.render_texture(&node, None);
                let _ = tex.save_to_png(&file);
                r.unrealize();
                eprintln!("snapshot: {file}");
            });
        }
    }

    pub fn current() -> Option<Window> {
        CURRENT.with(|c| c.borrow().clone())
    }
    pub fn present(&self) {
        // Locked before it's on the screen again, not once it is.
        if lock::enabled() && lock::needs_unlock() {
            self.show_lock();
        }
        self.0.win.present();
    }
    pub fn widget(&self) -> &adw::ApplicationWindow {
        &self.0.win
    }
    pub fn nav(&self) -> &adw::NavigationView {
        &self.0.nav
    }
    pub fn push(&self, p: &adw::NavigationPage) {
        self.0.nav.push(p);
    }
    pub fn pop(&self) {
        self.0.nav.pop();
    }
    /// Messages sit above the floating tab bar while the tabs show, and in a chat above the field where you write, not on it.
    fn lift_toasts(&self) {
        if self.0.nav.visible_page().and_then(|p| p.tag()).is_some_and(|t| t == "home" || t.starts_with("chat:")) {
            self.0.toasts.add_css_class("above-bar");
        } else {
            self.0.toasts.remove_css_class("above-bar");
        }
    }
    pub fn toast(&self, t: &str) {
        self.say(t, false);
    }
    /// `page`: on the page, whatever is open over it.
    fn say(&self, t: &str, page: bool) {
        let toast = adw::Toast::new("");
        toast.set_custom_title(Some(&message_label(t, self.0.win.width(), 30)));
        toast.set_timeout(4);
        self.lift_toasts();
        // The same message again: once, or they wait for each other for as long as there are.
        if let Some((_, old)) = self.0.said.replace(Some((t.to_string(), toast.clone()))).filter(|(s, _)| s == t) {
            old.dismiss();
        }
        // While a sheet is open: on the sheet, which lies over the page.
        let sheet = self.0.win.visible_dialog().filter(|_| !page).filter(|d| !d.has_css_class("gone"));
        match sheet.and_then(|d| Some((d.child().and_downcast::<adw::ToastOverlay>()?, d))) {
            Some((over, d)) => {
                over.add_toast(toast);
                // The sheet closes at the same moment ("Saved"): the message goes on, on the page.
                let (w, text, at) = (self.clone(), t.to_string(), std::time::Instant::now());
                d.connect_closed(move |_| {
                    if at.elapsed().as_millis() < 2000 {
                        w.say(&text, true);
                    }
                });
            }
            None => self.0.toasts.add_toast(toast),
        }
    }

    pub fn start(&self) {
        if lock::needs_unlock() {
            lock::lock();
        }
        self.show_main();
        if crate::data::reset::take_notice() {
            self.toast(crate::i18n::t("FluxCtrl couldn't sign out at the server. End that sign-in from another device, in your Fluxer account's settings."));
        }
        if lock::enabled() && lock::is_locked() {
            self.show_lock();
        }
        crate::data::account::load();
        tell_unreadable(self.widget());
        let me = self.clone();
        crate::saved::on_failure(move || {
            let now = me.widget().is_visible() && !(crate::data::lock::enabled() && !crate::data::lock::is_open());
            if now {
                me.toast(crate::i18n::t("This couldn't be saved. Is this phone's storage full?"));
            }
            now
        });
        crate::saved::later();
        // Long runs and large text (FLUXCTRL_TEST_SOAK=<s> with FLUXCTRL_TEST_SOAK_IDS="guild channel dm user",
        // FLUXCTRL_TEST_FONT / CTRL_FONT_SCALE).
        #[cfg(feature = "testhooks")]
        {
            let ids: Vec<String> = crate::hook!("FLUXCTRL_TEST_SOAK_IDS").unwrap_or_default().split(|c: char| c.is_whitespace() || c == ',').filter(|s| !s.is_empty()).map(str::to_string).collect();
            let mut targets: Vec<String> = ["tab:chats", "you", "tab:communities", "settings", "tab:inbox", "friends", "newdm", "settings:end", "emoji", "join"].iter().map(|s| s.to_string()).collect();
            if let [g, c, dm, u, ..] = ids.as_slice() {
                targets.extend([format!("guild:{g}"), format!("chat:{c}"), format!("members:{g}"), format!("chat:{dm}"), format!("profile:{u}"), format!("pins:{c}"), format!("threads:{c}"), format!("search:{g}"), format!("notif:{g}"), format!("chansheet:{c}")]);
            }
            let mut steps: Vec<crate::ui::soak::Step> = vec![];
            for t in targets {
                let w = self.clone();
                let name: &'static str = Box::leak(t.split(':').next().unwrap_or("").to_string().into_boxed_str());
                steps.push((name, Rc::new(move || {
                    if crate::session::current().is_some() {
                        crate::ui::you::open_named(&w, &t);
                    }
                })));
            }
            crate::ui::soak::start(&self.0.win, "FLUXCTRL_TEST_SOAK", "FLUXCTRL_TEST_FONT", steps);
        }
    }

    /// Home when signed in, otherwise the sign-in screens.
    pub fn show_main(&self) {
        // The lock screen stays on top of whatever is put underneath. (Just unlocked, it is still found while
        // it slides away: it must not come back then, with nothing left to take it off.)
        let lock_page = self.0.nav.find_page("lock").filter(|_| lock::is_locked());
        let signed_in = crate::session::current().is_some();
        let main = if signed_in {
            crate::ui::home::page(self)
        } else if (lock::enabled() && lock::is_locked() && crate::data::account::load().is_some()) || (crate::asking() && !crate::data::account::silent()) {
            // Signed in, but the token can only be read after unlocking, or the keyring is still being asked: nothing to show yet.
            adw::NavigationPage::builder().title("FluxCtrl").child(&gtk::Box::new(gtk::Orientation::Vertical, 0)).build()
        } else if crate::data::account::silent() {
            crate::ui::login::waiting()
        } else {
            crate::ui::login::page(self)
        };
        match lock_page {
            Some(l) => self.0.nav.replace(&[main, l]),
            None => self.0.nav.replace(&[main]),
        }
        if signed_in {
            self.run_pending();
        }
    }

    pub fn show_lock(&self) {
        if crate::ui::cover::shown(&self.0.win) {
            return;
        }
        lock::lock();
        crate::events::emit(&crate::events::Event::Lock);
        // The open chat stays, hidden (cover.rs), with what was typed; it doesn't count as being read.
        if let Some(s) = crate::session::current() {
            self.0.viewing.replace(s.viewing());
            s.set_viewing(None);
        }
        crate::ui::lock::lock_screen(self);
    }

    pub fn unlocked(&self) {
        // With the lock on, the saved sign-in only becomes readable now.
        if crate::session::current().is_none() && crate::data::account::load().is_some() {
            crate::ensure_session(false);
            crate::data::account::try_now();
        }
        // A token saved before the lock sealed tokens is sealed now that the lock's key is there.
        if lock::enabled() {
            crate::rt::spawn_local(async {
                let _ = crate::rt::thread(|| crate::data::account::rewrap(false)).await;
            });
        }
        crate::events::emit(&crate::events::Event::Lock);
        if let (Some(s), Some(c)) = (crate::session::current(), self.0.viewing.take()) {
            s.set_viewing(Some(&c));
            s.ack(&c);
        }
        self.run_pending();
    }

    pub fn queue(&self, p: Pending) {
        self.0.pending.borrow_mut().push(p);
    }

    pub fn open(&self, p: Pending) {
        self.0.pending.borrow_mut().push(p);
        self.run_pending();
    }

    fn to_home(&self) {
        if let Some(h) = self.0.nav.find_page("home") {
            self.0.nav.pop_to_page(&h);
        }
    }

    /// The open page with this name. One that is just closing is still found by its name until it has slid away,
    /// but can't be gone back to: it gives its name up.
    pub fn open_page(&self, tag: &str) -> Option<adw::NavigationPage> {
        let p = self.0.nav.find_page(tag)?;
        if self.0.nav.navigation_stack().iter::<adw::NavigationPage>().flatten().any(|q| q == p) {
            return Some(p);
        }
        p.set_tag(None);
        None
    }

    /// From a notification: the chat, over the first page or where it is open already.
    fn open_chat(&self, id: &str, reply: bool) {
        if self.open_page(&format!("chat:{id}")).is_none() {
            self.to_home();
        }
        crate::ui::chat::open(self, id, reply);
    }

    fn run_pending(&self) {
        // Also when the time away is up and the lock screen is only about to show: it waits for the unlock.
        if lock::needs_unlock() || crate::session::current().is_none() {
            return;
        }
        let list = std::mem::take(&mut *self.0.pending.borrow_mut());
        for p in list {
            match p {
                Pending::Channel(id) => self.open_chat(&id, false),
                Pending::Reply(id) => self.open_chat(&id, true),
                Pending::Tab(name) => {
                    self.to_home();
                    crate::ui::home::select_tab(&name);
                }
                Pending::Answer(id) => {
                    self.open_chat(&id, false);
                    crate::ui::call::join(self, &id);
                }
                Pending::Invite(code) => crate::ui::guilds::invite(self, &code),
            }
        }
    }
}

/// Says once what of the app's own files couldn't be read.
pub fn tell_unreadable(win: &impl IsA<gtk::Widget>) {
    // Behind the app lock the note stays where it is: unlocking calls this again.
    if win.as_ref().downcast_ref::<adw::ApplicationWindow>().is_some_and(crate::ui::cover::shown) {
        return;
    }
    crate::ui::unreadable::tell(win, &[
        (crate::data::account::file(), crate::i18n::t("Your sign-in: if FluxCtrl asks for it, sign in again.")),
        (crate::data::settings::file(), crate::i18n::t("Settings: some are back to what they were at the start. Check them.")),
        (crate::data::lock::lost_file(), crate::i18n::t("App lock: what it saved was damaged, so the lock is off now. Set a PIN again, and sign in again where the app asks for it.")),
    ]);
}

/// A message's words: a long text wraps instead of being cut off at the edge. No more characters a line than there is
/// room for beside the close button, in a narrow window or with large text, or the message is measured too low for its
/// lines and the first and last line are cut off. `width`: the window's, `most`: characters a line at most.
fn message_label(text: &str, width: i32, most: i32) -> gtk::Label {
    let label = gtk::Label::builder().label(text).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).build();
    let m = label.pango_context().metrics(None, None);
    let letter = m.approximate_char_width().max(m.approximate_digit_width()).max(1) as f64 / gtk::pango::SCALE as f64;
    let fit = |beside: i32| ((if width == 0 { 360 } else { width } - beside) as f64 / letter) as i32;
    let chars = fit(136).clamp(8, most);
    // (But as many as its longest word has, up to 19: a word stays whole where there is room.)
    let chars = text.split_whitespace().map(|w| w.chars().count() as i32).max().unwrap_or(0).min(19).min(fit(96)).max(chars);
    label.set_wrap(text.chars().count() as i32 > chars);
    label.set_max_width_chars(chars);
    label
}
