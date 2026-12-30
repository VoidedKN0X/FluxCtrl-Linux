// SPDX-License-Identifier: GPL-3.0-only
//! Signing in: the instance (fluxer.com or your own), then email or username and password, a
//! second factor (authenticator code or backup code), approval of a new location by email, and
//! creating an account. Fluxer's proof-of-work check runs by itself in the background.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use serde_json::{Value, json};

use crate::api::{self, Api, ApiError, Instance};
use crate::data::account::{self, Account};
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::widgets::*;
use crate::ui::window::Window;

fn test_login() -> Option<(String, String, String)> {
    if !crate::test_mode() {
        return None;
    }
    let v = crate::hook!("FLUXCTRL_LOGIN").ok()?;
    let mut p = v.splitn(3, ' ');
    Some((p.next()?.to_string(), p.next()?.to_string(), p.next()?.to_string()))
}

fn shell(title: &str, _tag: &str, back: bool, content: &gtk::Box) -> adw::NavigationPage {
    let tv = adw::ToolbarView::new();
    if back {
        tv.add_top_bar(&BackBar::new("", None, None).hb);
    }
    tv.set_content(Some(&scrolled(content)));
    adw::NavigationPage::builder().title(title).child(&tv).can_pop(back).build()
}

fn hero(title: &str, body: &str) -> gtk::Box {
    let b = vbox(10);
    b.set_margin_top(28);
    b.set_margin_bottom(8);
    let tile = gtk::Box::builder().css_classes(["lock-badge"]).halign(gtk::Align::Start).build();
    let i = icon("fluxctrl-chat-symbolic", 34, &[]);
    i.set_hexpand(true);
    tile.append(&i);
    b.append(&tile);
    b.append(&gtk::Label::builder().label("VKNXWORKS · CTRL").xalign(0.0).css_classes(["brand"]).margin_top(10).build());
    b.append(&gtk::Label::builder().label(title).xalign(0.0).wrap(true).css_classes(["title-1"]).build());
    b.append(&label(body, &["dim-label"]));
    b
}

fn busy_button(text: &str) -> (gtk::Button, adw::Spinner) {
    let spin = adw::Spinner::builder().visible(false).build();
    let l = gtk::Label::new(Some(text));
    let inner = hbox(8);
    inner.set_halign(gtk::Align::Center);
    inner.append(&spin);
    inner.append(&l);
    let b = gtk::Button::builder().child(&inner).css_classes(["accent-button"]).margin_top(12).build();
    (b, spin)
}

fn set_busy(b: &gtk::Button, s: &adw::Spinner, on: bool) {
    b.set_sensitive(!on);
    s.set_visible(on);
}

fn error_label() -> gtk::Label {
    let l = label("", &["error"]);
    l.set_visible(false);
    l
}

fn show_error(l: &gtk::Label, text: &str) {
    l.set_label(text);
    l.set_visible(!text.is_empty());
}

/// The keyring doesn't answer: never the sign-in page, as you're not signed out.
pub fn waiting() -> adw::NavigationPage {
    let p = adw::StatusPage::builder().icon_name("system-lock-screen-symbolic").title(t("Your sign-in can't be read now")).description(t("This phone's keyring isn't answering, and it keeps your sign-in. You're not signed out: FluxCtrl goes on by itself when the keyring answers.")).build();
    let b = gtk::Button::builder().label(t("Try again")).halign(gtk::Align::Center).css_classes(["pill", "suggested-action"]).build();
    b.connect_clicked(|_| crate::data::account::try_now());
    p.set_child(Some(&b));
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
    tv.set_content(Some(&p));
    adw::NavigationPage::builder().title("FluxCtrl").child(&tv).build()
}

