// SPDX-License-Identifier: GPL-3.0-only
//! Voice and video calls. FluxCtrl joins through the Gateway (Voice State Update) and gets a LiveKit
//! grant (Voice Server Update); the media then runs in FluxCtrl's call window, `fluxctrl-call`, a
//! small separate program on the WebKitGTK with WebRTC that ChatCtrl installs in
//! /opt/chatctrl/webkit (the phone's own WebKitGTK and GStreamer have no WebRTC), with LiveKit's own
//! JavaScript client. The window talks to FluxCtrl over its standard input and output: mute, camera,
//! leave. A peer-to-peer call (Fluxer's mesh mode) is moved to LiveKit when FluxCtrl joins, which
//! Fluxer allows any participant to do.

use std::cell::RefCell;
use std::io::{BufRead, Write};

use gtk::glib;
use serde_json::{Value, json};

use crate::i18n::{f, t};
use crate::session;
use crate::store;
use crate::ui::window::Window;

struct Active {
    guild: Option<String>,
    channel: String,
    connection: Option<String>,
    mute: bool,
    video: bool,
    /// The helper's standard input.
    stdin: Option<std::process::ChildStdin>,
    child: Option<std::process::Child>,
    /// Moving a peer-to-peer call to LiveKit.
    leaving_p2p: bool,
}

thread_local! {
    static ACTIVE: RefCell<Option<Active>> = const { RefCell::new(None) };
}

pub fn active_in(channel_id: &str) -> bool {
    ACTIVE.with(|a| a.borrow().as_ref().is_some_and(|x| x.channel == channel_id))
}

/// Where the call window program is: next to fluxctrl.
fn helper() -> Option<std::path::PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let p = dir.join("fluxctrl-call");
    p.is_file().then_some(p)
}

/// The engine the call window needs: ChatCtrl's WebKitGTK with WebRTC.
pub fn engine_installed() -> bool {
    std::path::Path::new("/opt/chatctrl/webkit/lib/libwebkitgtk-6.0.so.4").exists()
}

pub fn available() -> Result<(), String> {
    if !session::api().is_some_and(|a| a.instance.voice) {
        return Err(t("This server has voice and video turned off.").into());
    }
    if helper().is_none() || !engine_installed() {
        return Err(t("Calls need the call engine ChatCtrl installs (WebKitGTK with WebRTC in /opt/chatctrl/webkit). Install ChatCtrl, then try again.").into());
    }
    Ok(())
}

/// Joins the voice of a channel: a direct message or group (starting and ringing the call when
/// there is none) or a community voice channel.
pub fn join(win: &Window, channel_id: &str) {
    crate::notify::call_ended(channel_id);
    crate::notify::ring_stop();
    if let Err(e) = available() {
        win.toast(&e);
        return;
    }
    if ACTIVE.with(|a| a.borrow().is_some()) {
        if active_in(channel_id) {
            send(&json!({"cmd": "show"}));
        } else {
            win.toast(t("You're already in a call. Leave it first."));
        }
        return;
    }
    let (guild, private, has_call) = store::with(|s| {
        let c = s.channel(channel_id);
        (c.and_then(|c| c.guild_id.clone()), c.is_some_and(|c| c.is_private()), s.calls.contains_key(channel_id))
    });
    ACTIVE.with(|a| a.replace(Some(Active { guild: guild.clone(), channel: channel_id.to_string(), connection: None, mute: false, video: false, stdin: None, child: None, leaving_p2p: false })));
    let gw = session::current().and_then(|s| s.gateway());
    let Some(gw) = gw else { return };
    gw.voice_state(guild.as_deref(), Some(channel_id), None, false, false, false, None);
    if private && !has_call {
        let (w, cid) = (win.clone(), channel_id.to_string());
        crate::rt::spawn_local(async move {
            let path = format!("/channels/{cid}/call/ring");
            if let Err(e) = session::call(move |a| async move { a.post(&path, &json!({})).await }).await {
                w.toast(&e.text());
            }
        });
    }
    win.toast(t("Joining the call…"));
}

