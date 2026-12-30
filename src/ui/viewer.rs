// SPDX-License-Identifier: GPL-3.0-only
//! Pictures full screen (pinch or double-tap to zoom), videos and audio with GTK's player, and saving
//! any file to where you choose.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::{f, t};
use crate::session;
use crate::ui::widgets::*;
use crate::ui::window::Window;

fn is_media(name: &str) -> Option<bool> {
    let n = name.to_lowercase();
    let video = [".mp4", ".webm", ".mkv", ".mov", ".m4v", ".ogv"].iter().any(|e| n.ends_with(e));
    let audio = [".mp3", ".ogg", ".opus", ".m4a", ".wav", ".flac", ".aac", ".oga"].iter().any(|e| n.ends_with(e));
    if video || audio { Some(video) } else { None }
}

/// One picture or video to look at.
#[derive(Clone, Debug)]
pub struct Item {
    pub url: String,
    /// Its address for the browser, when that's another one.
    pub web: Option<String>,
    pub name: String,
    pub video: bool,
    /// Plays round and round.
    pub gif: bool,
}

pub fn open(win: &Window, url: &str, name: &str) {
    open_items(win, vec![Item { url: url.to_string(), web: None, name: name.to_string(), video: is_media(name).is_some(), gif: false }], 0);
}

/// [items] full screen, starting at [start]: swipe to the others. Each one is loaded when you get
/// to it, and a video stops when you leave it.
pub fn open_items(win: &Window, items: Vec<Item>, start: usize) {
    let Some(first) = items.get(start) else { return };
    let title = first.name.clone();
    let n = items.len();
    let bar = BackBar::new(&title, None, None);
    let items = Rc::new(items);
    let at = Rc::new(Cell::new(start));
    let web = gtk::Button::builder().icon_name("web-browser-symbolic").css_classes(["square-button", "small"]).tooltip_text(t("Open in browser")).valign(gtk::Align::Center).build();
    let (w, it, i) = (win.clone(), items.clone(), at.clone());
    web.connect_clicked(move |_| {
        let m = &it[i.get()];
        open_uri(w.widget(), m.web.as_deref().unwrap_or(&m.url));
    });
    let save = gtk::Button::builder().icon_name("document-save-symbolic").css_classes(["square-button", "small"]).tooltip_text(t("Save")).valign(gtk::Align::Center).build();
    let (w, it, i) = (win.clone(), items.clone(), at.clone());
    save.connect_clicked(move |_| {
        let m = &it[i.get()];
        save_to(&w, &m.url, &m.name);
    });
    bar.hb.pack_end(&save);
    bar.hb.pack_end(&web);
    let car = adw::Carousel::builder().hexpand(true).vexpand(true).allow_long_swipes(false).build();
    let slots: Vec<adw::Bin> = items.iter().map(|_| adw::Bin::builder().hexpand(true).vexpand(true).build()).collect();
    for s in &slots {
        car.append(s);
    }
    let show = {
        let (w, bar, car) = (win.clone(), bar.clone(), car.downgrade());
        move |i: usize| {
            let Some(m) = items.get(i) else { return };
            at.set(i);
            bar.set_title(&m.name);
            if n > 1 {
                bar.set_subtitle(&f("{n} of {total}", &[("n", &(i + 1)), ("total", &n)]));
            }
            for (k, s) in slots.iter().enumerate() {
                if k == i && s.child().is_none() {
                    s.set_child(Some(&if m.video { media(&w, m) } else { picture(&m.url, car.clone()) }));
                } else if k != i && items[k].video {
                    s.set_child(gtk::Widget::NONE);
                }
            }
        }
    };
    show(start);
    car.connect_page_changed(move |_, i| show(i as usize));
    if start > 0 {
        // Once it has a size (an idle can come before that, and the first page would stay).
        car.add_tick_callback(move |c, _| {
            if c.width() == 0 {
                return glib::ControlFlow::Continue;
            }
            c.scroll_to(&c.nth_page(start as u32), false);
            glib::ControlFlow::Break
        });
    }
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(&car));
    let c = car.downgrade();
    crate::ui::pinch::edge(&tv, move |on| {
        if let Some(c) = c.upgrade() {
            c.set_interactive(on && !c.has_css_class("zoomed"));
        }
    });
    let page = adw::NavigationPage::builder().title(&title).child(&tv).build();
    win.push(&page);
}

