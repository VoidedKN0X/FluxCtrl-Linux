// SPDX-License-Identifier: GPL-3.0-only
//! fluxctrl-call: FluxCtrl's call window. A separate small program so FluxCtrl itself never needs
//! WebKit: it runs on the WebKitGTK with WebRTC that ChatCtrl installs in /opt/chatctrl/webkit (the
//! phone's own WebKitGTK and GStreamer have no WebRTC), and shows the bundled call page, which uses
//! LiveKit's JavaScript client (Apache-2.0) to join Fluxer's LiveKit room.
//!
//! FluxCtrl sends JSON lines on standard input: `{"cmd":"grant", endpoint, token, e2ee_key, title,
//! names, lang, theme}`, `{"cmd":"show"}`, `{"cmd":"quit"}`. The window answers on standard output:
//! `{"ev":"ready"|"connected"|"left"}`, `{"ev":"mute","on":…}`, `{"ev":"video","on":…}`,
//! `{"ev":"error","msg":…}`. The page can reach nothing but the LiveKit server of the grant.

/// A test or debug hook from the environment (`<APP>_TAB`, …): only in builds with the
/// `testhooks` feature; release builds don't read (or contain) them.
#[macro_export]
macro_rules! hook {
    ($name:literal) => {{
        #[cfg(feature = "testhooks")]
        let v = std::env::var($name);
        #[cfg(not(feature = "testhooks"))]
        let v: Result<String, std::env::VarError> = Err(std::env::VarError::NotPresent);
        v
    }};
}

use std::io::{BufRead, Write};

use adw::prelude::*;
use gtk::{gio, glib};
use webkit6::prelude::*;

const SCHEME: &str = "fluxctrl-call";

fn asset(path: &str) -> Option<(&'static [u8], &'static str)> {
    Some(match path {
        "index.html" => (include_bytes!("../data/call/index.html"), "text/html"),
        "call.js" => (include_bytes!("../data/call/call.js"), "text/javascript"),
        "call.css" => (include_bytes!("../data/call/call.css"), "text/css"),
        "livekit-client.umd.js" => (include_bytes!("../data/call/livekit-client.umd.js"), "text/javascript"),
        "livekit-client.e2ee.worker.js" => (include_bytes!("../data/call/livekit-client.e2ee.worker.js"), "text/javascript"),
        _ => return None,
    })
}

/// WebKit finds its WebRTC GStreamer parts (webrtcbin, libnice) next to itself.
fn init_env() {
    let dir = "/opt/chatctrl/webkit/lib/gstreamer-1.0";
    let path = match std::env::var("GST_PLUGIN_PATH") {
        Ok(p) if !p.is_empty() => format!("{dir}:{p}"),
        _ => dir.to_string(),
    };
    // SAFETY: first thing in main, while the process has a single thread.
    unsafe { std::env::set_var("GST_PLUGIN_PATH", path) };
}

