// SPDX-License-Identifier: GPL-3.0-only
//! Pictures from the instance's media proxy: avatars, guild icons, custom emoji, attachments and
//! link previews, asked for as PNG or JPEG at the size they're shown. Kept in memory while they're
//! used and on disk in ~/.cache/fluxctrl/img for a week.

use std::cell::RefCell;
use std::collections::HashMap;

use adw::prelude::*;
use gtk::{gdk, glib};

use crate::picsize;
use crate::store;

thread_local! {
    static MEM: RefCell<HashMap<String, gdk::Texture>> = RefCell::new(HashMap::new());
    static WAITING: RefCell<HashMap<String, Vec<Box<dyn FnOnce(Option<gdk::Texture>)>>>> = RefCell::new(HashMap::new());
}

fn hash(s: &str) -> String {
    use sha2::Digest;
    let d = sha2::Sha256::digest(s.as_bytes());
    d.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

fn disk_path(url: &str) -> std::path::PathBuf {
    // Signed attachment URLs change their query; the path names the file.
    let key = if url.contains("/attachments/") { url.split(['&']).filter(|p| !p.starts_with("ex=") && !p.starts_with("is=") && !p.starts_with("hm=")).collect::<Vec<_>>().join("&") } else { url.to_string() };
    crate::data::cache_dir().join("img").join(hash(&key))
}

/// The avatar file for a notification icon, when it was shown before.
pub fn cached_avatar_path(user_id: &str, hash: &str) -> Option<std::path::PathBuf> {
    let api = crate::session::api()?;
    let p = disk_path(&api.avatar_url(user_id, Some(hash), 128)?);
    p.exists().then_some(p)
}

/// Removes pictures not used for a week (at start).
pub fn tidy() {
    std::thread::spawn(|| {
        let dir = crate::data::cache_dir().join("img");
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let week = std::time::Duration::from_secs(7 * 86400);
        for e in rd.flatten() {
            if e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age > week) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    });
}

/// Loads a picture and calls [f] with it (or None) on the main thread.
pub fn load(url: &str, f: impl FnOnce(Option<gdk::Texture>) + 'static) {
    if let Some(t) = MEM.with(|m| m.borrow().get(url).cloned()) {
        f(Some(t));
        return;
    }
    let first = WAITING.with(|w| {
        let mut w = w.borrow_mut();
        let list = w.entry(url.to_string()).or_default();
        list.push(Box::new(f));
        list.len() == 1
    });
    if !first {
        return;
    }
    let url = url.to_string();
    let api = crate::session::api();
    crate::rt::spawn_local(async move {
        let path = disk_path(&url);
        let u2 = url.clone();
        let bytes: Option<Vec<u8>> = match crate::rt::thread(move || std::fs::read(&path).ok()).await {
            Some(b) => Some(b),
            None => match api {
                Some(api) => {
                    let r = crate::rt::run(async move { api.fetch_bytes(&u2).await.ok() }).await;
                    if let Some(b) = &r {
                        let p = disk_path(&url);
                        let b = b.clone();
                        std::thread::spawn(move || {
                            if let Some(d) = p.parent() {
                                let _ = std::fs::create_dir_all(d);
                            }
                            let _ = crate::data::write_private(&p, &b);
                        });
                    }
                    r
                }
                None => None,
            },
        };
        let tex = match bytes {
            // (Not one with too many pixels, or a drawing: a small file can take all the phone's memory.)
            Some(b) if picsize::sent_opens(&b) => {
                let decode = move || {
                    let _turn = picsize::turn_for(&b);
                    gdk::Texture::from_bytes(&glib::Bytes::from_owned(b)).ok()
                };
                crate::rt::thread(decode).await
            }
            Some(_) => None,
            None => None,
        };
        // (Large ones aren't kept in memory: they are made again from the file.)
        if let Some(t) = tex.as_ref().filter(|t| t.width() as i64 * t.height() as i64 <= 4_000_000) {
            MEM.with(|m| {
                let mut m = m.borrow_mut();
                if m.len() > 400 {
                    m.clear();
                }
                m.insert(url.clone(), t.clone());
            });
        }
        let waiting = WAITING.with(|w| w.borrow_mut().remove(&url)).unwrap_or_default();
        for cb in waiting {
            cb(tex.clone());
        }
    });
}

/// A round avatar with initials until the picture arrives.
pub fn avatar(size: i32, name: &str, url: Option<String>) -> adw::Avatar {
    // Its initials come from the words' first characters: "Alex (mod)" is AM, not "A(".
    let words = name.split_whitespace().map(|w| w.trim_start_matches(|c: char| c.is_ascii_punctuation())).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let a = adw::Avatar::new(size, Some(if words.is_empty() { name } else { &words }), true);
    if let Some(u) = url {
        let weak = a.downgrade();
        load(&u, move |t| {
            if let (Some(a), Some(t)) = (weak.upgrade(), t) {
                a.set_custom_image(Some(&t));
            }
        });
    }
    a
}

/// A user's avatar (their guild avatar when they have one there).
pub fn user_avatar(user_id: &str, guild_id: Option<&str>, size: i32) -> adw::Avatar {
    let (name, url) = store::with(|s| {
        let name = s.name(user_id, guild_id);
        let api = crate::session::api();
        let member_av = guild_id.and_then(|g| s.member(g, user_id)).and_then(|m| m.avatar.clone());
        let url = api.and_then(|api| match (guild_id, member_av) {
            (Some(g), Some(h)) => Some(api.member_avatar_url(g, user_id, &h, 128)),
            _ => api.avatar_url(user_id, s.user(user_id).and_then(|u| u.avatar.as_deref()), 128),
        });
        (name, url)
    });
    avatar(size, &name, url)
}

/// A guild's icon: its picture or its initials on a rounded square.
pub fn guild_icon(guild_id: &str, size: i32) -> gtk::Widget {
    let (name, url) = store::with(|s| {
        let g = s.guilds.get(guild_id);
        let name = g.map(|g| g.props.name.clone()).unwrap_or_default();
        let url = crate::session::api().and_then(|a| a.guild_icon_url(guild_id, g.and_then(|g| g.props.icon.as_deref()), 128));
        (name, url)
    });
    let initials: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(3).collect();
    let frame = gtk::Box::builder().css_classes(["guild-icon"]).hexpand(false).width_request(size).height_request(size).valign(gtk::Align::Center).halign(gtk::Align::Center).overflow(gtk::Overflow::Hidden).build();
    let label = gtk::Label::builder().label(&initials).hexpand(true).css_classes(["guild-initials"]).build();
    frame.append(&label);
    if let Some(u) = url {
        let weak = frame.downgrade();
        load(&u, move |t| {
            let (Some(f), Some(t)) = (weak.upgrade(), t) else { return };
            while let Some(c) = f.first_child() {
                f.remove(&c);
            }
            let p = gtk::Picture::for_paintable(&t);
            p.set_content_fit(gtk::ContentFit::Cover);
            p.set_hexpand(true);
            f.append(&p);
        });
    }
    frame.upcast()
}

/// A custom emoji as a small picture.
pub fn emoji_image(id: &str, size: i32) -> gtk::Image {
    let img = gtk::Image::builder().pixel_size(size).icon_name("image-missing-symbolic").build();
    if let Some(api) = crate::session::api() {
        let weak = img.downgrade();
        load(&api.emoji_url(id, 64), move |t| {
            if let (Some(i), Some(t)) = (weak.upgrade(), t) {
                i.set_paintable(Some(&t));
            }
        });
    }
    img
}

/// Pictures in messages load by themselves now (the setting, and mobile data).
pub fn auto_load() -> bool {
    match crate::data::settings::load().media() {
        "tap" => false,
        "wifi" => !gtk::gio::NetworkMonitor::default().is_network_metered(),
        _ => true,
    }
}

/// [picture], or its place with "Tap to load" when pictures don't load by themselves. [cover]: the
/// text of a spoiler's or sensitive picture's cover. Tapping the shown picture calls [open].
pub fn message_picture(url: String, w: u32, h: u32, max_w: i32, cover: Option<&str>, open: impl Fn() + 'static) -> gtk::Overlay {
    let o = gtk::Overlay::builder().halign(gtk::Align::Start).build();
    let auto = auto_load();
    let pic = if auto {
        picture(url.clone(), w, h, max_w)
    } else {
        let (pw, ph) = fit(w, h, max_w, 320);
        gtk::Picture::builder().width_request(pw).height_request(ph).can_shrink(true).content_fit(gtk::ContentFit::Cover).css_classes(["media"]).build()
    };
    let click = gtk::GestureClick::new();
    click.connect_released(move |_, _, _, _| open());
    pic.add_controller(click);
    o.set_child(Some(&pic));
    if cover.is_some() || !auto {
        let b = gtk::Button::builder().label(cover.unwrap_or(crate::i18n::t("Tap to load"))).css_classes([if cover.is_some() { "spoiler-cover" } else { "load-cover" }]).build();
        let weak = pic.downgrade();
        b.connect_clicked(move |b| {
            b.set_visible(false);
            if auto {
                return;
            }
            let weak = weak.clone();
            load(&url, move |t| {
                if let Some(p) = weak.upgrade() {
                    fill(&p, t);
                }
            });
        });
        o.add_overlay(&b);
    }
    o
}

/// A picture that fills [w]×[h] (scaled down to fit [max_w]), loaded on demand.
pub fn picture(url: String, w: u32, h: u32, max_w: i32) -> gtk::Picture {
    let (pw, ph) = fit(w, h, max_w, 320);
    let p = gtk::Picture::builder().width_request(pw).height_request(ph).can_shrink(true).content_fit(gtk::ContentFit::Cover).css_classes(["media"]).build();
    let weak = p.downgrade();
    load(&url, move |t| {
        if let Some(p) = weak.upgrade() {
            fill(&p, t);
        }
    });
    p
}

/// The picture, or a sign that it couldn't be loaded or opened.
fn fill(p: &gtk::Picture, t: Option<gdk::Texture>) {
    p.set_paintable(t.as_ref());
    if t.is_some() {
        p.remove_css_class("no-picture");
    } else {
        p.add_css_class("no-picture");
    }
}

/// The size to show w×h at, at most [max_w] wide and [max_h] tall.
pub fn fit(w: u32, h: u32, max_w: i32, max_h: i32) -> (i32, i32) {
    let (w, h) = (w.max(1) as f64, h.max(1) as f64);
    let s = (max_w as f64 / w).min(max_h as f64 / h).min(1.0);
    (((w * s) as i32).max(48), ((h * s) as i32).max(48))
}