/// Declines a ringing call (it stops ringing for you).
pub fn decline(channel_id: &str) {
    crate::notify::call_ended(channel_id);
    let (cid, me) = (channel_id.to_string(), session::me());
    crate::rt::spawn_local(async move {
        let path = format!("/channels/{cid}/call/stop-ringing");
        let _ = session::call(move |a| async move { a.post(&path, &json!({"recipients": [me]})).await }).await;
    });
}

pub fn leave() {
    let a = ACTIVE.with(|a| a.borrow_mut().take());
    let Some(mut a) = a else { return };
    if let Some(gw) = session::current().and_then(|s| s.gateway()) {
        gw.voice_state(a.guild.as_deref(), None, a.connection.as_deref(), false, false, false, None);
    }
    if let Some(mut i) = a.stdin.take() {
        let _ = writeln!(i, "{}", json!({"cmd": "quit"}));
    }
    if let Some(mut c) = a.child.take() {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let _ = c.kill();
            let _ = c.wait();
        });
    }
}

fn send(v: &Value) {
    ACTIVE.with(|a| {
        if let Some(i) = a.borrow_mut().as_mut().and_then(|x| x.stdin.as_mut()) {
            let _ = writeln!(i, "{v}");
            let _ = i.flush();
        }
    });
}

/// A refused join (opcode 12).
pub fn on_gateway_error(code: &str, msg: &str) {
    let w = Window::current();
    if code == "VOICE_P2P_CONSENT_REQUIRED" {
        // Join the mesh, then move the call to LiveKit (FluxCtrl speaks LiveKit only).
        let target = ACTIVE.with(|a| a.borrow().as_ref().map(|x| (x.guild.clone(), x.channel.clone())));
        if let (Some((g, c)), Some(gw)) = (target, session::current().and_then(|s| s.gateway())) {
            ACTIVE.with(|a| {
                if let Some(x) = a.borrow_mut().as_mut() {
                    x.leaving_p2p = true;
                }
            });
            gw.voice_state(g.as_deref(), Some(&c), None, false, false, false, Some(true));
        }
        return;
    }
    ACTIVE.with(|a| a.replace(None));
    let text = match code {
        "VOICE_PERMISSION_DENIED" => t("You don't have permission to join this voice channel.").to_string(),
        "VOICE_CHANNEL_FULL" => t("This voice channel is full.").to_string(),
        "VOICE_E2EE_REQUIRED" => t("This voice channel uses encrypted call media, which FluxCtrl can't join yet.").to_string(),
        "VOICE_ACCOUNT_VERIFICATION_REQUIRED" => t("Confirm your email address to join voice.").to_string(),
        "VOICE_UNCLAIMED_ACCOUNT" => t("Claim your account to join voice.").to_string(),
        "VOICE_TOKEN_FAILED" => t("The server couldn't start the call. Try again later.").to_string(),
        _ => f("Couldn't join: {reason}", &[("reason", &msg)]),
    };
    if let Some(w) = w {
        w.toast(&text);
    }
}

