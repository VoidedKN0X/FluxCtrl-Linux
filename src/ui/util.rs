// SPDX-License-Identifier: GPL-3.0-only
//! Times, dates and sizes as the window shows them, in the app's language.

use gtk::glib;

use crate::i18n::{f, lang, t};

pub fn month(m: u32) -> &'static str {
    let i = (m.clamp(1, 12) - 1) as usize;
    match lang() {
        "nl" => ["jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec"][i],
        "fr" => ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."][i],
        "de" => ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."][i],
        _ => ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][i],
    }
}

/// The host of a server address ("https://ntfy.example.org/x" → "ntfy.example.org").
pub fn host(server: &str) -> String {
    let rest = server.split_once("://").map(|x| x.1).unwrap_or(server);
    rest.split('/').next().unwrap_or(rest).to_string()
}

pub fn today_iso() -> String {
    glib::DateTime::now_local().ok().and_then(|d| d.format("%Y-%m-%d").ok()).map(|s| s.to_string()).unwrap_or_default()
}


/// "2026-12-14T18:41:02.123Z" → Unix seconds.
pub fn parse_iso(s: &str) -> Option<i64> {
    glib::DateTime::from_iso8601(s, Some(&glib::TimeZone::utc())).ok().map(|d| d.to_unix())
}

fn hm(d: &glib::DateTime) -> String {
    if crate::data::settings::load().clock_24h {
        format!("{:02}:{:02}", d.hour(), d.minute())
    } else {
        let h = d.hour() % 12;
        format!("{}:{:02} {}", if h == 0 { 12 } else { h }, d.minute(), if d.hour() < 12 { "AM" } else { "PM" })
    }
}

/// A message's time: "18:41".
pub fn clock(ts: i64) -> String {
    glib::DateTime::from_unix_local(ts).map(|d| hm(&d)).unwrap_or_default()
}

/// The day a group of messages is from: "Today", "Yesterday", "14 Dec 2026".
pub fn day(ts: i64) -> String {
    let Ok(d) = glib::DateTime::from_unix_local(ts) else { return String::new() };
    let Ok(now) = glib::DateTime::now_local() else { return String::new() };
    let same = |a: &glib::DateTime, b: &glib::DateTime| a.year() == b.year() && a.day_of_year() == b.day_of_year();
    if same(&d, &now) {
        return t("Today").to_string();
    }
    if let Ok(y) = now.add_days(-1) {
        if same(&d, &y) {
            return t("Yesterday").to_string();
        }
    }
    format!("{} {} {}", d.day_of_month(), month(d.month() as u32), d.year())
}

/// Same calendar day.
pub fn same_day(a: i64, b: i64) -> bool {
    match (glib::DateTime::from_unix_local(a), glib::DateTime::from_unix_local(b)) {
        (Ok(x), Ok(y)) => x.year() == y.year() && x.day_of_year() == y.day_of_year(),
        _ => false,
    }
}

/// A list's time: today "18:41", else "14 Dec".
pub fn short(ts: i64) -> String {
    let Ok(d) = glib::DateTime::from_unix_local(ts) else { return String::new() };
    let now = glib::DateTime::now_local().ok();
    let today = now.as_ref().is_some_and(|n| n.year() == d.year() && n.day_of_year() == d.day_of_year());
    if today { hm(&d) } else { format!("{} {}", d.day_of_month(), month(d.month() as u32)) }
}

/// When something ends: today "18:41", else "14 Dec 18:41".
pub fn until(ts: i64) -> String {
    if same_day(ts, crate::data::now()) { clock(ts) } else { format!("{} {}", short(ts), clock(ts)) }
}

/// <t:unix:style> in a message: t, T, d, D, f, F or R.
pub fn timestamp_style(ts: i64, style: &str) -> String {
    let Ok(d) = glib::DateTime::from_unix_local(ts) else { return String::new() };
    let date = format!("{} {} {}", d.day_of_month(), month(d.month() as u32), d.year());
    match style {
        "t" => hm(&d),
        "T" => format!("{}:{:02}", hm(&d), d.second()),
        "d" => format!("{:02}/{:02}/{}", d.day_of_month(), d.month(), d.year()),
        "D" => date,
        "R" => {
            let diff = ts - crate::data::now();
            let (n, unit) = match diff.abs() {
                s if s < 60 => return t("just now").to_string(),
                s if s < 3600 => (s / 60, "min"),
                s if s < 86_400 => (s / 3600, "h"),
                s => (s / 86_400, "d"),
            };
            if diff < 0 { f("{n} {unit} ago", &[("n", &n), ("unit", &unit)]) } else { f("in {n} {unit}", &[("n", &n), ("unit", &unit)]) }
        }
        "F" => format!("{date} {}", hm(&d)),
        _ => format!("{date} {}", hm(&d)),
    }
}

