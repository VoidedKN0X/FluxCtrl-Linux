// SPDX-License-Identifier: GPL-3.0-only
//! What FluxCtrl knows of your account while it runs: guilds with their roles, channels, emoji and
//! the members it has seen, direct messages, read states, notification settings, presences,
//! relationships, typing and calls. Built from Ready and kept current by each Gateway dispatch, as
//! the Gateway documentation describes (Guild Create and Guild Sync replace a guild's lists, every
//! other event changes them). Main thread only.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use serde_json::Value;

use crate::api::sf;
use crate::api::types::*;
use crate::events::{self, Event};

#[derive(Default, Clone)]
pub struct Guild {
    pub props: GuildProps,
    pub roles: Vec<Role>,
    pub emojis: Vec<Emoji>,
    pub stickers: Vec<Sticker>,
    pub members: HashMap<String, Member>,
    pub member_count: i64,
    pub online_count: i64,
    pub unavailable: bool,
    /// Ids of its channels (threads included).
    pub channels: Vec<String>,
}

#[derive(Default)]
pub struct Store {
    pub me: User,
    pub users: HashMap<String, User>,
    pub guilds: HashMap<String, Guild>,
    /// Guild order (user settings' guild positions or folders, else as Ready listed them).
    pub guild_order: Vec<String>,
    pub channels: HashMap<String, Channel>,
    pub private: Vec<String>,
    pub read: HashMap<String, ReadState>,
    /// Notification settings by guild id ("" for direct messages).
    pub gsettings: HashMap<String, GuildSettings>,
    pub presences: HashMap<String, Presence>,
    pub relationships: HashMap<String, Relationship>,
    /// channel → (user, until unix s)
    pub typing: HashMap<String, Vec<(String, i64)>>,
    pub notes: HashMap<String, String>,
    pub calls: HashMap<String, Value>,
    /// channel → voice states in it
    pub voice: HashMap<String, Vec<VoiceState>>,
    pub pinned_dms: Vec<String>,
    pub user_settings: Value,
    pub status: String,
    pub ready: bool,
    pub conn: Option<crate::api::gateway::State>,
    /// The latest message of channels (direct message previews).
    pub previews: HashMap<String, Message>,
    /// Member lists from Lazy Request, by channel: (groups, items in list order).
    pub member_lists: HashMap<String, (Vec<Value>, Vec<Value>)>,
}

thread_local! {
    static STORE: Rc<RefCell<Store>> = Rc::new(RefCell::new(Store::default()));
}

pub fn with<T>(f: impl FnOnce(&Store) -> T) -> T {
    STORE.with(|s| f(&s.borrow()))
}

pub fn with_mut<T>(f: impl FnOnce(&mut Store) -> T) -> T {
    STORE.with(|s| f(&mut s.borrow_mut()))
}

pub fn reset() {
    with_mut(|s| *s = Store::default());
}

fn de<T: serde::de::DeserializeOwned + Default>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap_or_default()
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string()
}

#[allow(dead_code)]
pub mod perm {
    pub const ADMINISTRATOR: u64 = 1 << 3;
    pub const ADD_REACTIONS: u64 = 1 << 6;
    pub const VIEW_CHANNEL: u64 = 1 << 10;
    pub const SEND_MESSAGES: u64 = 1 << 11;
    pub const MANAGE_MESSAGES: u64 = 1 << 13;
    pub const EMBED_LINKS: u64 = 1 << 14;
    pub const ATTACH_FILES: u64 = 1 << 15;
    pub const READ_HISTORY: u64 = 1 << 16;
    pub const MENTION_EVERYONE: u64 = 1 << 17;
    pub const USE_EXTERNAL_EMOJIS: u64 = 1 << 18;
    pub const CONNECT: u64 = 1 << 20;
    pub const SPEAK: u64 = 1 << 21;
    pub const MANAGE_THREADS: u64 = 1 << 34;
    pub const CREATE_PUBLIC_THREADS: u64 = 1 << 35;
    pub const SEND_IN_THREADS: u64 = 1 << 38;
    pub const PIN_MESSAGES: u64 = 1 << 51;
    pub const BYPASS_SLOWMODE: u64 = 1 << 52;
    pub const ALL: u64 = u64::MAX;
}

impl Store {
    // ------------------------------------------------------------------ reading

    pub fn user(&self, id: &str) -> Option<&User> {
        if id == self.me.id {
            return Some(&self.me);
        }
        self.users.get(id)
    }

    pub fn member(&self, guild_id: &str, user_id: &str) -> Option<&Member> {
        self.guilds.get(guild_id)?.members.get(user_id)
    }

    /// The name to show: the guild nickname, the display name, the username.
    pub fn name(&self, user_id: &str, guild_id: Option<&str>) -> String {
        if let Some(g) = guild_id {
            if let Some(n) = self.member(g, user_id).and_then(|m| m.nick.clone()).filter(|n| !n.is_empty()) {
                return n;
            }
        }
        if let Some(n) = self.relationships.get(user_id).and_then(|r| r.nickname.clone()).filter(|n| !n.is_empty()) {
            return n;
        }
        self.user(user_id).map(|u| u.display()).unwrap_or_else(|| crate::i18n::t("Unknown user").to_string())
    }

    /// The colour of a member's highest coloured role.
    pub fn role_colour(&self, guild_id: &str, user_id: &str) -> Option<u32> {
        let g = self.guilds.get(guild_id)?;
        let m = g.members.get(user_id)?;
        g.roles.iter().filter(|r| m.roles.contains(&r.id) && r.color != 0).max_by_key(|r| r.position).map(|r| r.color)
    }

    pub fn channel(&self, id: &str) -> Option<&Channel> {
        self.channels.get(id)
    }