/// Voice dispatches: our grant, and voice states of our connection.
pub fn on_dispatch(t_: &str, d: &Value) {
    if t_ != "VOICE_SERVER_UPDATE" {
        return;
    }
    let cid = d["channel_id"].as_str().unwrap_or_default().to_string();
    let conn = d["connection_id"].as_str().map(str::to_string);
    let ours = ACTIVE.with(|a| a.borrow().as_ref().is_some_and(|x| x.channel == cid));
    if !ours {
        return;
    }
    ACTIVE.with(|a| {
        if let Some(x) = a.borrow_mut().as_mut() {
            x.connection = conn.clone();
        }
    });
    // A peer-to-peer grant: move the call to LiveKit, a LiveKit grant follows.
    if d["p2p"].as_bool() == Some(true) {
        let g = d["guild_id"].as_str().map(str::to_string);
        let rtc_p2p = store::with(|s| s.channel(&cid).is_some_and(|c| c.rtc_p2p));
        if rtc_p2p {
            if let Some(w) = Window::current() {
                w.toast(t("This voice channel is peer-to-peer only, which FluxCtrl can't join."));
            }
            leave();
            return;
        }
        if let Some(gw) = session::current().and_then(|s| s.gateway()) {
            gw.voice_state(g.as_deref(), Some(&cid), conn.as_deref(), false, false, false, Some(false));
        }
        return;
    }
    let (Some(endpoint), Some(token)) = (d["endpoint"].as_str(), d["token"].as_str()) else { return };
    let title = store::with(|s| s.channel(&cid).map(|c| s.channel_title(c)).unwrap_or_default());
    let names: serde_json::Map<String, Value> = store::with(|s| s.users.iter().map(|(k, u)| (k.clone(), json!(u.display()))).chain(std::iter::once((s.me.id.clone(), json!(s.me.display())))).collect());
    let grant = json!({"cmd": "grant", "endpoint": endpoint, "token": token, "e2ee_key": d["e2ee_key"], "title": title, "names": names, "lang": crate::i18n::lang(), "theme": if adw::StyleManager::default().is_dark() { "dark" } else { "light" }});
    let running = ACTIVE.with(|a| a.borrow().as_ref().is_some_and(|x| x.stdin.is_some()));
    if running {
        send(&grant);
        return;
    }
    start_helper(grant);
}

fn start_helper(grant: Value) {
    let Some(path) = helper() else { return };
    let mut cmd = std::process::Command::new(path);
    // (A call never jumps: its pictures may use the video chip.)
    cmd.env_remove("GST_PLUGIN_FEATURE_RANK");
    cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped());
    if crate::test_mode() {
        cmd.env("FLUXCTRL_TEST", "1");
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            if let Some(w) = Window::current() {
                w.toast(&f("Couldn't open the call window: {e}", &[("e", &crate::plain::cause(&e.to_string()))]));
            }
            leave();
            return;
        }
    };
    let mut stdin = child.stdin.take();
    let stdout = child.stdout.take();
    if let Some(i) = stdin.as_mut() {
        let _ = writeln!(i, "{grant}");
    }
    ACTIVE.with(|a| {
        if let Some(x) = a.borrow_mut().as_mut() {
            x.stdin = stdin;
            x.child = Some(child);
        }
    });
    let Some(out) = stdout else { return };
    let (tx, rx) = async_channel::unbounded::<String>();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            if tx.send_blocking(line).is_err() {
                break;
            }
        }
        let _ = tx.send_blocking("{\"ev\":\"exit\"}".into());
    });
    glib::spawn_future_local(async move {
        while let Ok(line) = rx.recv().await {
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            match v["ev"].as_str().unwrap_or_default() {
                "mute" | "video" => {
                    let on = v["on"].as_bool().unwrap_or(false);
                    let st = ACTIVE.with(|a| {
                        let mut a = a.borrow_mut();
                        let x = a.as_mut()?;
                        if v["ev"] == "mute" {
                            x.mute = on;
                        } else {
                            x.video = on;
                        }
                        Some((x.guild.clone(), x.channel.clone(), x.connection.clone(), x.mute, x.video))
                    });
                    if let (Some((g, c, conn, m, vid)), Some(gw)) = (st, session::current().and_then(|s| s.gateway())) {
                        gw.voice_state(g.as_deref(), Some(&c), conn.as_deref(), m, false, vid, None);
                    }
                }
                "left" | "exit" => {
                    leave();
                    break;
                }
                "error" => {
                    if let Some(w) = Window::current() {
                        w.toast(&f("Call: {msg}", &[("msg", &v["msg"].as_str().unwrap_or_default())]));
                    }
                }
                _ => {}
            }
        }
    });
}