/// The first screen: which Fluxer.
pub fn page(win: &Window) -> adw::NavigationPage {
    let col = column();
    col.append(&hero(t("Welcome to FluxCtrl"), t("A native client for Fluxer, the free and open chat platform. Sign in on fluxer.com or on a community's own Fluxer server.")));
    let g = group(Some(t("Server")), Some(t("Fluxer runs on fluxer.com, and anyone can run their own. Type the address you open Fluxer at.")));
    let entry = adw::EntryRow::builder().title(t("Server address")).text(crate::data::settings::load_last_instance().unwrap_or_else(|| api::DEFAULT_INSTANCE.to_string())).build();
    crate::ui::hint::fits(&entry);
    entry.set_input_purpose(gtk::InputPurpose::Url);
    g.add(&entry);
    col.append(&g);
    let err = error_label();
    if account::unreadable() {
        show_error(&err, t("This sign-in can't be read any more. Sign in again."));
    }
    col.append(&err);
    let (go, spin) = busy_button(t("Continue"));
    col.append(&go);
    let w = win.clone();
    let e2 = entry.clone();
    let go2 = go.clone();
    let run = Rc::new(move || {
        let addr = e2.text().to_string();
        if addr.trim().is_empty() {
            return;
        }
        set_busy(&go, &spin, true);
        show_error(&err, "");
        let (w, go, spin, err) = (w.clone(), go.clone(), spin.clone(), err.clone());
        rt::spawn_local(async move {
            let r = rt::run(async move { api::discover(&addr).await }).await;
            set_busy(&go, &spin, false);
            match r {
                Ok(inst) => {
                    crate::data::settings::save_last_instance(&inst.origin);
                    w.push(&sign_in_page(&w, Rc::new(inst)));
                }
                Err(e) => show_error(&err, &e.text()),
            }
        });
    });
    let r2 = run.clone();
    entry.connect_entry_activated(move |_| r2());
    // Test runs: FLUXCTRL_LOGIN="server login password" signs in by itself.
    if let Some((server, _, _)) = test_login() {
        entry.set_text(&server);
        let r3 = run.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || r3());
    }
    go2.connect_clicked(move |_| run());
    shell(t("Sign in"), "login", false, &col)
}

fn sign_in_page(win: &Window, inst: Rc<Instance>) -> adw::NavigationPage {
    let col = column();
    let username = inst.account_identity == "username";
    col.append(&hero(&f("Sign in to {name}", &[("name", &inst.name)]), &crate::ui::util::host(&inst.origin)));
    let g = group(None, None);
    let login = adw::EntryRow::builder().title(if username { t("Username") } else { t("Email") }).build();
    crate::ui::hint::fits(&login);
    login.set_input_purpose(if username { gtk::InputPurpose::FreeForm } else { gtk::InputPurpose::Email });
    let pass = adw::PasswordEntryRow::builder().title(t("Password")).build();
    crate::ui::hint::fits(&pass);
    g.add(&login);
    g.add(&pass);
    col.append(&g);
    let err = error_label();
    col.append(&err);
    let (go, spin) = busy_button(t("Sign in"));
    col.append(&go);
    let note = label(t("Fluxer checks every sign-in with a short calculation on this phone (no puzzle to solve). It can take a few seconds."), &["field-note"]);
    note.set_margin_top(6);
    col.append(&note);
    let more = vbox(8);
    more.set_margin_top(18);
    if inst.registration_mode != "closed" {
        let (w, i) = (win.clone(), inst.clone());
        more.append(&wide_button("list-add-symbolic", t("Create an account"), false, move || w.push(&register_page(&w, i.clone()))));
    }
    if !username {
        let (w, i, l) = (win.clone(), inst.clone(), login.clone());
        more.append(&wide_button("dialog-password-symbolic", t("Forgot your password?"), false, move || forgot(&w, i.clone(), l.text().to_string())));
    }
    if inst.sso {
        more.append(&label(t("This server also offers single sign-on, which happens in a browser; FluxCtrl signs in with a password, so set one for your account on the website first."), &["field-note"]));
    }
    col.append(&more);
    let (w, i, p2, l2) = (win.clone(), inst.clone(), pass.clone(), login.clone());
    let (g2, s2) = (go.clone(), spin.clone());
    let submit = Rc::new(move || {
        let (l, p) = (l2.text().trim().to_string(), p2.text().to_string());
        if l.is_empty() || p.is_empty() {
            show_error(&err, t("Fill in both fields."));
            return;
        }
        set_busy(&g2, &s2, true);
        show_error(&err, "");
        let (w, go, spin, err, inst) = (w.clone(), g2.clone(), s2.clone(), err.clone(), i.clone());
        rt::spawn_local(async move {
            let api = Api::new((*inst).clone(), None);
            let body = json!({"login": l, "password": p});
            let r = rt::run(async move { api.request(reqwest::Method::POST, "/auth/login", api::Body::Json(body), &[("X-Fluxer-Client-Properties", Api::client_properties())]).await }).await;
            set_busy(&go, &spin, false);
            handle_auth(&w, &inst, r, &err);
        });
    });
    let s3 = submit.clone();
    go.connect_clicked(move |_| s3());
    if let Some((_, l, p)) = test_login() {
        login.set_text(&l);
        pass.set_text(&p);
        let s4 = submit.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || s4());
    }
    // Enter in the password field signs in.
    pass.connect_entry_activated(move |_| submit());
    shell(t("Sign in"), "sign-in", true, &col)
}