    /// A channel's title: "#name" in a guild, the other people in a direct message.
    pub fn channel_title(&self, c: &Channel) -> String {
        match c.kind {
            kind::DM => c.recipients.first().map(|u| self.name(&u.id, None)).unwrap_or_else(|| crate::i18n::t("Direct message").to_string()),
            kind::GROUP_DM => match c.name.as_deref().filter(|n| !n.is_empty()) {
                Some(n) => n.to_string(),
                None => {
                    let names: Vec<String> = c.recipients.iter().map(|u| self.name(&u.id, None)).collect();
                    if names.is_empty() { crate::i18n::t("Group").to_string() } else { names.join(", ") }
                }
            },
            kind::NOTES => crate::i18n::t("Personal notes").to_string(),
            _ => c.name.clone().unwrap_or_default(),
        }
    }

    pub fn guild_name(&self, id: &str) -> String {
        self.guilds.get(id).map(|g| g.props.name.clone()).unwrap_or_default()
    }

    /// Your permissions in a channel (all of them in direct messages).
    pub fn permissions(&self, channel_id: &str) -> u64 {
        let Some(c) = self.channels.get(channel_id) else { return 0 };
        let Some(gid) = c.guild_id.clone() else { return perm::ALL };
        let Some(g) = self.guilds.get(&gid) else { return 0 };
        if g.props.owner_id.as_deref() == Some(self.me.id.as_str()) {
            return perm::ALL;
        }
        let my_roles: Vec<String> = g.members.get(&self.me.id).map(|m| m.roles.clone()).unwrap_or_default();
        let mut p = g.roles.iter().find(|r| r.id == gid).map(|r| r.perms()).unwrap_or(0);
        for r in &g.roles {
            if my_roles.contains(&r.id) {
                p |= r.perms();
            }
        }
        if p & perm::ADMINISTRATOR != 0 {
            return perm::ALL;
        }
        // Threads take their parent's overwrites.
        let target = if c.is_thread() { c.parent_id.as_deref().and_then(|p| self.channels.get(p)).unwrap_or(c) } else { c };
        let ow = &target.permission_overwrites;
        let num = |s: &str| s.parse::<u64>().unwrap_or(0);
        if let Some(o) = ow.iter().find(|o| o.id == gid) {
            p = (p & !num(&o.deny)) | num(&o.allow);
        }
        let (mut allow, mut deny) = (0u64, 0u64);
        for o in ow.iter().filter(|o| o.kind == 0 && my_roles.contains(&o.id)) {
            allow |= num(&o.allow);
            deny |= num(&o.deny);
        }
        p = (p & !deny) | allow;
        if let Some(o) = ow.iter().find(|o| o.kind == 1 && o.id == self.me.id) {
            p = (p & !num(&o.deny)) | num(&o.allow);
        }
        p
    }

    pub fn can(&self, channel_id: &str, bits: u64) -> bool {
        self.permissions(channel_id) & bits == bits
    }

    pub fn can_send(&self, channel_id: &str) -> bool {
        let thread = self.channels.get(channel_id).is_some_and(|c| c.is_thread());
        self.can(channel_id, if thread { perm::SEND_IN_THREADS } else { perm::SEND_MESSAGES })
    }

    fn settings_of(&self, guild_id: Option<&str>) -> Option<&GuildSettings> {
        self.gsettings.get(guild_id.unwrap_or(""))
    }

    fn mute_active(muted: bool, cfg: &Option<Value>) -> bool {
        if !muted {
            return false;
        }
        match cfg.as_ref().and_then(|c| c.get("end_time")).and_then(|e| e.as_str()) {
            Some(end) => crate::ui::util::parse_iso(end).is_none_or(|t| t > crate::data::now()),
            None => true,
        }
    }

    pub fn guild_muted(&self, guild_id: Option<&str>) -> bool {
        self.settings_of(guild_id).is_some_and(|s| Self::mute_active(s.muted, &s.mute_config))
    }

    pub fn channel_muted(&self, channel_id: &str) -> bool {
        let c = self.channels.get(channel_id);
        let gid = c.and_then(|c| c.guild_id.clone());
        let Some(set) = self.settings_of(gid.as_deref()) else { return false };
        let ov = set.channel_overrides.as_ref();
        let own = ov.and_then(|o| o.get(channel_id)).is_some_and(|o| Self::mute_active(o.muted, &o.mute_config));
        // A muted category mutes its channels.
        let parent = c.and_then(|c| c.parent_id.clone()).and_then(|p| ov.and_then(|o| o.get(&p)).map(|o| Self::mute_active(o.muted, &o.mute_config))).unwrap_or(false);
        own || parent
    }

    pub fn category_collapsed(&self, guild_id: &str, category_id: &str) -> bool {
        self.settings_of(Some(guild_id)).and_then(|s| s.channel_overrides.as_ref()).and_then(|o| o.get(category_id)).is_some_and(|o| o.collapsed)
    }

    /// The notification level that applies to a channel (0 all, 1 mentions, 2 nothing).
    pub fn notify_level(&self, channel_id: &str) -> i64 {
        let c = self.channels.get(channel_id);
        let gid = c.and_then(|c| c.guild_id.clone());
        if gid.is_none() {
            return notify_level::ALL;
        }
        let set = self.settings_of(gid.as_deref());
        let ov = set.and_then(|s| s.channel_overrides.as_ref());
        let pick = |id: Option<String>| id.and_then(|i| ov.and_then(|o| o.get(&i)).map(|o| o.message_notifications)).filter(|l| *l != notify_level::INHERIT);
        if let Some(l) = pick(Some(channel_id.to_string())) {
            return l;
        }
        if let Some(l) = pick(c.and_then(|c| c.parent_id.clone())) {
            return l;
        }
        match set.map(|s| s.message_notifications) {
            Some(l) if l != notify_level::INHERIT => l,
            // The guild's default: Fluxer's guilds default to mentions only for big ones; the
            // properties carry it as default_message_notifications when set.
            _ => notify_level::MENTIONS,
        }
    }

    pub fn last_message(&self, channel_id: &str) -> u64 {
        self.channels.get(channel_id).and_then(|c| c.last_message_id.as_deref()).map(sf).unwrap_or(0)
    }

