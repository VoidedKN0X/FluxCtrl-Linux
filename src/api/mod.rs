// SPDX-License-Identifier: GPL-3.0-only
//! Fluxer's HTTP API (docs.fluxer.com/http-api): instance discovery, JSON requests with the
//! session token, the ALTCHA proof-of-work check that sign-in asks for, and rate limits.
//!
//! FluxCtrl is a clean client implementation written from Fluxer's public API documentation; it
//! contains no code from Fluxer itself.

pub mod altcha;
pub mod gateway;
pub mod types;
pub mod webpush;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub const USER_AGENT: &str = concat!("FluxCtrl/", env!("CARGO_PKG_VERSION"), " (Linux; Phosh)");
/// What every request declares it understands (threads and forums; FluxCtrl hides stages).
const FEATURES: &str = "channel_threads";

/// The instance FluxCtrl offers first.
pub const DEFAULT_INSTANCE: &str = "fluxer.com";

pub mod sent_on;

#[derive(Debug, Clone)]
pub enum ApiError {
    /// No answer: offline, DNS, TLS, timeout.
    Network(String),
    /// A change went out and no answer came: the server may have carried it out.
    NoAnswer,
    /// An error response: status, code (`INVALID_FORM_BODY`, …), message and the whole body.
    Http { status: u16, code: String, message: String, body: Value },
    /// A change that would have gone on as a GET, in words ([sent_on]).
    SentOn(String),
    /// The answer wasn't what the documentation says.
    Decode(String),
}

impl ApiError {
    pub fn code(&self) -> &str {
        match self {
            ApiError::Http { code, .. } => code,
            _ => "",
        }
    }
    pub fn body(&self) -> Option<&Value> {
        match self {
            ApiError::Http { body, .. } => Some(body),
            _ => None,
        }
    }
    /// The first validation error's field code (`INVALID_LOGIN_OR_PASSWORD`, …).
    pub fn field_code(&self) -> Option<String> {
        let errs = self.body()?.get("errors")?.as_array()?;
        errs.iter().find_map(|e| e.get("code").and_then(|c| c.as_str()).map(str::to_string))
    }
    /// A sentence for a toast.
    pub fn text(&self) -> String {
        match self {
            ApiError::SentOn(said) => said.clone(),
            ApiError::Network(_) | ApiError::NoAnswer => crate::i18n::t("Can't reach the server. Check your connection.").to_string(),
            ApiError::Http { status: 401, .. } => crate::i18n::t("You're signed out. Sign in again.").to_string(),
            ApiError::Http { status: 403, message, .. } if !message.is_empty() => message.clone(),
            ApiError::Http { status: 429, .. } => crate::i18n::t("Too many requests. Try again in a moment.").to_string(),
            ApiError::Http { message, .. } if !message.is_empty() => {
                // Validation errors say which field: show the first one's message too.
                let detail = self.body().and_then(|b| b.get("errors")).and_then(|e| e.as_array()).and_then(|a| a.first()).and_then(|e| e.get("message")).and_then(|m| m.as_str()).map(str::to_string);
                match detail {
                    Some(d) if d != *message => format!("{message} {d}"),
                    _ => message.clone(),
                }
            }
            ApiError::Http { status, .. } => crate::i18n::f("The server answered with an error ({code}).", &[("code", status)]),
            ApiError::Decode(_) => crate::i18n::t("The server sent something FluxCtrl doesn't understand.").to_string(),
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::SentOn(said) => f.write_str(said),
            ApiError::Network(e) => write!(f, "network: {e}"),
            ApiError::NoAnswer => f.write_str("no answer"),
            ApiError::Http { status, code, message, .. } => write!(f, "{status} {code}: {message}"),
            ApiError::Decode(e) => write!(f, "decode: {e}"),
        }
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;

/// The addresses an instance announces in /.well-known/fluxer.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Instance {
    /// What the person typed, normalised ("https://fluxer.com").
    pub origin: String,
    pub api: String,
    pub gateway: String,
    pub media: String,
    pub invite: String,
    pub webapp: String,
    pub name: String,
    /// "email" or "username": how people sign in.
    pub account_identity: String,
    pub registration_mode: String,
    pub captcha: String,
    pub voice: bool,
    pub sso: bool,
    pub max_message_length: u32,
    pub max_attachment_size: u64,
    pub proxy_attachments: bool,
}

impl Instance {
    /// True when `url` is on one of the instance's own addresses (its media proxy, API or site),
    /// with the same scheme. Pictures in link previews only load by themselves from these: the
    /// linked site never learns your address or that you read the message.
    pub fn serves(&self, url: &str) -> bool {
        fn parts(u: &str) -> Option<(String, String)> {
            let (scheme, rest) = u.split_once("://")?;
            let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?.to_ascii_lowercase();
            (!host.is_empty()).then(|| (scheme.to_ascii_lowercase(), host))
        }
        let Some(target) = parts(url) else { return false };
        [&self.media, &self.api, &self.origin, &self.webapp].iter().any(|own| parts(own).is_some_and(|o| o == target))
    }

