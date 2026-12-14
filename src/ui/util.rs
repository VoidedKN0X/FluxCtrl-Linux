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

/// "18:41" today, "14 Dec 18:41" on another day; "" for 0.
pub fn when(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    let Ok(d) = glib::DateTime::from_unix_local(ts) else { return String::new() };
    let now = glib::DateTime::now_local().ok();
    let hm = format!("{:02}:{:02}", d.hour(), d.minute());
    let today = now.is_some_and(|n| n.year() == d.year() && n.day_of_year() == d.day_of_year());
    if today { hm } else { format!("{} {} {hm}", d.day_of_month(), month(d.month() as u32)) }
}

/// "3 min", "2 h", "4 d"
pub fn ago(ts: i64) -> String {
    let s = (crate::data::now() - ts).max(0);
    if s < 60 {
        t("just now").to_string()
    } else if s < 3600 {
        f("{n} min ago", &[("n", &(s / 60))])
    } else if s < 86_400 {
        f("{n} h ago", &[("n", &(s / 3600))])
    } else {
        f("{n} d ago", &[("n", &(s / 86_400))])
    }
}

/// "3.8 MB"
pub fn mb(kb: u64) -> String {
    format!("{:.1} MB", kb as f64 / 1024.0)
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
        format!("{:.1} MB", bytes as f64 / 1048576.0)
    } else {
        format!("{} KB", (bytes / 1024).max(1))
    }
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