fn out(v: serde_json::Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

/// The Content Security Policy: our own scheme, and the LiveKit server of the grant.
fn csp(endpoint_host: &str) -> String {
    let net = if endpoint_host.is_empty() { String::new() } else { format!(" wss://{endpoint_host} https://{endpoint_host} ws://{endpoint_host} http://{endpoint_host}") };
    format!("default-src {SCHEME}: blob: data:; script-src {SCHEME}: 'unsafe-eval' blob:; style-src {SCHEME}: 'unsafe-inline'; img-src {SCHEME}: blob: data:; media-src {SCHEME}: blob: mediastream:; connect-src {SCHEME}: blob: data:{net}; worker-src {SCHEME}: blob:; frame-src 'none'; object-src 'none'")
}

fn host_of(url: &str) -> String {
    url.split_once("://").map(|(_, r)| r.split('/').next().unwrap_or(r).to_string()).unwrap_or_default()
}

fn main() -> glib::ExitCode {
    init_env();
    let test = crate::hook!("FLUXCTRL_TEST").is_ok_and(|v| v == "1");
    let app = adw::Application::builder().application_id(if test { "com.vknxworks.FluxCtrl.Test.Call" } else { "com.vknxworks.FluxCtrl.Call" }).flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_activate(move |app| {
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::PreferDark);
        // Commands from FluxCtrl, read on a thread of their own.
        let (tx, rx) = async_channel::unbounded::<serde_json::Value>();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                    if tx.send_blocking(v).is_err() {
                        break;
                    }
                }
            }
            let _ = tx.send_blocking(serde_json::json!({"cmd": "quit"}));
        });
        let first = glib::MainContext::default().block_on(rx.recv()).ok();
        let Some(first) = first.filter(|v| v["cmd"] == "grant") else {
            out(serde_json::json!({"ev": "left"}));
            app.quit();
            return;
        };
        let policy = csp(&host_of(first["endpoint"].as_str().unwrap_or_default()));
        let context = webkit6::WebContext::new();
        if let Some(sec) = context.security_manager() {
            sec.register_uri_scheme_as_secure(SCHEME);
            sec.register_uri_scheme_as_cors_enabled(SCHEME);
        }
        context.register_uri_scheme(SCHEME, move |req| {
            let path = req.path().map(|p| p.trim_start_matches('/').to_string()).unwrap_or_default();
            let Some((data, mime)) = asset(&path) else {
                req.finish_error(&mut glib::Error::new(gio::IOErrorEnum::NotFound, "not found"));
                return;
            };
            let bytes: Vec<u8> = if path == "index.html" {
                String::from_utf8_lossy(data).replacen("<head>", &format!("<head><meta http-equiv=\"Content-Security-Policy\" content=\"{policy}\">"), 1).into_bytes()
            } else {
                data.to_vec()
            };
            let len = bytes.len() as i64;
            let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(bytes));
            req.finish(&stream, len, Some(mime));
        });
        let content = webkit6::UserContentManager::new();
        content.register_script_message_handler("flux", None);
        let settings = webkit6::Settings::new();
        settings.set_enable_webrtc(true);
        settings.set_enable_media_stream(true);
        settings.set_media_playback_requires_user_gesture(false);
        settings.set_javascript_can_open_windows_automatically(false);
        settings.set_enable_developer_extras(crate::hook!("FLUXCTRL_CALL_DEBUG").ok().map(std::ffi::OsString::from).is_some());
        let view = webkit6::WebView::builder().network_session(&webkit6::NetworkSession::new_ephemeral()).web_context(&context).user_content_manager(&content).settings(&settings).vexpand(true).hexpand(true).build();
        view.set_background_color(&gtk::gdk::RGBA::BLACK);
        // Microphone and camera for the call; nothing else.
        view.connect_permission_request(|_, req| {
            if req.is::<webkit6::UserMediaPermissionRequest>() {
                req.allow();
            } else {
                req.deny();
            }
            true
        });
        // The page never navigates anywhere.
        view.connect_decide_policy(|_, decision, kind| {
            if kind == webkit6::PolicyDecisionType::Response {
                return false;
            }
            if kind == webkit6::PolicyDecisionType::NavigationAction {
                if let Some(nav) = decision.downcast_ref::<webkit6::NavigationPolicyDecision>() {
                    let uri = nav.navigation_action().and_then(|a| a.request()).and_then(|r| r.uri()).map(|u| u.to_string()).unwrap_or_default();
                    if uri.starts_with(&format!("{SCHEME}:")) {
                        return false;
                    }
                }
            }
            decision.ignore();
            true
        });
        let win = adw::ApplicationWindow::builder().application(app).title(first["title"].as_str().unwrap_or("FluxCtrl")).default_width(400).default_height(800).content(&view).build();
        let pending: std::rc::Rc<std::cell::RefCell<Option<String>>> = std::rc::Rc::new(std::cell::RefCell::new(Some(first.to_string())));
        let send_grant = {
            let view = view.clone();
            move |json: &str| {
                // Passed as a JSON string literal and parsed in the page: only ever data.
                let lit = serde_json::to_string(json).unwrap_or_default();
                view.evaluate_javascript(&format!("window.fluxctrl && window.fluxctrl.grant({lit})"), None, None, gio::Cancellable::NONE, |_| {});
            }
        };
        let (p2, sg) = (pending.clone(), send_grant.clone());
        let a2 = app.clone();
        content.connect_script_message_received(Some("flux"), move |_, value| {
            let text = value.to_str().to_string();
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return };
            if v["ev"] == "ready" {
                if let Some(g) = p2.borrow_mut().take() {
                    sg(&g);
                }
                return;
            }
            out(v.clone());
            if v["ev"] == "left" {
                let a3 = a2.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || a3.quit());
            }
        });
        view.connect_web_process_terminated(|_, _| {
            out(serde_json::json!({"ev": "error", "msg": "the call page stopped"}));
            out(serde_json::json!({"ev": "left"}));
            std::process::exit(0);
        });
        let (v2, w2) = (view.clone(), win.clone());
        glib::spawn_future_local(async move {
            while let Ok(cmd) = rx.recv().await {
                match cmd["cmd"].as_str().unwrap_or_default() {
                    "grant" => send_grant(&cmd.to_string()),
                    "show" => w2.present(),
                    "quit" => {
                        v2.evaluate_javascript("window.fluxctrl && window.fluxctrl.quit()", None, None, gio::Cancellable::NONE, |_| {});
                        let w3 = w2.clone();
                        glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || w3.close());
                    }
                    _ => {}
                }
            }
        });
        win.connect_close_request(|_| {
            out(serde_json::json!({"ev": "left"}));
            glib::Propagation::Proceed
        });
        if crate::hook!("FLUXCTRL_CALL_DEBUG").ok().map(std::ffi::OsString::from).is_some() {
            view.connect_load_changed(|v, e| eprintln!("call: load {e:?} {:?}", v.uri()));
            view.connect_load_failed(|_, _, uri, err| {
                eprintln!("call: load failed {uri}: {err}");
                false
            });
        }
        view.load_uri(&format!("{SCHEME}://app/index.html"));
        win.present();
    });
    app.run_with_args::<&str>(&[])
}
