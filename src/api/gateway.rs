// SPDX-License-Identifier: GPL-3.0-only
//! The Gateway (docs.fluxer.com/gateway): one WebSocket with JSON payloads. Hello, then a heartbeat
//! every `heartbeat_interval` ms with the last sequence; Identify for a new session or Resume (within
//! 60 s, with the session id from Ready and the last sequence) after a drop; opcode 7 asks for a
//! reconnect and resume, opcode 9 for a fresh Identify. Dispatches go to the GTK side in order.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message as Ws;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

pub mod op {
    pub const DISPATCH: i64 = 0;
    pub const HEARTBEAT: i64 = 1;
    pub const IDENTIFY: i64 = 2;
    pub const PRESENCE: i64 = 3;
    pub const VOICE_STATE: i64 = 4;
    pub const RESUME: i64 = 6;
    pub const RECONNECT: i64 = 7;
    pub const REQUEST_MEMBERS: i64 = 8;
    pub const INVALID_SESSION: i64 = 9;
    pub const HELLO: i64 = 10;
    pub const HEARTBEAT_ACK: i64 = 11;
    pub const GATEWAY_ERROR: i64 = 12;
    pub const LAZY_REQUEST: i64 = 14;
}

/// Session flags: CHANNEL_THREADS (threads and forums).
pub const FLAGS: u64 = 1 << 2;

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Connecting,
    Connected,
    /// Waiting this many seconds before trying again.
    Waiting(u64),
    /// The token was refused (4004): signed out.
    SignedOut,
    Stopped,
}

#[derive(Debug)]
pub enum Event {
    Dispatch(String, Value),
    State(State),
    /// Opcode 12: a refused voice join (code, message).
    Error(String, String),
}

#[derive(Clone)]
pub struct Gateway {
    tx: mpsc::UnboundedSender<Cmd>,
}

enum Cmd {
    Send(Value),
    Reconnect,
    Stop,
}

struct Session {
    id: Option<String>,
    seq: Option<i64>,
    /// When the last socket dropped (monotonic ms): Resume only works for 60 s.
    dropped_at: Option<std::time::Instant>,
}

pub struct Options {
    pub url: String,
    pub token: String,
    /// Background mode: no typing or presence events.
    pub background: bool,
    pub mobile: bool,
}

impl Gateway {
    pub fn start(opts: Options, out: async_channel::Sender<Event>) -> Gateway {
        #[allow(deprecated)]
        let _ = rustls::crypto::CryptoProvider::install_default(rustls::crypto::ring::default_provider());
        let (tx, rx) = mpsc::unbounded_channel();
        crate::rt::rt().spawn(run(opts, out, rx));
        Gateway { tx }
    }

    pub fn send(&self, op: i64, d: Value) {
        let _ = self.tx.send(Cmd::Send(json!({"op": op, "d": d})));
    }

    /// Reconnects at once (the network came back, the phone woke up).
    pub fn reconnect(&self) {
        let _ = self.tx.send(Cmd::Reconnect);
    }

    pub fn stop(&self) {
        let _ = self.tx.send(Cmd::Stop);
    }

    pub fn presence(&self, status: &str, custom: Option<Value>) {
        let mut d = json!({"status": status, "afk": false, "mobile": true});
        if let Some(c) = custom {
            d["custom_status"] = c;
        }
        self.send(op::PRESENCE, d);
    }

    /// Lazy Request: the guild is active (all its events) with typing, and the member list window
    /// of one channel.
    pub fn subscribe_guild(&self, guild_id: &str, channel_id: Option<&str>, members_to: Option<u32>) {
        let mut sub = json!({"active": true, "typing": true});
        if let (Some(c), Some(end)) = (channel_id, members_to) {
            let mut ranges = vec![];
            let mut s = 0;
            while s <= end {
                ranges.push(json!([s, (s + 99).min(end.max(s))]));
                s += 100;
            }
            sub["member_list_channels"] = json!({ c: ranges });
        }
        self.send(op::LAZY_REQUEST, json!({"subscriptions": { guild_id: sub }}));
    }

