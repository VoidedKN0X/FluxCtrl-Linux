// SPDX-License-Identifier: GPL-3.0-only
//! Notification settings, kept on the server like in Fluxer's own apps: per community (mute for a
//! while or until you turn it back on, all messages / only mentions / nothing, @everyone and role
//! mentions, push to phones) and per channel or conversation (mute, its own level).

use std::collections::HashMap;

use adw::prelude::*;
use serde_json::{Value, json};

use crate::api::types::{Channel, ChannelOverride, GuildSettings, notify_level};
use crate::i18n::t;
use crate::session;
use crate::store;
use crate::ui::widgets::*;
use crate::ui::window::Window;

fn path(guild: Option<&str>) -> String {
    match guild {
        Some(g) => format!("/users/@me/guilds/{g}/settings"),
        None => "/users/@me/guilds/@me/settings".to_string(),
    }
}

/// Sends a change and applies the answer (the Gateway sends it too).
fn patch(win: &Window, guild: Option<&str>, body: Value) {
    let (w, p) = (win.clone(), path(guild));
    crate::rt::spawn_local(async move {
        match session::call(move |a| async move { a.patch(&p, &body).await }).await {
            Ok(v) => {
                if v.is_object() {
                    crate::store::dispatch("USER_GUILD_SETTINGS_UPDATE", &v);
                }
            }
            Err(e) => w.toast(&e.text()),
        }
    });
}

fn current(guild: Option<&str>) -> GuildSettings {
    store::with(|s| s.gsettings.get(guild.unwrap_or("")).cloned()).unwrap_or(GuildSettings { message_notifications: notify_level::INHERIT, mobile_push: true, ..Default::default() })
}

fn overrides_json(map: &HashMap<String, ChannelOverride>) -> Value {
    let mut out = serde_json::Map::new();
    for (k, o) in map {
        out.insert(k.clone(), json!({"collapsed": o.collapsed, "message_notifications": o.message_notifications, "muted": o.muted, "mute_config": o.mute_config}));
    }
    Value::Object(out)
}

/// The mute's end: minutes from now, or None for "until I turn it back on".
fn mute_config(minutes: Option<i64>) -> Value {
    match minutes {
        Some(m) => json!({"end_time": (crate::data::now() + m * 60) * 1000, "selected_time_window": m * 60}),
        None => Value::Null,
    }
}

fn change_channel(win: &Window, guild: Option<&str>, channel_id: &str, f: impl FnOnce(&mut ChannelOverride)) {
    let set = current(guild);
    let mut map = set.channel_overrides.unwrap_or_default();
    let mut o = map.get(channel_id).cloned().unwrap_or(ChannelOverride { message_notifications: notify_level::INHERIT, ..Default::default() });
    f(&mut o);
    map.insert(channel_id.to_string(), o);
    patch(win, guild, json!({"channel_overrides": overrides_json(&map)}));
}

pub fn set_channel_mute(win: &Window, guild: Option<&str>, channel_id: &str, on: bool) {
    if !on {
        change_channel(win, guild, channel_id, |o| {
            o.muted = false;
            o.mute_config = None;
        });
        return;
    }
    let (w, g, c) = (win.clone(), guild.map(str::to_string), channel_id.to_string());
    duration_sheet(win, move |minutes| {
        change_channel(&w, g.as_deref(), &c, |o| {
            o.muted = true;
            o.mute_config = minutes.map(|m| mute_config(Some(m)));
        })
    });
}

fn duration_sheet(win: &Window, on: impl Fn(Option<i64>) + 'static) {
    let options: Vec<(i64, String)> = vec![(15, t("For 15 minutes").into()), (60, t("For 1 hour").into()), (180, t("For 3 hours").into()), (480, t("For 8 hours").into()), (1440, t("For 24 hours").into()), (0, t("Until I turn it back on").into())];
    choice_sheet(win.widget(), t("Mute"), options, None, move |m| on(if m == 0 { None } else { Some(m) }));
}

fn level_name(l: i64) -> &'static str {
    match l {
        notify_level::ALL => t("All messages"),
        notify_level::MENTIONS => t("Only @mentions"),
        notify_level::NOTHING => t("Nothing"),
        _ => t("Use the default"),
    }
}

