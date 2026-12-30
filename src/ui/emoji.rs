// SPDX-License-Identifier: GPL-3.0-only
//! Emoji: the picker (recent, your communities' custom emoji, and every Unicode emoji by group, with
//! search), and `:name:` lookups for the composer. The Unicode list is the Unicode Consortium's
//! emoji-test.txt (Unicode License v3), up to Emoji 15.0, without skin-tone variants.

use std::rc::Rc;
use std::sync::OnceLock;

use adw::prelude::*;

use crate::api::types::Emoji;
use crate::i18n::t;
use crate::store;
use crate::ui::widgets::*;
use crate::ui::window::Window;

struct Entry {
    group: &'static str,
    ch: &'static str,
    name: &'static str,
}

fn all() -> &'static Vec<Entry> {
    static E: OnceLock<Vec<Entry>> = OnceLock::new();
    E.get_or_init(|| {
        include_str!("../../data/emoji.tsv")
            .lines()
            .filter_map(|l| {
                let mut p = l.splitn(3, '\t');
                Some(Entry { group: p.next()?, ch: p.next()?, name: p.next()? })
            })
            .collect()
    })
}

/// Common short names chat apps use, mapped to their emoji.
const ALIASES: &[(&str, &str)] = &[
    ("thumbsup", "👍"), ("+1", "👍"), ("thumbsdown", "👎"), ("-1", "👎"), ("heart", "❤️"), ("joy", "😂"), ("smile", "😄"), ("smiley", "😃"),
    ("grin", "😁"), ("sob", "😭"), ("cry", "😢"), ("fire", "🔥"), ("tada", "🎉"), ("eyes", "👀"), ("ok_hand", "👌"), ("wave", "👋"), ("pray", "🙏"),
    ("rofl", "🤣"), ("thinking", "🤔"), ("laughing", "😆"), ("wink", "😉"), ("blush", "😊"), ("clap", "👏"), ("100", "💯"), ("star", "⭐"),
    ("rocket", "🚀"), ("skull", "💀"), ("sweat_smile", "😅"), ("heart_eyes", "😍"), ("sunglasses", "😎"), ("shrug", "🤷"), ("facepalm", "🤦"),
    ("check", "✅"), ("x", "❌"), ("warning", "⚠️"), ("sparkles", "✨"), ("party", "🥳"), ("hug", "🤗"), ("muscle", "💪"), ("coffee", "☕"),
];

/// "grinning face" → "grinning_face"
fn snake(name: &str) -> String {
    name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect::<String>().split('_').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("_")
}

/// The short name of a Unicode emoji ("👍" → "thumbs_up").
pub fn short_name(ch: &str) -> String {
    if let Some((a, _)) = ALIASES.iter().find(|(_, e)| *e == ch) {
        return a.to_string();
    }
    all().iter().find(|e| e.ch == ch).map(|e| snake(e.name)).unwrap_or_default()
}

fn unicode(ch: &str) -> Emoji {
    Emoji { id: None, name: ch.to_string(), animated: false, available: None }
}

/// `:name:` → the emoji (your communities' custom ones first, the current one before others).
pub fn lookup(name: &str, guild: Option<&str>) -> Option<Emoji> {
    let n = name.to_lowercase();
    let custom = store::with(|s| s.emoji_sets(guild).into_iter().flat_map(|(_, _, v)| v).find(|e| e.name.to_lowercase() == n));
    if custom.is_some() {
        return custom;
    }
    if let Some((_, e)) = ALIASES.iter().find(|(a, _)| *a == n) {
        return Some(unicode(e));
    }
    all().iter().find(|e| snake(e.name) == n).map(|e| unicode(e.ch))
}

/// Emoji whose name contains [q], best matches first.
pub fn search(q: &str, guild: Option<&str>, max: usize) -> Vec<Emoji> {
    let q = q.to_lowercase();
    let mut out: Vec<(u8, Emoji)> = vec![];
    for (_, _, list) in store::with(|s| s.emoji_sets(guild)) {
        for e in list {
            let n = e.name.to_lowercase();
            if n.contains(&q) {
                out.push((if n.starts_with(&q) { 0 } else { 2 }, e));
            }
        }
    }
    for (a, e) in ALIASES {
        if a.starts_with(&q) && !out.iter().any(|(_, x)| x.name == *e) {
            out.push((0, unicode(e)));
        }
    }
    for e in all() {
        let n = snake(e.name);
        if n.contains(&q) && !out.iter().any(|(_, x)| x.name == e.ch) {
            out.push((if n.starts_with(&q) { 1 } else { 3 }, unicode(e.ch)));
        }
    }
    out.sort_by_key(|(r, _)| *r);
    out.into_iter().take(max).map(|(_, e)| e).collect()
}

const GROUPS: &[(&str, &str)] = &[("smileys", "😀"), ("people", "👋"), ("nature", "🐶"), ("food", "🍕"), ("travel", "🚗"), ("activities", "⚽"), ("objects", "💡"), ("symbols", "❤️"), ("flags", "🏳️")];