    pub fn request_members(&self, guild_id: &str, query: &str, user_ids: &[String], nonce: &str) {
        let mut d = json!({"guild_id": guild_id, "presences": true, "nonce": nonce});
        if user_ids.is_empty() {
            d["query"] = json!(query);
            d["limit"] = json!(25);
        } else {
            d["user_ids"] = json!(user_ids);
        }
        self.send(op::REQUEST_MEMBERS, d);
    }

    pub fn voice_state(&self, guild_id: Option<&str>, channel_id: Option<&str>, connection_id: Option<&str>, mute: bool, deaf: bool, video: bool, p2p: Option<bool>) {
        let mut d = json!({"guild_id": guild_id, "channel_id": channel_id, "self_mute": mute, "self_deaf": deaf, "self_video": video, "is_mobile": true});
        if let Some(c) = connection_id {
            d["connection_id"] = json!(c);
        }
        if let Some(p) = p2p {
            d["p2p"] = json!(p);
        }
        self.send(op::VOICE_STATE, d);
    }
}

fn identify(opts: &Options) -> Value {
    let mut ignored: Vec<&str> = vec![];
    if opts.background {
        ignored.extend(["TYPING_START", "PRESENCE_UPDATE", "GUILD_MEMBER_LIST_UPDATE", "MESSAGE_REACTION_ADD", "MESSAGE_REACTION_REMOVE"]);
    }
    json!({"op": op::IDENTIFY, "d": {
        "token": opts.token,
        "properties": {"os": "Linux", "browser": "FluxCtrl", "device": "FluxCtrl", "mobile": opts.mobile},
        "flags": FLAGS,
        "ignored_events": ignored,
    }})
}

async fn run(opts: Options, out: async_channel::Sender<Event>, mut rx: mpsc::UnboundedReceiver<Cmd>) {
    let session = Arc::new(Mutex::new(Session { id: None, seq: None, dropped_at: None }));
    let mut backoff = 1u64;
    let url = {
        let sep = if opts.url.contains('?') { '&' } else { '?' };
        format!("{}{sep}v=1&encoding=json", opts.url)
    };
    loop {
        let _ = out.send(Event::State(State::Connecting)).await;
        let res = tokio::time::timeout(Duration::from_secs(20), tokio_tungstenite::connect_async(url.as_str())).await;
        let ws = match res {
            Ok(Ok((ws, _))) => ws,
            _ => {
                // (Asked for while this try was still going on: one more at once, however often it was asked.)
                let asked = pending(&mut rx);
                if asked.stop {
                    let _ = out.send(Event::State(State::Stopped)).await;
                    return;
                }
                if asked.reconnect {
                    backoff = 1;
                    let _ = out.send(Event::State(State::Waiting(backoff))).await;
                    continue;
                }
                if wait(&out, &mut rx, &mut backoff).await {
                    let _ = out.send(Event::State(State::Stopped)).await;
                    return;
                }
                continue;
            }
        };
        match socket(&opts, ws, &session, &out, &mut rx).await {
            End::Stop => {
                let _ = out.send(Event::State(State::Stopped)).await;
                return;
            }
            End::SignedOut => {
                let _ = out.send(Event::State(State::SignedOut)).await;
                return;
            }
            End::Fatal => {
                let _ = out.send(Event::State(State::Stopped)).await;
                return;
            }
            End::Reconnect { healthy } => {
                session.lock().unwrap().dropped_at = Some(std::time::Instant::now());
                if healthy {
                    backoff = 1;
                    continue;
                }
                if wait(&out, &mut rx, &mut backoff).await {
                    let _ = out.send(Event::State(State::Stopped)).await;
                    return;
                }
            }
        }
    }
}

