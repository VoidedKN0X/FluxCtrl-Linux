// SPDX-License-Identifier: GPL-3.0-only
//! The signed-in account: the instance (as discovered) and who you are, in
//! ~/.config/fluxctrl/account.json; the session token only in the keyring.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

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

pub fn file() -> std::path::PathBuf {
    crate::data::config_dir().join("account.json")
}

pub fn load() -> Option<Account> {
    let a: Account = crate::intact::load(&file());
    (!a.user_id.is_empty() && !a.instance.origin.is_empty()).then_some(a)
}

pub fn save(a: &Account) {
    crate::saved::json(a, |b| crate::intact::write(&file(), b));
}

/// What a token sealed with the app lock's key starts with in the keyring.
const SEALED: &str = "L1:";

/// A sealed token is in the keyring and the app lock hasn't been opened yet in this run.
static WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

/// The app lock is being turned off: nothing may be sealed with it any more, as its key goes in a moment.
static LEAVING: AtomicBool = AtomicBool::new(false);

/// [LEAVING] for as long as this lives.
struct Leaving;

impl Leaving {
    fn new() -> Leaving {
        LEAVING.store(true, Ordering::SeqCst);
        Leaving
    }
}

impl Drop for Leaving {
    fn drop(&mut self) {
        LEAVING.store(false, Ordering::SeqCst);
    }
}

/// One at a time: whoever writes the token.
static WRITING: Mutex<()> = Mutex::new(());

/// Whether a token written now is sealed. Asked with [WRITING] held, or it can be out of date when it's written.
fn seal_now() -> bool {
    !LEAVING.load(Ordering::SeqCst) && crate::data::lock::enabled()
}

fn sealed(token: &str) -> Option<String> {
    use base64::Engine;
    crate::data::lock::seal(token.as_bytes()).map(|s| format!("{SEALED}{}", b64().encode(s)))
}

/// Writes `text` as the keyring's token and reads it back; on any failure the text from before is
/// put back, so a half-done change never costs the sign-in.
fn replace_checked(a: &Account, text: &str, old: &str) -> bool {
    let label = format!("FluxCtrl session ({})", a.username);
    if crate::data::keyring::put("token", &a.key(), &label, text) && crate::data::keyring::get("token", &a.key()).ok().flatten().as_deref() == Some(text) {
        return true;
    }
    let _ = crate::data::keyring::put("token", &a.key(), &label, old);
    false
}

/// Seals the token that is in the keyring without the lock, when it should be sealed.
fn seal_plain(a: &Account) {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    if !seal_now() {
        return;
    }
    // (Looked at again: it may have been written meanwhile.)
    let Some(now) = crate::data::keyring::get("token", &a.key()).ok().flatten().filter(|t| !t.trim().is_empty() && !t.starts_with(SEALED)) else { return };
    if let Some(text) = sealed(&now) {
        replace_checked(a, &text, &now);
    }
}

/// The session token (blocking: the keyring). With the app lock on, the token in the keyring is
/// encrypted with the lock's key, so there is none until FluxCtrl has been unlocked ([waiting]).
/// Err: the keyring didn't answer, so whether you're signed in isn't known.
pub fn token(a: &Account) -> Result<Option<String>, ()> {
    let (token, plain) = read(a)?;
    // Saved before tokens were sealed (or before the lock was on): seal it now.
    if plain && crate::data::lock::enabled() {
        seal_plain(a);
    }
    Ok(token)
}

/// The token, and whether the keyring has it without the lock.
fn read(a: &Account) -> Result<(Option<String>, bool), ()> {
    use base64::Engine;
    let stored = crate::data::keyring::get("token", &a.key())?.filter(|t| !t.trim().is_empty());
    let Some(stored) = stored else {
        WAITING.store(false, Ordering::SeqCst);
        return Ok((None, false));
    };
    let Some(body) = stored.strip_prefix(SEALED) else {
        WAITING.store(false, Ordering::SeqCst);
        return Ok((Some(stored), true));
    };
    let token = match b64().decode(body).ok().map(|d| crate::data::lock::open(&d)) {
        Some(None) => {
            WAITING.store(true, Ordering::SeqCst);
            None
        }
        Some(Some(plain)) => {
            WAITING.store(false, Ordering::SeqCst);
            plain.and_then(|p| String::from_utf8(p).ok())
        }
        None => {
            WAITING.store(false, Ordering::SeqCst);
            None
        }
    };
    Ok((token, false))
}

/// There is an account, but its token is gone from the keyring or damaged: the sign-in page says so.
static UNREADABLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn unreadable() -> bool {
    UNREADABLE.load(std::sync::atomic::Ordering::SeqCst) && load().is_some()
}

pub fn set_unreadable(on: bool) {
    UNREADABLE.store(on, std::sync::atomic::Ordering::SeqCst);
}

