// SPDX-License-Identifier: GPL-3.0-only
//! Backing up and restoring FluxCtrl's settings as a JSON file: the look, chats, notifications and
//! the app lock's "Lock again" time, plus the server you sign in to. Never in the file: your session
//! token, the push keys, the app PIN, or your messages.

use serde::{Deserialize, Serialize};

use crate::data::settings::{self, Settings};

pub const FORMAT: u32 = 1;
pub const MAX_BYTES: usize = 512 * 1024;

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Contents {
    pub app: String,
    pub format: u32,
    pub created_at: String,
    pub settings: Option<Settings>,
    pub server: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum BackupError {
    NotValid,
    TooNew,
}

pub fn export(now: &str) -> String {
    let mut s = settings::load();
    // The push topic belongs to this phone's registration.
    s.ntfy_topic.clear();
    let server = crate::data::account::load().map(|a| a.instance.origin).or_else(settings::load_last_instance);
    let c = Contents { app: "FluxCtrl".into(), format: FORMAT, created_at: now.to_string(), settings: Some(s), server };
    serde_json::to_string_pretty(&c).unwrap_or_default()
}

pub fn parse(text: &str) -> Result<Contents, BackupError> {
    let c: Contents = serde_json::from_str(text).map_err(|_| BackupError::NotValid)?;
    if c.app != "FluxCtrl" {
        return Err(BackupError::NotValid);
    }
    if c.format > FORMAT {
        return Err(BackupError::TooNew);
    }
    Ok(c)
}

/// Replaces the settings (the lock never waits longer than now; push stays as it is on this phone).
pub fn restore(c: &Contents) {
    if let Some(s) = &c.settings {
        let cur = settings::load();
        let mut new = s.clone();
        let stricter = |a: i64, b: i64| if a < 0 { b } else if b < 0 { a } else { a.min(b) };
        new.lock_timeout = stricter(cur.lock_timeout, s.lock_timeout);
        new.push = cur.push;
        new.ntfy_topic = cur.ntfy_topic;
        new.ntfy_server = cur.ntfy_server;
        settings::save(&new);
    }
    if let Some(sv) = &c.server {
        if crate::data::account::load().is_none() {
            settings::save_last_instance(sv);
        }
    }
}
