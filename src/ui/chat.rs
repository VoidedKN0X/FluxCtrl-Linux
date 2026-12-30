// SPDX-License-Identifier: GPL-3.0-only
//! A channel: its messages (older ones load as you scroll up), who's typing, and the composer with
//! replies, edits, files, emoji and autocomplete for @people, #channels and :emoji:. Every message
//! has its menu on a long press (reply, react, edit, delete, pin, copy, thread, mark unread).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{Value, json};

use crate::api::types::{Channel, Emoji, Message, kind, mtype};
use crate::events::{self, Event, Kind};
use crate::i18n::{f, plural, t};
use crate::session;
use crate::store::{self, perm};
use crate::ui::draft::{self, Attach, Draft};
use crate::ui::unsent::{self, State, Unsent};
use crate::ui::message::{self, Host};
use crate::ui::widgets::*;
use crate::ui::window::Window;

const PAGE: usize = 50;

pub struct Chat {
    win: Window,
    pub channel_id: String,
    guild_id: Option<String>,
    list: gtk::Box,
    scroll: gtk::ScrolledWindow,
    msgs: RefCell<Vec<Message>>,
    /// The rows of messages the server hasn't confirmed ([unsent]), at the end.
    waiting: RefCell<Vec<gtk::Widget>>,
    rows: RefCell<HashMap<String, gtk::Widget>>,
    loading: Cell<bool>,
    /// Counts the times other messages were put on the page: an answer asked for before that is dropped.
    turn: Cell<u32>,
    at_start: Cell<bool>,
    /// Newer messages exist beyond what's shown (after jumping to an old one).
    gap_after: Cell<bool>,
    first_unread: RefCell<Option<String>>,
    typing_label: gtk::Label,
    composer: RefCell<Option<Rc<Composer>>>,
    jump: gtk::Button,
    /// Keep the view at the newest message while the list grows (pictures arriving, new messages).
    stick: Cell<bool>,
}

impl Attach {
    /// The name it's sent under: a spoiler starts with SPOILER_.
    fn sent_name(&self) -> String {
        if self.spoiler && !self.name.starts_with("SPOILER_") { format!("SPOILER_{}", self.name) } else { self.name.clone() }
    }
}

struct Composer {
    view: gtk::TextView,
    send: gtk::Button,
    reply: RefCell<Option<Message>>,
    reply_ping: Cell<bool>,
    editing: RefCell<Option<Message>>,
    files: RefCell<Vec<Attach>>,
    /// The new message, while a sent one is being edited.
    aside: RefCell<Draft>,
    /// The account this page belongs to.
    account: String,
    closed: Cell<bool>,
    bar: gtk::Box,
    bar_label: gtk::Label,
    ping: gtk::ToggleButton,
    files_box: gtk::Box,
    suggest: gtk::Box,
    last_typing: Cell<i64>,
}

/// What a message of ours is called until the server has it.
fn new_nonce() -> String {
    format!("{}", (crate::data::now() as u64) << 22 | (rand::random::<u32>() as u64 & 0x3FFFFF))
}

/// The pages of [channel] that are open.
fn open_on(channel: &str) -> Vec<Rc<Chat>> {
    let open = |c: &Rc<Chat>| c.channel_id == channel && !c.composer.borrow().as_ref().is_some_and(|c| c.closed.get());
    OPEN.with(|o| o.borrow().iter().filter_map(|w| w.upgrade()).filter(open).collect())
}

fn text_of(b: &gtk::TextBuffer) -> String {
    b.text(&b.start_iter(), &b.end_iter(), false).to_string()
}

impl Composer {
    /// The new message as it is now.
    fn draft(&self, b: &gtk::TextBuffer) -> Draft {
        Draft { text: text_of(b), reply: self.reply.borrow().clone(), quiet_reply: !self.reply_ping.get(), files: self.files.borrow().clone() }
    }
}

#[derive(Clone)]
struct ChatHost(Rc<Chat>);

thread_local! {
    static OPEN: RefCell<Vec<std::rc::Weak<Chat>>> = const { RefCell::new(vec![]) };
    /// Age-restricted channels you chose to enter, until FluxCtrl stops.
    static NSFW_OK: RefCell<std::collections::HashSet<String>> = RefCell::new(std::collections::HashSet::new());
    /// Channel → when you may write there again (slow mode; Unix milliseconds).
    static COOLDOWN: RefCell<HashMap<String, i64>> = RefCell::new(HashMap::new());
}

impl Host for ChatHost {
    fn guild(&self) -> Option<String> {
        self.0.guild_id.clone()
    }
    fn open_link(&self, uri: &str, _msg: &Message) {
        open_link(&self.0.win, self.0.guild_id.as_deref(), uri);
    }
    fn jump_to(&self, message_id: &str) {
        self.0.clone().jump_to(message_id);
    }
    fn react(&self, msg: &Message, emoji: &Emoji, add: bool) {
        react(&self.0.win, &msg.channel_id, &msg.id, emoji, add);
    }
    fn menu(&self, anchor: &gtk::Widget, msg: &Message) {
        match unsent::state(&session::me(), &self.0.channel_id, &msg.id) {
            Some(State::Sending) => {}
            Some(s) => self.0.unsent_menu(anchor, &msg.id, s),
            None => self.0.clone().message_menu(anchor, msg),
        }
    }
    fn pick_reaction(&self, anchor: &gtk::Widget, msg: &Message) {
        let (w, m) = (self.0.win.clone(), msg.clone());
        crate::ui::emoji::pick(&self.0.win, anchor, self.0.guild_id.as_deref(), move |e| react(&w, &m.channel_id, &m.id, &e, true));
    }
    fn open_image(&self, msg: &Message, url: String, name: String) {
        // With the message's other pictures and videos to swipe to.
        let items: Vec<crate::ui::viewer::Item> = msg
            .attachments
            .iter()
            .filter(|a| (a.is_image() || a.is_video()) && !a.expired)
            .filter_map(|a| Some(crate::ui::viewer::Item { url: a.proxy_url.clone().or(a.url.clone())?, web: a.url.clone(), name: a.filename.clone(), video: a.is_video(), gif: false }))
            .collect();
        match items.iter().position(|i| i.url == url) {
            Some(at) => crate::ui::viewer::open_items(&self.0.win, items, at),
            None => crate::ui::viewer::open(&self.0.win, &url, &name),
        }
    }
    fn open_gif(&self, url: String) {
        crate::ui::viewer::open_items(&self.0.win, vec![crate::ui::viewer::Item { url, web: None, name: "animation.mp4".into(), video: true, gif: true }], 0);
    }
    fn open_thread(&self, thread_id: &str) {
        open(&self.0.win, thread_id, false);
    }
    fn open_profile(&self, user_id: &str) {
        crate::ui::profile::show(&self.0.win, user_id, self.0.guild_id.as_deref());
    }
    fn width(&self) -> i32 {
        let w = self.0.win.widget().width();
        let w = if w > 0 { w } else { 360 };
        (w.min(760) - 76).max(160)
    }
}

/// An invite link to this instance ("https://fluxer.gg/abc").
fn invite_in(uri: &str) -> Option<String> {
    let base = session::api()?.instance.invite.clone();
    let rest = uri.strip_prefix(&format!("{base}/"))?;
    (!rest.is_empty() && !rest.contains('/')).then(|| rest.to_string())
}

/// Opens a link of a text with markdown: someone's profile, a channel, an invite or a web page.
pub fn open_link(win: &Window, guild: Option<&str>, uri: &str) {
    if let Some(id) = uri.strip_prefix("user:") {
        crate::ui::profile::show(win, id, guild);
    } else if let Some(id) = uri.strip_prefix("channel:") {
        open(win, id, false);
    } else if uri.starts_with("role:") {
    } else if let Some(code) = invite_in(uri) {
        crate::ui::guilds::invite(win, &code);
    } else if uri.starts_with("https://") || uri.starts_with("http://") {
        open_uri(win.widget(), uri);
    }
}

pub fn react(win: &Window, channel_id: &str, message_id: &str, e: &Emoji, add: bool) {
    let path = format!("/channels/{channel_id}/messages/{message_id}/reactions/{}/@me", crate::api::enc(&e.route()));
    if add && e.id.is_none() {
        crate::data::settings::used_emoji(&e.name);
    }
    let w = win.clone();
    crate::rt::spawn_local(async move {
        let r = session::call(move |a| async move { if add { a.put(&path, None).await } else { a.delete(&path).await } }).await;
        if let Err(e) = r {
            w.toast(&e.text());
        }
    });
}

/// Opens a channel (or thread) on a page of its own; [reply]: with the keyboard ready.
pub fn open(win: &Window, channel_id: &str, reply: bool) {
    let known = store::with(|s| s.channel(channel_id).cloned());
    let Some(ch) = known else {
        // A thread or channel FluxCtrl hasn't seen: ask the API.
        let (w, id) = (win.clone(), channel_id.to_string());
        crate::rt::spawn_local(async move {
            let path = format!("/channels/{id}");
            match session::call(move |a| async move { a.get::<Channel>(&path).await }).await {
                Ok(c) => {
                    store::with_mut(|s| {
                        s.channels.insert(c.id.clone(), c.clone());
                        if let Some(g) = c.guild_id.as_ref().and_then(|g| s.guilds.get_mut(g)) {
                            if !g.channels.contains(&c.id) {
                                g.channels.push(c.id.clone());
                            }
                        }
                    });
                    open(&w, &id, reply);
                }
                Err(e) => w.toast(&e.text()),
            }
        });
        return;
    };
    if ch.nsfw && !NSFW_OK.with(|n| n.borrow().contains(channel_id)) {
        let (w, id) = (win.clone(), channel_id.to_string());
        confirm(win.widget(), t("Age-restricted channel"), t("This channel may contain content for adults (18+). Continue only if you're old enough to see it."), t("Continue"), false, move || {
            NSFW_OK.with(|n| n.borrow_mut().insert(id.clone()));
            open(&w, &id, reply);
        });
        return;
    }
    if matches!(ch.kind, kind::FORUM | kind::MEDIA | kind::LINK) {
        crate::ui::guilds::open_channel(win, &ch);
        return;
    }
    let tag = format!("chat:{channel_id}");
    if let Some(p) = win.open_page(&tag) {
        if win.nav().visible_page().as_ref() != Some(&p) {
            win.nav().pop_to_page(&p);
        }
        if reply {
            write(&p);
        }
        return;
    }
    let page = page(win, ch, reply);
    win.push(&page);
}

/// The cursor goes to where you write (the chat was open already).
fn write(page: &adw::NavigationPage) {
    fn field(w: &gtk::Widget) -> Option<gtk::TextView> {
        w.downcast_ref::<gtk::TextView>().filter(|v| v.is_editable()).cloned().or_else(|| {
            let mut c = w.first_child();
            while let Some(ch) = c {
                if let Some(v) = field(&ch) {
                    return Some(v);
                }
                c = ch.next_sibling();
            }
            None
        })
    }
    let page = page.clone();
    glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
        if let Some(v) = field(page.upcast_ref()) {
            v.grab_focus();
        }
    });
}

