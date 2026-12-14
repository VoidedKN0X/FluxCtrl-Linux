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

pub fn open(win: &Window, url: &str, name: &str) {
    let bar = BackBar::new(name, None, None);
    let save = gtk::Button::builder().icon_name("document-save-symbolic").css_classes(["square-button", "small"]).tooltip_text(t("Save")).valign(gtk::Align::Center).build();
    let (w, u, n) = (win.clone(), url.to_string(), name.to_string());
    save.connect_clicked(move |_| save_to(&w, &u, &n));
    bar.hb.pack_end(&save);
    let content: gtk::Widget = match is_media(name) {
        Some(_) => media(win, url),
        None => picture(url),
    };
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(&content));
    let page = adw::NavigationPage::builder().title(name).tag("viewer").child(&tv).build();
    win.push(&page);
}

fn picture(url: &str) -> gtk::Widget {
    let pic = gtk::Picture::builder().can_shrink(true).content_fit(gtk::ContentFit::Contain).build();
    let spinner = gtk::Spinner::builder().spinning(true).halign(gtk::Align::Center).valign(gtk::Align::Center).width_request(32).height_request(32).build();
    let o = gtk::Overlay::new();
    let sc = gtk::ScrolledWindow::builder().child(&pic).hexpand(true).vexpand(true).build();
    o.set_child(Some(&sc));
    o.add_overlay(&spinner);
    // Full size for the viewer (the media proxy keeps PNG/JPEG for GTK).
    let full = session::api().map(|a| a.preview_url(url, 2048, url.to_lowercase().contains(".png"))).unwrap_or(url.to_string());
    let (p2, s2) = (pic.clone(), spinner.clone());
    crate::ui::images::load(&full, move |t| {
        s2.set_visible(false);
        if let Some(t) = t {
            p2.set_paintable(Some(&t));
        }
    });
    // Zoom: pinch, or double tap between fit and 2×.
    let zoom = Rc::new(Cell::new(1.0f64));
    let apply = {
        let (pic, sc, zoom) = (pic.clone(), sc.clone(), zoom.clone());
        Rc::new(move |z: f64| {
            let z = z.clamp(1.0, 5.0);
            zoom.set(z);
            if z <= 1.01 {
                pic.set_size_request(-1, -1);
                pic.set_can_shrink(true);
            } else {
                let (w, h) = (sc.width().max(1), sc.height().max(1));
                pic.set_can_shrink(false);
                pic.set_size_request((w as f64 * z) as i32, (h as f64 * z) as i32);
            }
        })
    };
    let pinch = gtk::GestureZoom::new();
    let start = Rc::new(Cell::new(1.0));
    let (st, z2) = (start.clone(), zoom.clone());
    pinch.connect_begin(move |_, _| st.set(z2.get()));
    let (st, a2) = (start.clone(), apply.clone());
    pinch.connect_scale_changed(move |_, s| a2(st.get() * s));
    sc.add_controller(pinch);
    let dbl = gtk::GestureClick::new();
    let (z3, a3) = (zoom.clone(), apply.clone());
    dbl.connect_pressed(move |_, n, _, _| {
        if n == 2 {
            a3(if z3.get() > 1.01 { 1.0 } else { 2.0 });
        }
    });
    sc.add_controller(dbl);
    o.upcast()
}

/// Downloads (with your token when the file is served by the API) and plays with GTK's player.
fn media(win: &Window, url: &str) -> gtk::Widget {
    let video = gtk::Video::builder().autoplay(true).hexpand(true).vexpand(true).build();
    let spinner = gtk::Spinner::builder().spinning(true).halign(gtk::Align::Center).valign(gtk::Align::Center).width_request(32).height_request(32).build();
    let o = gtk::Overlay::new();
    o.set_child(Some(&video));
    o.add_overlay(&spinner);
    let (u, v2, s2, w) = (url.to_string(), video.clone(), spinner.clone(), win.clone());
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