    /// The address a link preview's picture is loaded from: the media proxy's copy, never the
    /// linked site itself. None: no picture.
    pub fn preview_source(&self, proxy_url: Option<&str>, url: &str) -> Option<String> {
        match proxy_url.filter(|p| !p.is_empty()) {
            Some(p) => Some(p.to_string()),
            None => self.serves(url).then(|| url.to_string()),
        }
    }
}

/// "fluxer.com" → "https://fluxer.com"; keeps http:// for a local test server.
pub fn normalise_origin(input: &str) -> String {
    let s = input.trim().trim_end_matches('/');
    let s = if s.starts_with("http://") || s.starts_with("https://") { s.to_string() } else { format!("https://{s}") };
    // Only scheme, host and port.
    match s.split_once("://") {
        Some((scheme, rest)) => format!("{scheme}://{}", rest.split('/').next().unwrap_or(rest)),
        None => s,
    }
}

fn http_client() -> reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        #[allow(deprecated)]
        let _ = rustls::crypto::CryptoProvider::install_default(rustls::crypto::ring::default_provider());
        reqwest::Client::builder().referer(false).user_agent(USER_AGENT).connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(120)).build().expect("http client")
    })
    .clone()
}

/// For everything that isn't a GET: only on the same server, and only as the change it is ([sent_on]).
fn changes_client() -> reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        http_client();
        let policy = reqwest::redirect::Policy::custom(|a| {
            let same = a.previous().first().is_some_and(|p| p.origin() == a.url().origin());
            match sent_on::refuse(&a) {
                Some(e) => a.error(e),
                None if !same => {
                    let host = a.url().host_str().unwrap_or("").to_string();
                    a.error(sent_on::SentOn(host))
                }
                None if a.previous().len() > 5 => a.stop(),
                None => a.follow(),
            }
        });
        reqwest::Client::builder().referer(false).user_agent(USER_AGENT).connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(120)).redirect(policy).build().expect("http client")
    })
    .clone()
}

/// Reads /.well-known/fluxer.
pub async fn discover(input: &str) -> Result<Instance> {
    let origin = normalise_origin(input);
    let http = http_client();
    let r = http.get(format!("{origin}/.well-known/fluxer")).timeout(Duration::from_secs(20)).send().await.map_err(|e| ApiError::Network(e.to_string()))?;
    if !r.status().is_success() {
        return Err(ApiError::Http { status: r.status().as_u16(), code: "NOT_FLUXER".into(), message: crate::i18n::t("This address isn't a Fluxer server.").into(), body: Value::Null });
    }
    let v: Value = r.json().await.map_err(|_| ApiError::Http { status: 404, code: "NOT_FLUXER".into(), message: crate::i18n::t("This address isn't a Fluxer server.").into(), body: Value::Null })?;
    let ep = |k: &str| v.pointer(&format!("/endpoints/{k}")).and_then(|x| x.as_str()).unwrap_or_default().trim_end_matches('/').to_string();
    let api = { let p = ep("api_public"); if p.is_empty() { ep("api") } else { p } };
    if api.is_empty() || ep("gateway").is_empty() {
        return Err(ApiError::Decode("no endpoints".into()));
    }
    let limit = |k: &str| -> Option<u64> {
        v.pointer("/limits/rules")?.as_array()?.iter().find(|r| r.get("id").and_then(|i| i.as_str()) == Some("default"))?.pointer(&format!("/overrides/{k}"))?.as_u64()
    };
    let s = |p: &str| v.pointer(p).and_then(|x| x.as_str()).unwrap_or_default().to_string();
    Ok(Instance {
        origin,
        api,
        gateway: ep("gateway"),
        media: ep("media"),
        invite: ep("invite"),
        webapp: ep("webapp"),
        name: { let n = s("/app_public/branding/product_name"); if n.is_empty() { "Fluxer".into() } else { n } },
        account_identity: { let a = s("/features/account_identity"); if a.is_empty() { "email".into() } else { a } },
        registration_mode: s("/registration/mode"),
        captcha: s("/captcha/provider"),
        voice: v.pointer("/features/voice_enabled").and_then(|x| x.as_bool()).unwrap_or(false),
        sso: v.pointer("/sso/enabled").and_then(|x| x.as_bool()).unwrap_or(false),
        max_message_length: limit("max_message_length").unwrap_or(2000) as u32,
        max_attachment_size: limit("max_attachment_file_size").unwrap_or(25 * 1024 * 1024),
        proxy_attachments: v.pointer("/features/proxy_attachments_through_api").and_then(|x| x.as_bool()).unwrap_or(false),
    })
}

