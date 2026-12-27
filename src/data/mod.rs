// SPDX-License-Identifier: GPL-3.0-only
//! What FluxCtrl keeps: its settings, the signed-in account (the session token only in the keyring),
//! the app lock, and the settings file for backing up.

pub mod away;
pub mod account;
pub mod backup;
pub mod keyring;
#[cfg(test)]
pub mod fake_keyring;
pub mod fprint;
pub mod guard;
pub mod lock;
pub mod lockstate;
pub(crate) use crate::intact;
pub mod reset;
pub mod settings;

/// ~/.local/share/fluxctrl (the app lock's state).
pub fn data_dir() -> std::path::PathBuf {
    gtk::glib::user_data_dir().join("fluxctrl")
}

/// ~/.config/fluxctrl
pub fn config_dir() -> std::path::PathBuf {
    gtk::glib::user_config_dir().join("fluxctrl")
}

/// ~/.cache/fluxctrl (pictures)
pub fn cache_dir() -> std::path::PathBuf {
    gtk::glib::user_cache_dir().join("fluxctrl")
}

/// Writes a file only this user can read, atomically.
pub fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    if let Some(d) = path.parent() {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(d)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    {
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(bytes)?;
    }
    std::fs::rename(&tmp, path)
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}
