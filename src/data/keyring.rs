// SPDX-License-Identifier: GPL-3.0-only
//! Secrets in the keyring (gnome-keyring through org.freedesktop.secrets): the session token and the
//! Web Push keys, one item each, tagged with the app id (the test instance has its own).

use super::guard::{self, Secret};

/// Runs the request to its end from any thread, on a runtime of its own (the shared one may have every
/// worker waiting on the keyring). A keyring that doesn't answer (a stuck service) gives up after 15 s.
fn ask(kind: &str, account: Option<&str>, what: Secret) -> Result<Option<Vec<u8>>, ()> {
    std::thread::scope(|s| {
        s.spawn(|| {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_| ())?;
            rt.block_on(guard::keyring_of(crate::app_id(), kind, account.map(|a| ("account", a)), what))
        })
        .join()
        .unwrap_or(Err(()))
    })
}

/// Ok(None): the keyring answered and has none. Err: it didn't answer, so nothing is known.
pub fn get(kind: &str, account: &str) -> Result<Option<String>, ()> {
    Ok(ask(kind, Some(account), Secret::Get)?.and_then(|b| String::from_utf8(b).ok()))
}

pub fn put(kind: &str, account: &str, label: &str, secret: &str) -> bool {
    ask(kind, Some(account), Secret::Put { label: label.into(), value: secret.as_bytes().to_vec() }).is_ok()
}

/// Like [put], but never in the place of one that is there. What the keyring has after it.
pub fn put_new(kind: &str, account: &str, label: &str, secret: &str) -> Option<String> {
    ask(kind, Some(account), Secret::PutNew { label: label.into(), value: secret.as_bytes().to_vec() }).ok()?;
    get(kind, account).ok()?
}

/// Deletes every item of this [kind], whoever's it is. True when the keyring answered and has none left.
pub fn erase(kind: &str) -> bool {
    ask(kind, None, Secret::Delete).is_ok() && matches!(ask(kind, None, Secret::Get), Ok(None))
}

pub fn delete(kind: &str, account: &str) {
    let _ = ask(kind, Some(account), Secret::Delete);
}
