// SPDX-License-Identifier: GPL-3.0-only
//! The signed-in account: the instance (as discovered) and who you are, in
//! ~/.config/fluxctrl/account.json; the session token only in the keyring.

use serde::{Deserialize, Serialize};

use crate::api::Instance;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Account {
    pub instance: Instance,
    pub user_id: String,
    pub username: String,
    pub display: String,
    /// The device proof from sign-in, offered again next time (identifier-first sign-in).
    pub device_proof: String,
}

impl Account {
    /// The keyring's "account" attribute: user id and instance.
    pub fn key(&self) -> String {
        format!("{}@{}", self.user_id, crate::ui::util::host(&self.instance.origin))
    }
}

fn file() -> std::path::PathBuf {
    crate::data::config_dir().join("account.json")
}

pub fn load() -> Option<Account> {
    let a: Account = std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok())?;
    (!a.user_id.is_empty()).then_some(a)
}

pub fn save(a: &Account) {
    let _ = crate::data::write_private(&file(), &serde_json::to_vec_pretty(a).unwrap_or_default());
}

/// The session token (blocking: the keyring).
pub fn token(a: &Account) -> Option<String> {
    crate::data::keyring::get("token", &a.key())
}

pub fn store_token(a: &Account, token: &str) -> bool {
    crate::data::keyring::put("token", &a.key(), &format!("FluxCtrl session ({})", a.username), token)
}

/// Forgets the account here (token, push keys, the file).
pub fn forget(a: &Account) {
    crate::data::keyring::delete("token", &a.key());
    crate::data::keyring::delete("webpush", &a.key());
    let _ = std::fs::remove_file(file());
}