fn page(win: &Window, ch: Channel, reply: bool) -> adw::NavigationPage {
    let title = store::with(|s| s.channel_title(&ch));
    let shown_title = if ch.guild_id.is_some() && !ch.is_thread() { format!("#{title}") } else { title.clone() };
    let bar = BackBar::new(&shown_title, None, None);
    let list = vbox(0);
    list.add_css_class("msg-list");
    let typing_label = gtk::Label::builder().xalign(0.0).css_classes(["typing"]).ellipsize(gtk::pango::EllipsizeMode::End).build();
    let clamp = adw::Clamp::builder().maximum_size(760).child(&list).build();
    let scroll = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&clamp).build();
    let jump = gtk::Button::builder().icon_name("go-down-symbolic").css_classes(["jump-button", "circular"]).halign(gtk::Align::End).valign(gtk::Align::End).margin_end(16).margin_bottom(12).visible(false).tooltip_text(t("Jump to the latest")).build();
    let chat = Rc::new(Chat {
        win: win.clone(),
        channel_id: ch.id.clone(),
        guild_id: ch.guild_id.clone(),
        list,
        scroll: scroll.clone(),
        msgs: RefCell::new(vec![]),
        waiting: RefCell::new(vec![]),
        rows: RefCell::new(HashMap::new()),
        loading: Cell::new(false),
        turn: Cell::new(0),
        at_start: Cell::new(false),
        gap_after: Cell::new(false),
        first_unread: RefCell::new(None),
        typing_label: typing_label.clone(),
        composer: RefCell::new(None),
        jump: jump.clone(),
        stick: Cell::new(true),
    });
    OPEN.with(|o| o.borrow_mut().push(Rc::downgrade(&chat)));
    // Header actions.
    let more = gtk::Button::builder().icon_name("view-more-symbolic").css_classes(["square-button", "small"]).tooltip_text(t("More")).valign(gtk::Align::Center).build();
    let c2 = chat.clone();
    more.connect_clicked(move |b| c2.clone().channel_menu(b.upcast_ref()));
    bar.hb.pack_end(&more);
    let callable = matches!(ch.kind, kind::DM | kind::GROUP_DM | kind::VOICE);
    if callable && session::api().is_some_and(|a| a.instance.voice) {
        let call = gtk::Button::builder().icon_name("call-start-symbolic").css_classes(["square-button", "small"]).tooltip_text(if ch.kind == kind::VOICE { t("Join voice") } else { t("Call") }).valign(gtk::Align::Center).build();
        let (w, id) = (win.clone(), ch.id.clone());
        call.connect_clicked(move |_| crate::ui::call::join(&w, &id));
        bar.hb.pack_end(&call);
    }
    if ch.guild_id.is_some() && !ch.is_thread() && matches!(ch.kind, kind::TEXT | kind::ANNOUNCEMENT) {
        let th = gtk::Button::builder().icon_name("fluxctrl-thread-symbolic").css_classes(["square-button", "small"]).tooltip_text(t("Threads")).valign(gtk::Align::Center).build();
        let (w, id) = (win.clone(), ch.id.clone());
        th.connect_clicked(move |_| w.push(&crate::ui::threads::list_page(&w, &id)));
        bar.hb.pack_end(&th);
    }
    chat.update_subtitle(&bar);
    // The message list with the jump button over it, then typing, then the composer.
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&scroll));
    overlay.add_overlay(&jump);
    let c2 = chat.clone();
    jump.connect_clicked(move |_| c2.clone().to_latest());
    // The list grew: stay at the bottom when that's where you were.
    let c2 = Rc::downgrade(&chat);
    let stay = move |a: &gtk::Adjustment| {
        if let Some(c) = c2.upgrade() {
            if c.stick.get() && !c.loading.get() {
                // After this layout: a value set in the middle of it isn't drawn until the next one.
                let a = a.clone();
                glib::idle_add_local_once(move || a.set_value(a.upper() - a.page_size()));
            }
        }
    };
    scroll.vadjustment().connect_upper_notify(stay.clone());
    // Less room (the keyboard opened): the newest message stays in view too.
    scroll.vadjustment().connect_page_size_notify(stay);
    let body = vbox(0);
    // Who is in this conversation's call or voice channel.
    let in_call = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["in-call"]).visible(false).build();
    chat.update_call(&in_call);
    body.append(&in_call);
    let (c2, l2) = (Rc::downgrade(&chat), in_call.clone());
    events::on(Kind::Voice, &in_call, move |_| {
        if let Some(c) = c2.upgrade() {
            c.update_call(&l2);
        }
    });
    body.append(&overlay);
    body.append(&typing_label);
    let can_send = store::with(|s| s.can_send(&ch.id));
    let archived = ch.thread_metadata.as_ref().is_some_and(|m| m.archived || m.locked);
    let mut writing = None;
    if can_send && !archived {
        let (comp, suggestions, field) = chat.clone().build_composer();
        body.append(&comp);
        writing = Some((suggestions, field));
    } else {
        let note = gtk::Label::builder().label(if archived { t("This thread is archived.") } else { t("You can't send messages here.") }).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).css_classes(["dim-label", "composer-note"]).build();
        body.append(&note);
    }
    // Older messages when scrolled to the top; read marks at the bottom.
    let c2 = chat.clone();
    scroll.vadjustment().connect_value_changed(move |a| {
        if a.value() < 400.0 && !c2.loading.get() && !c2.at_start.get() && !c2.msgs.borrow().is_empty() {
            c2.clone().load_older();
        }
        let bottom = a.upper() - a.page_size() - a.value() < 80.0;
        c2.stick.set(bottom && !c2.gap_after.get());
        c2.jump.set_visible(!bottom || c2.gap_after.get());
        if bottom && !c2.gap_after.get() {
            c2.mark_read();
        }
    });
    // Events.
    let c2 = Rc::downgrade(&chat);
    events::on(Kind::Messages, &chat.list, move |e| {
        if let (Some(c), Event::Messages(d)) = (c2.upgrade(), e) {
            if d.1 == c.channel_id {
                c.on_event(&d.0, &d.2);
            }
        }
    });
    let (c2, b2) = (Rc::downgrade(&chat), bar.clone());
    events::on(Kind::Typing, &chat.list, move |_| {
        if let Some(c) = c2.upgrade() {
            c.update_typing();
            c.update_subtitle(&b2);
        }
    });
    let (c2, b2) = (Rc::downgrade(&chat), bar.clone());
    events::on(Kind::Presence, &chat.list, move |_| {
        if let Some(c) = c2.upgrade() {
            c.update_subtitle(&b2);
        }
    });
    let (c2, b2) = (Rc::downgrade(&chat), bar.clone());
    events::on(Kind::Channels, &chat.list, move |_| {
        if let Some(c) = c2.upgrade() {
            if let Some(ch) = store::with(|s| s.channel(&c.channel_id).cloned()) {
                let t = store::with(|s| s.channel_title(&ch));
                b2.set_title(&if ch.guild_id.is_some() && !ch.is_thread() { format!("#{t}") } else { t });
                c.update_subtitle(&b2);
            }
        }
    });
    // Reconnected: fetch what came meanwhile.
    let c2 = Rc::downgrade(&chat);
    events::on(Kind::Session, &chat.list, move |_| {
        if let Some(c) = c2.upgrade() {
            if store::with(|s| s.ready) {
                c.catch_up();
            }
        }
    });
    // The same connection went on: only what couldn't be loaded.
    let c2 = Rc::downgrade(&chat);
    events::on(Kind::Connection, &chat.list, move |_| {
        if let Some(c) = c2.upgrade() {
            if c.msgs.borrow().is_empty() && !c.at_start.get() && store::with(|s| s.conn == Some(crate::api::gateway::State::Connected)) {
                c.catch_up();
            }
        }
    });
    // Typing dots expire.
    let c2 = Rc::downgrade(&chat);
    glib::timeout_add_seconds_local(3, move || match c2.upgrade() {
        Some(c) => {
            c.update_typing();
            glib::ControlFlow::Continue
        }
        None => glib::ControlFlow::Break,
    });
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(&body));
    let page = adw::NavigationPage::builder().title(&title).tag(format!("chat:{}", ch.id)).build();
    match writing {
        Some((suggestions, field)) => page.set_child(Some(&keep_field(&tv, suggestions.upcast_ref(), &field, overlay.upcast_ref()))),
        None => page.set_child(Some(&tv)),
    }
    let c2 = chat.clone();
    page.connect_shown(move |_| {
        if let Some(s) = session::current() {
            s.set_viewing(Some(&c2.channel_id));
        }
    });
    let c2 = chat.clone();
    page.connect_hidden(move |_| {
        if let Some(s) = session::current() {
            if s.viewing().as_deref() == Some(c2.channel_id.as_str()) {
                s.set_viewing(None);
            }
        }
    });
    *chat.first_unread.borrow_mut() = store::with(|s| if s.unread(&ch.id) { s.read.get(&ch.id).and_then(|r| r.last_message_id.clone()) } else { None });
    chat.clone().load_initial();
    if reply {
        let c2 = chat.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
            if let Some(c) = c2.composer.borrow().as_ref() {
                c.view.grab_focus();
            }
        });
    }
    page
}

impl Chat {
    fn host(self: &Rc<Self>) -> Rc<dyn Host> {
        Rc::new(ChatHost(self.clone()))
    }

    fn update_subtitle(&self, bar: &BackBar) {
        let (sub, typing, topic_in) = store::with(|s| {
            let typing = s.typing_in(&self.channel_id);
            let c = s.channel(&self.channel_id);
            let sub = match c {
                Some(c) if c.kind == kind::DM => {
                    let uid = c.recipients.first().map(|u| u.id.clone()).unwrap_or_default();
                    status_text(&s.status_of(&uid))
                }
                Some(c) if c.kind == kind::GROUP_DM => plural(c.recipients.len() as i64 + 1, "{n} member", "{n} members", &[]),
                Some(c) if c.is_thread() => c.parent_id.as_deref().and_then(|p| s.channel(p)).map(|p| format!("#{}", p.name.clone().unwrap_or_default())).unwrap_or_default(),
                Some(c) => c.topic.clone().unwrap_or_else(|| c.guild_id.as_deref().map(|g| s.guild_name(g)).unwrap_or_default()),
                None => String::new(),
            };
            // (A topic is written with formatting: shown as plain text on one line.)
            let topic = c.filter(|c| c.topic.is_some() && !c.is_thread() && c.kind != kind::DM && c.kind != kind::GROUP_DM);
            (sub, !typing.is_empty(), topic.map(|c| c.guild_id.clone()))
        });
        let sub = match topic_in {
            Some(guild) => crate::ui::markdown::plain(&sub, guild.as_deref()).split_whitespace().collect::<Vec<_>>().join(" "),
            None => sub,
        };
        bar.set_subtitle(if typing { t("typing…") } else { &sub });
    }

    fn update_call(&self, l: &gtk::Label) {
        let names: Vec<String> = store::with(|s| {
            let mut ids: Vec<&str> = vec![];
            for v in s.voice.get(&self.channel_id).into_iter().flatten() {
                if let Some(u) = v.user_id.as_deref().filter(|u| !ids.contains(u)) {
                    ids.push(u);
                }
            }
            ids.iter().map(|u| s.name(u, self.guild_id.as_deref())).collect()
        });
        l.set_visible(!names.is_empty());
        l.set_label(&f("In the call: {names}", &[("names", &names.join(", "))]));
    }

    fn update_typing(&self) {
        let names: Vec<String> = store::with(|s| s.typing_in(&self.channel_id).iter().map(|u| s.name(u, self.guild_id.as_deref())).collect());
        let text = match names.len() {
            0 => String::new(),
            1 => f("{name} is typing…", &[("name", &names[0])]),
            2 => f("{a} and {b} are typing…", &[("a", &names[0]), ("b", &names[1])]),
            n => plural(n as i64, "{n} person is typing…", "{n} people are typing…", &[]),
        };
        self.typing_label.set_label(&text);
        self.typing_label.set_visible(!text.is_empty());
    }

    fn mark_read(&self) {
        let active = self.win.widget().is_active();
        if !active {
            return;
        }
        if let Some(s) = session::current() {
            if s.viewing().as_deref() == Some(self.channel_id.as_str()) {
                s.ack(&self.channel_id);
            }
        }
    }

    // ---------------------------------------------------------------- loading

