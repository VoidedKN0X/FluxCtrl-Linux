// SPDX-License-Identifier: GPL-3.0-only
//! Web Push message encryption (RFC 8291, "aes128gcm" records of RFC 8188), the way Fluxer sends
//! notifications to a UnifiedPush endpoint (docs.fluxer.com/http-api/users/push-notifications):
//! FluxCtrl makes a P-256 key pair and a 16-byte auth secret, registers the public half, and opens
//! each record with the private half. The keys live in the keyring.

use aes_gcm::aead::{Aead, KeyInit};
use base64::Engine;
use hmac::{Hmac, Mac};
use p256::elliptic_curve::sec1::ToEncodedPoint;
use rand::RngCore;
use sha2::Sha256;

pub struct Keys {
    pub secret: p256::SecretKey,
    pub auth: [u8; 16],
}

fn b64u() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
}

impl Keys {
    pub fn generate() -> Keys {
        let secret = p256::SecretKey::random(&mut rand::rngs::OsRng);
        let mut auth = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut auth);
        Keys { secret, auth }
    }

    /// The uncompressed public key (65 bytes).
    pub fn public(&self) -> Vec<u8> {
        self.secret.public_key().to_encoded_point(false).as_bytes().to_vec()
    }

    pub fn public_b64(&self) -> String {
        b64u().encode(self.public())
    }

    pub fn auth_b64(&self) -> String {
        b64u().encode(self.auth)
    }

    /// For the keyring: private scalar and auth secret, base64url, separated by a dot.
    pub fn to_secret(&self) -> String {
        format!("{}.{}", b64u().encode(self.secret.to_bytes()), b64u().encode(self.auth))
    }

    pub fn from_secret(s: &str) -> Option<Keys> {
        let (a, b) = s.trim().split_once('.')?;
        let k = b64u().decode(a).ok()?;
        let auth: [u8; 16] = b64u().decode(b).ok()?.try_into().ok()?;
        let secret = p256::SecretKey::from_slice(&k).ok()?;
        Some(Keys { secret, auth })
    }
}

fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("hmac key");
    for p in parts {
        m.update(p);
    }
    let out = m.finalize().into_bytes();
    let mut r = [0u8; 32];
    r.copy_from_slice(&out);
    r
}

/// HKDF with SHA-256 for outputs of at most 32 bytes: one expand block.
fn hkdf(salt: &[u8], ikm: &[u8], info: &[u8], len: usize) -> Vec<u8> {
    let prk = hmac(salt, &[ikm]);
    hmac(&prk, &[info, &[1u8]])[..len].to_vec()
}

/// Opens one aes128gcm Web Push record. None when it isn't for these keys.
pub fn decrypt(keys: &Keys, body: &[u8]) -> Option<Vec<u8>> {
    if body.len() < 21 {
        return None;
    }
    let salt = &body[..16];
    let rs = u32::from_be_bytes(body[16..20].try_into().ok()?) as usize;
    let idlen = body[20] as usize;
    if body.len() < 21 + idlen || idlen != 65 || rs < 18 {
        return None;
    }
    let sender = &body[21..21 + idlen];
    let ciphertext = &body[21 + idlen..];
    let sender_key = p256::PublicKey::from_sec1_bytes(sender).ok()?;
    let shared = p256::ecdh::diffie_hellman(keys.secret.to_nonzero_scalar(), sender_key.as_affine());
    let ua_public = keys.public();
    let mut key_info = b"WebPush: info\0".to_vec();
    key_info.extend_from_slice(&ua_public);
    key_info.extend_from_slice(sender);
    let ikm = hkdf(&keys.auth, shared.raw_secret_bytes(), &key_info, 32);
    let cek = hkdf(salt, &ikm, b"Content-Encoding: aes128gcm\0", 16);
    let base_nonce = hkdf(salt, &ikm, b"Content-Encoding: nonce\0", 12);
    let cipher = aes_gcm::Aes128Gcm::new_from_slice(&cek).ok()?;
    let mut out = vec![];
    for (i, chunk) in ciphertext.chunks(rs).enumerate() {
        let mut nonce = base_nonce.clone();
        let seq = (i as u64).to_be_bytes();
        for k in 0..8 {
            nonce[4 + k] ^= seq[k];
        }
        let n = aes_gcm::Nonce::try_from(&nonce[..]).ok()?;
        let mut plain = cipher.decrypt(&n, chunk).ok()?;
        // Padding: the data, a delimiter (2 for the last record, 1 otherwise), then zeros.
        while plain.last() == Some(&0) {
            plain.pop();
        }
        match plain.pop() {
            Some(1) | Some(2) => {}
            _ => return None,
        }
        out.extend_from_slice(&plain);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 8291 section 5's example, decrypted with its receiver key.
    #[test]
    fn rfc8291_example() {
        let d = |s: &str| b64u().decode(s).unwrap();
        let secret = p256::SecretKey::from_slice(&d("q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94")).unwrap();
        let auth: [u8; 16] = d("BTBZMqHH6r4Tts7J_aSIgg").try_into().unwrap();
        let keys = Keys { secret, auth };
        assert_eq!(keys.public_b64(), "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4");
        let body = d("DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN");
        assert_eq!(decrypt(&keys, &body).unwrap(), b"When I grow up, I want to be a watermelon");
    }
}
