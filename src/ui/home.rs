// SPDX-License-Identifier: GPL-3.0-only
//! The three tabs on the floating tab bar: Chats (direct messages and groups, friends), Communities
//! (your guilds) and Inbox (where you were mentioned). Your picture at the top right opens You.

use std::rc::Rc;

use adw::prelude::*;

use crate::events::{self, Kind};
use crate::i18n::t;
use crate::store;
use crate::ui::widgets::*;
use crate::ui::window::Window;

thread_local! {
    static STACK: std::cell::RefCell<Option<adw::ViewStack>> = const { std::cell::RefCell::new(None) };
}

/// Your picture (ProfileButton): opens You; the accent badge while the app lock is on.
pub fn profile_button(win: &Window) -> gtk::Widget {
    let b = gtk::Button::builder().css_classes(["profile-button"]).tooltip_text(t("You")).valign(gtk::Align::Center).build();
    // (Read aloud as its first letter otherwise.)
    b.update_property(&[gtk::accessible::Property::Label(t("You"))]);
    let set = {
        let b = b.clone();
        move || {
            let id = store::with(|s| s.me.id.clone());
            if id.is_empty() {
                b.set_icon_name("avatar-default-symbolic");
            } else {
                b.set_child(Some(&crate::ui::images::user_avatar(&id, None, 32)));
            }
        }
    };
    set();
    let s2 = set.clone();
    events::on(Kind::Me, &b, move |_| s2());
    events::on(Kind::Session, &b, move |_| set());
    let w = win.clone();
    b.connect_clicked(move |_| w.push(&crate::ui::you::page(&w)));
    let o = gtk::Overlay::new();
    o.set_child(Some(&b));
    let badge = gtk::Box::builder().css_classes(["profile-badge"]).halign(gtk::Align::End).valign(gtk::Align::Start).can_target(false).visible(crate::data::lock::enabled()).build();
    o.add_overlay(&badge);
    let bd = badge.clone();
    events::on(Kind::Lock, &o, move |_| bd.set_visible(crate::data::lock::enabled()));
    o.set_valign(gtk::Align::Center);
    o.upcast()
}

/// The server can't be reached: waiting for the next try. (Not when it was reached and refused the connection.)
pub fn offline() -> bool {
    use crate::api::gateway::State;
    matches!(store::with(|s| s.conn.clone()), Some(State::Waiting(_)))
}

/// "Connecting…" next to the wordmark while the Gateway isn't connected.
fn connection_chip() -> gtk::Label {
    // (Large text, long translations: ends in "…", or the whole page gets wider than the screen.)
    let l = gtk::Label::builder().css_classes(["chip", "muted"]).ellipsize(gtk::pango::EllipsizeMode::End).visible(false).valign(gtk::Align::Center).build();
    let set = {
        let l = l.clone();
        move || {
            use crate::api::gateway::State;
            let st = store::with(|s| s.conn.clone());
            let text = match st {
                Some(State::Connected) if store::with(|s| s.ready) => None,
                Some(State::Waiting(n)) => Some(crate::i18n::f("Offline · retry in {n} s", &[("n", &n)])),
                Some(State::Stopped) => Some(t("Offline").to_string()),
                _ => Some(t("Connecting…").to_string()),
            };
            l.set_visible(text.is_some());
            l.set_tooltip_text(text.as_deref());
            l.set_label(&text.unwrap_or_default());
        }
    };
    set();
    let s2 = set.clone();
    events::on(Kind::Connection, &l, move |_| s2());
    events::on(Kind::Session, &l, move |_| set());
    l
}