    /// Adds messages that aren't there yet, in order.
    fn merge(&self, more: Vec<Message>) {
        // Our own among them: those that waited here did arrive.
        unsent::seen_in(&session::me(), &self.channel_id, &more);
        let mut msgs = self.msgs.borrow_mut();
        for m in more {
            if !msgs.iter().any(|x| x.id == m.id) {
                msgs.push(m);
            }
        }
        msgs.sort_by(|a, b| (a.id.len(), &a.id).cmp(&(b.id.len(), &b.id)));
    }

    fn next_turn(&self) -> u32 {
        self.turn.set(self.turn.get().wrapping_add(1));
        self.turn.get()
    }

    fn load_initial(self: Rc<Self>) {
        self.loading.set(true);
        let turn = self.next_turn();
        let spinner = adw::Spinner::builder().halign(gtk::Align::Center).margin_top(32).width_request(28).height_request(28).build();
        self.list.append(&spinner);
        let id = self.channel_id.clone();
        let me = self.clone();
        crate::rt::spawn_local(async move {
            let path = format!("/channels/{id}/messages?limit={PAGE}");
            let r = session::call(move |a| async move { a.get::<Vec<Message>>(&path).await }).await;
            if me.turn.get() != turn {
                return;
            }
            me.loading.set(false);
            match r {
                Ok(mut v) => {
                    v.reverse();
                    if v.len() < PAGE {
                        me.at_start.set(true);
                    }
                    // (With what came in while this was loading.)
                    me.merge(v);
                    me.clone().render_all();
                    me.clone().scroll_to_bottom();
                }
                Err(e) => {
                    clear(&me.list);
                    let me2 = Rc::downgrade(&me);
                    let again = Box::new(move || {
                        if let Some(c) = me2.upgrade() {
                            c.catch_up();
                        }
                    });
                    me.list.append(&message_view("dialog-error-symbolic", t("Couldn't load the messages"), Some(&e.text()), Some((t("Try again"), again))));
                }
            }
        });
    }

    fn catch_up(self: &Rc<Self>) {
        let after = self.msgs.borrow().last().map(|m| m.id.clone());
        let Some(mut after) = after else {
            // Nothing here yet, or it couldn't be loaded: again.
            if !self.loading.get() {
                clear(&self.list);
                self.clone().load_initial();
            }
            return;
        };
        if self.gap_after.get() {
            return;
        }
        let (id, me, turn) = (self.channel_id.clone(), self.clone(), self.turn.get());
        crate::rt::spawn_local(async move {
            for _ in 0..10 {
                let path = format!("/channels/{id}/messages?limit=100&after={after}");
                let Ok(mut v) = session::call(move |a| async move { a.get::<Vec<Message>>(&path).await }).await else { return };
                if me.turn.get() != turn {
                    return;
                }
                v.reverse();
                let Some(last) = v.last() else { return };
                after = last.id.clone();
                let more = v.len() == 100;
                let at_bottom = me.is_at_bottom();
                let before = me.msgs.borrow().len();
                me.merge(v);
                if me.msgs.borrow().len() != before {
                    me.clone().render_all();
                    if at_bottom {
                        me.clone().scroll_to_bottom();
                    }
                }
                if !more {
                    return;
                }
            }
            // Very many: the latest, as on opening the chat.
            me.gap_after.set(true);
            me.to_latest();
        });
    }

    fn load_older(self: Rc<Self>) {
        let before = self.msgs.borrow().first().map(|m| m.id.clone());
        let Some(before) = before else { return };
        self.loading.set(true);
        let (id, me, turn) = (self.channel_id.clone(), self.clone(), self.turn.get());
        crate::rt::spawn_local(async move {
            let path = format!("/channels/{id}/messages?limit={PAGE}&before={before}");
            let r = session::call(move |a| async move { a.get::<Vec<Message>>(&path).await }).await;
            if me.turn.get() != turn {
                return;
            }
            if let Ok(mut v) = r {
                if v.len() < PAGE {
                    me.at_start.set(true);
                }
                v.reverse();
                let adj = me.scroll.vadjustment();
                let from_bottom = adj.upper() - adj.value();
                {
                    let mut msgs = me.msgs.borrow_mut();
                    let mut all = v;
                    all.append(&mut msgs);
                    *msgs = all;
                }
                me.clone().render_all();
                // Keep what was on screen in place.
                let me2 = me.clone();
                glib::idle_add_local_once(move || {
                    let adj = me2.scroll.vadjustment();
                    adj.set_value((adj.upper() - from_bottom).max(0.0));
                    me2.loading.set(false);
                });
            } else {
                me.loading.set(false);
            }
        });
    }

