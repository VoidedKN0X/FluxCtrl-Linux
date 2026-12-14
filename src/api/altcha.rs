// SPDX-License-Identifier: GPL-3.0-only
//! The ALTCHA v2 proof-of-work check (docs.fluxer.com/topics/captcha): find the counter whose
//! PBKDF2-SHA256 key, from the challenge's nonce followed by the counter (4 bytes, big endian) and
//! its salt, starts with `keyPrefix`. No person is asked anything; the phone's cores share the work.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use base64::Engine;
use serde_json::{Value, json};

fn hex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn derive(nonce: &[u8], counter: u32, salt: &[u8], cost: u32, len: usize) -> Vec<u8> {
    let mut pw = nonce.to_vec();
    pw.extend_from_slice(&counter.to_be_bytes());
    let mut out = vec![0u8; len];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(&pw, salt, cost, &mut out);
    out
}

fn matches(key: &[u8], prefix_hex: &str) -> bool {
    if prefix_hex.len() % 2 == 0 {
        match hex(prefix_hex) {
            Some(p) => key.starts_with(&p),
            None => false,
        }
    } else {
        to_hex(key).starts_with(prefix_hex)
    }
}

/// Solves the `altcha_challenge` of a CAPTCHA_REQUIRED answer and returns the X-Captcha-Token
/// value, or None when it isn't a challenge FluxCtrl can solve (or nothing matched in 3 minutes).
pub fn solve(challenge: &Value) -> Option<String> {
    let p = challenge.get("parameters")?;
    let algorithm = p.get("algorithm")?.as_str()?;
    if algorithm != "PBKDF2/SHA-256" {
        return None;
    }
    let nonce = hex(p.get("nonce")?.as_str()?)?;
    let salt = hex(p.get("salt")?.as_str()?)?;
    let cost = p.get("cost")?.as_u64()? as u32;
    let len = p.get("keyLength").and_then(|k| k.as_u64()).unwrap_or(32) as usize;
    let prefix = p.get("keyPrefix")?.as_str()?.to_ascii_lowercase();
    if prefix.is_empty() || cost == 0 || len == 0 || len > 64 {
        return None;
    }
    let start = std::time::Instant::now();
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 8) as u32;
    let found = Arc::new(AtomicBool::new(false));
    let result = Arc::new(AtomicU64::new(u64::MAX));
    let (nonce, salt, prefix) = (Arc::new(nonce), Arc::new(salt), Arc::new(prefix));
    let handles: Vec<_> = (0..threads)
        .map(|t| {
            let (found, result, nonce, salt, prefix) = (found.clone(), result.clone(), nonce.clone(), salt.clone(), prefix.clone());
            std::thread::spawn(move || {
                let mut c = t;
                while !found.load(Ordering::Relaxed) {
                    if start.elapsed().as_secs() > 180 {
                        return;
                    }
                    let key = derive(&nonce, c, &salt, cost, len);
                    if matches(&key, &prefix) {
                        result.fetch_min(c as u64, Ordering::SeqCst);
                        found.store(true, Ordering::SeqCst);
                        return;
                    }
                    match c.checked_add(threads) {
                        Some(n) => c = n,
                        None => return,
                    }
                }
            })
        })
        .collect();
    for h in handles {
        let _ = h.join();
    }
    let counter = result.load(Ordering::SeqCst);
    if counter == u64::MAX {
        return None;
    }
    let key = derive(&nonce, counter as u32, &salt, cost, len);
    let payload = json!({
        "challenge": {"parameters": p, "signature": challenge.get("signature")?},
        "solution": {"counter": counter, "derivedKey": to_hex(&key), "time": start.elapsed().as_millis() as u64},
    });
    Some(base64::engine::general_purpose::STANDARD.encode(payload.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solves_own_challenge() {
        let nonce = [1u8, 2, 3, 4, 5, 6, 7, 8];
        let salt = [9u8; 16];
        let key = derive(&nonce, 37, &salt, 100, 32);
        let prefix = to_hex(&key[..2]);
        let ch = json!({"parameters": {"algorithm": "PBKDF2/SHA-256", "nonce": to_hex(&nonce), "salt": to_hex(&salt), "cost": 100, "keyLength": 32, "keyPrefix": prefix}, "signature": "ab"});
        let tok = solve(&ch).expect("solved");
        let v: Value = serde_json::from_slice(&base64::engine::general_purpose::STANDARD.decode(tok).unwrap()).unwrap();
        let c = v["solution"]["counter"].as_u64().unwrap() as u32;
        assert!(matches(&derive(&nonce, c, &salt, 100, 32), &prefix));
    }
}