/// One signed-in account's way to the API.
#[derive(Clone)]
pub struct Api {
    pub instance: Arc<Instance>,
    token: Arc<Mutex<Option<String>>>,
    http: reqwest::Client,
    changes: reqwest::Client,
}

pub enum Body {
    None,
    Json(Value),
    /// payload_json plus files (name, mime, bytes).
    Multipart(Value, Vec<(String, String, Vec<u8>)>),
}

impl Api {
    pub fn new(instance: Instance, token: Option<String>) -> Api {
        Api { instance: Arc::new(instance), token: Arc::new(Mutex::new(token)), http: http_client(), changes: changes_client() }
    }

    pub fn token(&self) -> Option<String> {
        self.token.lock().unwrap().clone()
    }

    fn url(&self, path: &str) -> String {
        format!("{}/v1{path}", self.instance.api)
    }

    /// One request; solves an ALTCHA challenge and waits out a rate limit by itself (a few times).
    pub async fn request(&self, method: reqwest::Method, path: &str, body: Body, extra: &[(&str, String)]) -> Result<Value> {
        let mut captcha: Option<String> = None;
        let mut sudo_retry = false;
        for attempt in 0..5 {
            let http = if method == reqwest::Method::GET { &self.http } else { &self.changes };
            let mut rb = http.request(method.clone(), self.url(path)).header("X-Fluxer-Features", FEATURES).header("Accept-Language", crate::i18n::lang());
            if let Some(t) = self.token() {
                rb = rb.header("Authorization", t);
            }
            for (k, v) in extra {
                rb = rb.header(*k, v);
            }
            if let Some(c) = &captcha {
                rb = rb.header("X-Captcha-Token", c);
            }
            rb = match &body {
                Body::None => rb,
                Body::Json(v) => rb.json(v),
                Body::Multipart(payload, files) => {
                    let mut form = reqwest::multipart::Form::new().text("payload_json", payload.to_string());
                    for (i, (name, mime, bytes)) in files.iter().enumerate() {
                        let part = reqwest::multipart::Part::bytes(bytes.clone()).file_name(name.clone()).mime_str(mime).unwrap_or_else(|_| reqwest::multipart::Part::bytes(bytes.clone()).file_name(name.clone()));
                        form = form.part(format!("files[{i}]"), part);
                    }
                    rb.multipart(form)
                }
            };
            let change = method != reqwest::Method::GET;
            let resp = rb.send().await.map_err(|e| match sent_on::message(&e) {
                Some(said) => ApiError::SentOn(said),
                // (No connection at all: it never left.)
                None if change && !e.is_connect() && !e.is_builder() => ApiError::NoAnswer,
                None => ApiError::Network(e.to_string()),
            })?;
            let status = resp.status().as_u16();
            let retry_header = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|s| s.parse::<f64>().ok());
            let bytes = resp.bytes().await.map_err(|e| if change { ApiError::NoAnswer } else { ApiError::Network(e.to_string()) })?;
            if (200..300).contains(&status) {
                if bytes.is_empty() {
                    return Ok(Value::Null);
                }
                return serde_json::from_slice(&bytes).map_err(|e| ApiError::Decode(e.to_string()));
            }
            let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            let code = v.get("code").and_then(|c| c.as_str()).unwrap_or_default().to_string();
            let message = v.get("message").and_then(|c| c.as_str()).unwrap_or_default().to_string();
            // The proof-of-work check: solve it and send the same request again.
            if status == 400 && (code == "CAPTCHA_REQUIRED" || code == "INVALID_CAPTCHA") && attempt < 3 {
                if let Some(ch) = v.get("altcha_challenge").cloned() {
                    match crate::rt::thread(move || altcha::solve(&ch)).await {
                        Some(token) => {
                            captcha = Some(token);
                            continue;
                        }
                        None => return Err(ApiError::Http { status, code, message, body: v }),
                    }
                }
            }
            // 503 may come from a proxy after the server did it: only what changes nothing is asked again.
            if (status == 429 || (status == 503 && method == reqwest::Method::GET)) && attempt < 4 {
                let wait = v.get("retry_after").and_then(|r| r.as_f64()).or(retry_header).unwrap_or(1.0).clamp(0.05, 30.0);
                if wait <= 30.0 && !code.starts_with("IP_AUTHORIZATION") && code != "EMAIL_CODE_RESEND_COOLDOWN" {
                    tokio::time::sleep(Duration::from_secs_f64(wait)).await;
                    continue;
                }
            }
            let _ = &mut sudo_retry;
            return Err(ApiError::Http { status, code, message, body: v });
        }
        Err(ApiError::Network("gave up".into()))
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let v = self.request(reqwest::Method::GET, path, Body::None, &[]).await?;
        serde_json::from_value(v).map_err(|e| ApiError::Decode(format!("{path}: {e}")))
    }

    pub async fn get_value(&self, path: &str) -> Result<Value> {
        self.request(reqwest::Method::GET, path, Body::None, &[]).await
    }

    pub async fn post<B: Serialize>(&self, path: &str, body: &B) -> Result<Value> {
        self.request(reqwest::Method::POST, path, Body::Json(serde_json::to_value(body).unwrap_or(Value::Null)), &[]).await
    }

    pub async fn patch<B: Serialize>(&self, path: &str, body: &B) -> Result<Value> {
        self.request(reqwest::Method::PATCH, path, Body::Json(serde_json::to_value(body).unwrap_or(Value::Null)), &[]).await
    }

    pub async fn put(&self, path: &str, body: Option<Value>) -> Result<Value> {
        self.request(reqwest::Method::PUT, path, body.map(Body::Json).unwrap_or(Body::None), &[]).await
    }

    pub async fn delete(&self, path: &str) -> Result<Value> {
        self.request(reqwest::Method::DELETE, path, Body::None, &[]).await
    }

    /// Downloads media (avatars, attachments, emoji). Attachments served by the API need the token.
    pub async fn fetch_bytes(&self, url: &str) -> Result<Vec<u8>> {
        let mut rb = self.http.get(url);
        if url.starts_with(&self.instance.api) {
            if let Some(t) = self.token() {
                rb = rb.header("Authorization", t);
            }
        }
        let r = rb.send().await.map_err(|e| ApiError::Network(e.to_string()))?;
        let status = r.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(ApiError::Http { status, code: String::new(), message: String::new(), body: Value::Null });
        }
        Ok(r.bytes().await.map_err(|e| ApiError::Network(e.to_string()))?.to_vec())
    }

    // ------------------------------------------------------------ media addresses

    pub fn avatar_url(&self, user_id: &str, hash: Option<&str>, size: u32) -> Option<String> {
        let h = hash.filter(|h| !h.is_empty())?;
        Some(format!("{}/avatars/{user_id}/{h}.png?size={size}&animated=false", self.instance.media))
    }

    pub fn member_avatar_url(&self, guild_id: &str, user_id: &str, hash: &str, size: u32) -> String {
        format!("{}/guilds/{guild_id}/users/{user_id}/avatars/{hash}.png?size={size}&animated=false", self.instance.media)
    }

    pub fn guild_icon_url(&self, guild_id: &str, hash: Option<&str>, size: u32) -> Option<String> {
        let h = hash.filter(|h| !h.is_empty())?;
        Some(format!("{}/icons/{guild_id}/{h}.png?size={size}&animated=false", self.instance.media))
    }

    pub fn emoji_url(&self, emoji_id: &str, size: u32) -> String {
        format!("{}/emojis/{emoji_id}.png?size={size}&animated=false", self.instance.media)
    }

    pub fn sticker_url(&self, sticker_id: &str) -> String {
        format!("{}/stickers/{sticker_id}.png?size=160&animated=false", self.instance.media)
    }

    /// A still, size-limited version of an attachment or proxied image (PNG or JPEG that GTK reads).
    pub fn preview_url(&self, url: &str, width: u32, png: bool) -> String {
        let sep = if url.contains('?') { '&' } else { '?' };
        format!("{url}{sep}width={width}&format={}", if png { "png" } else { "jpeg" })
    }

    // ------------------------------------------------------------ sign-in

    pub fn client_properties() -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(json!({"os": "Linux", "browser": "FluxCtrl", "device": "phone"}).to_string())
    }
}