/// A tab: the top row (wordmark, connection, actions, profile), the tab's title and its column.
pub fn tab(win: &Window, title: &str, col: &gtk::Box, actions: &[gtk::Widget]) -> gtk::Box {
    let root = vbox(0);
    let top = hbox(8);
    top.add_css_class("app-top");
    let mark = gtk::Label::builder().label("FluxCtrl").css_classes(["wordmark"]).xalign(0.0).build();
    top.append(&mark);
    top.append(&connection_chip());
    top.append(&gtk::Box::builder().hexpand(true).build());
    for a in actions {
        top.append(a);
    }
    top.append(&profile_button(win));
    root.append(&top);
    let head = gtk::Label::builder().label(title).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["tab-title"]).build();
    head.set_margin_start(20);
    head.set_margin_end(20);
    head.set_margin_top(6);
    head.set_margin_bottom(6);
    let inner = vbox(0);
    inner.append(&head);
    inner.append(col);
    col.add_css_class("list-pad");
    let sc = scrolled(&inner);
    sc.add_css_class("tab-content");
    root.append(&sc);
    root
}

fn tab_bar(stack: &adw::ViewStack, tabs: &[(&'static str, &'static str, &'static str)]) -> gtk::Box {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    bar.add_css_class("ctrl-tabbar");
    bar.set_halign(gtk::Align::Center);
    bar.set_valign(gtk::Align::End);
    let mut parts: Vec<(&'static str, gtk::Button, gtk::Image, gtk::Label)> = vec![];
    for (name, title, icon_name) in tabs {
        let img = gtk::Image::from_icon_name(icon_name);
        // Shortens (…) before the floating bar gets wider than the screen (large text, long translations).
        let label = gtk::Label::builder().label(*title).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["ctrl-tab-label"]).build();
        let inner = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        inner.set_halign(gtk::Align::Center);
        // An unread dot on the icon's top right corner.
        let o = gtk::Overlay::builder().child(&img).valign(gtk::Align::Center).build();
        inner.append(&o);
        inner.append(&label);
        let dot = gtk::Box::builder().css_classes(["tab-dot"]).halign(gtk::Align::End).valign(gtk::Align::Start).can_target(false).visible(false).build();
        o.add_overlay(&dot);
        let b = gtk::Button::builder().child(&inner).css_classes(["ctrl-tab"]).tooltip_text(*title).build();
        b.update_property(&[gtk::accessible::Property::Label(title)]);
        let (st, n) = (stack.clone(), *name);
        b.connect_clicked(move |_| {
            if st.visible_child_name().as_deref() != Some(n) {
                crate::app::haptic(crate::haptic::TOUCH);
            } else if let Some(page) = st.visible_child() {
                // The tab you are on: back to the top of its list.
                to_top(&page);
            }
            st.set_visible_child_name(n);
        });
        let set_dot = {
            let (dot, n) = (dot.clone(), *name);
            move || {
                let on = match n {
                    "chats" => store::with(|s| s.dm_unread().0 > 0 || s.relationships.values().any(|r| r.kind == 3)),
                    "communities" => store::with(|s| s.guilds.keys().any(|g| s.guild_unread(g).1 > 0)),
                    _ => false,
                };
                dot.set_visible(on);
            }
        };
        set_dot();
        let s2 = set_dot.clone();
        events::on(Kind::Unread, &b, move |_| s2());
        events::on(Kind::Relationships, &b, move |_| set_dot());
        bar.append(&b);
        parts.push((name, b, img, label));
    }
    let update = move |st: &adw::ViewStack| {
        let cur = st.visible_child_name();
        for (name, b, img, label) in &parts {
            let sel = cur.as_deref() == Some(*name);
            if sel {
                b.add_css_class("selected");
            } else {
                b.remove_css_class("selected");
            }
            img.set_pixel_size(if sel { 18 } else { 20 });
            label.set_visible(sel);
            b.set_has_tooltip(!sel);
        }
    };
    update(stack);
    stack.connect_visible_child_name_notify(update);
    bar
}

pub fn select_tab(name: &str) {
    STACK.with(|s| {
        if let Some(st) = s.borrow().as_ref() {
            st.set_visible_child_name(name);
        }
    });
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let stack = adw::ViewStack::new();
    stack.set_vhomogeneous(false);
    let tabs = [("chats", t("Chats"), "fluxctrl-chat-symbolic"), ("communities", t("Communities"), "fluxctrl-groups-symbolic"), ("inbox", t("Inbox"), "fluxctrl-inbox-symbolic")];
    stack.add_titled_with_icon(&crate::ui::chats::view(win), Some("chats"), tabs[0].1, tabs[0].2);
    stack.add_titled_with_icon(&crate::ui::guilds::view(win), Some("communities"), tabs[1].1, tabs[1].2);
    stack.add_titled_with_icon(&crate::ui::inbox::view(win), Some("inbox"), tabs[2].1, tabs[2].2);
    let bar = tab_bar(&stack, &tabs);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&stack));
    // The page scrolls on under the bar, blurred (blurbar.rs, like Android's blur behind CtrlBottomBar).
    let bar_blur = crate::ui::blurbar::BlurBar::new(&bar, &stack, 999.0, false);
    bar_blur.set_halign(gtk::Align::Center);
    bar_blur.set_valign(gtk::Align::End);
    overlay.add_overlay(&bar_blur);
    crate::ui::room::bar(win.widget(), &bar_blur);
    // FLUXCTRL_TEST_FRAMES=<s> (test builds): measures scrolling under the bar.
    #[cfg(feature = "testhooks")]
    crate::ui::frametest::schedule(&stack, "FLUXCTRL_TEST_FRAMES");
    STACK.with(|s| s.replace(Some(stack.clone())));
    // For checking screens on a device: FLUXCTRL_TAB=communities|inbox, FLUXCTRL_PAGE=you|settings|…
    if let Ok(tab) = crate::hook!("FLUXCTRL_TAB") {
        stack.set_visible_child_name(&tab);
    }
    if let Ok(p) = crate::hook!("FLUXCTRL_PAGE") {
        unsafe { std::env::remove_var("FLUXCTRL_PAGE") };
        // Steps separated by ";" run one after another, 1.2 s apart (once the session is ready).
        let steps: Rc<std::cell::RefCell<Vec<String>>> = Rc::new(std::cell::RefCell::new(p.split(';').map(String::from).rev().collect()));
        let w = win.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(1200), move || {
            if crate::data::lock::enabled() && crate::data::lock::is_locked() || !store::with(|s| s.ready) {
                return gtk::glib::ControlFlow::Continue;
            }
            let next = steps.borrow_mut().pop();
            match next {
                Some(step) => {
                    crate::ui::you::open_named(&w, &step);
                    gtk::glib::ControlFlow::Continue
                }
                None => gtk::glib::ControlFlow::Break,
            }
        });
    }
    adw::NavigationPage::builder().title("FluxCtrl").tag("home").child(&overlay).build()
}