/// "3.8 MB", "120 KB"
pub fn size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        let s = format!("{:.1} MB", bytes as f64 / 1048576.0);
        if crate::i18n::lang() == "en" { s } else { s.replace('.', ",") }
    } else {
        format!("{} KB", (bytes / 1024).max(1))
    }
}

/// A text view knows how tall its text is only once it has its width, and what it stands in doesn't ask again: after the
/// screen was turned, the last lines of a text were gone or had a gap below them. So it asks when its width changes.
pub fn follows_width(view: &gtk::TextView) {
    use gtk::prelude::*;
    let Some(a) = view.hadjustment() else { return };
    let (width, view) = (std::cell::Cell::new(0.0), view.downgrade());
    a.connect_page_size_notify(move |a| {
        let before = width.replace(a.page_size());
        if let (Some(v), true) = (view.upgrade(), before > 0.0 && before != a.page_size()) {
            // (After this layout.)
            v.add_tick_callback(|v, _| {
                v.queue_resize();
                gtk::glib::ControlFlow::Break
            });
        }
    });
}

/// Size steps ([adw::Breakpoint]) for a page that leave the focus where it is: add them to the bin, and put the overlay
/// where the page would be. A BreakpointBin hides what stands in it for a moment at every step, and a text field loses the
/// focus then: the on-screen keyboard closed as soon as it opened. So the bin stands empty behind the page and only
/// measures. The page can get as small as `width` x `height`, whatever it asks for: the steps have to make it fit.
pub fn steps(page: &impl gtk::prelude::IsA<gtk::Widget>, width: i32, height: i32) -> (gtk::Overlay, adw::BreakpointBin) {
    use gtk::prelude::*;
    let bin = adw::BreakpointBin::builder().width_request(width).height_request(height).child(&gtk::Box::default()).build();
    let over = gtk::Overlay::builder().child(&bin).build();
    over.add_overlay(page);
    (over, bin)
}

/// A text view without a scroller of its own only knows its own lines: while you type past the edge, its page stays where it
/// is and you no longer see what you write. So after each change you make, the page follows the line with the cursor, if that
/// is out of sight or under the floating tab bar.
pub fn follows_cursor(view: &gtk::TextView) {
    use gtk::prelude::*;
    let (view, asked) = (view.downgrade(), std::rc::Rc::new(std::cell::Cell::new(false)));
    let Some(buffer) = view.upgrade().map(|v| v.buffer()) else { return };
    // (Typing, Enter, deleting and pasting; not a text the app puts in.)
    buffer.connect_end_user_action(move |_| {
        let Some(v) = view.upgrade().filter(|v| v.has_focus() && !asked.replace(true)) else { return };
        // The text, and with it the page, gets its new height in the frames after this.
        let (asked, height, frames) = (asked.clone(), std::cell::Cell::new(-1.0), std::cell::Cell::new(0));
        v.add_tick_callback(move |v, _| {
            frames.set(frames.get() + 1);
            let page = v.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>();
            let upper = page.as_ref().map_or(0.0, |p| p.vadjustment().upper());
            if frames.get() < 3 || (height.replace(upper) != upper && frames.get() < 12) {
                return gtk::glib::ControlFlow::Continue;
            }
            asked.set(false);
            if let Some(page) = page {
                line_in_sight(v, &page);
            }
            gtk::glib::ControlFlow::Break
        });
    });
}

fn line_in_sight(v: &gtk::TextView, page: &gtk::ScrolledWindow) {
    use gtk::prelude::*;
    let line = v.cursor_locations(None).0;
    let (x, y) = v.buffer_to_window_coords(gtk::TextWindowType::Widget, line.x(), line.y());
    let at = |w: &gtk::Widget, x: i32, y: i32| v.compute_point(w, &gtk::graphene::Point::new(x as f32, y as f32));
    let Some(top) = at(page.upcast_ref(), x, y).map(|p| f64::from(p.y())) else { return };
    let (a, bottom) = (page.vadjustment(), top + f64::from(line.height()));
    let room = a.page_size();
    // The tab bar lies over the middle of the end of the page.
    let covered = || {
        let root = v.root()?.upcast::<gtk::Widget>();
        let p = at(&root, v.width() / 2, y + line.height() / 2)?;
        let on = root.pick(f64::from(p.x()), f64::from(p.y()), gtk::PickFlags::INSENSITIVE)?;
        Some(on != *v.upcast_ref::<gtk::Widget>() && !on.is_ancestor(v) && !v.is_ancestor(&on))
    };
    let by = if top < 0.0 {
        top - 8.0
    } else if bottom > room {
        bottom + 8.0 - room
    } else if top > room / 2.0 && covered().unwrap_or(false) {
        (bottom + 96.0 - room).clamp(0.0, top)
    } else {
        return;
    };
    a.set_value(a.value() + by);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_and_sizes() {
        assert_eq!(host("https://chat.example.org/base"), "chat.example.org");
        assert_eq!(size(3 * 1048576), "3.0 MB");
        assert_eq!(parse_iso("1970-01-01T00:01:00.000Z"), Some(60));
    }
}