/// Percent-encodes one path segment (an emoji in a reaction route).
pub fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Snowflakes compare as numbers.
pub fn sf(s: &str) -> u64 {
    s.parse().unwrap_or(0)
}

/// The time a snowflake was made (Unix ms): bits 62 to 22 count from the Fluxer epoch, 2015-01-01.
pub fn snowflake_ms(id: &str) -> i64 {
    ((sf(id) >> 22) as i64) + FLUXER_EPOCH_MS
}

pub const FLUXER_EPOCH_MS: i64 = 1_420_070_400_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins() {
        assert_eq!(normalise_origin("fluxer.com"), "https://fluxer.com");
        assert_eq!(normalise_origin("http://127.0.0.1:18480/"), "http://127.0.0.1:18480");
        assert_eq!(normalise_origin("https://chat.example.org/app/x"), "https://chat.example.org");
        assert_eq!(enc("👍"), "%F0%9F%91%8D");
        assert_eq!(enc("blob:123"), "blob%3A123");
    }
}

#[cfg(test)]
mod preview_tests {
    use super::Instance;

    #[test]
    fn previews_never_load_from_the_linked_site() {
        let i = Instance { origin: "https://chat.example.org".into(), api: "https://api.chat.example.org/v1".into(), media: "https://media.chat.example.org".into(), webapp: "https://chat.example.org".into(), ..Default::default() };
        assert_eq!(i.preview_source(Some("https://media.chat.example.org/external/abc"), "https://tracker.example.net/a.png").as_deref(), Some("https://media.chat.example.org/external/abc"));
        assert_eq!(i.preview_source(None, "https://tracker.example.net/a.png"), None);
        assert_eq!(i.preview_source(Some(""), "https://tracker.example.net/a.png"), None);
        assert_eq!(i.preview_source(None, "https://media.chat.example.org/attachments/1/a.png").as_deref(), Some("https://media.chat.example.org/attachments/1/a.png"));
        assert!(!i.serves("http://media.chat.example.org/a.png"), "not over plain HTTP");
        assert!(!i.serves("https://media.chat.example.org.evil.example.net/a.png"));
        assert!(!i.serves("https://evil.example.net/?https://media.chat.example.org/"));
        assert!(i.serves("https://user@media.chat.example.org/a.png") && !i.serves("https://media.chat.example.org@evil.example.net/a.png"));
    }
}