    pub fn unread(&self, channel_id: &str) -> bool {
        let last = self.last_message(channel_id);
        if last == 0 {
            return false;
        }
        let read = self.read.get(channel_id).and_then(|r| r.last_message_id.as_deref()).map(sf);
        match read {
            Some(r) => last > r,
            // Never opened: unread only for direct messages (a guild's old channels aren't news).
            None => self.channels.get(channel_id).is_some_and(|c| c.is_private()),
        }
    }

    pub fn mentions(&self, channel_id: &str) -> i64 {
        self.read.get(channel_id).map(|r| r.mention_count).unwrap_or(0)
    }

    /// (unread, mentions) of a guild, leaving out muted channels for the dot.
    pub fn guild_unread(&self, guild_id: &str) -> (bool, i64) {
        let Some(g) = self.guilds.get(guild_id) else { return (false, 0) };
        let muted = self.guild_muted(Some(guild_id));
        let mut unread = false;
        let mut mentions = 0;
        for id in &g.channels {
            let Some(c) = self.channels.get(id) else { continue };
            // Threads count in their own lists; categories, links and forums have no messages.
            if !c.has_messages() || c.is_thread() {
                continue;
            }
            mentions += self.mentions(id);
            if !muted && !self.channel_muted(id) && self.unread(id) {
                unread = true;
            }
        }
        (unread, mentions)
    }

    /// Direct messages with something new: (channels unread, mentions).
    pub fn dm_unread(&self) -> (usize, i64) {
        let mut n = 0;
        let mut m = 0;
        for id in &self.private {
            if self.unread(id) && !self.channel_muted(id) {
                n += 1;
            }
            m += self.mentions(id);
        }
        (n, m)
    }

    /// Your roles in a guild.
    pub fn my_roles(&self, guild_id: &str) -> Vec<String> {
        self.member(guild_id, &self.me.id).map(|m| m.roles.clone()).unwrap_or_default()
    }

    /// Whether a message mentions you (directly, a role of yours, @everyone/@here unless suppressed).
    pub fn mentions_me(&self, m: &Message) -> bool {
        if m.mentions.iter().any(|u| u.id == self.me.id) {
            return true;
        }
        let gid = m.guild_id.clone().or_else(|| self.channels.get(&m.channel_id).and_then(|c| c.guild_id.clone()));
        let set = self.settings_of(gid.as_deref());
        if (m.mention_everyone || m.mention_here) && !set.is_some_and(|s| s.suppress_everyone) {
            return true;
        }
        if let Some(g) = gid {
            if !set.is_some_and(|s| s.suppress_roles) {
                let mine = self.my_roles(&g);
                if m.mention_roles.iter().any(|r| mine.contains(r)) {
                    return true;
                }
            }
        }
        false
    }

    /// Whether a new message should notify, as the notification settings say.
    pub fn should_notify(&self, m: &Message) -> bool {
        if m.author.id == self.me.id || m.flags & (1 << 12) != 0 && !self.mentions_me(m) {
            return false;
        }
        if self.relationships.get(&m.author.id).is_some_and(|r| r.kind == 2) {
            return false; // blocked
        }
        let c = self.channels.get(&m.channel_id);
        let private = c.is_some_and(|c| c.is_private()) || (m.guild_id.is_none() && c.is_none());
        if private {
            return !self.guild_muted(None) && !self.channel_muted(&m.channel_id);
        }
        let gid = m.guild_id.clone().or_else(|| c.and_then(|c| c.guild_id.clone()));
        let mention = self.mentions_me(m);
        if self.guild_muted(gid.as_deref()) || self.channel_muted(&m.channel_id) {
            return false;
        }
        match self.notify_level(&m.channel_id) {
            notify_level::ALL => true,
            notify_level::MENTIONS => mention,
            _ => false,
        }
    }

    pub fn typing_in(&self, channel_id: &str) -> Vec<String> {
        let now = crate::data::now();
        self.typing.get(channel_id).map(|v| v.iter().filter(|(u, t)| *t > now && *u != self.me.id).map(|(u, _)| u.clone()).collect()).unwrap_or_default()
    }

    pub fn status_of(&self, user_id: &str) -> String {
        if user_id == self.me.id {
            return if self.status.is_empty() { "online".into() } else { self.status.clone() };
        }
        self.presences.get(user_id).map(|p| p.status.clone()).unwrap_or_else(|| "offline".into())
    }

    /// Guild channels in list order: (category or None, channels under it), categories by position.
    pub fn guild_layout(&self, guild_id: &str) -> Vec<(Option<Channel>, Vec<Channel>)> {
        let Some(g) = self.guilds.get(guild_id) else { return vec![] };
        let all: Vec<&Channel> = g.channels.iter().filter_map(|id| self.channels.get(id)).filter(|c| !c.is_thread() && c.kind != kind::STAGE).collect();
        let order = |c: &&Channel| (if matches!(c.kind, kind::VOICE) { 1 } else { 0 }, c.position, sf(&c.id));
        let mut top: Vec<&Channel> = all.iter().copied().filter(|c| c.kind != kind::CATEGORY && c.parent_id.as_deref().is_none_or(|p| !all.iter().any(|x| x.id == p))).collect();
        top.sort_by_key(order);
        let mut cats: Vec<&Channel> = all.iter().copied().filter(|c| c.kind == kind::CATEGORY).collect();
        cats.sort_by_key(|c| (c.position, sf(&c.id)));
        let mut out = vec![(None, top.into_iter().cloned().collect::<Vec<_>>())];
        for cat in cats {
            let mut kids: Vec<&Channel> = all.iter().copied().filter(|c| c.parent_id.as_deref() == Some(cat.id.as_str()) && c.kind != kind::CATEGORY).collect();
            kids.sort_by_key(order);
            out.push((Some(cat.clone()), kids.into_iter().cloned().collect()));
        }
        out
    }

