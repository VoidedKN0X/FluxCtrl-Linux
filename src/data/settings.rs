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
    /// (Kept beside `load_media`: older versions read only this one.)
    pub auto_images: bool,
    /// When pictures load: "always", "wifi" (not on mobile data) or "tap".
    pub load_media: Option<String>,
    /// No pictures next to messages.
    pub compact: bool,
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
            load_media: None,
            compact: false,
            reveal_spoilers: false,
            enter_sends: false,
            clock_24h: true,
            recent_emoji: vec![],
        }
    }
}

impl Settings {
    /// "always", "wifi" or "tap" (from the older switch when the choice was never made).
    pub fn media(&self) -> &'static str {
        match (self.load_media.as_deref(), self.auto_images) {
            (Some("tap"), _) => "tap",
            (Some("wifi"), _) => "wifi",
            (Some("always"), _) => "always",
            (_, true) => "always",
            (_, false) => "tap",
        }
    }
    pub fn set_media(&mut self, v: &str) {
        self.load_media = Some(v.to_string());
        self.auto_images = v != "tap";
    }
}

pub fn file() -> std::path::PathBuf {
    crate::data::config_dir().join("settings.json")
}

pub fn load() -> Settings {
    crate::intact::load(&file())
}

pub fn save(s: &Settings) -> bool {
    crate::saved::json(s, |b| crate::intact::write(&file(), b))
}

/// Changes a setting. What comes back is what holds from now on: without room to save it, the old one.
pub fn update(f: impl FnOnce(&mut Settings)) -> Settings {
    let mut s = load();
    f(&mut s);
    let kept = save(&s);
    crate::events::emit(&crate::events::Event::Settings);
    if kept { s } else { load() }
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

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn the_older_picture_switch_still_counts() {
        let old: Settings = serde_json::from_str(r#"{"auto_images": false}"#).unwrap();
        assert_eq!(old.media(), "tap");
        let old: Settings = serde_json::from_str(r#"{"auto_images": true}"#).unwrap();
        assert_eq!(old.media(), "always");
        let mut s: Settings = serde_json::from_str(r#"{"auto_images": true, "load_media": "wifi"}"#).unwrap();
        assert_eq!(s.media(), "wifi");
        s.set_media("tap");
        assert!(!s.auto_images);
        assert_eq!(s.media(), "tap");
    }
}