/// What was asked for while a connection was being made.
struct Pending {
    stop: bool,
    reconnect: bool,
    sends: Vec<Value>,
}

fn pending(rx: &mut mpsc::UnboundedReceiver<Cmd>) -> Pending {
    let mut p = Pending { stop: false, reconnect: false, sends: vec![] };
    while let Ok(c) = rx.try_recv() {
        match c {
            Cmd::Stop => p.stop = true,
            Cmd::Reconnect => p.reconnect = true,
            Cmd::Send(v) => p.sends.push(v),
        }
    }
    p
}

/// Waits before the next attempt; true when told to stop meanwhile. A Reconnect command cuts it short.
/// Each wait is twice as long as the one before, up to a minute; after a Reconnect it starts small again.
async fn wait(out: &async_channel::Sender<Event>, rx: &mut mpsc::UnboundedReceiver<Cmd>, secs: &mut u64) -> bool {
    let _ = out.send(Event::State(State::Waiting(*secs))).await;
    let sleep = tokio::time::sleep(Duration::from_secs(*secs));
    tokio::pin!(sleep);
    loop {
        tokio::select! {
            _ = &mut sleep => {
                *secs = (*secs * 2).min(60);
                return false;
            }
            c = rx.recv() => match c {
                None | Some(Cmd::Stop) => return true,
                Some(Cmd::Reconnect) => {
                    *secs = 1;
                    return false;
                }
                Some(Cmd::Send(_)) => {}
            }
        }
    }
}