/// The keyring hasn't answered (yet): never shown as signed out.
static SILENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static AGAIN: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub fn silent() -> bool {
    SILENT.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn set_silent(on: bool) {
    SILENT.store(on, std::sync::atomic::Ordering::SeqCst);
}

/// "Try again", or FluxCtrl came back in front.
pub fn try_now() {
    if silent() {
        crate::data::guard::ask_again();
        AGAIN.notify_one();
    }
}

/// The pause before the keyring is asked again; [try_now] ends it.
pub async fn pause(secs: u64) {
    let _ = tokio::time::timeout(std::time::Duration::from_secs(secs), AGAIN.notified()).await;
}

/// The saved sign-in can't be read until FluxCtrl is unlocked (set by the last [token] call).
pub fn waiting() -> bool {
    WAITING.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn store_token(a: &Account, token: &str) -> bool {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let text = if seal_now() {
        match sealed(token) {
            Some(t) => t,
            None => return false,
        }
    } else {
        token.to_string()
    };
    crate::data::keyring::put("token", &a.key(), &format!("FluxCtrl session ({})", a.username), &text)
}

/// Stores the token for the lock's state: sealed with the lock's key (call right after the lock
/// was turned on), or plain when `plain` (call just BEFORE the lock goes off, while its key is
/// still there). False when that failed; the token is then as it was. Blocking.
pub fn rewrap(plain: bool) -> bool {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(a) = load() else { return true };
    let Ok(old) = crate::data::keyring::get("token", &a.key()) else { return false };
    let Some(old) = old.filter(|t| !t.trim().is_empty()) else { return true };
    if old.starts_with(SEALED) != plain {
        return true;
    }
    let Ok((Some(tok), _)) = read(&a) else { return false };
    let text = if plain { Some(tok) } else { sealed(&tok) };
    text.is_some_and(|t| replace_checked(&a, &t, &old))
}

/// Turns the app lock off with `off` (true: it is off), after storing the token without it. Whoever writes the token
/// meanwhile, on any thread, does it without the lock too. Still on: it is sealed again, as before. Blocking.
pub fn turn_off_lock(off: impl FnOnce() -> bool) -> bool {
    let leaving = Leaving::new();
    let off = rewrap(true) && off();
    drop(leaving);
    if !off {
        rewrap(false);
    }
    off
}

/// The keyring has the token (or none) in a form that needs no app lock. False too when it doesn't
/// answer: only when this is known may the lock go. Blocking.
pub fn without_lock() -> bool {
    let Some(a) = load() else { return true };
    plain_in_keyring(&a)
}

fn plain_in_keyring(a: &Account) -> bool {
    matches!(crate::data::keyring::get("token", &a.key()), Ok(t) if !t.as_deref().unwrap_or_default().starts_with(SEALED))
}

/// Test hook: CTRL_TEST_GAP=30 goes on reading the token, as the start does while the keyring is silent, for that many seconds from the PIN on that turns the lock off, and says
/// each time whether it is sealed.
#[cfg(feature = "testhooks")]
pub fn test_gap() {
    let Some(n) = std::env::var("CTRL_TEST_GAP").ok().and_then(|v| v.parse::<u32>().ok()) else { return };
    std::thread::spawn(move || {
        for i in 0..n * 2 {
            let Some(a) = load() else { return };
            let sealed = crate::data::keyring::get("token", &a.key()).map(|t| t.unwrap_or_default().starts_with(SEALED));
            println!("TEST gap {i}: lock on {}, open {}, token sealed {sealed:?}, read {}", crate::data::lock::enabled(), crate::data::lock::is_open(), matches!(token(&a), Ok(Some(_))));
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    });
}

/// As [forget], after a token that is just being written: it would be put back. (Off the main thread: the keyring may be asked meanwhile.)
pub fn forget_in_turn(a: &Account) {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    forget(a);
}

/// Forgets the account here (token, push keys, the file).
pub fn forget(a: &Account) {
    crate::data::keyring::delete("token", &a.key());
    crate::data::keyring::delete("webpush", &a.key());
    // What was kept of a damaged file first: with the account's file gone, nothing would ask for it any more.
    crate::intact::forget(&crate::data::config_dir());
    let _ = std::fs::remove_file(file());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fake_keyring::with;

    /// The keyring drops out right after the sealed token was written: the lock that seals it may not go.
    #[test]
    fn a_sealed_token_keeps_its_lock() {
        let a = Account { user_id: "1".into(), username: "alice".into(), ..Default::default() };
        let stored = || crate::data::keyring::get("token", &a.key());
        assert!(plain_in_keyring(&a), "signed out");
        assert!(store_token(&a, "token-value") && plain_in_keyring(&a));
        with(|k| k.answers = vec![true, false, false]);
        assert!(!replace_checked(&a, "L1:sealed", "token-value"));
        assert!(!plain_in_keyring(&a));
        with(|k| k.silent = true);
        assert!(!plain_in_keyring(&a), "not known");
        assert_eq!(token(&a), Err(()), "silent isn't signed out");
        with(|k| k.silent = false);
        // It comes back in time: the old text is put back.
        with(|k| k.answers = vec![true, false, true]);
        assert!(!replace_checked(&a, "L1:sealed", "token-value"));
        assert!(plain_in_keyring(&a));
        assert_eq!(stored(), Ok(Some("token-value".into())));
    }
}