    /// Threads of a channel you can see (active ones FluxCtrl knows).
    pub fn threads_of(&self, channel_id: &str) -> Vec<Channel> {
        let mut v: Vec<Channel> = self.channels.values().filter(|c| c.is_thread() && c.parent_id.as_deref() == Some(channel_id) && !c.thread_metadata.as_ref().is_some_and(|m| m.archived)).cloned().collect();
        v.sort_by_key(|c| std::cmp::Reverse(c.last_message_id.as_deref().map(sf).unwrap_or(sf(&c.id))));
        v
    }

    /// Direct messages, newest activity first (pinned ones on top).
    pub fn private_sorted(&self) -> Vec<Channel> {
        let mut v: Vec<Channel> = self.private.iter().filter_map(|id| self.channels.get(id)).cloned().collect();
        v.sort_by_key(|c| (!self.pinned_dms.contains(&c.id), std::cmp::Reverse(c.last_message_id.as_deref().map(sf).unwrap_or(sf(&c.id)))));
        v
    }

    pub fn ordered_guilds(&self) -> Vec<String> {
        let mut v: Vec<String> = self.guild_order.iter().filter(|g| self.guilds.contains_key(*g)).cloned().collect();
        for g in self.guilds.keys() {
            if !v.contains(g) {
                v.push(g.clone());
            }
        }
        v
    }

    /// Custom emoji you can use: every guild's (Fluxer lets members use other guilds' emoji with
    /// USE_EXTERNAL_EMOJIS; FluxCtrl offers the current guild's first).
    pub fn emoji_sets(&self, current_guild: Option<&str>) -> Vec<(String, String, Vec<Emoji>)> {
        let mut out = vec![];
        let order = self.ordered_guilds();
        let mut ids: Vec<&String> = order.iter().collect();
        if let Some(c) = current_guild {
            ids.sort_by_key(|g| g.as_str() != c);
        }
        for id in ids {
            if let Some(g) = self.guilds.get(id) {
                if !g.emojis.is_empty() {
                    out.push((id.clone(), g.props.name.clone(), g.emojis.clone()));
                }
            }
        }
        out
    }


    // ------------------------------------------------------------------ writing

    fn add_user(&mut self, u: &User) {
        if u.id.is_empty() {
            return;
        }
        if u.id == self.me.id {
            return;
        }
        match self.users.get_mut(&u.id) {
            // A partial user from a member list may lack fields the full one had.
            Some(old) if u.username.is_empty() => {
                if old.avatar.is_none() {
                    old.avatar = u.avatar.clone();
                }
            }
            _ => {
                self.users.insert(u.id.clone(), u.clone());
            }
        }
    }

    fn add_member(&mut self, guild_id: &str, mut m: Member) {
        let Some(u) = m.user.clone() else { return };
        self.add_user(&u);
        if let Some(p) = m.presence.take() {
            if !p.status.is_empty() {
                let mut p = p;
                p.user = Some(User { id: u.id.clone(), ..Default::default() });
                self.presences.insert(u.id.clone(), p);
            }
        }
        if let Some(g) = self.guilds.get_mut(guild_id) {
            g.members.insert(u.id.clone(), m);
        }
    }

    fn put_channel(&mut self, c: Channel) {
        for u in &c.recipients {
            self.add_user(u);
        }
        if c.is_private() {
            if !self.private.contains(&c.id) {
                self.private.push(c.id.clone());
            }
        } else if let Some(g) = c.guild_id.as_ref().and_then(|g| self.guilds.get_mut(g)) {
            if !g.channels.contains(&c.id) {
                g.channels.push(c.id.clone());
            }
        }
        self.channels.insert(c.id.clone(), c);
    }

    fn guild_ready(&mut self, g: &GuildReady) {
        if g.unavailable {
            self.guilds.entry(g.id.clone()).or_default().unavailable = true;
            return;
        }
        // Replace roles, channels, emoji, stickers, voice states and threads; members add up.
        let old_members = self.guilds.get(&g.id).map(|x| x.members.clone()).unwrap_or_default();
        if let Some(old) = self.guilds.get(&g.id) {
            for c in &old.channels {
                self.channels.remove(c);
            }
        }
        let mut props = g.properties.clone().unwrap_or_default();
        if props.id.is_empty() {
            props.id = g.id.clone();
        }
        self.guilds.insert(g.id.clone(), Guild { props, roles: g.roles.clone(), emojis: g.emojis.clone(), stickers: g.stickers.clone(), members: old_members, member_count: g.member_count, online_count: g.online_count, unavailable: false, channels: vec![] });
        for c in g.channels.iter().chain(g.threads.iter()) {
            let mut c = c.clone();
            c.guild_id = Some(g.id.clone());
            self.put_channel(c);
        }
        for m in &g.members {
            self.add_member(&g.id, m.clone());
        }
        self.voice.retain(|_, v| {
            v.retain(|s| s.guild_id.as_deref() != Some(g.id.as_str()));
            !v.is_empty()
        });
        for vs in &g.voice_states {
            self.put_voice(vs.clone());
        }
        if !self.guild_order.contains(&g.id) {
            self.guild_order.push(g.id.clone());
        }
    }

    fn put_voice(&mut self, vs: VoiceState) {
        if let Some(m) = vs.member.clone() {
            if let Some(g) = vs.guild_id.clone() {
                self.add_member(&g, m);
            }
        }
        // Remove this connection wherever it was.
        for list in self.voice.values_mut() {
            list.retain(|s| !(s.connection_id == vs.connection_id && s.user_id == vs.user_id));
        }
        self.voice.retain(|_, v| !v.is_empty());
        if let Some(c) = vs.channel_id.clone() {
            self.voice.entry(c).or_default().push(vs);
        }
    }