pub fn guild_sheet(win: &Window, guild_id: &str) {
    let set = current(Some(guild_id));
    let col = vbox(12);
    col.set_margin_start(12);
    col.set_margin_end(12);
    col.set_margin_bottom(16);
    let g = group(None, None);
    let gid = guild_id.to_string();
    let w = win.clone();
    let muted = store::with(|s| s.guild_muted(Some(guild_id)));
    g.add(&switch_row(t("Mute community"), Some(t("No notifications and no unread dot, except where you're mentioned")), Some("notifications-disabled-symbolic"), muted, {
        let (w, gid) = (w.clone(), gid.clone());
        move |on| {
            if on {
                let (w2, g2) = (w.clone(), gid.clone());
                duration_sheet(&w, move |m| patch(&w2, Some(&g2), json!({"muted": true, "mute_config": mute_config(m)})));
            } else {
                patch(&w, Some(&gid), json!({"muted": false, "mute_config": null}));
            }
        }
    }));
    let lvl = if set.message_notifications == notify_level::INHERIT { notify_level::MENTIONS } else { set.message_notifications };
    let (w2, g2) = (w.clone(), gid.clone());
    g.add(&nav_row(t("Notify me about"), Some(level_name(lvl)), Some("preferences-system-notifications-symbolic"), move || {
        let (w3, g3) = (w2.clone(), g2.clone());
        choice_sheet(w2.widget(), t("Notify me about"), vec![(0i64, level_name(0).into()), (1, level_name(1).into()), (2, level_name(2).into())], Some(lvl), move |l| patch(&w3, Some(&g3), json!({"message_notifications": l})));
    }));
    let (w2, g2) = (w.clone(), gid.clone());
    g.add(&switch_row(t("Ignore @everyone and @here"), None, Some("fluxctrl-at-symbolic"), set.suppress_everyone, move |on| patch(&w2, Some(&g2), json!({"suppress_everyone": on}))));
    let (w2, g2) = (w.clone(), gid.clone());
    g.add(&switch_row(t("Ignore role mentions"), None, Some("system-users-symbolic"), set.suppress_roles, move |on| patch(&w2, Some(&g2), json!({"suppress_roles": on}))));
    let (w2, g2) = (w.clone(), gid.clone());
    g.add(&switch_row(t("Push notifications"), Some(t("Fluxer pushes this community's notifications to your phones")), Some("phone-symbolic"), set.mobile_push, move |on| patch(&w2, Some(&g2), json!({"mobile_push": on}))));
    col.append(&g);
    let name = store::with(|s| s.guild_name(guild_id));
    sheet(win.widget(), &name, &col);
}

pub fn channel_sheet(win: &Window, c: &Channel) {
    let guild = c.guild_id.clone();
    let set = current(guild.as_deref());
    let o = set.channel_overrides.as_ref().and_then(|m| m.get(&c.id)).cloned().unwrap_or(ChannelOverride { message_notifications: notify_level::INHERIT, ..Default::default() });
    let col = vbox(12);
    col.set_margin_start(12);
    col.set_margin_end(12);
    col.set_margin_bottom(16);
    let g = group(None, None);
    let (w, gid, cid) = (win.clone(), guild.clone(), c.id.clone());
    g.add(&switch_row(t("Mute"), Some(t("No notifications and no unread mark, except where you're mentioned")), Some("notifications-disabled-symbolic"), store::with(|s| s.channel_muted(&c.id)), move |on| set_channel_mute(&w, gid.as_deref(), &cid, on)));
    if guild.is_some() {
        let lvl = o.message_notifications;
        let (w, gid, cid) = (win.clone(), guild.clone(), c.id.clone());
        g.add(&nav_row(t("Notify me about"), Some(level_name(lvl)), Some("preferences-system-notifications-symbolic"), move || {
            let (w2, g2, c2) = (w.clone(), gid.clone(), cid.clone());
            choice_sheet(w.widget(), t("Notify me about"), vec![(3i64, level_name(3).into()), (0, level_name(0).into()), (1, level_name(1).into()), (2, level_name(2).into())], Some(lvl), move |l| change_channel(&w2, g2.as_deref(), &c2, |o| o.message_notifications = l));
        }));
        let (w, gid) = (win.clone(), guild.clone().unwrap_or_default());
        g.add(&nav_row(t("Community settings"), None, Some("fluxctrl-groups-symbolic"), move || guild_sheet(&w, &gid)));
    }
    col.append(&g);
    let title = store::with(|s| s.channel_title(c));
    sheet(win.widget(), &title, &col);
}

/// Direct messages as a whole (Settings).
pub fn dm_sheet(win: &Window) {
    let col = vbox(12);
    col.set_margin_start(12);
    col.set_margin_end(12);
    col.set_margin_bottom(16);
    let g = group(None, None);
    let w = win.clone();
    g.add(&switch_row(t("Mute all direct messages"), None, Some("notifications-disabled-symbolic"), store::with(|s| s.guild_muted(None)), move |on| patch(&w, None, json!({"muted": on, "mute_config": null}))));
    col.append(&g);
    sheet(win.widget(), t("Direct messages"), &col);
}