enum End {
    Stop,
    SignedOut,
    Fatal,
    Reconnect { healthy: bool },
}

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn socket(opts: &Options, ws: Socket, session: &Arc<Mutex<Session>>, out: &async_channel::Sender<Event>, rx: &mut mpsc::UnboundedReceiver<Cmd>) -> End {
    let (mut sink, mut stream) = ws.split();
    // Hello first.
    let interval = match tokio::time::timeout(Duration::from_secs(20), stream.next()).await {
        Ok(Some(Ok(Ws::Text(t)))) => serde_json::from_str::<Value>(&t).ok().filter(|v| v["op"] == op::HELLO).and_then(|v| v["d"]["heartbeat_interval"].as_u64()),
        _ => None,
    };
    let Some(interval) = interval else { return End::Reconnect { healthy: false } };
    // Resume within 60 s of the drop, otherwise a new session.
    let hello = {
        let s = session.lock().unwrap();
        let fresh = s.dropped_at.is_some_and(|t| t.elapsed() < Duration::from_secs(55));
        match (&s.id, s.seq, fresh) {
            (Some(id), Some(seq), true) => json!({"op": op::RESUME, "d": {"token": opts.token, "session_id": id, "seq": seq}}),
            _ => identify(opts),
        }
    };
    if sink.send(Ws::text(hello.to_string())).await.is_err() {
        return End::Reconnect { healthy: false };
    }
    let mut beat = tokio::time::interval_at(tokio::time::Instant::now() + Duration::from_millis((interval as f64 * rand::random::<f64>()) as u64 + 500), Duration::from_millis(interval));
    let mut acked = true;
    let mut ready = false;
    // ("Try again" tapped while this connection was being made: it is here now, not one more.)
    let asked = pending(rx);
    if asked.stop {
        let _ = sink.send(Ws::Close(Some(CloseFrame { code: CloseCode::Normal, reason: "bye".into() }))).await;
        return End::Stop;
    }
    let mut queued: Vec<Value> = asked.sends;
    queued.truncate(50);
    let _ = out.send(Event::State(State::Connected)).await;
    loop {
        tokio::select! {
            _ = beat.tick() => {
                if !acked {
                    // No answer to the last heartbeat: a dead connection. Resume on a new one.
                    let _ = sink.send(Ws::Close(Some(CloseFrame { code: CloseCode::Library(4000), reason: "zombie".into() }))).await;
                    return End::Reconnect { healthy: true };
                }
                acked = false;
                let seq = session.lock().unwrap().seq;
                if sink.send(Ws::text(json!({"op": op::HEARTBEAT, "d": seq}).to_string())).await.is_err() {
                    return End::Reconnect { healthy: false };
                }
            }
            c = rx.recv() => match c {
                None | Some(Cmd::Stop) => {
                    // 1000 ends the session at once (signing out, quitting).
                    let _ = sink.send(Ws::Close(Some(CloseFrame { code: CloseCode::Normal, reason: "bye".into() }))).await;
                    return End::Stop;
                }
                Some(Cmd::Reconnect) => {
                    let _ = sink.send(Ws::Close(Some(CloseFrame { code: CloseCode::Library(4000), reason: "reconnect".into() }))).await;
                    return End::Reconnect { healthy: true };
                }
                Some(Cmd::Send(v)) => {
                    if !ready {
                        if queued.len() < 50 {
                            queued.push(v);
                        }
                    } else if sink.send(Ws::text(v.to_string())).await.is_err() {
                        return End::Reconnect { healthy: false };
                    }
                }
            },
            m = stream.next() => {
                let text = match m {
                    Some(Ok(Ws::Text(t))) => t.to_string(),
                    Some(Ok(Ws::Binary(_))) | Some(Ok(Ws::Ping(_))) | Some(Ok(Ws::Pong(_))) | Some(Ok(Ws::Frame(_))) => continue,
                    Some(Ok(Ws::Close(frame))) => {
                        let code: u16 = frame.map(|f| f.code.into()).unwrap_or(1006);
                        return match code {
                            4004 => End::SignedOut,
                            4010..=4012 => End::Fatal,
                            _ => End::Reconnect { healthy: false },
                        };
                    }
                    Some(Err(_)) | None => return End::Reconnect { healthy: false },
                };
                let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                match v["op"].as_i64().unwrap_or(-1) {
                    op::DISPATCH => {
                        if let Some(s) = v["s"].as_i64() {
                            session.lock().unwrap().seq = Some(s);
                        }
                        let t = v["t"].as_str().unwrap_or_default().to_string();
                        if t == "READY" {
                            let mut s = session.lock().unwrap();
                            s.id = v["d"]["session_id"].as_str().map(str::to_string);
                        }
                        if t == "READY" || t == "RESUMED" {
                            ready = true;
                            for q in queued.drain(..) {
                                let _ = sink.send(Ws::text(q.to_string())).await;
                            }
                        }
                        let d = v.get("d").cloned().unwrap_or(Value::Null);
                        if out.send(Event::Dispatch(t, d)).await.is_err() {
                            return End::Stop;
                        }
                    }
                    op::HEARTBEAT => {
                        let seq = session.lock().unwrap().seq;
                        let _ = sink.send(Ws::text(json!({"op": op::HEARTBEAT, "d": seq}).to_string())).await;
                    }
                    op::HEARTBEAT_ACK => acked = true,
                    op::RECONNECT => {
                        let _ = sink.send(Ws::Close(Some(CloseFrame { code: CloseCode::Library(4000), reason: "reconnect".into() }))).await;
                        return End::Reconnect { healthy: true };
                    }
                    op::INVALID_SESSION => {
                        {
                            let mut s = session.lock().unwrap();
                            s.id = None;
                            s.seq = None;
                        }
                        ready = false;
                        tokio::time::sleep(Duration::from_millis(1000 + (rand::random::<u64>() % 4000))).await;
                        if sink.send(Ws::text(identify(opts).to_string())).await.is_err() {
                            return End::Reconnect { healthy: false };
                        }
                    }
                    op::GATEWAY_ERROR => {
                        let code = v["d"]["code"].as_str().unwrap_or_default().to_string();
                        let msg = v["d"]["message"].as_str().unwrap_or_default().to_string();
                        let _ = out.send(Event::Error(code, msg)).await;
                    }
                    _ => {}
                }
            }
        }
    }
}