/// What sign-in answered: a token, a second factor, an email approval or an error.
fn handle_auth(win: &Window, inst: &Rc<Instance>, r: Result<Value, ApiError>, err: &gtk::Label) {
    match r {
        Ok(v) if v.get("token").and_then(|t| t.as_str()).is_some() => finish(win, inst, &v),
        Ok(v) if v.get("mfa").and_then(|m| m.as_bool()) == Some(true) => win.push(&mfa_page(win, inst.clone(), v)),
        Ok(v) if v.get("pending_approval").is_some() || v.get("status").and_then(|s| s.as_str()) == Some("pending") => {
            show_error(err, t("Your account waits for the server's admins to approve it. Try signing in later."));
        }
        Ok(_) => show_error(err, t("The server sent something FluxCtrl doesn't understand.")),
        Err(e) if e.code() == "IP_AUTHORIZATION_REQUIRED" => {
            let ticket = e.body().and_then(|b| b.get("ticket")).and_then(|t| t.as_str()).unwrap_or_default().to_string();
            win.push(&ip_page(win, inst.clone(), ticket));
        }
        Err(e) => {
            let text = match e.field_code().as_deref() {
                Some("INVALID_EMAIL_OR_PASSWORD") => t("Wrong email or password.").to_string(),
                Some("INVALID_LOGIN_OR_PASSWORD") => t("Wrong username or password.").to_string(),
                _ => e.text(),
            };
            show_error(err, &text);
        }
    }
}

/// Keeps the token in the keyring and starts the session.
fn finish(win: &Window, inst: &Rc<Instance>, v: &Value) {
    let token = v["token"].as_str().unwrap_or_default().to_string();
    let user: crate::api::types::User = serde_json::from_value(v["user"].clone()).unwrap_or_default();
    let acc = Account {
        instance: (**inst).clone(),
        user_id: v["user_id"].as_str().map(str::to_string).unwrap_or(user.id.clone()),
        username: user.username.clone(),
        display: user.display(),
        device_proof: v["device_proof"].as_str().unwrap_or_default().to_string(),
    };
    let w = win.clone();
    rt::spawn_local(async move {
        let (a2, tok) = (acc.clone(), token.clone());
        let stored = rt::thread(move || account::store_token(&a2, &tok)).await;
        if !stored {
            w.toast(t("The keyring isn't available, so FluxCtrl can't keep you signed in."));
            return;
        }
        account::save(&acc);
        crate::session::start(acc, token, false);
        crate::background_changed();
        w.show_main();
    });
}

