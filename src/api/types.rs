// SPDX-License-Identifier: GPL-3.0-only
//! The objects of Fluxer's API that FluxCtrl reads, as the documentation describes them. Every
//! field is optional on the way in: a missing one takes its default instead of failing the whole
//! object.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct User {
    pub id: String,
    pub username: String,
    pub discriminator: String,
    pub global_name: Option<String>,
    pub avatar: Option<String>,
    pub avatar_color: Option<u32>,
    pub bot: bool,
    pub system: bool,
    pub flags: u64,
    // The private representation (Ready's user):
    pub email: Option<String>,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
    pub banner: Option<String>,
    pub mfa_enabled: bool,
    pub verified: bool,
}

impl User {
    pub fn display(&self) -> String {
        match self.global_name.as_deref().filter(|n| !n.trim().is_empty()) {
            Some(n) => n.to_string(),
            None if !self.username.is_empty() => self.username.clone(),
            None => crate::i18n::t("Unknown user").to_string(),
        }
    }
    /// "alex" or "alex#0042" when the instance shows tags.
    pub fn tag(&self) -> String {
        if self.discriminator.is_empty() || self.discriminator == "0" || self.discriminator == "0000" {
            self.username.clone()
        } else {
            format!("{}#{}", self.username, self.discriminator)
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Role {
    pub id: String,
    pub name: String,
    pub color: u32,
    pub position: i64,
    pub hoist: bool,
    pub permissions: String,
    pub mentionable: bool,
}

impl Role {
    pub fn perms(&self) -> u64 {
        self.permissions.parse().unwrap_or(0)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Member {
    pub user: Option<User>,
    pub nick: Option<String>,
    pub avatar: Option<String>,
    pub roles: Vec<String>,
    pub joined_at: Option<String>,
    pub communication_disabled_until: Option<String>,
    pub guild_id: Option<String>,
    pub presence: Option<Presence>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Overwrite {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: i64,
    pub allow: String,
    pub deny: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ThreadMetadata {
    pub archived: bool,
    pub locked: bool,
    pub auto_archive_duration: Option<i64>,
    pub archive_timestamp: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Channel {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: i64,
    pub guild_id: Option<String>,
    pub name: Option<String>,
    pub topic: Option<String>,
    pub url: Option<String>,
    pub icon: Option<String>,
    pub owner_id: Option<String>,
    pub position: i64,
    pub parent_id: Option<String>,
    pub last_message_id: Option<String>,
    pub last_pin_timestamp: Option<String>,
    pub permission_overwrites: Vec<Overwrite>,
    pub recipients: Vec<User>,
    pub nsfw: bool,
    pub rate_limit_per_user: i64,
    pub thread_metadata: Option<ThreadMetadata>,
    pub message_count: Option<i64>,
    pub member_count: Option<i64>,
    pub user_limit: Option<i64>,
    pub rtc_p2p: bool,
    pub flags: u64,
    pub nicks: Option<std::collections::HashMap<String, String>>,
    /// A forum's tags, and the ones on a post.
    pub available_tags: Option<Vec<ForumTag>>,
    pub applied_tags: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ForumTag {
    pub id: String,
    pub name: String,
    pub moderated: bool,
    pub emoji_id: Option<String>,
    pub emoji_name: Option<String>,
}

/// A forum whose posts need a tag (a channel flag).
pub const REQUIRE_TAG: u64 = 1 << 4;

pub mod kind {
    pub const TEXT: i64 = 0;
    pub const DM: i64 = 1;
    pub const VOICE: i64 = 2;
    pub const GROUP_DM: i64 = 3;
    pub const CATEGORY: i64 = 4;
    pub const ANNOUNCEMENT: i64 = 5;
    pub const ANNOUNCEMENT_THREAD: i64 = 10;
    pub const PUBLIC_THREAD: i64 = 11;
    pub const PRIVATE_THREAD: i64 = 12;
    pub const STAGE: i64 = 13;
    pub const FORUM: i64 = 15;
    pub const MEDIA: i64 = 16;
    pub const LINK: i64 = 998;
    pub const NOTES: i64 = 999;
}

impl Channel {
    pub fn is_thread(&self) -> bool {
        matches!(self.kind, kind::ANNOUNCEMENT_THREAD | kind::PUBLIC_THREAD | kind::PRIVATE_THREAD)
    }
    pub fn is_private(&self) -> bool {
        matches!(self.kind, kind::DM | kind::GROUP_DM | kind::NOTES)
    }
    /// Has a message list of its own.
    pub fn has_messages(&self) -> bool {
        matches!(self.kind, kind::TEXT | kind::DM | kind::VOICE | kind::GROUP_DM | kind::ANNOUNCEMENT | kind::ANNOUNCEMENT_THREAD | kind::PUBLIC_THREAD | kind::PRIVATE_THREAD | kind::NOTES)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Emoji {
    pub id: Option<String>,
    pub name: String,
    pub animated: bool,
    pub available: Option<bool>,
}

impl Emoji {
    /// The route form of a reaction: "name:id" for a custom emoji, the character otherwise.
    pub fn route(&self) -> String {
        match &self.id {
            Some(id) => format!("{}:{id}", self.name),
            None => self.name.clone(),
        }
    }
    pub fn same(&self, o: &Emoji) -> bool {
        match (&self.id, &o.id) {
            (Some(a), Some(b)) => a == b,
            (None, None) => self.name == o.name,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Sticker {
    pub id: String,
    pub name: String,
    pub format_type: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Attachment {
    pub id: String,
    pub filename: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub content_type: Option<String>,
    pub size: u64,
    pub url: Option<String>,
    pub proxy_url: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub flags: u64,
    pub duration: Option<f64>,
    pub expired: bool,
}

impl Attachment {
    pub fn is_image(&self) -> bool {
        self.content_type.as_deref().is_some_and(|c| c.starts_with("image/")) && self.width.is_some()
    }
    pub fn is_video(&self) -> bool {
        self.content_type.as_deref().is_some_and(|c| c.starts_with("video/"))
    }
    pub fn is_audio(&self) -> bool {
        self.content_type.as_deref().is_some_and(|c| c.starts_with("audio/"))
    }
    pub fn spoiler(&self) -> bool {
        self.flags & (1 << 3) != 0 || self.filename.starts_with("SPOILER_")
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EmbedMedia {
    pub url: String,
    pub proxy_url: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EmbedNamed {
    pub name: Option<String>,
    pub text: Option<String>,
    pub url: Option<String>,
    pub value: Option<String>,
    pub inline: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Embed {
    #[serde(rename = "type")]
    pub kind: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub url: Option<String>,
    pub color: Option<u32>,
    pub author: Option<EmbedNamed>,
    pub provider: Option<EmbedNamed>,
    pub footer: Option<EmbedNamed>,
    pub fields: Vec<EmbedNamed>,
    pub thumbnail: Option<EmbedMedia>,
    pub image: Option<EmbedMedia>,
    pub video: Option<EmbedMedia>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Reaction {
    pub emoji: Emoji,
    pub count: i64,
    pub me: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MessageReference {
    pub channel_id: Option<String>,
    pub message_id: Option<String>,
    pub guild_id: Option<String>,
    #[serde(rename = "type")]
    pub kind: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Message {
    pub id: String,
    pub channel_id: String,
    pub guild_id: Option<String>,
    pub author: User,
    pub member: Option<Member>,
    pub webhook_id: Option<String>,
    #[serde(rename = "type")]
    pub kind: i64,
    pub flags: u64,
    pub content: String,
    pub timestamp: String,
    pub edited_timestamp: Option<String>,
    pub pinned: bool,
    pub mention_everyone: bool,
    pub mention_here: bool,
    pub mentions: Vec<User>,
    pub mention_roles: Vec<String>,
    pub users: Vec<User>,
    pub embeds: Vec<Embed>,
    pub attachments: Vec<Attachment>,
    pub stickers: Vec<Sticker>,
    pub reactions: Vec<Reaction>,
    pub message_reference: Option<MessageReference>,
    pub referenced_message: Option<Box<Message>>,
    pub message_snapshots: Vec<Value>,
    pub nonce: Option<Value>,
    pub thread: Option<Channel>,
    pub call: Option<Value>,
    pub poll: Option<Value>,
}

pub mod mtype {
    pub const DEFAULT: i64 = 0;
    pub const RECIPIENT_ADD: i64 = 1;
    pub const RECIPIENT_REMOVE: i64 = 2;
    pub const CALL: i64 = 3;
    pub const NAME_CHANGE: i64 = 4;
    pub const ICON_CHANGE: i64 = 5;
    pub const PINNED: i64 = 6;
    pub const USER_JOIN: i64 = 7;
    pub const THREAD_CREATED: i64 = 18;
    pub const REPLY: i64 = 19;
    pub const THREAD_STARTER: i64 = 21;
}

impl Message {
    pub fn is_system(&self) -> bool {
        !matches!(self.kind, mtype::DEFAULT | mtype::REPLY)
    }
    pub fn ms(&self) -> i64 {
        super::snowflake_ms(&self.id)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomStatus {
    pub text: Option<String>,
    pub emoji_name: Option<String>,
    pub emoji_id: Option<String>,
    pub expires_at: Option<String>,
}

impl CustomStatus {
    /// "🥾 On the trail", or None when it's empty or over (the server keeps one that has ended).
    pub fn shown(&self) -> Option<String> {
        if self.expires_at.as_deref().and_then(crate::ui::util::parse_iso).is_some_and(|t| t <= crate::data::now()) {
            return None;
        }
        let emoji = self.emoji_name.clone().unwrap_or_default();
        // (A custom emoji only has its name here.)
        let emoji = if self.emoji_id.is_some() { format!(":{emoji}:") } else { emoji };
        let s = format!("{emoji} {}", self.text.as_deref().unwrap_or_default()).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
}

/// What someone is doing: 0 playing, 1 streaming, 2 listening, 3 watching, 5 competing.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Activity {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: i64,
    pub state: Option<String>,
    pub details: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Presence {
    pub user: Option<User>,
    pub status: String,
    pub mobile: bool,
    pub afk: bool,
    pub custom_status: Option<CustomStatus>,
    pub activities: Option<Vec<Activity>>,
    pub guild_id: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadState {
    pub id: String,
    pub mention_count: i64,
    pub last_message_id: Option<String>,
    pub last_pin_timestamp: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelOverride {
    pub collapsed: bool,
    pub message_notifications: i64,
    pub muted: bool,
    pub mute_config: Option<Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GuildSettings {
    pub guild_id: Option<String>,
    pub message_notifications: i64,
    pub muted: bool,
    pub mute_config: Option<Value>,
    pub mobile_push: bool,
    pub suppress_everyone: bool,
    pub suppress_roles: bool,
    pub hide_muted_channels: bool,
    pub channel_overrides: Option<std::collections::HashMap<String, ChannelOverride>>,
    pub version: i64,
}

pub mod notify_level {
    pub const ALL: i64 = 0;
    pub const MENTIONS: i64 = 1;
    pub const NOTHING: i64 = 2;
    pub const INHERIT: i64 = 3;
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Relationship {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: i64,
    pub user: Option<User>,
    pub nickname: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceState {
    pub guild_id: Option<String>,
    pub channel_id: Option<String>,
    pub user_id: Option<String>,
    pub connection_id: Option<String>,
    pub session_id: Option<String>,
    pub member: Option<Member>,
    pub self_mute: bool,
    pub self_deaf: bool,
    pub self_video: bool,
    pub mute: bool,
    pub deaf: bool,
    pub p2p: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GuildProps {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub banner: Option<String>,
    pub owner_id: Option<String>,
    pub description: Option<String>,
    pub features: Vec<String>,
    pub system_channel_id: Option<String>,
    pub rules_channel_id: Option<String>,
    pub afk_channel_id: Option<String>,
}

/// A guild in Ready, Guild Create and Guild Sync.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GuildReady {
    pub id: String,
    pub properties: Option<GuildProps>,
    pub roles: Vec<Role>,
    pub channels: Vec<Channel>,
    pub emojis: Vec<Emoji>,
    pub stickers: Vec<Sticker>,
    pub members: Vec<Member>,
    pub member_count: i64,
    pub online_count: i64,
    pub voice_states: Vec<VoiceState>,
    pub threads: Vec<Channel>,
    pub joined_at: Option<String>,
    pub unavailable: bool,
    pub visiting: bool,
}

/// GET /users/{id}/profile, loosely.
#[allow(dead_code)]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub user: User,
    pub user_profile: Option<Value>,
    pub guild_member: Option<Member>,
    pub mutual_guilds: Vec<Value>,
    pub mutual_friends: Vec<User>,
    pub premium_since: Option<String>,
}
