// SPDX-License-Identifier: GPL-3.0-only
//! Secrets in the keyring (gnome-keyring through org.freedesktop.secrets): the session token and the
//! Web Push keys, one item each, tagged with the app id (the test instance has its own).

use std::collections::HashMap;

fn attrs<'a>(kind: &'a str, account: &'a str) -> HashMap<&'a str, &'a str> {
    HashMap::from([("application", crate::app_id()), ("kind", kind), ("account", account)])
}

/// Runs `fut` to completion from any thread, on a runtime of its own (the shared one may have every
/// worker waiting on the keyring).
fn block<T: Send + Default + 'static>(fut: impl std::future::Future<Output = T> + Send + 'static) -> T {
    // A keyring that doesn't answer (a prompt nobody sees, a stuck service) gives up after 15 s
    // instead of hanging the window: the same as no keyring.
    let fut = async move { tokio::time::timeout(std::time::Duration::from_secs(15), fut).await.unwrap_or_default() };
    std::thread::spawn(move || tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime").block_on(fut)).join().expect("keyring thread")
}

pub fn get(kind: &str, account: &str) -> Option<String> {
    let (kind, account) = (kind.to_string(), account.to_string());
    block(async move {
        let kr = oo7::Keyring::new().await.ok()?;
        let _ = kr.unlock().await;
        let items = kr.search_items(&attrs(&kind, &account)).await.ok()?;
        let s = items.first()?.secret().await.ok()?;
        String::from_utf8(s.to_vec()).ok()
    })
}

pub fn put(kind: &str, account: &str, label: &str, secret: &str) -> bool {
    let (kind, account, label, secret) = (kind.to_string(), account.to_string(), label.to_string(), secret.to_string());
    block(async move {
        let Ok(kr) = oo7::Keyring::new().await else { return false };
        let _ = kr.unlock().await;
        kr.create_item(&label, &attrs(&kind, &account), secret.into_bytes(), true).await.is_ok()
    })
}

/// Deletes every item of this [kind], whoever's it is. True when the keyring answered and has none left.
pub fn erase(kind: &str) -> bool {
    let kind = kind.to_string();
    block(async move {
        let Ok(kr) = oo7::Keyring::new().await else { return false };
        let _ = kr.unlock().await;
        let a = HashMap::from([("application", crate::app_id()), ("kind", kind.as_str())]);
        let _ = kr.delete(&a).await;
        kr.search_items(&a).await.is_ok_and(|l| l.is_empty())
    })
}

pub fn delete(kind: &str, account: &str) {
    let (kind, account) = (kind.to_string(), account.to_string());
    block(async move {
        if let Ok(kr) = oo7::Keyring::new().await {
            let _ = kr.delete(&attrs(&kind, &account)).await;
        }
    })
}