fn mfa_page(win: &Window, inst: Rc<Instance>, v: Value) -> adw::NavigationPage {
    let col = column();
    let ticket = v["ticket"].as_str().unwrap_or_default().to_string();
    let totp = v["totp"].as_bool().unwrap_or(false);
    let backup = v["backup_codes"].as_bool().unwrap_or(false);
    let body = if totp { t("Type the 6-digit code from your authenticator app.") } else if backup { t("Type one of your backup codes.") } else { t("This account signs in with a passkey, which FluxCtrl can't use on Linux phones. Add an authenticator app to your account on the website to sign in here.") };
    col.append(&hero(t("Two-step check"), body));
    let g = group(None, if backup && totp { Some(t("No phone with the app at hand? A backup code works here too.")) } else { None });
    let code = adw::EntryRow::builder().title(t("Code")).build();
    crate::ui::hint::fits(&code);
    code.set_input_purpose(gtk::InputPurpose::FreeForm);
    g.add(&code);
    col.append(&g);
    let err = error_label();
    col.append(&err);
    let (go, spin) = busy_button(t("Verify"));
    go.set_sensitive(totp || backup);
    col.append(&go);
    let (w, c2, g2, s2, e2) = (win.clone(), code.clone(), go.clone(), spin.clone(), err.clone());
    let submit = Rc::new(move || {
        let c = c2.text().replace([' ', '-'], "");
        if c.is_empty() {
            return;
        }
        set_busy(&g2, &s2, true);
        let (w, go, spin, err, inst, ticket) = (w.clone(), g2.clone(), s2.clone(), e2.clone(), inst.clone(), ticket.clone());
        rt::spawn_local(async move {
            let api = Api::new((*inst).clone(), None);
            let r = rt::run(async move { api.post("/auth/login/mfa/totp", &json!({"code": c, "ticket": ticket})).await }).await;
            set_busy(&go, &spin, false);
            match r {
                Err(e) if e.field_code().as_deref() == Some("INVALID_CODE") => show_error(&err, t("That code isn't right. Try the current one.")),
                Err(e) if e.field_code().as_deref() == Some("SESSION_TIMEOUT") => show_error(&err, t("This took too long. Go back and sign in again.")),
                r => handle_auth(&w, &inst, r, &err),
            }
        });
    });
    let s3 = submit.clone();
    code.connect_entry_activated(move |_| s3());
    go.connect_clicked(move |_| submit());
    shell(t("Two-step check"), "mfa", true, &col)
}

/// A sign-in from a new place waits until you approve it from the email.
fn ip_page(win: &Window, inst: Rc<Instance>, ticket: String) -> adw::NavigationPage {
    let col = column();
    col.append(&hero(t("Check your email"), t("Fluxer sent you an email to confirm this sign-in from a new place. Open the link in it; FluxCtrl continues by itself.")));
    let status = label(t("Waiting for your approval…"), &["dim-label"]);
    col.append(&status);
    let w = win.clone();
    let (i2, t2) = (inst.clone(), ticket.clone());
    col.append(&wide_button("mail-send-symbolic", t("Send the email again"), false, move || {
        let (api, tk, w) = (Api::new((*i2).clone(), None), t2.clone(), w.clone());
        rt::spawn_local(async move {
            let r = rt::run(async move { api.post("/auth/ip-authorization/resend", &json!({"ticket": tk})).await }).await;
            w.toast(&match r {
                Ok(_) => t("Sent again.").to_string(),
                Err(e) => e.text(),
            });
        });
    }));
    let page = shell(t("Check your email"), "ip", true, &col);
    let (w, weak) = (win.clone(), page.downgrade());
    glib::timeout_add_seconds_local(3, move || {
        let Some(p) = weak.upgrade() else { return glib::ControlFlow::Break };
        if !p.is_mapped() && p.parent().is_none() {
            return glib::ControlFlow::Break;
        }
        let (api, tk, w, inst, status) = (Api::new((*inst).clone(), None), ticket.clone(), w.clone(), inst.clone(), status.clone());
        rt::spawn_local(async move {
            let r = rt::run(async move { api.get_value(&format!("/auth/ip-authorization/poll?ticket={}", api::enc(&tk))).await }).await;
            match r {
                Ok(v) if v["completed"].as_bool() == Some(true) && v["token"].as_str().is_some() => finish(&w, &inst, &v),
                Ok(_) => {}
                Err(e) => status.set_label(&e.text()),
            }
        });
        glib::ControlFlow::Continue
    });
    page
}