fn emoji_button(e: &Emoji, on: &Rc<dyn Fn(Emoji)>, d: &adw::Dialog) -> gtk::Button {
    let b = match &e.id {
        Some(id) => {
            let b = gtk::Button::builder().css_classes(["flat", "emoji-cell"]).tooltip_text(format!(":{}:", e.name)).build();
            b.set_child(Some(&crate::ui::images::emoji_image(id, 28)));
            b
        }
        None => gtk::Button::builder().label(&e.name).css_classes(["flat", "emoji-cell"]).build(),
    };
    let (on, d, e) = (on.clone(), d.clone(), e.clone());
    b.connect_clicked(move |_| {
        d.close();
        on(e.clone());
    });
    b
}

fn grid() -> gtk::FlowBox {
    // (Large text: six don't fit beside each other.)
    let least = if gtk::Settings::default().is_some_and(|s| s.gtk_xft_dpi() > 98304 * 5 / 4) { 4 } else { 6 };
    gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).homogeneous(true).min_children_per_line(least).max_children_per_line(9).column_spacing(0).row_spacing(0).valign(gtk::Align::Start).build()
}

/// The emoji picker as a bottom sheet.
pub fn pick(win: &Window, _anchor: &gtk::Widget, guild: Option<&str>, on: impl Fn(Emoji) + 'static) {
    let on: Rc<dyn Fn(Emoji)> = Rc::new(on);
    let d = adw::Dialog::builder().content_width(520).content_height(560).title(t("Emoji")).build();
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&adw::HeaderBar::new());
    let col = vbox(8);
    col.set_margin_start(12);
    col.set_margin_end(12);
    col.set_margin_bottom(12);
    let entry = gtk::SearchEntry::builder().placeholder_text(t("Search emoji")).build();
    crate::ui::hint::fits(&entry);
    col.append(&entry);
    // Tabs: recent, each community with custom emoji, the Unicode groups.
    let tabs = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    let tabs_sc = gtk::ScrolledWindow::builder().child(&tabs).vscrollbar_policy(gtk::PolicyType::Never).css_classes(["emoji-tabs"]).build();
    col.append(&tabs_sc);
    let body = vbox(0);
    let sc = gtk::ScrolledWindow::builder().child(&body).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
    col.append(&sc);
    tv.set_content(Some(&col));
    d.set_child(Some(&tv));
    let guild = guild.map(str::to_string);
    let show: Rc<dyn Fn(String)> = {
        let (body, on, d, guild) = (body.clone(), on.clone(), d.clone(), guild.clone());
        Rc::new(move |which: String| {
            clear(&body);
            let g = grid();
            let list: Vec<Emoji> = if which == "recent" {
                let r = crate::data::settings::load().recent_emoji;
                let r = if r.is_empty() { ["👍", "❤️", "😂", "😮", "😢", "🙏", "🎉", "🔥"].iter().map(|s| s.to_string()).collect() } else { r };
                r.iter().map(|c| unicode(c)).collect()
            } else if let Some(gid) = which.strip_prefix("guild:") {
                store::with(|s| s.guilds.get(gid).map(|g| g.emojis.clone()).unwrap_or_default())
            } else {
                all().iter().filter(|e| e.group == which).map(|e| unicode(e.ch)).collect()
            };
            let _ = &guild;
            for e in &list {
                g.insert(&emoji_button(e, &on, &d), -1);
            }
            body.append(&g);
        })
    };
    let add_tab = |key: String, child: gtk::Widget| {
        let b = gtk::Button::builder().child(&child).css_classes(["flat", "emoji-tab"]).build();
        let (show, k) = (show.clone(), key);
        b.connect_clicked(move |_| show(k.clone()));
        tabs.append(&b);
    };
    add_tab("recent".into(), icon("document-open-recent-symbolic", 18, &[]).upcast());
    for (gid, _name, list) in store::with(|s| s.emoji_sets(guild.as_deref())) {
        let first = list.first().and_then(|e| e.id.clone()).unwrap_or_default();
        add_tab(format!("guild:{gid}"), crate::ui::images::emoji_image(&first, 22).upcast());
    }
    for (g, sample) in GROUPS {
        add_tab(g.to_string(), gtk::Label::new(Some(sample)).upcast());
    }
    show("recent".into());
    let (body2, on2, d2, g2) = (body.clone(), on.clone(), d.clone(), guild.clone());
    let show2 = show.clone();
    entry.connect_search_changed(move |e| {
        let q = e.text().to_string();
        if q.trim().is_empty() {
            show2("recent".into());
            return;
        }
        clear(&body2);
        let g = grid();
        for em in search(q.trim(), g2.as_deref(), 120) {
            g.insert(&emoji_button(&em, &on2, &d2), -1);
        }
        body2.append(&g);
    });
    d.present(Some(win.widget()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(snake("grinning face"), "grinning_face");
        assert_eq!(short_name("👍"), "thumbsup");
        assert!(all().len() > 1500);
        assert_eq!(lookup("thumbsup", None).map(|e| e.name), Some("👍".into()));
        assert_eq!(lookup("grinning_face", None).map(|e| e.name), Some("😀".into()));
    }
}