/// Scrolls the tab's main list back to its top (a tap on the tab that is already open): the first
/// scrolled list on screen under `page` that isn't at its top. Animated over a quarter of a second;
/// at once when animations are off or the way is long. At the top already: nothing happens.
fn to_top(page: &gtk::Widget) {
    use adw::prelude::*;
    let mut queue = std::collections::VecDeque::from([page.clone()]);
    while let Some(w) = queue.pop_front() {
        if !w.is_mapped() {
            continue;
        }
        if let Some(sc) = w.downcast_ref::<gtk::ScrolledWindow>() {
            let adj = sc.vadjustment();
            let from = adj.value();
            if from > adj.lower() {
                let animate = gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations()) && from - adj.lower() < 20.0 * adj.page_size().max(1.0);
                if animate {
                    let (a2, to) = (adj.clone(), adj.lower());
                    let target = adw::CallbackAnimationTarget::new(move |v| a2.set_value(v));
                    adw::TimedAnimation::builder().widget(sc).value_from(from).value_to(to).duration(250).easing(adw::Easing::EaseOutCubic).target(&target).build().play();
                } else {
                    adj.set_value(adj.lower());
                }
                return;
            }
        }
        let mut c = w.first_child();
        while let Some(x) = c {
            c = x.next_sibling();
            queue.push_back(x);
        }
    }
}