    /// Shows the messages around one (a reply's original, a search result, a pin).
    pub fn jump_to(self: Rc<Self>, message_id: &str) {
        if let Some(w) = self.rows.borrow().get(message_id).cloned() {
            self.flash(&w);
            return;
        }
        let (id, me, mid, asked) = (self.channel_id.clone(), self.clone(), message_id.to_string(), self.turn.get());
        crate::rt::spawn_local(async move {
            let path = format!("/channels/{id}/messages?limit={PAGE}&around={mid}");
            let r = session::call(move |a| async move { a.get::<Vec<Message>>(&path).await }).await;
            if me.turn.get() != asked {
                return;
            }
            match r {
                Ok(mut v) => {
                    v.reverse();
                    me.next_turn();
                    me.loading.set(false);
                    me.at_start.set(false);
                    me.gap_after.set(true);
                    me.stick.set(false);
                    *me.msgs.borrow_mut() = v;
                    me.clone().render_all();
                    let me2 = me.clone();
                    glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || {
                        if let Some(w) = me2.rows.borrow().get(&mid).cloned() {
                            me2.flash(&w);
                        }
                    });
                }
                Err(e) => me.win.toast(&e.text()),
            }
        });
    }

    fn flash(&self, w: &gtk::Widget) {
        if let Some(p) = w.compute_point(&self.list, &gtk::graphene::Point::new(0.0, 0.0)) {
            let adj = self.scroll.vadjustment();
            adj.set_value((p.y() as f64 - adj.page_size() / 3.0).max(0.0));
        }
        w.add_css_class("jump-highlight");
        let w2 = w.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(1600), move || w2.remove_css_class("jump-highlight"));
    }

    fn to_latest(self: Rc<Self>) {
        if self.gap_after.get() {
            self.gap_after.set(false);
            self.at_start.set(false);
            clear(&self.list);
            self.msgs.borrow_mut().clear();
            self.load_initial();
        } else {
            self.scroll_to_bottom();
        }
    }

    fn is_at_bottom(&self) -> bool {
        let a = self.scroll.vadjustment();
        a.upper() - a.page_size() - a.value() < 80.0
    }

    fn scroll_to_bottom(self: Rc<Self>) {
        self.stick.set(true);
        // A few times: rows and pictures settle their height over the next frames.
        for ms in [30u64, 150, 400, 900] {
            let me = self.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || {
                let adj = me.scroll.vadjustment();
                adj.set_value(adj.upper());
                if ms == 400 {
                    me.mark_read();
                }
            });
        }
    }

    // ---------------------------------------------------------------- drawing

    fn grouped(prev: Option<&Message>, m: &Message) -> bool {
        let Some(p) = prev else { return false };
        p.author.id == m.author.id && !p.is_system() && !m.is_system() && m.kind != mtype::REPLY && (m.ms() - p.ms()) < 7 * 60 * 1000 && crate::ui::util::same_day(p.ms() / 1000, m.ms() / 1000) && p.webhook_id == m.webhook_id
    }

    /// Before [w] goes: the focus in it (a reaction that was tapped) goes to nobody. Else GTK looks for the next one from
    /// the top, and the chat jumps to an old message with a link.
    fn let_focus_go(&self, w: &gtk::Widget) {
        let win = self.win.widget();
        if gtk::prelude::GtkWindowExt::focus(win).is_some_and(|f| f.is_ancestor(w)) {
            gtk::prelude::GtkWindowExt::set_focus(win, gtk::Widget::NONE);
        }
    }

    fn render_all(self: Rc<Self>) {
        self.let_focus_go(self.list.upcast_ref());
        clear(&self.list);
        self.rows.borrow_mut().clear();
        let host = self.host();
        let msgs = self.msgs.borrow().clone();
        if self.at_start.get() {
            let start = vbox(6);
            start.add_css_class("chat-start");
            let title = store::with(|s| s.channel(&self.channel_id).map(|c| s.channel_title(c)).unwrap_or_default());
            start.append(&gtk::Label::builder().label(&title).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(3).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["title-2"]).build());
            start.append(&label(t("This is the beginning of the conversation."), &["dim-label"]));
            self.list.append(&start);
        }
        let first_unread = self.first_unread.borrow().clone();
        let mut prev: Option<&Message> = None;
        for m in &msgs {
            if prev.is_none_or(|p| !crate::ui::util::same_day(p.ms() / 1000, m.ms() / 1000)) {
                self.list.append(&message::day_separator(m.ms() / 1000));
            }
            let mut first = !Self::grouped(prev, m);
            if let (Some(fu), Some(p)) = (&first_unread, prev) {
                if p.id == *fu && m.author.id != session::me() {
                    self.list.append(&message::new_separator());
                    first = true;
                }
            }
            let w = message::row(&host, m, first, None);
            self.rows.borrow_mut().insert(m.id.clone(), w.clone());
            self.list.append(&w);
            prev = Some(m);
        }
        self.waiting.borrow_mut().clear();
        self.draw_waiting();
        if msgs.is_empty() && self.waiting.borrow().is_empty() && !self.at_start.get() {
            self.list.append(&message_view("fluxctrl-chat-symbolic", t("No messages yet"), Some(t("Say hello!")), None));
        }
    }

    /// What the server hasn't confirmed, under the newest messages.
    fn draw_waiting(self: &Rc<Self>) {
        for w in self.waiting.take() {
            self.let_focus_go(&w);
            self.list.remove(&w);
        }
        // (Not under old messages.)
        if self.gap_after.get() {
            return;
        }
        let host = self.host();
        for (m, s) in unsent::list(&session::me(), &self.channel_id) {
            let w = message::row(&host, &m, true, Some(&s));
            self.list.append(&w);
            self.waiting.borrow_mut().push(w);
        }
    }

    fn redraw_row(self: &Rc<Self>, id: &str) {
        let Some(old) = self.rows.borrow().get(id).cloned() else { return };
        let msgs = self.msgs.borrow().clone();
        let Some(i) = msgs.iter().position(|m| m.id == id) else { return };
        let prev = if i > 0 { msgs.get(i - 1) } else { None };
        let first = !Self::grouped(prev, &msgs[i]) || old.has_css_class("first");
        let w = message::row(&self.host(), &msgs[i], first, None);
        self.let_focus_go(&old);
        self.list.insert_child_after(&w, Some(&old));
        self.list.remove(&old);
        self.rows.borrow_mut().insert(id.to_string(), w);
    }

    fn on_event(self: &Rc<Self>, t: &str, d: &Value) {
        match t {
            "MESSAGE_CREATE" => {
                let Ok(m) = serde_json::from_value::<Message>(d.clone()) else { return };
                // Our own message coming back: the local copy goes.
                let had_pending = unsent::nonce_of(&m).is_some_and(|n| unsent::came(&session::me(), &self.channel_id, &n, &m.id));
                // (Looking at old messages, or there already.)
                if self.gap_after.get() || self.msgs.borrow().iter().any(|x| x.id == m.id) {
                    if had_pending {
                        self.clone().render_all();
                    }
                    return;
                }
                let at_bottom = self.is_at_bottom();
                let prev = self.msgs.borrow().last().cloned();
                self.msgs.borrow_mut().push(m.clone());
                if had_pending {
                    self.clone().render_all();
                } else {
                    if prev.as_ref().is_none_or(|p| !crate::ui::util::same_day(p.ms() / 1000, m.ms() / 1000)) {
                        self.list.append(&message::day_separator(m.ms() / 1000));
                    }
                    // The "No messages yet" placeholder goes.
                    if prev.is_none() {
                        self.clone().render_all();
                    } else {
                        let w = message::row(&self.host(), &m, !Self::grouped(prev.as_ref(), &m), None);
                        self.rows.borrow_mut().insert(m.id.clone(), w.clone());
                        self.list.append(&w);
                        if !self.waiting.borrow().is_empty() {
                            self.draw_waiting();
                        }
                    }
                }
                if at_bottom || m.author.id == session::me() {
                    self.clone().scroll_to_bottom();
                }
            }
            "MESSAGE_UPDATE" => {
                let id = d["id"].as_str().unwrap_or_default().to_string();
                let found = {
                    let mut msgs = self.msgs.borrow_mut();
                    match msgs.iter_mut().find(|m| m.id == id) {
                        Some(m) => {
                            // A partial update (an embed arriving) keeps the rest.
                            let mut v = serde_json::to_value(&*m).unwrap_or(Value::Null);
                            if let (Some(o), Some(n)) = (v.as_object_mut(), d.as_object()) {
                                for (k, x) in n {
                                    o.insert(k.clone(), x.clone());
                                }
                            }
                            if let Ok(nm) = serde_json::from_value::<Message>(v) {
                                *m = nm;
                            }
                            true
                        }
                        None => false,
                    }
                };
                if found {
                    self.redraw_row(&id);
                }
            }
            "MESSAGE_DELETE" => {
                let id = d["id"].as_str().unwrap_or_default();
                let before = self.msgs.borrow().len();
                self.msgs.borrow_mut().retain(|m| m.id != id);
                if self.msgs.borrow().len() != before {
                    self.clone().render_all();
                }
            }
            "MESSAGE_DELETE_BULK" => {
                let ids: Vec<String> = d["ids"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect();
                self.msgs.borrow_mut().retain(|m| !ids.contains(&m.id));
                self.clone().render_all();
            }
            "MESSAGE_REACTION_ADD" | "MESSAGE_REACTION_REMOVE" | "MESSAGE_REACTION_REMOVE_ALL" | "MESSAGE_REACTION_REMOVE_EMOJI" => {
                let id = d["message_id"].as_str().unwrap_or_default().to_string();
                let me = session::me();
                let e: Emoji = serde_json::from_value(d["emoji"].clone()).unwrap_or_default();
                let mine = d["user_id"].as_str() == Some(me.as_str());
                {
                    let mut msgs = self.msgs.borrow_mut();
                    let Some(m) = msgs.iter_mut().find(|m| m.id == id) else { return };
                    match t {
                        "MESSAGE_REACTION_ADD" => match m.reactions.iter_mut().find(|r| r.emoji.same(&e)) {
                            Some(r) => {
                                r.count += 1;
                                r.me |= mine;
                            }
                            None => m.reactions.push(crate::api::types::Reaction { emoji: e, count: 1, me: mine }),
                        },
                        "MESSAGE_REACTION_REMOVE" => {
                            if let Some(r) = m.reactions.iter_mut().find(|r| r.emoji.same(&e)) {
                                r.count -= 1;
                                if mine {
                                    r.me = false;
                                }
                            }
                            m.reactions.retain(|r| r.count > 0);
                        }
                        "MESSAGE_REACTION_REMOVE_EMOJI" => m.reactions.retain(|r| !r.emoji.same(&e)),
                        _ => m.reactions.clear(),
                    }
                }
                self.redraw_row(&id);
            }
            "MESSAGE_POLL_VOTE_ADD" | "MESSAGE_POLL_VOTE_REMOVE" => {
                let id = d["message_id"].as_str().unwrap_or_default().to_string();
                let (me, mine) = (session::me(), d["user_id"].as_str().map(str::to_string));
                let answer = d["answer_id"].as_i64().unwrap_or(0);
                let add = t == "MESSAGE_POLL_VOTE_ADD";
                {
                    let mut msgs = self.msgs.borrow_mut();
                    let Some(m) = msgs.iter_mut().find(|m| m.id == id) else { return };
                    if let Some(p) = m.poll.as_mut() {
                        let results = p.as_object_mut().map(|o| o.entry("results").or_insert(json!({"answer_counts": [], "total_votes": 0})));
                        if let Some(r) = results {
                            let mut counts: Vec<Value> = r["answer_counts"].as_array().cloned().unwrap_or_default();
                            match counts.iter_mut().find(|c| c["id"].as_i64() == Some(answer)) {
                                Some(c) => {
                                    let n = c["count"].as_i64().unwrap_or(0) + if add { 1 } else { -1 };
                                    c["count"] = json!(n.max(0));
                                    if mine.as_deref() == Some(me.as_str()) {
                                        c["me_voted"] = json!(add);
                                    }
                                }
                                None if add => counts.push(json!({"id": answer, "count": 1, "me_voted": mine.as_deref() == Some(me.as_str())})),
                                None => {}
                            }
                            let total: i64 = counts.iter().map(|c| c["count"].as_i64().unwrap_or(0)).sum();
                            r["answer_counts"] = json!(counts);
                            r["total_votes"] = json!(total);
                        }
                    }
                }
                self.redraw_row(&id);
            }
            "MESSAGE_ACK" => {}
            _ => {}
        }
    }

    // ---------------------------------------------------------------- menus

    fn channel_menu(self: Rc<Self>, anchor: &gtk::Widget) {
        let c = store::with(|s| s.channel(&self.channel_id).cloned());
        let Some(c) = c else { return };
        let muted = store::with(|s| s.channel_muted(&c.id));
        let mut items: Vec<(String, &'static str, bool, Box<dyn Fn()>)> = vec![];
        let (w, id) = (self.win.clone(), c.id.clone());
        items.push((t("Pinned messages").into(), "view-pin-symbolic", false, Box::new(move || w.push(&crate::ui::pins::page(&w, &id)))));
        let (w, id, g) = (self.win.clone(), c.id.clone(), c.guild_id.clone());
        items.push((t("Search").into(), "system-search-symbolic", false, Box::new(move || w.push(&crate::ui::search::page(&w, g.clone(), Some(id.clone()))))));
        let (w, c2) = (self.win.clone(), c.clone());
        items.push((t("Members").into(), "system-users-symbolic", false, Box::new(move || match &c2.guild_id {
            Some(g) => w.push(&crate::ui::members::guild_page(&w, g, Some(&c2.id))),
            None => w.push(&crate::ui::members::group_page(&w, &c2.id)),
        })));
        if c.kind == kind::DM {
            let (w, uid) = (self.win.clone(), c.recipients.first().map(|u| u.id.clone()).unwrap_or_default());
            items.push((t("Profile").into(), "avatar-default-symbolic", false, Box::new(move || crate::ui::profile::show(&w, &uid, None))));
        }
        let (w, c2) = (self.win.clone(), c.clone());
        items.push((t("Notification settings").into(), "preferences-system-notifications-symbolic", false, Box::new(move || crate::ui::notif::channel_sheet(&w, &c2))));
        let (w, id, g) = (self.win.clone(), c.id.clone(), c.guild_id.clone());
        items.push((if muted { t("Unmute") } else { t("Mute") }.into(), "notifications-disabled-symbolic", false, Box::new(move || crate::ui::notif::set_channel_mute(&w, g.as_deref(), &id, !muted))));
        if c.kind == kind::GROUP_DM {
            let (w, id) = (self.win.clone(), c.id.clone());
            items.push((t("Add people").into(), "contact-new-symbolic", false, Box::new(move || crate::ui::friends::add_to_group(&w, &id))));
        }
        crate::ui::chats::menu(anchor, items);
    }

    fn message_menu(self: Rc<Self>, anchor: &gtk::Widget, m: &Message) {
        let me = session::me();
        let own = m.author.id == me;
        let perms = store::with(|s| s.permissions(&self.channel_id));
        let private = self.guild_id.is_none();
        let editable = own && matches!(m.kind, mtype::DEFAULT | mtype::REPLY) && m.poll.is_none();
        let can_delete = own || perms & perm::MANAGE_MESSAGES != 0;
        let can_pin = private || perms & perm::PIN_MESSAGES != 0 || perms & perm::MANAGE_MESSAGES != 0;
        let can_react = private || perms & perm::ADD_REACTIONS != 0;
        let pop = gtk::Popover::builder().has_arrow(false).css_classes(["ctrl-menu"]).build();
        crate::ui::chats::note_menu(&pop);
        let col = vbox(0);
        // Quick reactions on top.
        if can_react {
            let quick = hbox(2);
            quick.add_css_class("quick-reactions");
            let mut emoji: Vec<String> = crate::data::settings::load().recent_emoji.into_iter().take(5).collect();
            for d in ["👍", "❤️", "😂", "😮", "😢", "🙏"] {
                if emoji.len() >= 6 {
                    break;
                }
                if !emoji.iter().any(|e| e == d) {
                    emoji.push(d.to_string());
                }
            }
            for e in emoji {
                let b = gtk::Button::builder().label(&e).css_classes(["flat", "quick-emoji"]).build();
                let (w, m2, p) = (self.win.clone(), m.clone(), pop.clone());
                b.connect_clicked(move |_| {
                    p.popdown();
                    react(&w, &m2.channel_id, &m2.id, &Emoji { name: e.clone(), ..Default::default() }, true);
                });
                quick.append(&b);
            }
            let more = gtk::Button::builder().icon_name("fluxctrl-smile-symbolic").css_classes(["flat", "quick-emoji"]).tooltip_text(t("More emoji")).build();
            let (me2, m2, p, a2) = (self.clone(), m.clone(), pop.clone(), anchor.clone());
            more.connect_clicked(move |_| {
                p.popdown();
                ChatHost(me2.clone()).pick_reaction(&a2, &m2);
            });
            quick.append(&more);
            col.append(&quick);
        }
        let mut items: Vec<(String, &'static str, bool, Box<dyn Fn()>)> = vec![];
        if store::with(|s| s.can_send(&self.channel_id)) && matches!(m.kind, mtype::DEFAULT | mtype::REPLY) {
            let (me2, m2) = (self.clone(), m.clone());
            items.push((t("Reply").into(), "fluxctrl-reply-symbolic", false, Box::new(move || me2.start_reply(&m2))));
        }
        if editable {
            let (me2, m2) = (self.clone(), m.clone());
            items.push((t("Edit").into(), "document-edit-symbolic", false, Box::new(move || me2.start_edit(&m2))));
        }
        if !m.content.is_empty() {
            let (w, text) = (self.win.clone(), m.content.clone());
            items.push((t("Copy text").into(), "edit-copy-symbolic", false, Box::new(move || {
                w.widget().clipboard().set_text(&text);
                w.toast(t("Copied"));
            })));
        }
        {
            let (w, m2, g) = (self.win.clone(), m.clone(), self.guild_id.clone());
            items.push((t("Copy link").into(), "fluxctrl-link-symbolic", false, Box::new(move || {
                let base = session::api().map(|a| a.instance.webapp.clone()).unwrap_or_default();
                let link = format!("{base}/channels/{}/{}/{}", g.clone().unwrap_or_else(|| "@me".into()), m2.channel_id, m2.id);
                w.widget().clipboard().set_text(&link);
                w.toast(t("Link copied"));
            })));
        }
        if can_pin && matches!(m.kind, mtype::DEFAULT | mtype::REPLY) {
            let (w, m2) = (self.win.clone(), m.clone());
            items.push((if m.pinned { t("Unpin") } else { t("Pin") }.into(), "view-pin-symbolic", false, Box::new(move || {
                let (w, m2) = (w.clone(), m2.clone());
                crate::rt::spawn_local(async move {
                    let path = format!("/channels/{}/pins/{}", m2.channel_id, m2.id);
                    let pinned = m2.pinned;
                    let r = session::call(move |a| async move { if pinned { a.delete(&path).await } else { a.put(&path, None).await } }).await;
                    w.toast(&match r {
                        Ok(_) => if pinned { t("Unpinned") } else { t("Pinned") }.to_string(),
                        Err(e) => e.text(),
                    });
                });
            })));
        }
        let thread_ok = self.guild_id.is_some() && m.thread.is_none() && store::with(|s| s.channel(&self.channel_id).is_some_and(|c| matches!(c.kind, kind::TEXT | kind::ANNOUNCEMENT)) && s.can(&self.channel_id, perm::CREATE_PUBLIC_THREADS));
        if thread_ok {
            let (w, m2) = (self.win.clone(), m.clone());
            items.push((t("Start a thread").into(), "fluxctrl-thread-symbolic", false, Box::new(move || crate::ui::threads::start_from(&w, &m2))));
        }
        if !own {
            let (me2, m2) = (self.clone(), m.clone());
            items.push((t("Mark unread").into(), "mail-unread-symbolic", false, Box::new(move || me2.mark_unread(&m2))));
        }
        {
            let (w, m2) = (self.win.clone(), m.clone());
            items.push((t("Save message").into(), "document-save-symbolic", false, Box::new(move || {
                let (w, m2) = (w.clone(), m2.clone());
                crate::rt::spawn_local(async move {
                    let body = json!({"channel_id": m2.channel_id, "message_id": m2.id});
                    let r = session::call(move |a| async move { a.post("/users/@me/saved-messages", &body).await }).await;
                    w.toast(&match r {
                        Ok(_) => t("Saved: find it in Inbox").to_string(),
                        Err(e) => e.text(),
                    });
                });
            })));
        }
        if can_delete {
            let (w, m2) = (self.win.clone(), m.clone());
            items.push((t("Delete").into(), "user-trash-symbolic", true, Box::new(move || {
                let (w2, m3) = (w.clone(), m2.clone());
                confirm(w.widget(), t("Delete this message?"), t("This can't be undone."), t("Delete"), true, move || {
                    let (w, m3) = (w2.clone(), m3.clone());
                    crate::rt::spawn_local(async move {
                        let path = format!("/channels/{}/messages/{}", m3.channel_id, m3.id);
                        if let Err(e) = session::call(move |a| async move { a.delete(&path).await }).await {
                            w.toast(&e.text());
                        }
                    });
                });
            })));
        }
        for (text, icon_name, danger, action) in items {
            let content = hbox(12);
            content.append(&gtk::Image::from_icon_name(icon_name));
            let name = gtk::Label::builder().label(&text).xalign(0.0).hexpand(true).build();
            crate::ui::widgets::menu_text(&name);
            content.append(&name);
            let b = gtk::Button::builder().child(&content).css_classes(["flat", "menu-entry"]).build();
            if danger {
                b.add_css_class("danger");
            }
            let p = pop.clone();
            b.connect_clicked(move |_| {
                p.popdown();
                action();
            });
            col.append(&b);
        }
        crate::ui::menus::fill(&pop, &col);
        pop.set_parent(anchor);
        pop.connect_closed(|p| {
            let p = p.clone();
            glib::idle_add_local_once(move || p.unparent());
        });
        pop.popup();
    }

    fn mark_unread(self: &Rc<Self>, m: &Message) {
        let prev = {
            let msgs = self.msgs.borrow();
            msgs.iter().position(|x| x.id == m.id).and_then(|i| if i > 0 { msgs.get(i - 1).map(|p| p.id.clone()) } else { None })
        };
        let target = prev.unwrap_or_else(|| ((crate::api::sf(&m.id)) - 1).to_string());
        let cid = self.channel_id.clone();
        let before = store::with_mut(|s| {
            let r = s.read.entry(cid.clone()).or_insert_with(|| crate::api::types::ReadState { id: cid.clone(), ..Default::default() });
            r.last_message_id.replace(target.clone())
        });
        if let Some(s) = session::current() {
            s.set_viewing(None);
        }
        events::emit(&Event::Unread);
        let (w, stays) = (self.win.clone(), session::stays());
        crate::rt::spawn_local(async move {
            let body = json!({"read_states": [{"channel_id": &cid, "message_id": &target, "manual": true}]});
            if let Err(e) = session::call(move |a| async move { a.post("/read-states/ack", &body).await }).await {
                // Not taken: read again, as on the server (unless something was read meanwhile).
                store::with_mut(|s| {
                    if let Some(r) = s.read.get_mut(&cid).filter(|r| stays() && r.last_message_id.as_ref() == Some(&target)) {
                        r.last_message_id = before;
                    }
                });
                events::emit(&Event::Unread);
                w.toast(&e.text());
            }
        });
        self.win.pop();
    }

    // ---------------------------------------------------------------- composer

    /// The composer, what holds its suggestions, and its text field.
    fn build_composer(self: Rc<Self>) -> (gtk::Box, gtk::Box, gtk::ScrolledWindow) {
        let root = vbox(0);
        root.add_css_class("composer");
        // Suggestions (autocomplete) above everything.
        let suggest = vbox(0);
        suggest.add_css_class("suggestions");
        suggest.set_visible(false);
        let suggestions = vbox(0);
        suggestions.append(&suggest);
        root.append(&suggestions);
        // Reply / edit bar.
        let bar = hbox(8);
        bar.add_css_class("composer-bar");
        bar.set_visible(false);
        let bar_label = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
        bar.append(&bar_label);
        let ping = gtk::ToggleButton::builder().icon_name("fluxctrl-at-symbolic").active(true).css_classes(["flat", "circular"]).tooltip_text(t("Mention the author")).build();
        bar.append(&ping);
        let close = gtk::Button::builder().icon_name("window-close-symbolic").css_classes(["flat", "circular"]).tooltip_text(t("Cancel")).build();
        bar.append(&close);
        root.append(&bar);
        let files_box = hbox(6);
        files_box.add_css_class("composer-files");
        files_box.set_visible(false);
        root.append(&files_box);
        let row = hbox(6);
        row.add_css_class("composer-row");
        let attach = gtk::Button::builder().icon_name("list-add-symbolic").css_classes(["composer-button"]).tooltip_text(t("Attach files")).valign(gtk::Align::End).build();
        let can_attach = store::with(|s| self.guild_id.is_none() || s.can(&self.channel_id, perm::ATTACH_FILES));
        attach.set_visible(can_attach);
        row.append(&attach);
        let view = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).accepts_tab(false).css_classes(["composer-text"]).top_margin(12).bottom_margin(12).left_margin(12).right_margin(12).build();
        view.set_input_hints(gtk::InputHints::SPELLCHECK | gtk::InputHints::EMOJI | gtk::InputHints::WORD_COMPLETION);
        let sc = gtk::ScrolledWindow::builder().child(&view).hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).max_content_height(140).hexpand(true).css_classes(["composer-field"]).build();
        let placeholder = gtk::Label::builder().label(f("Message {where}", &[("where", &store::with(|s| s.channel(&self.channel_id).map(|c| if c.guild_id.is_some() && !c.is_thread() { format!("#{}", s.channel_title(c)) } else { s.channel_title(c) }).unwrap_or_default()))])).css_classes(["composer-placeholder"]).xalign(0.0).can_target(false).margin_start(14).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let o = gtk::Overlay::new();
        crate::ui::util::follows_width(&view);
        o.set_child(Some(&sc));
        o.add_overlay(&placeholder);
        o.set_hexpand(true);
        row.append(&o);
        let emoji = gtk::Button::builder().icon_name("fluxctrl-smile-symbolic").css_classes(["composer-button"]).tooltip_text(t("Emoji")).valign(gtk::Align::End).build();
        row.append(&emoji);
        let send = gtk::Button::builder().icon_name("document-send-symbolic").css_classes(["composer-send"]).tooltip_text(t("Send")).valign(gtk::Align::End).sensitive(false).build();
        row.append(&send);
        root.append(&row);
        let comp = Rc::new(Composer { view: view.clone(), send: send.clone(), reply: RefCell::new(None), reply_ping: Cell::new(true), editing: RefCell::new(None), files: RefCell::new(vec![]), aside: Default::default(), account: session::me(), closed: Cell::new(false), bar, bar_label, ping: ping.clone(), files_box, suggest, last_typing: Cell::new(0) });
        self.composer.replace(Some(comp.clone()));
        // What was left here (before anything listens: that isn't typing).
        let left = draft::take(&comp.account, &self.channel_id);
        self.show(&comp, left.draft);
        if let Some((m, text)) = left.editing {
            self.show_edit(&comp, &m, &text);
        }
        placeholder.set_visible(view.buffer().char_count() == 0);
        // Text changes: placeholder, send button, typing, autocomplete.
        let (me, c2, ph) = (Rc::downgrade(&self), comp.clone(), placeholder.clone());
        // The buffer's handlers hold the composer, which holds the view and so the buffer: let go of
        // them when the chat's page is closed.
        {
            let buf = view.buffer();
            let (keep, channel) = (RefCell::new(Some(comp.clone())), self.channel_id.clone());
            crate::ui::release::on_close(&view, move || {
                if let Some(c) = keep.take() {
                    c.closed.set(true);
                    let editing = c.editing.borrow_mut().take().map(|m| (m, text_of(&buf)));
                    let draft = if editing.is_some() { c.aside.take() } else { c.draft(&buf) };
                    draft::leave(&c.account, &channel, draft::Left { draft, editing });
                }
                // SAFETY: a live GObject; dropping its handlers frees their closures.
                unsafe { glib::gobject_ffi::g_signal_handlers_destroy(buf.as_ptr() as *mut glib::gobject_ffi::GObject) };
            });
        }
        view.buffer().connect_changed(move |b| {
            let text = b.text(&b.start_iter(), &b.end_iter(), false).to_string();
            ph.set_visible(text.is_empty());
            c2.send.set_sensitive(!text.trim().is_empty() || !c2.files.borrow().is_empty());
            if let Some(me) = me.upgrade() {
                if !text.is_empty() && c2.editing.borrow().is_none() {
                    me.typing();
                }
                me.autocomplete(&c2);
            }
        });
        let c2 = comp.clone();
        ping.connect_toggled(move |p| c2.reply_ping.set(p.is_active()));
        let (me, c2) = (Rc::downgrade(&self), comp.clone());
        close.connect_clicked(move |_| {
            if let Some(me) = me.upgrade() {
                me.cancel_bar(&c2);
            }
        });
        let me = Rc::downgrade(&self);
        send.connect_clicked(move |_| {
            if let Some(me) = me.upgrade() {
                me.send();
            }
        });
        // Enter sends when the setting says so (Shift+Enter: a new line); Escape cancels a reply/edit.
        let key = gtk::EventControllerKey::new();
        let (me, c2) = (Rc::downgrade(&self), comp.clone());
        key.connect_key_pressed(move |_, k, _, mods| {
            let Some(me) = me.upgrade() else { return glib::Propagation::Proceed };
            if (k == gtk::gdk::Key::Return || k == gtk::gdk::Key::KP_Enter) && !mods.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
                if c2.suggest.is_visible() {
                    if let Some(first) = c2.suggest.first_child().and_then(|w| w.downcast::<gtk::Button>().ok()) {
                        first.emit_clicked();
                        return glib::Propagation::Stop;
                    }
                }
                if crate::data::settings::load().enter_sends {
                    me.send();
                    return glib::Propagation::Stop;
                }
            }
            if k == gtk::gdk::Key::Escape && c2.bar.is_visible() {
                me.cancel_bar(&c2);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        view.add_controller(key);
        let me = Rc::downgrade(&self);
        attach.connect_clicked(move |_| {
            if let Some(me) = me.upgrade() {
                me.pick_files();
            }
        });
        let (me, v2) = (Rc::downgrade(&self), view.clone());
        emoji.connect_clicked(move |b| {
            let Some(me) = me.upgrade() else { return };
            let v3 = v2.clone();
            crate::ui::emoji::pick(&me.win, b.upcast_ref(), me.guild_id.as_deref(), move |e| {
                let text = match &e.id {
                    Some(id) => format!("<{}:{}:{id}>", if e.animated { "a" } else { "" }, e.name),
                    None => e.name.clone(),
                };
                v3.buffer().insert_at_cursor(&text);
                v3.grab_focus();
            });
        });
        // Pasting a picture attaches it.
        let me = Rc::downgrade(&self);
        view.connect_paste_clipboard(move |v| {
            let Some(me) = me.upgrade() else { return };
            let cb = v.clipboard();
            if cb.formats().contains_type(gtk::gdk::Texture::static_type()) {
                v.stop_signal_emission_by_name("paste-clipboard");
                let me2 = me.clone();
                cb.read_texture_async(gio::Cancellable::NONE, move |r| {
                    if let Ok(Some(t)) = r {
                        let png = t.save_to_png_bytes();
                        me2.add_file(format!("pasted-{}.png", crate::data::now()), "image/png".into(), png.to_vec());
                    }
                });
            }
        });
        (root, suggestions, sc)
    }

    fn typing(&self) {
        if !crate::data::settings::load().send_typing {
            return;
        }
        let Some(c) = self.composer.borrow().clone() else { return };
        let now = crate::data::now();
        if now - c.last_typing.get() < 8 {
            return;
        }
        c.last_typing.set(now);
        let (id, api) = (self.channel_id.clone(), session::api());
        crate::rt::rt().spawn(async move {
            if let Some(api) = api {
                let _ = api.post(&format!("/channels/{id}/typing"), &json!({})).await;
            }
        });
    }

    fn cancel_bar(self: &Rc<Self>, c: &Rc<Composer>) {
        if c.editing.take().is_some() {
            return self.after_edit(c);
        }
        c.reply.replace(None);
        c.bar.set_visible(false);
    }

    /// The edit is over: back to the new message.
    fn after_edit(self: &Rc<Self>, c: &Rc<Composer>) {
        // (With files that were added during the edit.)
        let files = c.files.take();
        self.show(c, c.aside.take().then(Draft { files, ..Default::default() }));
    }

    /// Puts a new message in the field.
    fn show(self: &Rc<Self>, c: &Rc<Composer>, d: Draft) {
        c.view.buffer().set_text(&d.text);
        c.files.replace(d.files);
        self.draw_files(c);
        c.reply.replace(None);
        c.bar.set_visible(false);
        if let Some(m) = d.reply {
            self.show_reply(c, &m, !d.quiet_reply);
        }
    }

    fn start_reply(self: &Rc<Self>, m: &Message) {
        let Some(c) = self.composer.borrow().clone() else { return };
        if c.editing.take().is_some() {
            self.after_edit(&c);
        }
        self.show_reply(&c, m, true);
        c.view.grab_focus();
    }

    fn show_reply(&self, c: &Composer, m: &Message, ping: bool) {
        c.reply.replace(Some(m.clone()));
        let name = store::with(|s| s.name(&m.author.id, self.guild_id.as_deref()));
        c.bar_label.set_label(&f("Replying to {name}", &[("name", &name)]));
        c.ping.set_visible(m.author.id != session::me());
        c.ping.set_active(ping);
        c.reply_ping.set(ping);
        c.bar.set_visible(true);
    }

    fn start_edit(self: &Rc<Self>, m: &Message) {
        let Some(c) = self.composer.borrow().clone() else { return };
        let text = draft::take_edit(&c.account, &m.id).unwrap_or_else(|| m.content.clone());
        self.show_edit(&c, m, &text);
        c.view.grab_focus();
    }

    fn show_edit(self: &Rc<Self>, c: &Rc<Composer>, m: &Message, text: &str) {
        let b = c.view.buffer();
        match c.editing.take() {
            // From one edit to another: the first waits for "Edit" on its message.
            Some(old) if old.id != m.id && text_of(&b) != old.content => draft::keep_edit(&c.account, &old.id, text_of(&b)),
            Some(_) => {}
            None => {
                c.aside.replace(c.draft(&b));
                c.files.take();
                self.draw_files(c);
            }
        }
        c.reply.replace(None);
        c.editing.replace(Some(m.clone()));
        c.bar_label.set_label(t("Editing message"));
        c.ping.set_visible(false);
        c.bar.set_visible(true);
        b.set_text(text);
    }

    fn pick_files(self: &Rc<Self>) {
        crate::data::lock::expect_return();
        let d = gtk::FileDialog::builder().title(t("Attach files")).modal(true).build();
        let me = self.clone();
        d.open_multiple(Some(self.win.widget()), gio::Cancellable::NONE, move |r| {
            let Ok(list) = r else { return };
            for i in 0..list.n_items() {
                let Some(file) = list.item(i).and_downcast::<gio::File>() else { continue };
                let me = me.clone();
                crate::rt::spawn_local(async move {
                    let f2 = file.clone();
                    let r = crate::rt::thread(move || {
                        let info = f2.query_info("standard::content-type,standard::display-name,standard::size", gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE).ok();
                        let name = info.as_ref().map(|i| i.display_name().to_string()).unwrap_or_else(|| "file".into());
                        let mime = info.as_ref().and_then(|i| i.content_type()).and_then(|c| gio::content_type_get_mime_type(&c)).map(|m| m.to_string()).unwrap_or_else(|| "application/octet-stream".into());
                        let bytes = f2.load_contents(gio::Cancellable::NONE).ok().map(|(b, _)| b.to_vec());
                        (name, mime, bytes)
                    })
                    .await;
                    match r {
                        (name, mime, Some(bytes)) => me.add_file(name, mime, bytes),
                        _ => me.win.toast(t("Couldn't read the file")),
                    }
                });
            }
        });
    }

    fn add_file(self: &Rc<Self>, name: String, mime: String, bytes: Vec<u8>) {
        let Some(c) = self.composer.borrow().clone() else { return };
        let max = session::api().map(|a| a.instance.max_attachment_size).unwrap_or(25 << 20);
        if bytes.len() as u64 > max {
            self.win.toast(&f("{name} is bigger than this server allows ({size}).", &[("name", &name), ("size", &crate::ui::util::size(max))]));
            return;
        }
        c.files.borrow_mut().push(Attach { name, mime, bytes, spoiler: false });
        self.draw_files(&c);
    }

    fn draw_files(self: &Rc<Self>, c: &Rc<Composer>) {
        clear(&c.files_box);
        let files = c.files.borrow().clone();
        for (i, Attach { name, mime, bytes, spoiler }) in files.iter().enumerate() {
            let chip = hbox(4);
            chip.add_css_class("file-chip");
            if mime.starts_with("image/") && crate::picsize::opens(bytes, crate::picsize::OWN) {
                // (Read on a thread: a big photo held up the window.)
                let p = gtk::Picture::builder().width_request(36).height_request(36).content_fit(gtk::ContentFit::Cover).visible(false).build();
                chip.append(&p);
                let bytes = bytes.clone();
                crate::rt::spawn_local(async move {
                    if let Some(t) = crate::rt::thread(move || gtk::gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)).ok()).await {
                        p.set_paintable(Some(&t));
                        p.set_visible(true);
                    }
                });
            }
            chip.append(&gtk::Label::builder().label(name).max_width_chars(14).ellipsize(gtk::pango::EllipsizeMode::Middle).build());
            let eye = |on: bool| if on { "view-conceal-symbolic" } else { "view-reveal-symbolic" };
            let sp = gtk::ToggleButton::builder().icon_name(eye(*spoiler)).active(*spoiler).tooltip_text(t("Mark as spoiler")).css_classes(["flat", "circular"]).build();
            let c2 = c.clone();
            sp.connect_toggled(move |b| {
                b.set_icon_name(eye(b.is_active()));
                if let Some(a) = c2.files.borrow_mut().get_mut(i) {
                    a.spoiler = b.is_active();
                }
            });
            chip.append(&sp);
            let x = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text(t("Remove")).css_classes(["flat", "circular"]).build();
            let (me, c2) = (Rc::downgrade(self), c.clone());
            x.connect_clicked(move |_| {
                if i < c2.files.borrow().len() {
                    c2.files.borrow_mut().remove(i);
                }
                if let Some(me) = me.upgrade() {
                    me.draw_files(&c2);
                }
            });
            chip.append(&x);
            c.files_box.append(&chip);
        }
        c.files_box.set_visible(!files.is_empty());
        let b = c.view.buffer();
        c.send.set_sensitive(!files.is_empty() || !b.text(&b.start_iter(), &b.end_iter(), false).trim().is_empty());
    }

    /// Turns `:name:` of known emoji into the emoji itself (custom ones into their token).
    fn expand_emoji(&self, text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(a) = rest.find(':') {
            out.push_str(&rest[..a]);
            let after = &rest[a + 1..];
            match after.find(':') {
                Some(b) if b > 1 && after[..b].chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') => {
                    let name = &after[..b];
                    match crate::ui::emoji::lookup(name, self.guild_id.as_deref()) {
                        Some(e) => {
                            out.push_str(&match &e.id {
                                Some(id) => format!("<{}:{}:{id}>", if e.animated { "a" } else { "" }, e.name),
                                None => e.name.clone(),
                            });
                            rest = &after[b + 1..];
                        }
                        None => {
                            out.push(':');
                            rest = after;
                        }
                    }
                }
                _ => {
                    out.push(':');
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        out
    }

    fn send(self: &Rc<Self>) {
        let Some(c) = self.composer.borrow().clone() else { return };
        let b = c.view.buffer();
        let raw = b.text(&b.start_iter(), &b.end_iter(), false).to_string();
        let text = self.expand_emoji(raw.trim_end());
        let files = std::mem::take(&mut *c.files.borrow_mut());
        if text.trim().is_empty() && files.is_empty() {
            return;
        }
        let limit = session::api().map(|a| a.instance.max_message_length).unwrap_or(2000) as usize;
        if text.chars().count() > limit {
            self.win.toast(&f("Messages can be at most {n} characters here.", &[("n", &limit)]));
            c.files.replace(files);
            return;
        }
        // An edit.
        let edited = c.editing.take();
        if let Some(m) = edited {
            c.files.replace(files);
            self.after_edit(&c);
            let (w, path) = (self.win.clone(), format!("/channels/{}/messages/{}", m.channel_id, m.id));
            let me = self.clone();
            crate::rt::spawn_local(async move {
                let r = session::call(move |a| async move { a.patch(&path, &json!({"content": text})).await }).await;
                if let Err(e) = r {
                    // Back in the field when nothing else is there by now; else it waits for "Edit" on its message.
                    if !c.closed.get() && c.editing.borrow().is_none() && c.draft(&c.view.buffer()).is_empty() {
                        me.show_edit(&c, &m, &raw);
                        w.toast(&e.text());
                    } else {
                        draft::keep_edit(&c.account, &m.id, raw);
                        let why = e.text();
                        let dot = if why.ends_with(['.', '!', '?']) { "" } else { "." };
                        w.toast(&format!("{why}{dot} {}", t("Your edit is kept: choose Edit on that message again.")));
                    }
                }
            });
            return;
        }
        // Slow mode: not yet (your text and files stay where they are).
        let slow = self.slow_mode();
        if self.must_wait(slow) {
            c.files.replace(files);
            return;
        }
        let reply = c.reply.borrow_mut().take();
        let again = Draft { text: text.clone(), reply: reply.clone(), quiet_reply: !c.reply_ping.get(), files };
        c.bar.set_visible(false);
        b.set_text("");
        self.draw_files(&c);
        // The local copy until the server confirms.
        let nonce = new_nonce();
        let shown = Message {
            id: nonce.clone(),
            channel_id: self.channel_id.clone(),
            author: store::with(|s| s.me.clone()),
            kind: if reply.is_some() { mtype::REPLY } else { mtype::DEFAULT },
            content: text,
            timestamp: glib::DateTime::now_utc().ok().and_then(|d| d.format_iso8601().ok()).map(|s| s.to_string()).unwrap_or_default(),
            message_reference: reply.as_ref().map(|r| crate::api::types::MessageReference { message_id: Some(r.id.clone()), ..Default::default() }),
            referenced_message: reply.map(Box::new),
            attachments: again.files.iter().enumerate().map(|(i, a)| crate::api::types::Attachment { id: i.to_string(), filename: a.sent_name(), content_type: Some(a.mime.clone()), size: a.bytes.len() as u64, url: Some(String::new()), ..Default::default() }).collect(),
            ..Default::default()
        };
        let after = self.msgs.borrow().last().map(|m| m.id.clone());
        unsent::add(&c.account, &self.channel_id, Unsent { shown, draft: again, state: State::Sending, after, at_ms: glib::real_time() / 1000 });
        // Looking at old messages: back to the latest, where this one goes.
        if self.gap_after.get() {
            self.clone().to_latest();
        }
        self.clone().render_all();
        self.clone().scroll_to_bottom();
        self.post(&c.account, nonce, slow, false);
    }

    /// Seconds between your messages here; 0: no slow mode (or not for you).
    fn slow_mode(&self) -> i64 {
        store::with(|s| match s.channel(&self.channel_id) {
            Some(ch) if ch.rate_limit_per_user > 0 && !s.can(&self.channel_id, perm::MANAGE_MESSAGES) && !s.can(&self.channel_id, perm::BYPASS_SLOWMODE) => ch.rate_limit_per_user,
            _ => 0,
        })
    }

    /// Slow mode says not yet (in a toast); else its time starts now.
    fn must_wait(&self, slow: i64) -> bool {
        if slow <= 0 {
            return false;
        }
        let now = glib::real_time() / 1000;
        let until = COOLDOWN.with(|c| c.borrow().get(&self.channel_id).copied()).unwrap_or(0);
        if now < until {
            self.win.toast(&f("Slow mode: wait {n} s", &[("n", &((until - now) / 1000 + 1))]));
            return true;
        }
        COOLDOWN.with(|c| c.borrow_mut().insert(self.channel_id.clone(), now + slow * 1000));
        false
    }

    /// Sends what waits under [nonce] ([unsent]). [look]: it may be on the server already, so its newest messages are
    /// asked for first.
    fn post(self: &Rc<Self>, account: &str, nonce: String, slow: i64, look: bool) {
        let (win, channel, account) = (self.win.clone(), self.channel_id.clone(), account.to_string());
        let path = format!("/channels/{channel}/messages");
        crate::rt::spawn_local(async move {
            if look {
                let p = format!("{path}?limit={PAGE}");
                let found = match session::call(move |a| async move { a.get::<Vec<Message>>(&p).await }).await {
                    Ok(newest) => {
                        unsent::seen_in(&account, &channel, &newest);
                        for c in open_on(&channel).into_iter().filter(|c| !c.gap_after.get() && !c.loading.get()) {
                            c.merge(newest.clone());
                        }
                        unsent::state(&account, &channel, &nonce).is_none()
                    }
                    // Still unknown.
                    Err(e) => {
                        unsent::failed(&account, &channel, &nonce, State::Maybe);
                        win.toast(&e.text());
                        true
                    }
                };
                if found {
                    open_on(&channel).into_iter().for_each(|c| c.render_all());
                    return;
                }
            }
            let Some(d) = unsent::draft(&account, &channel, &nonce) else { return };
            let mut body = json!({"content": d.text, "nonce": nonce});
            if let Some(r) = &d.reply {
                body["message_reference"] = json!({"message_id": r.id, "channel_id": r.channel_id});
                if d.quiet_reply {
                    body["allowed_mentions"] = json!({"parse": ["users", "roles", "everyone"], "replied_user": false});
                }
            }
            let r = if d.files.is_empty() {
                session::call(move |a| async move { a.post(&path, &body).await }).await
            } else {
                let files: Vec<(String, String, Vec<u8>)> = d.files.into_iter().map(|a| (a.sent_name(), a.mime, a.bytes)).collect();
                body["attachments"] = json!(files.iter().enumerate().map(|(i, (n, _, _))| json!({"id": i, "filename": n})).collect::<Vec<_>>());
                session::call(move |a| async move { a.request(reqwest::Method::POST, &path, crate::api::Body::Multipart(body, files), &[]).await }).await
            };
            match r {
                Ok(v) => {
                    // Usually the Gateway's copy arrived first; if not, this is it.
                    let m = serde_json::from_value::<Message>(v).ok();
                    if let Some(m) = &m {
                        let mut d = serde_json::to_value(m).unwrap_or(Value::Null);
                        d["nonce"] = json!(nonce);
                        open_on(&channel).into_iter().for_each(|c| c.on_event("MESSAGE_CREATE", &d));
                    }
                    if unsent::came(&account, &channel, &nonce, m.as_ref().map_or("", |m| m.id.as_str())) {
                        open_on(&channel).into_iter().for_each(|c| c.draw_waiting());
                    }
                }
                Err(e) => {
                    let state = State::of(&e);
                    // It wasn't sent: slow mode doesn't count it.
                    if slow > 0 && state != State::Maybe {
                        COOLDOWN.with(|c| c.borrow_mut().remove(&channel));
                    }
                    if !unsent::failed(&account, &channel, &nonce, state) {
                        return;
                    }
                    // It stays in the chat, marked. Elsewhere by now: said there.
                    let open = open_on(&channel);
                    if open.is_empty() {
                        win.toast(&e.text());
                    }
                    for c in open {
                        let at_bottom = c.is_at_bottom();
                        c.draw_waiting();
                        if at_bottom {
                            c.scroll_to_bottom();
                        }
                    }
                }
            }
        });
    }

    /// A long press on a message that didn't go: retry or delete. What is being typed stays as it is.
    fn unsent_menu(self: &Rc<Self>, anchor: &gtk::Widget, nonce: &str, state: State) {
        let pop = gtk::Popover::builder().has_arrow(false).css_classes(["ctrl-menu"]).build();
        crate::ui::chats::note_menu(&pop);
        let col = vbox(0);
        col.append(&gtk::Label::builder().label(if state == State::Maybe { t("Maybe sent") } else { t("Message not sent") }).xalign(0.0).wrap(true).margin_start(12).margin_end(12).margin_top(6).margin_bottom(6).css_classes(["dim-label"]).build());
        for (text, icon_name, retry) in [(t("Try again"), "view-refresh-symbolic", true), (t("Delete"), "user-trash-symbolic", false)] {
            let content = hbox(12);
            content.append(&gtk::Image::from_icon_name(icon_name));
            let name = gtk::Label::builder().label(text).xalign(0.0).hexpand(true).build();
            crate::ui::widgets::menu_text(&name);
            content.append(&name);
            let b = gtk::Button::builder().child(&content).css_classes(["flat", "menu-entry"]).build();
            if !retry {
                b.add_css_class("danger");
            }
            let (me, p, nonce) = (self.clone(), pop.clone(), nonce.to_string());
            b.connect_clicked(move |_| {
                p.popdown();
                if retry {
                    me.try_again(&nonce);
                } else {
                    unsent::delete(&session::me(), &me.channel_id, &nonce);
                    me.clone().render_all();
                }
            });
            col.append(&b);
        }
        crate::ui::menus::fill(&pop, &col);
        pop.set_parent(anchor);
        pop.connect_closed(|p| {
            let p = p.clone();
            glib::idle_add_local_once(move || p.unparent());
        });
        pop.popup();
    }

    /// As it was, with its reply and files.
    fn try_again(self: &Rc<Self>, nonce: &str) {
        let (account, slow) = (session::me(), self.slow_mode());
        if !matches!(unsent::state(&account, &self.channel_id, nonce), Some(State::Refused(_) | State::Maybe)) || self.must_wait(slow) {
            return;
        }
        let Some((nonce, was)) = unsent::again(&account, &self.channel_id, nonce, new_nonce()) else { return };
        self.draw_waiting();
        self.clone().scroll_to_bottom();
        self.post(&account, nonce, slow, was == State::Maybe);
    }

    // ---------------------------------------------------------------- autocomplete

    fn autocomplete(self: &Rc<Self>, c: &Rc<Composer>) {
        let b = c.view.buffer();
        let cursor = b.iter_at_mark(&b.get_insert());
        let mut start = cursor;
        // The word before the cursor.
        while start.backward_char() {
            let ch = start.char();
            if ch.is_whitespace() {
                start.forward_char();
                break;
            }
        }
        let word = b.text(&start, &cursor, false).to_string();
        clear(&c.suggest);
        let mut items: Vec<(gtk::Widget, String)> = vec![];
        if let Some(q) = word.strip_prefix('@') {
            let q = q.to_lowercase();
            let mut found: Vec<(String, String)> = store::with(|s| {
                let mut v: Vec<(String, String)> = vec![];
                let ids: Vec<String> = match &self.guild_id {
                    Some(g) => s.guilds.get(g).map(|g| g.members.keys().cloned().collect()).unwrap_or_default(),
                    None => s.channel(&self.channel_id).map(|c| c.recipients.iter().map(|u| u.id.clone()).collect()).unwrap_or_default(),
                };
                for id in ids {
                    let name = s.name(&id, self.guild_id.as_deref());
                    let user = s.user(&id).map(|u| u.username.to_lowercase()).unwrap_or_default();
                    if name.to_lowercase().contains(&q) || user.contains(&q) {
                        v.push((id, name));
                    }
                }
                v.sort_by_key(|(_, n)| (!n.to_lowercase().starts_with(&q), n.to_lowercase()));
                v
            });
            found.truncate(6);
            for (id, name) in found {
                let r = hbox(8);
                r.append(&crate::ui::images::user_avatar(&id, self.guild_id.as_deref(), 24));
                r.append(&gtk::Label::builder().label(&name).ellipsize(gtk::pango::EllipsizeMode::End).build());
                items.push((r.upcast(), format!("<@{id}> ")));
            }
            if let Some(g) = &self.guild_id {
                if store::with(|s| s.can(&self.channel_id, perm::MENTION_EVERYONE)) {
                    for (w, what) in [("everyone", t("Notify everyone in this channel")), ("here", t("Notify everyone online in this channel"))] {
                        if w.starts_with(&q) {
                            items.push((two_lines(&format!("@{w}"), what), format!("@{w} ")));
                        }
                    }
                }
                let roles: Vec<(String, String)> = store::with(|s| s.guilds.get(g).map(|g| g.roles.iter().filter(|r| r.mentionable && r.id != g.props.id && r.name.to_lowercase().contains(&q)).map(|r| (r.id.clone(), r.name.clone())).take(3).collect()).unwrap_or_default());
                for (id, name) in roles {
                    items.push((two_lines(&format!("@{name}"), t("Role")), format!("<@&{id}> ")));
                }
                // Ask the Gateway for members FluxCtrl hasn't seen.
                if q.len() >= 2 {
                    if let Some(gw) = session::current().and_then(|s| s.gateway()) {
                        gw.request_members(g, &q, &[], "ac");
                    }
                }
            }
        } else if let Some(q) = word.strip_prefix('#').filter(|_| self.guild_id.is_some()) {
            let q = q.to_lowercase();
            let g = self.guild_id.clone().unwrap_or_default();
            let chans: Vec<(String, String)> = store::with(|s| s.guild_layout(&g).into_iter().flat_map(|(_, v)| v).filter(|c| c.has_messages() && c.name.as_deref().unwrap_or_default().to_lowercase().contains(&q)).map(|c| (c.id.clone(), c.name.clone().unwrap_or_default())).take(6).collect());
            for (id, name) in chans {
                items.push((gtk::Label::builder().label(format!("#{name}")).ellipsize(gtk::pango::EllipsizeMode::End).build().upcast(), format!("<#{id}> ")));
            }
        } else if let Some(q) = word.strip_prefix(':').filter(|q| q.chars().count() >= 2 && !q.contains(':')) {
            for e in crate::ui::emoji::search(q, self.guild_id.as_deref(), 8) {
                let r = hbox(8);
                match &e.id {
                    Some(id) => r.append(&crate::ui::images::emoji_image(id, 22)),
                    None => r.append(&gtk::Label::builder().label(&e.name).css_classes(["suggest-emoji"]).build()),
                }
                let shown = if e.id.is_some() { format!(":{}:", e.name) } else { format!(":{}:", crate::ui::emoji::short_name(&e.name)) };
                r.append(&gtk::Label::builder().label(&shown).ellipsize(gtk::pango::EllipsizeMode::End).build());
                let insert = match &e.id {
                    Some(id) => format!("<{}:{}:{id}> ", if e.animated { "a" } else { "" }, e.name),
                    None => e.name.clone(),
                };
                items.push((r.upcast(), insert));
            }
        }
        for (w, insert) in items {
            let btn = gtk::Button::builder().child(&w).css_classes(["flat", "suggestion"]).build();
            let (v, sm, em, ins) = (c.view.clone(), b.create_mark(None, &start, true), b.create_mark(None, &cursor, false), insert);
            btn.connect_clicked(move |_| {
                let buf = v.buffer();
                let mut s = buf.iter_at_mark(&sm);
                let mut e = buf.iter_at_mark(&em);
                buf.delete(&mut s, &mut e);
                buf.insert(&mut s, &ins);
                buf.delete_mark(&sm);
                buf.delete_mark(&em);
                v.grab_focus();
            });
            c.suggest.append(&btn);
        }
        c.suggest.set_visible(c.suggest.first_child().is_some());
    }
}

/// "Online", "Away", "Do not disturb", "Offline"
/// A suggestion with what it does under it.
fn two_lines(title: &str, sub: &str) -> gtk::Widget {
    let v = vbox(0);
    v.append(&gtk::Label::builder().label(title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build());
    v.append(&gtk::Label::builder().label(sub).xalign(0.0).wrap(true).css_classes(["msg-time"]).build());
    v.upcast()
}

pub fn status_text(s: &str) -> String {
    match s {
        "online" => t("Online"),
        "idle" => t("Away"),
        "dnd" => t("Do not disturb"),
        _ => t("Offline"),
    }
    .to_string()
}

/// A poll: the question, its answers with bars, your votes, tap to vote.
pub fn poll_widget(_host: &Rc<dyn Host>, m: &Message) -> gtk::Widget {
    let p = m.poll.clone().unwrap_or_default();
    let card = vbox(6);
    card.add_css_class("poll");
    card.append(&gtk::Label::builder().label(p["question"]["text"].as_str().unwrap_or_default()).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["poll-question"]).build());
    let results = &p["results"];
    let total = results["total_votes"].as_i64().unwrap_or(0);
    let finalized = results["is_finalized"].as_bool().unwrap_or(false);
    let multi = p["allow_multiselect"].as_bool().unwrap_or(false);
    let mine: Vec<i64> = results["answer_counts"].as_array().into_iter().flatten().filter(|c| c["me_voted"].as_bool() == Some(true)).filter_map(|c| c["id"].as_i64()).chain(results["me_answer_ids"].as_array().into_iter().flatten().filter_map(|x| x.as_i64())).collect();
    for a in p["answers"].as_array().into_iter().flatten() {
        let id = a["answer_id"].as_i64().unwrap_or(0);
        let text = format!("{} {}", a["poll_media"]["emoji"]["name"].as_str().unwrap_or_default(), a["poll_media"]["text"].as_str().unwrap_or_default()).trim().to_string();
        let count = results["answer_counts"].as_array().into_iter().flatten().find(|c| c["id"].as_i64() == Some(id)).and_then(|c| c["count"].as_i64()).unwrap_or(0);
        let row = vbox(2);
        let top = hbox(6);
        if mine.contains(&id) {
            top.append(&icon("object-select-symbolic", 14, &["accent-icon"]));
        }
        top.append(&gtk::Label::builder().label(&text).xalign(0.0).hexpand(true).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).build());
        top.append(&gtk::Label::builder().label(count.to_string()).css_classes(["msg-time"]).build());
        row.append(&top);
        let bar = gtk::ProgressBar::builder().fraction(if total > 0 { count as f64 / total as f64 } else { 0.0 }).build();
        row.append(&bar);
        let b = gtk::Button::builder().child(&row).css_classes(["flat", "poll-answer"]).sensitive(!finalized).build();
        let (cid, mid, mine2) = (m.channel_id.clone(), m.id.clone(), mine.clone());
        b.connect_clicked(move |_| {
            let mut votes = if multi { mine2.clone() } else { vec![] };
            if mine2.contains(&id) {
                votes.retain(|x| *x != id);
            } else {
                votes.push(id);
            }
            let path = format!("/channels/{cid}/polls/{mid}/answers/@me");
            crate::rt::spawn_local(async move {
                let r = session::call(move |a| async move { a.put(&path, Some(json!({"answer_ids": votes}))).await }).await;
                if let (Err(e), Some(w)) = (r, Window::current()) {
                    w.toast(&e.text());
                }
            });
        });
        card.append(&b);
    }
    let foot = if finalized { f("{n} votes · final results", &[("n", &total)]) } else { plural(total, "{n} vote", "{n} votes", &[]) };
    card.append(&gtk::Label::builder().label(&foot).xalign(0.0).css_classes(["msg-time"]).build());
    card.upcast()
}

/// Opens a channel at one message (a mention, a pin, a search result).
pub fn open_at(win: &Window, channel_id: &str, message_id: &str) {
    open(win, channel_id, false);
    let (cid, mid) = (channel_id.to_string(), message_id.to_string());
    let tries = Cell::new(0);
    glib::timeout_add_local(std::time::Duration::from_millis(300), move || {
        tries.set(tries.get() + 1);
        let chat = OPEN.with(|o| o.borrow().iter().filter_map(|w| w.upgrade()).find(|c| c.channel_id == cid));
        match chat {
            Some(c) if !c.loading.get() => {
                c.jump_to(&mid);
                glib::ControlFlow::Break
            }
            _ if tries.get() > 20 => glib::ControlFlow::Break,
            _ => glib::ControlFlow::Continue,
        }
    });
}

/// Test runs (FLUXCTRL_PAGE=send:<channel>:<text>): types [text] into an open chat and sends it.
pub fn test_send(channel_id: &str, text: &str) {
    let chat = OPEN.with(|o| o.borrow().iter().filter_map(|w| w.upgrade()).find(|c| c.channel_id == channel_id));
    if let Some(c) = chat {
        if let Some(comp) = c.composer.borrow().clone() {
            comp.view.buffer().set_text(text);
        }
        c.send();
    }
}

/// Test runs (FLUXCTRL_PAGE=menu:<channel>): the newest message's menu.
pub fn test_menu(channel_id: &str) {
    let chat = OPEN.with(|o| o.borrow().iter().filter_map(|w| w.upgrade()).find(|c| c.channel_id == channel_id));
    if let Some(c) = chat {
        let last = c.msgs.borrow().iter().rev().find(|m| !m.is_system()).cloned();
        if let Some(m) = last {
            if let Some(w) = c.rows.borrow().get(&m.id).cloned() {
                c.clone().message_menu(&w, &m);
            }
        }
    }
}

/// Test runs (FLUXCTRL_PAGE=react:/upload:/edit:/delete:<channel>…): the message actions on a live
/// server without tapping.
pub fn test_action(kind: &str, channel_id: &str, arg: &str) {
    let chat = OPEN.with(|o| o.borrow().iter().filter_map(|w| w.upgrade()).find(|c| c.channel_id == channel_id));
    let Some(c) = chat else { return };
    let me = session::me();
    let newest = c.msgs.borrow().iter().rev().find(|m| !m.is_system()).cloned();
    let mine = c.msgs.borrow().iter().rev().find(|m| m.author.id == me && !m.is_system()).cloned();
    match kind {
        "react" => {
            if let Some(m) = newest {
                react(&c.win, &m.channel_id, &m.id, &Emoji { name: arg.to_string(), ..Default::default() }, true);
            }
        }
        "upload" => {
            if let Ok(bytes) = std::fs::read(arg) {
                let name = std::path::Path::new(arg).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
                c.add_file(name, if arg.ends_with(".png") { "image/png".into() } else { "application/octet-stream".into() }, bytes);
                c.send();
            }
        }
        "edit" => {
            if let Some(m) = mine {
                c.start_edit(&m);
                if let Some(comp) = c.composer.borrow().clone() {
                    comp.view.buffer().set_text(arg);
                }
                c.send();
            }
        }
        "delete" => {
            if let Some(m) = mine {
                let (w, path) = (c.win.clone(), format!("/channels/{}/messages/{}", m.channel_id, m.id));
                crate::rt::spawn_local(async move {
                    if let Err(e) = session::call(move |a| async move { a.delete(&path).await }).await {
                        w.toast(&e.text());
                    }
                });
            }
        }
        _ => {}
    }
}

/// The phone on its side with the keyboard open: the field to write in stays on the screen. The suggestions above it make
/// room first, then the top bar (it's there again when the keyboard closes), in the end the messages too.
fn keep_field(tv: &adw::ToolbarView, suggestions: &gtk::Widget, field: &gtk::ScrolledWindow, messages: &gtk::Widget) -> gtk::Overlay {
    let (page, bin) = crate::ui::util::steps(tv, 320, 100);
    for (when, bar_goes, messages_go) in [("max-height: 293px", false, false), ("max-height: 240px or max-height: 160sp", true, false), ("max-height: 190px", true, true)] {
        let Ok(c) = adw::BreakpointCondition::parse(when) else { continue };
        let low = adw::Breakpoint::new(c);
        low.add_setter(suggestions, "visible", Some(&false.to_value()));
        low.add_setter(field, "max-content-height", Some(&64.to_value()));
        if bar_goes {
            low.add_setter(tv, "reveal-top-bars", Some(&false.to_value()));
        }
        if messages_go {
            low.add_setter(messages, "visible", Some(&false.to_value()));
        }
        bin.add_breakpoint(low);
    }
    // The line being written on stays in view when the field gets another height, and a text that fits is shown from its
    // top. (Worked out from the view itself: after a turn its adjustment still has the height of before, so
    // scroll_mark_onscreen went too far and left a gap below the text.)
    if let Some(v) = field.child().and_downcast::<gtk::TextView>() {
        let v = v.downgrade();
        field.vadjustment().connect_page_size_notify(move |_| {
            let Some(v) = v.upgrade() else { return };
            let frames = std::cell::Cell::new(0);
            v.add_tick_callback(move |v, _| {
                frames.set(frames.get() + 1);
                if frames.get() < 4 {
                    return gtk::glib::ControlFlow::Continue;
                }
                if let Some(a) = v.vadjustment() {
                    let (b, bottom) = (v.buffer(), |r: gtk::gdk::Rectangle| r.y() + r.height());
                    let below = bottom(v.iter_location(&b.end_iter())) - bottom(v.iter_location(&b.iter_at_mark(&b.get_insert())));
                    a.set_value((a.upper() - f64::from(v.height() + below)).max(0.0));
                }
                gtk::glib::ControlFlow::Break
            });
        });
    }
    page
}
