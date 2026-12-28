// SPDX-License-Identifier: GPL-3.0-only
//! Secrets in the keyring (gnome-keyring through org.freedesktop.secrets): the session token and the
//! Web Push keys, one item each, tagged with the app id (the test instance has its own).

#[cfg(not(test))]
use super::guard;
use super::guard::Secret;

/// Runs the request to its end from any thread, on a runtime of its own (the shared one may have every
/// worker waiting on the keyring). A keyring that doesn't answer (a stuck service) gives up after 15 s.
#[cfg(not(test))]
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

#[cfg(test)]
fn ask(kind: &str, account: Option<&str>, what: Secret) -> Result<Option<Vec<u8>>, ()> {
    super::fake_keyring::ask(kind, account.unwrap_or_default(), what)
}

/// Ok(None): the keyring answered and has none. Err: it didn't answer, so nothing is known.
pub fn get(kind: &str, account: &str) -> Result<Option<String>, ()> {
    Ok(ask(kind, Some(account), Secret::Get)?.and_then(|b| String::from_utf8(b).ok()))
}

/// Like [get], for keys that are made once: with two, the first one, as it is the one in use.
pub fn get_key(kind: &str, account: &str) -> Result<Option<String>, ()> {
    Ok(ask(kind, Some(account), Secret::GetKey)?.and_then(|b| String::from_utf8(b).ok()))
}

pub fn put(kind: &str, account: &str, label: &str, secret: &str) -> bool {
    ask(kind, Some(account), Secret::Put { label: label.into(), value: secret.as_bytes().to_vec() }).is_ok()
}

/// Like [put], but never in the place of one that is there. What the keyring has after it.
pub fn put_new(kind: &str, account: &str, label: &str, secret: &str) -> Option<String> {
    ask(kind, Some(account), Secret::PutNew { label: label.into(), value: secret.as_bytes().to_vec() }).ok()?;
    get_key(kind, account).ok()?
}

/// Deletes every item of this [kind], whoever's it is. True when the keyring answered and has none left.
pub fn erase(kind: &str) -> bool {
    ask(kind, None, Secret::Delete).is_ok() && matches!(ask(kind, None, Secret::Get), Ok(None))
}

pub fn delete(kind: &str, account: &str) {
    let _ = ask(kind, Some(account), Secret::Delete);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fake_keyring::with;

    #[test]
    fn a_silent_keyring_is_not_empty() {
        assert_eq!(get("token", "alice"), Ok(None));
        assert_eq!(put_new("webpush", "alice", "Test", "keys-1").as_deref(), Some("keys-1"));
        // Keys that are there are never replaced by new ones.
        assert_eq!(put_new("webpush", "alice", "Test", "keys-2").as_deref(), Some("keys-1"));
        with(|k| (k.silent, k.writes) = (true, 0));
        assert_eq!(get("webpush", "alice"), Err(()));
        assert_eq!(put_new("webpush", "alice", "Test", "keys-3"), None);
        assert!(!erase("webpush"));
        with(|k| k.silent = false);
        assert_eq!(get("webpush", "alice"), Ok(Some("keys-1".into())));
        assert_eq!(with(|k| k.writes), 0);
    }
}
