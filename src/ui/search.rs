// SPDX-License-Identifier: GPL-3.0-only
//! Searching messages: in one channel, one community, or all your conversations, with filters for
//! who wrote it and what it has (pictures, files, links), as the instance's search allows.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use serde_json::json;

use crate::api::types::Message;
use crate::i18n::{plural, t};
use crate::session;
use crate::ui::widgets::*;
use crate::ui::window::Window;

pub fn page(win: &Window, guild_id: Option<String>, channel_id: Option<String>) -> adw::NavigationPage {
    let col = column();
    let entry = gtk::SearchEntry::builder().placeholder_text(t("Search messages")).hexpand(true).build();
    crate::ui::hint::fits(&entry);
    col.append(&entry);
    let filters = hbox(6);
    let has: [(&str, &str); 4] = [("", t("Everything")), ("image", t("Pictures")), ("file", t("Files")), ("link", t("Links"))];
    let first = gtk::ToggleButton::builder().label(has[0].1).active(true).css_classes(["chip-toggle"]).build();
    filters.append(&first);
    let which = Rc::new(std::cell::RefCell::new(String::new()));
    let mut buttons = vec![(first.clone(), String::new())];
    for (k, l) in &has[1..] {
        let b = gtk::ToggleButton::builder().label(*l).group(&first).css_classes(["chip-toggle"]).build();
        filters.append(&b);
        buttons.push((b, k.to_string()));
    }
    let fsc = gtk::ScrolledWindow::builder().child(&filters).vscrollbar_policy(gtk::PolicyType::Never).build();
    col.append(&fsc);
    let scope_all = gtk::CheckButton::builder().child(&gtk::Label::builder().label(if channel_id.is_some() { t("Search the whole community") } else { t("Search all your conversations and communities") }).wrap(true).xalign(0.0).build()).active(false).build();
    if guild_id.is_some() || channel_id.is_some() {
        col.append(&scope_all);
    }
    let status = label("", &["dim-label"]);
    col.append(&status);
    let list = vbox(10);
    col.append(&list);
    let page_n = Rc::new(Cell::new(1));
    // Counts the searches: an answer to an earlier one is dropped.
    let turn = Rc::new(Cell::new(0u32));
    let run = {
        let (w, e, l, st, which, g, c, all, page_n) = (win.clone(), entry.clone(), list.clone(), status.clone(), which.clone(), guild_id.clone(), channel_id.clone(), scope_all.clone(), page_n.clone());
        Rc::new(move |more: bool| {
            let q = e.text().trim().to_string();
            let kind = which.borrow().clone();
            if !more {
                page_n.set(1);
                turn.set(turn.get().wrapping_add(1));
                clear(&l);
                st.set_label("");
            }
            if q.is_empty() && kind.is_empty() {
                return;
            }
            let mut body = json!({"hits_per_page": 25, "page": page_n.get()});
            if !q.is_empty() {
                body["content"] = json!(q);
            }
            if !kind.is_empty() {
                body["has"] = json!([kind]);
            }
            match (&c, &g, all.is_active()) {
                (Some(ch), _, false) => {
                    body["context_channel_id"] = json!(ch);
                    if let Some(gid) = &g {
                        body["context_guild_id"] = json!(gid);
                        body["channel_ids"] = json!([ch]);
                    }
                }
                (_, Some(gid), false) => body["context_guild_id"] = json!(gid),
                (Some(_), Some(gid), true) => body["context_guild_id"] = json!(gid),
                _ => body["scope"] = json!("all"),
            }
            st.set_label(t("Searching…"));
            let (w, l, st, page_n, turn, asked) = (w.clone(), l.clone(), st.clone(), page_n.clone(), turn.clone(), turn.get());
            crate::rt::spawn_local(async move {
                let r = session::call(move |a| async move { a.post("/search/messages", &body).await }).await;
                if turn.get() != asked {
                    return;
                }
                match r {
                    Ok(v) if v["indexing"].as_bool() == Some(true) => st.set_label(t("The server is still preparing search here. Try again in a few minutes.")),
                    Ok(v) => {
                        let total = v["total"].as_i64().unwrap_or(0);
                        st.set_label(&plural(total, "{n} result", "{n} results", &[]));
                        for m in v["messages"].as_array().into_iter().flatten() {
                            if let Ok(m) = serde_json::from_value::<Message>(m.clone()) {
                                l.append(&crate::ui::msglist::card(&w, &m, true));
                            }
                        }
                        if (page_n.get() * 25) < total as i32 {
                            page_n.set(page_n.get() + 1);
                            st.set_label(&format!("{} · {}", plural(total, "{n} result", "{n} results", &[]), t("scroll for more")));
                        }
                    }
                    Err(e) if e.code() == "FEATURE_TEMPORARILY_DISABLED" => st.set_label(t("This server has no message search.")),
                    // (The next page: scrolling asks again.)
                    Err(e) if more => st.set_label(&format!("{} · {}", e.text(), t("scroll for more"))),
                    Err(e) => st.set_label(&e.text()),
                }
            });
        })
    };
    let r = run.clone();
    entry.connect_activate(move |_| r(false));
    for (b, k) in buttons {
        let (r, w2) = (run.clone(), which.clone());
        b.connect_toggled(move |b| {
            if b.is_active() {
                *w2.borrow_mut() = k.clone();
                r(false);
            }
        });
    }
    let r = run.clone();
    scope_all.connect_toggled(move |_| r(false));
    let sc = scrolled(&col);
    let (r, st) = (run.clone(), status.clone());
    sc.vadjustment().connect_value_changed(move |a| {
        if a.upper() - a.page_size() - a.value() < 200.0 && st.label().contains(t("scroll for more")) {
            st.set_label(t("Searching…"));
            r(true);
        }
    });
    let tv = adw::ToolbarView::new();
    let sub = channel_id.as_deref().map(crate::ui::msglist::place).or(guild_id.as_deref().map(|g| crate::store::with(|s| s.guild_name(g))));
    tv.add_top_bar(&BackBar::new(t("Search"), sub.as_deref(), None).hb);
    tv.set_content(Some(&sc));
    let p = adw::NavigationPage::builder().title(t("Search")).child(&tv).build();
    let e2 = entry.clone();
    p.connect_shown(move |_| {
        e2.grab_focus();
    });
    p
}
