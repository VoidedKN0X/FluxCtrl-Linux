// SPDX-License-Identifier: GPL-3.0-only
//! The window's screens.

// The shared blurbar.rs is identical in every Ctrl app; not every app uses all of it.
pub mod aside;
pub mod calm;
pub mod inview;
pub mod menus;
pub mod pinch;
pub mod room;
mod title_slot;
pub mod unreadable;
#[allow(dead_code)]
pub mod blurbar;
pub mod release;
#[cfg(feature = "testhooks")]
pub mod soak;
#[cfg(feature = "testhooks")]
pub mod frametest;
pub mod call;
pub mod chat;
pub mod chats;
pub mod emoji;
pub mod friends;
pub mod guilds;
pub mod fit;
pub mod home;
pub mod images;
pub mod inbox;
pub mod draft;
pub mod cover;
pub mod covered;
pub mod quiet;
pub mod links;
pub mod lock;
pub mod login;
pub mod markdown;
pub mod members;
pub mod message;
pub mod msglist;
pub mod notif;
pub mod pins;
pub mod profile;
pub mod search;
pub mod settings;
pub mod threads;
pub mod unsent;
pub mod util;
pub mod viewer;
pub mod hint;
pub mod widgets;
pub mod window;
pub mod you;