#[cfg(test)]
mod redirect_tests {
    use super::*;

    async fn send(base: &str, m: reqwest::Method) -> std::result::Result<(), String> {
        let a = Api::new(Instance { api: base.to_string(), ..Default::default() }, None);
        a.request(m, "/old", Body::None, &[]).await.map(|_| ()).map_err(|e| e.text())
    }

    #[tokio::test]
    async fn a_change_that_would_go_on_as_a_get_isnt_done() {
        use reqwest::Method;
        for status in [301, 302, 303] {
            for m in [Method::DELETE, Method::POST, Method::PUT, Method::PATCH] {
                let (base, seen) = sent_on::server(status, "/new", "{}");
                let e = send(&base, m.clone()).await.unwrap_err();
                assert!(e.contains("(127.0.0.1), so it wasn't carried out"), "{status} {m}: {e}");
                // Sent once, and nothing went on.
                let seen = seen.lock().unwrap();
                assert!(seen.len() == 1 && seen[0].ends_with("/old"), "{seen:?}");
            }
        }
        // With 307 and 308 the change itself goes on, and what is only read may always go on.
        for (status, m) in [(307, Method::DELETE), (308, Method::POST), (302, Method::GET)] {
            let (base, seen) = sent_on::server(status, "/new", "{}");
            send(&base, m.clone()).await.unwrap();
            let seen = seen.lock().unwrap();
            assert!(seen.len() == 2 && seen[1] == format!("{m} /new"), "{seen:?}");
        }
        // To another server never, whatever the status.
        for status in [301, 302, 303, 307, 308] {
            let (other, there) = sent_on::server(200, "", "{}");
            let (base, seen) = sent_on::server(status, &format!("{other}/new"), "{}");
            assert!(send(&base, Method::POST).await.is_err());
            assert!(seen.lock().unwrap().len() == 1 && there.lock().unwrap().is_empty());
        }
    }
}
