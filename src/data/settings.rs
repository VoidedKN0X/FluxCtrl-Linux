// SPDX-License-Identifier: GPL-3.0-only
//! FluxCtrl's own settings (~/.config/fluxctrl/settings.json): the look, the app lock's timing,
//! notifications and background mode, and how chats show.

use serde::{Deserialize, Serialize};

/// Seconds away before the lock asks again; -1 only when the app restarts.
pub const LOCK_TIMEOUTS: [i64; 6] = [0, 60, 300, 900, 3600, -1];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "system", "light", "dark" or "black".
    pub theme: String,
    pub wallpaper_colour: bool,
    pub reduce_transparency: bool,
    pub lock_timeout: i64,
    /// Notifications at all.
    pub notifications: bool,
    /// Show who wrote what in notifications (otherwise "New message").
    pub previews: bool,
    /// Keep the Gateway connection with the window closed (FluxCtrl stays running).
    /// FluxCtrl may run with its window closed (staying connected, or push through ntfy).
    pub run_in_background: bool,
    pub background: bool,
    /// Instant push through ntfy (Fluxer's UnifiedPush) instead of staying connected.
    pub push: bool,
    pub ntfy_server: String,
    pub ntfy_topic: String,
    /// Incoming calls ring (direct messages and groups).
    pub ring: bool,
    /// Let others see when you're typing.
    pub send_typing: bool,
    /// Link previews and rich embeds under messages.
    pub embeds: bool,
    /// Pictures in messages load by themselves (otherwise on a tap).
    pub auto_images: bool,
    /// Show 18+ (spoiler-marked and explicit) pictures without a tap.
    pub reveal_spoilers: bool,
    /// Enter sends (otherwise the send button; Enter makes a new line).
    pub enter_sends: bool,
    /// 24-hour times.
    pub clock_24h: bool,
    /// Recently used emoji, newest first.
    pub recent_emoji: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            wallpaper_colour: true,
            reduce_transparency: false,
            lock_timeout: 0,
            notifications: true,
            previews: true,
            run_in_background: true,
            background: true,
            push: false,
            ntfy_server: "https://ntfy.sh".into(),
            ntfy_topic: String::new(),
            ring: true,
            send_typing: true,
            embeds: true,
            auto_images: true,
            reveal_spoilers: false,
            enter_sends: false,
            clock_24h: true,
            recent_emoji: vec![],
        }
    }
}

fn file() -> std::path::PathBuf {
    crate::data::config_dir().join("settings.json")
}

pub fn load() -> Settings {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(s: &Settings) {
    let _ = crate::data::write_private(&file(), &serde_json::to_vec_pretty(s).unwrap_or_default());
}

pub fn update(f: impl FnOnce(&mut Settings)) -> Settings {
    let mut s = load();
    f(&mut s);
    save(&s);
    crate::events::emit(&crate::events::Event::Settings);
    s
}

/// Puts an emoji first in the recent list (at most 24).
pub fn used_emoji(e: &str) {
    let mut s = load();
    s.recent_emoji.retain(|x| x != e);
    s.recent_emoji.insert(0, e.to_string());
    s.recent_emoji.truncate(24);
    save(&s);
}

/// The server typed last on the sign-in screen.
pub fn load_last_instance() -> Option<String> {
    std::fs::read_to_string(crate::data::config_dir().join("last-server")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn save_last_instance(origin: &str) {
    let _ = crate::data::write_private(&crate::data::config_dir().join("last-server"), origin.as_bytes());
}
