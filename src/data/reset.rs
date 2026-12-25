// SPDX-License-Identifier: GPL-3.0-only
//! "Forgot PIN?": everything behind the lock goes first, the app lock last.
//!
//! That a reset has started is written down first, in a file that survives FluxCtrl being killed, and
//! FluxCtrl starts again: nothing of the old run (open connections, copies in memory) can write
//! anything back. The erasing happens at that start, before a window shows, and is done again at the
//! next one if it was cut off. The lock is only taken off when everything is gone. Only FluxCtrl's
//! own folders and keyring items are touched, never your account.
//! Signing out at the server is tried first; when that fails everything here still goes, and FluxCtrl
//! says so ([take_notice]).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::data::{guard, keyring, lock, settings};

/// The server couldn't be told; said once in the window.
static NOTICE: AtomicBool = AtomicBool::new(false);
/// What the marker says once the server ended the session.
const SIGNED_OUT: &[u8] = b"signed out";

/// The last try left something behind (the lock screen says so).
static FAILED: AtomicBool = AtomicBool::new(false);

fn marker() -> PathBuf {
    super::data_dir().join("reset-started")
}

/// Makes a new or removed file in [dir] survive a power cut.
fn sync_dir(dir: &Path) {
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
}

/// Test builds: CTRL_TEST_RESET_KILL=<step> ends the app at that step, with no chance to tidy up.
fn test_kill(step: &str) {
    if crate::hook!("CTRL_TEST_RESET_KILL").as_deref() == Ok(step) {
        std::process::abort();
    }
}

/// Writes down that everything has to go, and starts FluxCtrl again to do it. Only returns when
/// that didn't work; nothing has changed then.
pub async fn start(api: Option<crate::api::Api>) {
    if guard::write_private(&marker(), b"1").is_err() {
        return;
    }
    sync_dir(&super::data_dir());
    if let Some(api) = api {
        let out = crate::rt::run(async move { tokio::time::timeout(std::time::Duration::from_secs(10), api.post("/auth/logout", &serde_json::json!({}))).await });
        if matches!(out.await, Ok(Ok(_))) {
            let _ = guard::write_private(&marker(), SIGNED_OUT);
        }
    } else if super::account::load().is_none() {
        let _ = guard::write_private(&marker(), SIGNED_OUT);
    }
    test_kill("started");
    use std::os::unix::process::CommandExt;
    let _ = std::process::Command::new(crate::exe_path()).exec();
    let _ = std::fs::remove_file(marker());
}

/// The right PIN was given after all: what's left stays.
pub fn cancel() {
    if marker().exists() {
        let _ = std::fs::remove_file(marker());
    }
    FAILED.store(false, Ordering::SeqCst);
}

/// True once after a reset that couldn't sign out at the server.
pub fn take_notice() -> bool {
    NOTICE.swap(false, Ordering::SeqCst)
}

pub fn failed() -> bool {
    FAILED.load(Ordering::SeqCst)
}

/// At the start, before anything else: finishes a reset that was started. Without one, nothing.
pub fn finish() {
    let Ok(said) = std::fs::read(marker()) else { return };
    let ok = crate::rt::rt().block_on(async {
        if !erase().await {
            return false;
        }
        test_kill("erased");
        lock::reset().await
    });
    if !ok {
        FAILED.store(true, Ordering::SeqCst);
        return;
    }
    settings::save(&settings::Settings::default());
    for d in [super::data_dir(), super::config_dir()] {
        crate::intact::forget(&d);
    }
    NOTICE.store(said != SIGNED_OUT, Ordering::SeqCst);
    test_kill("unlocked");
    let _ = std::fs::remove_file(marker());
    sync_dir(&super::data_dir());
}

/// Deletes what is in [dir] except [keep]. True when nothing else is left.
fn empty(dir: &Path, keep: &[&str]) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else { return !dir.exists() };
    let mut ok = true;
    for e in rd.flatten() {
        if keep.iter().any(|k| e.file_name() == *k) {
            continue;
        }
        // (A link is removed itself, not what it points to.)
        let r = if e.file_type().is_ok_and(|t| t.is_dir()) { std::fs::remove_dir_all(e.path()) } else { std::fs::remove_file(e.path()) };
        ok &= r.is_ok();
    }
    sync_dir(dir);
    ok
}

/// The settings stay until the lock is gone, so before that: can they go at all? False: they couldn't.
fn can_go(file: &Path) -> bool {
    match std::fs::read(file) {
        Ok(b) => crate::intact::write(file, &b).is_ok(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// The sign-in, saved pictures and the last server. The lock's own state stays until all of it is
/// gone (the settings are reset after that).
async fn erase() -> bool {
    let keys = tokio::task::spawn_blocking(|| keyring::erase("token") & keyring::erase("webpush")).await.unwrap_or(false);
    keys & can_go(&super::config_dir().join("settings.json")) & empty(&super::data_dir(), &["lock.json", "lock.json.copy", "lock.json.tries", "lock.json.writer", "reset-started"]) & empty(&super::cache_dir(), &[]) & empty(&super::config_dir(), &["settings.json"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empties_but_keeps() {
        let d = std::env::temp_dir().join(format!("fluxctrl-reset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("own/sealed/lists")).unwrap();
        std::fs::create_dir_all(d.join("other")).unwrap();
        for f in ["own/lock.json", "own/sealed/lists/a.bin", "own/x.json", "other/kept.txt"] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        std::os::unix::fs::symlink(d.join("other"), d.join("own/link")).unwrap();
        assert!(empty(&d.join("own"), &["lock.json"]));
        assert_eq!(std::fs::read_dir(d.join("own")).unwrap().count(), 1);
        assert!(d.join("other/kept.txt").exists(), "what a link points to stays");
        assert!(empty(&d.join("not-there"), &[]));
        let _ = std::fs::remove_dir_all(&d);
    }
}