fn forgot(win: &Window, inst: Rc<Instance>, email: String) {
    let w = win.clone();
    let body = if email.contains('@') { f("FluxCtrl asks {host} to email a link to {email} to choose a new password.", &[("host", &crate::ui::util::host(&inst.origin)), ("email", &email)]) } else { t("Type your email address in the Email field first.").to_string() };
    if !email.contains('@') {
        win.toast(&body);
        return;
    }
    confirm(win.widget(), t("Reset your password?"), &body, t("Send"), false, move || {
        let (api, e, w) = (Api::new((*inst).clone(), None), email.clone(), w.clone());
        rt::spawn_local(async move {
            let r = rt::run(async move { api.post("/auth/forgot", &json!({"email": e})).await }).await;
            w.toast(&match r {
                Ok(_) => t("If the address has an account, the email is on its way.").to_string(),
                Err(e) => e.text(),
            });
        });
    });
}

fn register_page(win: &Window, inst: Rc<Instance>) -> adw::NavigationPage {
    let col = column();
    let username_mode = inst.account_identity == "username";
    col.append(&hero(t("Create an account"), &f("On {host}. You can change your names later.", &[("host", &crate::ui::util::host(&inst.origin))])));
    let g = group(None, None);
    let email = adw::EntryRow::builder().title(t("Email")).build();
    crate::ui::hint::fits(&email);
    email.set_input_purpose(gtk::InputPurpose::Email);
    let user = adw::EntryRow::builder().title(t("Username")).build();
    crate::ui::hint::fits(&user);
    let name = adw::EntryRow::builder().title(t("Display name")).build();
    crate::ui::hint::fits(&name);
    let pass = adw::PasswordEntryRow::builder().title(t("Password")).build();
    crate::ui::hint::fits(&pass);
    let dob = adw::EntryRow::builder().title(t("Date of birth (YYYY-MM-DD)")).build();
    crate::ui::hint::fits(&dob);
    if !username_mode {
        g.add(&email);
    }
    g.add(&user);
    g.add(&name);
    g.add(&pass);
    g.add(&dob);
    col.append(&g);
    pass.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label(t("Password (8 or more characters)"))]);
    col.append(&label(t("At least 8 characters"), &["dim-label", "caption"]));
    let consent = gtk::CheckButton::builder().child(&gtk::Label::builder().label(t("I accept the server's terms of service and privacy policy")).wrap(true).xalign(0.0).build()).margin_top(8).build();
    col.append(&consent);
    let err = error_label();
    col.append(&err);
    let (go, spin) = busy_button(t("Create account"));
    col.append(&go);
    let w = win.clone();
    let (g2, s2) = (go.clone(), spin.clone());
    go.connect_clicked(move |_| {
        let mut body = json!({
            "username": user.text().trim(),
            "global_name": name.text().trim(),
            "password": pass.text().to_string(),
            "date_of_birth": dob.text().trim(),
            "consent": consent.is_active(),
        });
        if !username_mode {
            body["email"] = json!(email.text().trim());
        }
        if let Some(o) = body.as_object_mut() {
            o.retain(|_, v| v.as_str() != Some(""));
        }
        set_busy(&g2, &s2, true);
        show_error(&err, "");
        let (w, go, spin, err, inst) = (w.clone(), g2.clone(), s2.clone(), err.clone(), inst.clone());
        rt::spawn_local(async move {
            let api = Api::new((*inst).clone(), None);
            let r = rt::run(async move { api.post("/auth/register", &body).await }).await;
            set_busy(&go, &spin, false);
            handle_auth(&w, &inst, r, &err);
        });
    });
    shell(t("Create an account"), "register", true, &col)
}