    fn apply_order(&mut self) {
        // guild_folders: [{guild_ids: [...]}] in the order the person arranged them.
        let mut order: Vec<String> = vec![];
        if let Some(folders) = self.user_settings.get("guild_folders").and_then(|f| f.as_array()) {
            for f in folders {
                for id in f.get("guild_ids").and_then(|g| g.as_array()).into_iter().flatten() {
                    if let Some(id) = id.as_str() {
                        order.push(id.to_string());
                    }
                }
            }
        }
        if order.is_empty() {
            if let Some(pos) = self.user_settings.get("guild_positions").and_then(|f| f.as_array()) {
                order = pos.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
            }
        }
        for g in std::mem::take(&mut self.guild_order) {
            if !order.contains(&g) {
                order.push(g);
            }
        }
        self.guild_order = order;
    }

    pub fn apply_ready(&mut self, d: &Value) {
        let mut fresh = Store { conn: self.conn.clone(), ..Default::default() };
        fresh.me = de(&d["user"]);
        for u in d["users"].as_array().into_iter().flatten() {
            fresh.add_user(&de(u));
        }
        for g in d["guilds"].as_array().into_iter().flatten() {
            fresh.guild_ready(&de(g));
        }
        for c in d["private_channels"].as_array().into_iter().flatten() {
            fresh.put_channel(de(c));
        }
        for r in d["read_states"].as_array().into_iter().flatten() {
            let r: ReadState = de(r);
            fresh.read.insert(r.id.clone(), r);
        }
        for gs in d["user_guild_settings"].as_array().into_iter().flatten() {
            let gs: GuildSettings = de(gs);
            fresh.gsettings.insert(gs.guild_id.clone().unwrap_or_default(), gs);
        }
        for p in d["presences"].as_array().into_iter().flatten() {
            let p: Presence = de(p);
            if let Some(u) = &p.user {
                fresh.presences.insert(u.id.clone(), p.clone());
            }
        }
        for r in d["relationships"].as_array().into_iter().flatten() {
            let mut r: Relationship = de(r);
            if r.user.is_none() {
                r.user = fresh.users.get(&r.id).cloned();
            }
            fresh.relationships.insert(r.id.clone(), r);
        }
        if let Some(n) = d["notes"].as_object() {
            for (k, v) in n {
                fresh.notes.insert(k.clone(), v.as_str().unwrap_or_default().to_string());
            }
        }
        fresh.pinned_dms = d["pinned_dms"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect();
        fresh.user_settings = d["user_settings"].clone();
        fresh.status = d["sessions"].as_array().and_then(|a| a.first()).map(|x| s(x, "status")).filter(|x| !x.is_empty()).or_else(|| Some(s(&fresh.user_settings, "status"))).unwrap_or_default();
        fresh.apply_order();
        fresh.ready = true;
        *self = fresh;
    }

    /// Applies one dispatch and says what changed.
    pub fn apply(&mut self, t: &str, d: &Value) -> Vec<Event> {
        let mut ev = vec![];
        match t {
            "READY" => {
                self.apply_ready(d);
                ev.extend([Event::Session, Event::Guilds, Event::Channels(String::new()), Event::Unread, Event::Me, Event::Relationships]);
            }
            "GUILD_CREATE" | "GUILD_SYNC" => {
                let g: GuildReady = de(d);
                self.guild_ready(&g);
                ev.extend([Event::Guilds, Event::Channels(g.id.clone()), Event::Unread, Event::Members(g.id)]);
            }
            "GUILD_UPDATE" => {
                let p: GuildProps = de(d);
                if let Some(g) = self.guilds.get_mut(&p.id) {
                    g.props = p;
                }
                ev.push(Event::Guilds);
            }
            "GUILD_DELETE" => {
                let id = s(d, "id");
                if d["unavailable"].as_bool() == Some(true) {
                    if let Some(g) = self.guilds.get_mut(&id) {
                        g.unavailable = true;
                    }
                } else if let Some(g) = self.guilds.remove(&id) {
                    for c in g.channels {
                        self.channels.remove(&c);
                    }
                    self.guild_order.retain(|x| *x != id);
                }
                ev.extend([Event::Guilds, Event::Unread]);
            }
            "GUILD_ROLE_CREATE" | "GUILD_ROLE_UPDATE" => {
                let gid = s(d, "guild_id");
                let r: Role = de(&d["role"]);
                if let Some(g) = self.guilds.get_mut(&gid) {
                    g.roles.retain(|x| x.id != r.id);
                    g.roles.push(r);
                }
                ev.push(Event::Channels(gid));
            }
            "GUILD_ROLE_UPDATE_BULK" => {
                let gid = s(d, "guild_id");
                for r in d["roles"].as_array().into_iter().flatten() {
                    let r: Role = de(r);
                    if let Some(g) = self.guilds.get_mut(&gid) {
                        g.roles.retain(|x| x.id != r.id);
                        g.roles.push(r);
                    }
                }
                ev.push(Event::Channels(gid));
            }
            "GUILD_ROLE_DELETE" => {
                let gid = s(d, "guild_id");
                let rid = s(d, "role_id");
                if let Some(g) = self.guilds.get_mut(&gid) {
                    g.roles.retain(|x| x.id != rid);
                }
                ev.push(Event::Channels(gid));
            }
            "GUILD_EMOJIS_UPDATE" => {
                let gid = s(d, "guild_id");
                if let Some(g) = self.guilds.get_mut(&gid) {
                    g.emojis = de(&d["emojis"]);
                }
            }
            "GUILD_STICKERS_UPDATE" => {
                let gid = s(d, "guild_id");
                if let Some(g) = self.guilds.get_mut(&gid) {
                    g.stickers = de(&d["stickers"]);
                }
            }
            "CHANNEL_CREATE" | "CHANNEL_UPDATE" | "THREAD_CREATE" | "THREAD_UPDATE" => {
                let c: Channel = de(d);
                let gid = c.guild_id.clone().unwrap_or_default();
                // Keep what the update leaves out (last message of a thread update).
                let mut c = c;
                if c.last_message_id.is_none() {
                    c.last_message_id = self.channels.get(&c.id).and_then(|o| o.last_message_id.clone());
                }
                self.put_channel(c);
                ev.extend([Event::Channels(gid), Event::Unread]);
            }
            "CHANNEL_UPDATE_BULK" => {
                for c in d["channels"].as_array().into_iter().flatten() {
                    let c: Channel = de(c);
                    self.put_channel(c);
                }
                ev.extend([Event::Channels(s(d, "guild_id")), Event::Unread]);
            }
            "CHANNEL_DELETE" | "THREAD_DELETE" => {
                let id = s(d, "id");
                if let Some(c) = self.channels.remove(&id) {
                    if let Some(g) = c.guild_id.as_ref().and_then(|g| self.guilds.get_mut(g)) {
                        g.channels.retain(|x| *x != id);
                    }
                }
                self.private.retain(|x| *x != id);
                ev.extend([Event::Channels(s(d, "guild_id")), Event::Unread]);
            }
            "THREAD_LIST_SYNC" => {
                for c in d["threads"].as_array().into_iter().flatten() {
                    self.put_channel(de(c));
                }
                ev.push(Event::Channels(s(d, "guild_id")));
            }
            "CHANNEL_RECIPIENT_ADD" | "CHANNEL_RECIPIENT_REMOVE" => {
                let cid = s(d, "channel_id");
                let u: User = de(&d["user"]);
                self.add_user(&u);
                if let Some(c) = self.channels.get_mut(&cid) {
                    c.recipients.retain(|x| x.id != u.id);
                    if t == "CHANNEL_RECIPIENT_ADD" {
                        c.recipients.push(u);
                    }
                }
                ev.push(Event::Channels(String::new()));
            }
            "GUILD_MEMBER_ADD" | "GUILD_MEMBER_UPDATE" => {
                let gid = s(d, "guild_id");
                let m: Member = de(d);
                let me = m.user.as_ref().is_some_and(|u| u.id == self.me.id);
                self.add_member(&gid, m);
                if t == "GUILD_MEMBER_ADD" {
                    if let Some(g) = self.guilds.get_mut(&gid) {
                        g.member_count += 1;
                    }
                }
                ev.push(Event::Members(gid.clone()));
                if me {
                    ev.push(Event::Channels(gid));
                }
            }
            "GUILD_MEMBER_REMOVE" => {
                let gid = s(d, "guild_id");
                let uid = s(&d["user"], "id");
                if let Some(g) = self.guilds.get_mut(&gid) {
                    g.members.remove(&uid);
                    g.member_count = (g.member_count - 1).max(0);
                }
                ev.push(Event::Members(gid));
            }
            "GUILD_MEMBERS_CHUNK" => {
                let gid = s(d, "guild_id");
                for m in d["members"].as_array().into_iter().flatten() {
                    self.add_member(&gid, de(m));
                }
                for p in d["presences"].as_array().into_iter().flatten() {
                    let p: Presence = de(p);
                    if let Some(u) = &p.user {
                        self.presences.insert(u.id.clone(), p.clone());
                    }
                }
                ev.push(Event::Members(gid));
            }
            "GUILD_MEMBER_LIST_UPDATE" => {
                let gid = s(d, "guild_id");
                let lid = s(d, "id");
                {
                    let entry = self.member_lists.entry(lid).or_default();
                    entry.0 = d["groups"].as_array().cloned().unwrap_or_default();
                    for op in d["ops"].as_array().into_iter().flatten() {
                        let range: Vec<usize> = op["range"].as_array().into_iter().flatten().filter_map(|x| x.as_u64().map(|n| n as usize)).collect();
                        let items = op["items"].as_array().cloned().unwrap_or_default();
                        if let [a, b] = range[..] {
                            if entry.1.len() < a {
                                entry.1.resize(a, Value::Null);
                            }
                            let end = (b + 1).min(entry.1.len()).max(a);
                            entry.1.splice(a..end, items);
                        }
                    }
                    let total: usize = d["member_count"].as_u64().unwrap_or(0) as usize + entry.0.len();
                    if total > 0 && entry.1.len() > total {
                        entry.1.truncate(total);
                    }
                }
                for op in d["ops"].as_array().into_iter().flatten() {
                    for item in op["items"].as_array().into_iter().flatten() {
                        if item.get("member").is_some() {
                            self.add_member(&gid, de(&item["member"]));
                        }
                    }
                }
                if let Some(g) = self.guilds.get_mut(&gid) {
                    if let Some(n) = d["online_count"].as_i64() {
                        g.online_count = n;
                    }
                }
                ev.push(Event::Members(gid));
            }
            "PRESENCE_UPDATE" => {
                let p: Presence = de(d);
                if let Some(u) = p.user.clone() {
                    if !u.username.is_empty() {
                        self.add_user(&u);
                    }
                    let id = u.id.clone();
                    self.presences.insert(id.clone(), p);
                    ev.push(Event::Presence(id));
                }
            }
            "USER_UPDATE" => {
                let u: User = de(d);
                if u.id == self.me.id {
                    let email = self.me.email.clone();
                    self.me = u;
                    if self.me.email.is_none() {
                        self.me.email = email;
                    }
                    ev.push(Event::Me);
                } else {
                    self.add_user(&u);
                }
            }
            "USER_SETTINGS_UPDATE" => {
                if let (Some(o), Some(n)) = (self.user_settings.as_object_mut(), d.as_object()) {
                    for (k, v) in n {
                        o.insert(k.clone(), v.clone());
                    }
                } else {
                    self.user_settings = d.clone();
                }
                if let Some(st) = d["status"].as_str() {
                    self.status = st.to_string();
                }
                self.apply_order();
                ev.extend([Event::Me, Event::Guilds]);
            }
            "USER_GUILD_SETTINGS_UPDATE" => {
                let gs: GuildSettings = de(d);
                let key = gs.guild_id.clone().unwrap_or_default();
                if self.gsettings.get(&key).is_none_or(|o| o.version <= gs.version) {
                    self.gsettings.insert(key.clone(), gs);
                }
                ev.extend([Event::Unread, Event::Channels(key)]);
            }
            "USER_NOTE_UPDATE" => {
                self.notes.insert(s(d, "id"), s(d, "note"));
                ev.push(Event::Me);
            }
            "USER_PINNED_DMS_UPDATE" => {
                self.pinned_dms = d.as_array().or_else(|| d["pinned_dms"].as_array()).into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect();
                ev.push(Event::Channels(String::new()));
            }
            "RELATIONSHIP_ADD" | "RELATIONSHIP_UPDATE" => {
                let mut r: Relationship = de(d);
                if let Some(u) = &r.user {
                    self.add_user(u);
                } else {
                    r.user = self.users.get(&r.id).cloned();
                }
                self.relationships.insert(r.id.clone(), r);
                ev.push(Event::Relationships);
            }
            "RELATIONSHIP_REMOVE" => {
                self.relationships.remove(&s(d, "id"));
                ev.push(Event::Relationships);
            }
            "MESSAGE_CREATE" => {
                let m: Message = de(d);
                self.add_user(&m.author);
                for u in m.mentions.iter().chain(m.users.iter()) {
                    self.add_user(u);
                }
                if let (Some(g), Some(mem)) = (m.guild_id.clone(), m.member.clone()) {
                    let mut mem = mem;
                    mem.user = Some(m.author.clone());
                    self.add_member(&g, mem);
                }
                if let Some(c) = self.channels.get_mut(&m.channel_id) {
                    c.last_message_id = Some(m.id.clone());
                }
                self.previews.insert(m.channel_id.clone(), m.clone());
                // Your own message reads the channel.
                if m.author.id == self.me.id {
                    let r = self.read.entry(m.channel_id.clone()).or_insert_with(|| ReadState { id: m.channel_id.clone(), ..Default::default() });
                    r.last_message_id = Some(m.id.clone());
                    r.mention_count = 0;
                } else if self.mentions_me(&m) {
                    let r = self.read.entry(m.channel_id.clone()).or_insert_with(|| ReadState { id: m.channel_id.clone(), ..Default::default() });
                    r.mention_count += 1;
                }
                // Typing stops with the message.
                if let Some(v) = self.typing.get_mut(&m.channel_id) {
                    v.retain(|(u, _)| *u != m.author.id);
                }
                ev.extend([Event::Unread, Event::Typing(m.channel_id.clone())]);
                ev.push(Event::Messages(Rc::new((t.to_string(), m.channel_id.clone(), d.clone()))));
            }
            "MESSAGE_UPDATE" | "MESSAGE_DELETE" | "MESSAGE_DELETE_BULK" | "MESSAGE_REACTION_ADD" | "MESSAGE_REACTION_REMOVE" | "MESSAGE_REACTION_REMOVE_ALL" | "MESSAGE_REACTION_REMOVE_EMOJI" | "CHANNEL_PINS_UPDATE" | "MESSAGE_POLL_VOTE_ADD" | "MESSAGE_POLL_VOTE_REMOVE" => {
                let cid = s(d, "channel_id");
                if t == "MESSAGE_UPDATE" {
                    if let Some(a) = d.get("author") {
                        self.add_user(&de(a));
                    }
                    let id = s(d, "id");
                    if self.previews.get(&cid).is_some_and(|m| m.id == id) && d.get("content").is_some() {
                        self.previews.insert(cid.clone(), de(d));
                    }
                }
                if t == "MESSAGE_DELETE" && self.previews.get(&cid).is_some_and(|m| m.id == s(d, "id")) {
                    self.previews.remove(&cid);
                }
                if t == "CHANNEL_PINS_UPDATE" {
                    if let Some(c) = self.channels.get_mut(&cid) {
                        c.last_pin_timestamp = d["last_pin_timestamp"].as_str().map(str::to_string);
                    }
                }
                ev.push(Event::Messages(Rc::new((t.to_string(), cid, d.clone()))));
            }
            "MESSAGE_ACK" => {
                let cid = s(d, "channel_id");
                let r = self.read.entry(cid.clone()).or_insert_with(|| ReadState { id: cid.clone(), ..Default::default() });
                r.last_message_id = d["message_id"].as_str().map(str::to_string);
                r.mention_count = d["mention_count"].as_i64().unwrap_or(0);
                ev.push(Event::Unread);
                ev.push(Event::Messages(Rc::new((t.to_string(), cid, d.clone()))));
            }
            "CHANNEL_PINS_ACK" => {}
            "TYPING_START" => {
                let cid = s(d, "channel_id");
                let uid = s(d, "user_id");
                if let (Some(g), Some(m)) = (d["guild_id"].as_str(), d.get("member")) {
                    let mut m: Member = de(m);
                    if m.user.is_none() {
                        m.user = Some(User { id: uid.clone(), ..Default::default() });
                    }
                    if m.user.as_ref().is_some_and(|u| !u.username.is_empty()) {
                        self.add_member(g, m);
                    }
                }
                let until = crate::data::now() + 10;
                let v = self.typing.entry(cid.clone()).or_default();
                v.retain(|(u, _)| *u != uid);
                v.push((uid, until));
                ev.push(Event::Typing(cid));
            }
            "PASSIVE_UPDATES" => {
                if let Some(ch) = d["channels"].as_object() {
                    for (cid, last) in ch {
                        if let Some(c) = self.channels.get_mut(cid) {
                            c.last_message_id = last.as_str().map(str::to_string);
                        }
                    }
                }
                for vs in d["voice_states"].as_array().into_iter().flatten() {
                    self.put_voice(de(vs));
                }
                ev.extend([Event::Unread, Event::Voice(String::new())]);
            }
            "VOICE_STATE_UPDATE" => {
                let vs: VoiceState = de(d);
                let c = vs.channel_id.clone().unwrap_or_default();
                self.put_voice(vs);
                ev.push(Event::Voice(c));
            }
            "CALL_CREATE" | "CALL_UPDATE" => {
                let cid = s(d, "channel_id");
                for vs in d["voice_states"].as_array().into_iter().flatten() {
                    self.put_voice(de(vs));
                }
                self.calls.insert(cid.clone(), d.clone());
                ev.push(Event::Voice(cid));
            }
            "CALL_DELETE" => {
                let cid = s(d, "channel_id");
                self.calls.remove(&cid);
                if d["unavailable"].as_bool() != Some(true) {
                    self.voice.remove(&cid);
                }
                ev.push(Event::Voice(cid));
            }
            "SESSIONS_REPLACE" => {
                if let Some(st) = d.as_array().and_then(|a| a.first()).map(|x| s(x, "status")) {
                    if !st.is_empty() {
                        self.status = st;
                        ev.push(Event::Me);
                    }
                }
            }
            _ => {}
        }
        ev
    }
}

/// Applies a dispatch on the main thread and tells the screens.
pub fn dispatch(t: &str, d: &Value) {
    let evs = with_mut(|s| s.apply(t, d));
    for e in evs {
        events::emit(&e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Me (1), a guild (g) with a category (c0) holding #general (c1), a direct message (d1).
    fn store(settings: Value) -> Store {
        let mut s = Store::default();
        s.me.id = "1".into();
        for c in [json!({"id": "c0", "type": 4, "guild_id": "g"}), json!({"id": "c1", "type": 0, "guild_id": "g", "parent_id": "c0"}), json!({"id": "d1", "type": 1})] {
            let c: Channel = serde_json::from_value(c).unwrap();
            s.channels.insert(c.id.clone(), c);
        }
        let mut g = Guild::default();
        g.members.insert("1".into(), Member { roles: vec!["r1".into()], ..Member::default() });
        s.guilds.insert("g".into(), g);
        for (k, v) in settings.as_object().unwrap() {
            s.gsettings.insert(k.clone(), serde_json::from_value(v.clone()).unwrap());
        }
        s
    }

    fn msg(channel: &str, extra: Value) -> Message {
        let mut m = json!({"id": "9", "channel_id": channel, "author": {"id": "2"}, "content": "hi"});
        for (k, v) in extra.as_object().unwrap() {
            m[k] = v.clone();
        }
        serde_json::from_value(m).unwrap()
    }

    #[test]
    fn direct_messages_notify_unless_muted() {
        let s = store(json!({}));
        assert!(s.should_notify(&msg("d1", json!({}))));
        // My own message, and one sent silently.
        assert!(!s.should_notify(&msg("d1", json!({"author": {"id": "1"}}))));
        assert!(!s.should_notify(&msg("d1", json!({"flags": 4096}))));
        let s = store(json!({"": {"channel_overrides": {"d1": {"muted": true}}}}));
        assert!(!s.should_notify(&msg("d1", json!({}))));
        // A mute that has run out no longer counts; one that runs on does.
        let s = store(json!({"": {"channel_overrides": {"d1": {"muted": true, "mute_config": {"end_time": "2020-01-01T00:00:00.000Z"}}}}}));
        assert!(s.should_notify(&msg("d1", json!({}))));
        let s = store(json!({"": {"channel_overrides": {"d1": {"muted": true, "mute_config": {"end_time": "2999-01-01T00:00:00.000Z"}}}}}));
        assert!(!s.should_notify(&msg("d1", json!({}))));
        // Someone I blocked.
        let mut s = store(json!({}));
        s.relationships.insert("2".into(), Relationship { id: "2".into(), kind: 2, ..Relationship::default() });
        assert!(!s.should_notify(&msg("d1", json!({}))));
    }

    #[test]
    fn a_community_notifies_for_mentions_unless_set_otherwise() {
        let me = json!({"mentions": [{"id": "1"}]});
        let s = store(json!({}));
        assert!(!s.should_notify(&msg("c1", json!({}))));
        assert!(s.should_notify(&msg("c1", me.clone())));
        assert!(s.should_notify(&msg("c1", json!({"mention_roles": ["r1"]}))));
        assert!(!s.should_notify(&msg("c1", json!({"mention_roles": ["r2"]}))));
        assert!(s.should_notify(&msg("c1", json!({"mention_everyone": true}))));
        // @everyone and roles switched off; my name still counts.
        let s = store(json!({"g": {"message_notifications": 1, "suppress_everyone": true, "suppress_roles": true}}));
        assert!(!s.should_notify(&msg("c1", json!({"mention_everyone": true}))));
        assert!(!s.should_notify(&msg("c1", json!({"mention_roles": ["r1"]}))));
        assert!(s.should_notify(&msg("c1", me.clone())));
        // Everything, nothing, and a channel or category that decides for itself.
        assert!(store(json!({"g": {"message_notifications": 0}})).should_notify(&msg("c1", json!({}))));
        assert!(!store(json!({"g": {"message_notifications": 2}})).should_notify(&msg("c1", me.clone())));
        assert!(store(json!({"g": {"message_notifications": 2, "channel_overrides": {"c1": {"message_notifications": 0}}}})).should_notify(&msg("c1", json!({}))));
        assert!(store(json!({"g": {"message_notifications": 2, "channel_overrides": {"c0": {"message_notifications": 0}, "c1": {"message_notifications": 3}}}})).should_notify(&msg("c1", json!({}))));
        // Muted: the community, the channel or its category, whatever the message says.
        for muted in [json!({"muted": true}), json!({"channel_overrides": {"c1": {"muted": true}}}), json!({"channel_overrides": {"c0": {"muted": true}}})] {
            assert!(!store(json!({"g": muted})).should_notify(&msg("c1", me.clone())));
        }
    }

    #[test]
    fn unread() {
        let mut s = store(json!({}));
        for (id, last) in [("c1", "200"), ("d1", "200")] {
            s.channels.get_mut(id).unwrap().last_message_id = Some(last.into());
        }
        // Never opened: news in a direct message, not in a community's old channel.
        assert!(s.unread("d1") && !s.unread("c1"));
        for (read, want) in [("199", true), ("200", false)] {
            s.read.insert("c1".into(), ReadState { last_message_id: Some(read.into()), ..ReadState::default() });
            assert_eq!(s.unread("c1"), want);
        }
    }
}