/// Said in place of a picture that doesn't open (taps go through it).
fn cant_show() -> gtk::Label {
    let text = t("This picture can't be shown here. It couldn't be loaded, is damaged, has too many pixels or is of a kind that isn't shown, such as JPEG XL. Saving it may still work.");
    gtk::Label::builder().label(text).wrap(true).justify(gtk::Justification::Center).halign(gtk::Align::Center).valign(gtk::Align::Center).margin_start(32).margin_end(32).can_target(false).css_classes(["cant-show"]).build()
}

fn picture(url: &str, car: glib::WeakRef<adw::Carousel>) -> gtk::Widget {
    let pic = gtk::Picture::builder().can_shrink(true).content_fit(gtk::ContentFit::Contain).build();
    let spinner = adw::Spinner::builder().halign(gtk::Align::Center).valign(gtk::Align::Center).width_request(32).height_request(32).build();
    let o = gtk::Overlay::builder().hexpand(true).vexpand(true).build();
    let sc = gtk::ScrolledWindow::builder().child(&pic).hexpand(true).vexpand(true).build();
    o.set_child(Some(&sc));
    o.add_overlay(&spinner);
    // Full size for the viewer (the media proxy keeps PNG/JPEG for GTK).
    let full = session::api().map(|a| a.preview_url(url, 2048, url.to_lowercase().contains(".png"))).unwrap_or(url.to_string());
    let (p2, s2) = (pic.clone(), spinner.clone());
    crate::ui::images::load(&full, move |t| {
        s2.set_visible(false);
        match t {
            Some(t) => p2.set_paintable(Some(&t)),
            None => {
                if let Some(o) = s2.parent().and_downcast::<gtk::Overlay>() {
                    o.add_overlay(&cant_show());
                }
            }
        }
    });
    // Zoom: pinch, or double tap between fit and 2×.
    let zoom = Rc::new(Cell::new(1.0f64));
    let apply = {
        // (Weak: the gestures on these hold this, and the picture would stay in memory.)
        let (pic, sc, zoom) = (pic.downgrade(), sc.downgrade(), zoom.clone());
        Rc::new(move |z: f64, x: f64, y: f64| {
            let (Some(pic), Some(sc)) = (pic.upgrade(), sc.upgrade()) else { return };
            let z = z.clamp(1.0, 5.0);
            let old = zoom.replace(z);
            // Zoomed in, a finger moves the picture instead of going to the next one.
            if let Some(c) = car.upgrade() {
                c.set_interactive(z <= 1.01);
                if z <= 1.01 { c.remove_css_class("zoomed") } else { c.add_css_class("zoomed") }
            }
            if z <= 1.01 {
                pic.set_size_request(-1, -1);
            } else {
                let (w, h) = (sc.width().max(1), sc.height().max(1));
                pic.set_size_request((w as f64 * z) as i32, (h as f64 * z) as i32);
                // The spot at (x, y) stays there.
                for (adj, at, side) in [(sc.hadjustment(), x, sc.width() as f64), (sc.vadjustment(), y, sc.height() as f64)] {
                    let value = (adj.value() + at) * z / old - at;
                    adj.set_upper((side * z).max(side));
                    adj.set_value(value);
                }
            }
        })
    };
    let pinch = gtk::GestureZoom::new();
    let start = Rc::new(Cell::new(1.0));
    let (st, z2) = (start.clone(), zoom.clone());
    pinch.connect_begin(move |_, _| st.set(z2.get()));
    let (st, a2) = (start.clone(), apply.clone());
    pinch.connect_scale_changed(move |g, s| {
        let (x, y) = g.bounding_box_center().unwrap_or_default();
        a2(st.get() * s, x, y);
    });
    sc.add_controller(pinch.clone());
    crate::ui::pinch::in_scroller(&sc, &pinch);
    let dbl = gtk::GestureClick::new();
    let (z3, a3) = (zoom.clone(), apply.clone());
    dbl.connect_pressed(move |_, n, x, y| {
        if n == 2 {
            a3(if z3.get() > 1.01 { 1.0 } else { 2.0 }, x, y);
        }
    });
    sc.add_controller(dbl);
    o.upcast()
}

/// Downloads (with your token when the file is served by the API) and plays with GTK's player.
fn media(win: &Window, item: &Item) -> gtk::Widget {
    let video = gtk::Video::builder().autoplay(true).loop_(item.gif).hexpand(true).vexpand(true).build();
    crate::ui::quiet::video(&video);
    let spinner = adw::Spinner::builder().halign(gtk::Align::Center).valign(gtk::Align::Center).width_request(32).height_request(32).build();
    let o = gtk::Overlay::builder().hexpand(true).vexpand(true).build();
    o.set_child(Some(&video));
    o.add_overlay(&spinner);
    let (u, v2, s2, w) = (item.url.clone(), video.clone(), spinner.clone(), win.clone());
    crate::rt::spawn_local(async move {
        let r = session::call(move |a| async move { a.fetch_bytes(&u).await }).await;
        s2.set_visible(false);
        match r {
            Ok(bytes) => {
                let path = crate::data::cache_dir().join("media").join(format!("play-{}", glib::random_int()));
                let p2 = path.clone();
                let ok = crate::rt::thread(move || {
                    std::fs::create_dir_all(p2.parent().unwrap_or(std::path::Path::new("/tmp"))).ok();
                    std::fs::write(&p2, bytes).is_ok()
                })
                .await;
                if ok {
                    v2.set_file(Some(&gio::File::for_path(&path)));
                    // Removed when the page goes.
                    v2.connect_destroy(move |_| {
                        let _ = std::fs::remove_file(&path);
                    });
                } else {
                    let _ = std::fs::remove_file(&path);
                    w.toast(t("This couldn't be saved. Is this phone's storage full?"));
                }
            }
            Err(e) => w.toast(&e.text()),
        }
    });
    o.upcast()
}

/// Asks where to save and writes the file there.
pub fn save_to(win: &Window, url: &str, name: &str) {
    crate::data::lock::expect_return();
    let d = gtk::FileDialog::builder().initial_name(name).modal(true).build();
    let (w, u) = (win.clone(), url.to_string());
    d.save(Some(win.widget()), gio::Cancellable::NONE, move |r| {
        let Ok(file) = r else { return };
        let (w, u) = (w.clone(), u.clone());
        crate::rt::spawn_local(async move {
            let res = session::call(move |a| async move { a.fetch_bytes(&u).await }).await;
            match res {
                Ok(b) => {
                    let ok = file.replace_contents(&b, None, false, gio::FileCreateFlags::REPLACE_DESTINATION, gio::Cancellable::NONE).is_ok();
                    w.toast(&if ok { f("Saved {name}", &[("name", &file.basename().map(|p| p.display().to_string()).unwrap_or_default())]) } else { t("Couldn't save the file").to_string() });
                }
                Err(e) => w.toast(&e.text()),
            }
        });
    });
}

/// A file from a message: media plays, other files are saved.
pub fn save_file(_host: &dyn crate::ui::message::Host, url: &str, name: &str) {
    if let Some(w) = Window::current() {
        match is_media(name) {
            Some(_) => open(&w, url, name),
            None => save_to(&w, url, name),
        }
    }
}
