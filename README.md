# FluxCtrl for Linux phones

A native client for [Fluxer](https://fluxer.com), the free and open source chat platform for
friends, groups and communities, made for Linux phones (postmarketOS / Phosh, aarch64 Alpine). Rust
and GTK4/libadwaita in the Ctrl Tonal look, with its own green; no web view for the app itself. It
replaces the Fluxer Android and desktop (Electron) apps on the phone, for fluxer.com and for
self-hosted Fluxer servers.

FluxCtrl is an independent, clean implementation of a Fluxer client, written from Fluxer's public
API documentation (docs.fluxer.com: the HTTP API, the Gateway protocol, the media proxy, captcha and
push). It contains no code from Fluxer, whose server and apps are free software by their own authors
under the AGPL-3.0 (github.com/fluxerapp/fluxer). FluxCtrl is not made or endorsed by Fluxer;
"Fluxer" is used only to say what it connects to.

## Features

**Signing in**: fluxer.com or any self-hosted Fluxer (the instance is discovered from
`/.well-known/fluxer`, so its API, Gateway and media addresses, sign-in style (email or username),
limits and voice support are its own). Email or username and password; Fluxer's ALTCHA proof of work
is solved on the phone by itself, on all cores (no puzzle to click); second factor with an
authenticator code or a backup code; approving a sign-in from a new place by email (FluxCtrl waits
and continues by itself, with "send again"); creating an account (with the server's terms, date of
birth); password reset email. The session token lives only in the keyring.

**Chats**: direct messages and groups, newest first, pinned ones on top, with the latest message,
"typing…", unread marks and mention counts; mark read, mute (for 15 minutes to "until I turn it back
on"), pin to the top, close or leave. Friends with requests to accept or decline, waiting requests,
blocked people, adding friends by username; new direct messages and new groups, adding people to a
group.

**Communities**: your guilds in your own order (folders), with unread dots and mention counts;
channels by category (collapsible, collapsed categories still show what's new), text, announcement,
voice channels with who's in them, forums, link channels and the threads you joined; joining by
invite link, creating invite links, mark all read, leave; member lists from the Gateway (hoisted
roles, online, offline, more as you scroll, search), role colours, the owner's crown.

**Messages**: Fluxer's markdown (bold, italics, underline, strike, inline code and code blocks,
quotes, headings, small text, lists, spoilers, masked links), mentions of people, roles and channels
(tap to open), @everyone/@here, custom emoji (big when alone), timestamps (`<t:…>`), replies with the
original above (tap to jump there), forwarded messages, pictures (tap for full screen with pinch and
double-tap zoom), videos and audio in GTK's player, files to save, link previews and rich embeds with
their colour, stickers, polls with voting, reactions (tap to add or remove, emoji picker with your
communities' custom emoji, recent ones first), the thread started from a message, system messages
(joins, pins, calls, renames), day separators and a "NEW" line at the first unread message, and older
messages as you scroll up. Long press a message for: quick reactions, reply (mention the author or
not), edit, copy text, copy link, pin/unpin, start a thread, mark unread, save, delete.

**Writing**: a growing composer with files (pictures shown as you attach them, pasted pictures
too), replies and edits, the emoji picker, `:shortcodes:` turned into emoji, autocomplete for
@people (asking the Gateway for members FluxCtrl hasn't seen), @roles, @everyone, #channels and
:emoji:, typing indicators (can be turned off), Enter sends (optional), sending shows at once and is
confirmed by the server (a failed send gives the text back).

**More per channel**: pinned messages, search (in the channel, the community or everywhere, with
filters for pictures, files and links, as far as the server's search allows), threads (active and
archived, start, join, leave), forum posts (with their first message, new posts), member lists,
profiles, notification settings.

**People**: profiles with picture, display name and username, status and custom status, pronouns,
bio, their roles in the community, member since, communities you share, your private note, and
Message, Call, Add friend / Accept / Cancel / Remove, Block / Unblock.

**Inbox**: where you were mentioned in your communities, and your saved messages.

**Notifications** in the Ctrl style: one per channel (new messages add lines), with Mark as read
and Reply (opens the chat with the keyboard ready; not while the app lock is on), following your
notification settings on the server: per community (all messages / only mentions / nothing, mute
for a while, ignore @everyone and role mentions, push to phones), per channel and per conversation,
and for all direct messages. Incoming calls ring with the phone's ringtone (feedbackd) with Answer
and Decline. With the window closed, either:
- **Stay connected**: FluxCtrl keeps its Gateway connection in the background (it identifies without
  typing and presence traffic, reconnects at once after suspend or when the network comes back, and
  starts at login), or
- **Push through ntfy**: Fluxer's own UnifiedPush. FluxCtrl makes a P-256 key pair, registers an
  ntfy topic only this phone knows as an `android_unified_push` device, and opens each encrypted push
  itself (RFC 8291). With [NtfyCtrl](https://github.com/VoidedKN0X/NtfyCtrl-Linux) handed the topic,
  FluxCtrl doesn't run in the background at all: NtfyCtrl wakes it for each push. Fluxer itself
  decides what is pushed, and its "clear" pushes remove notifications you read elsewhere.

**Calls**: voice and video in direct messages, groups and voice channels, through Fluxer's LiveKit
servers: FluxCtrl joins through the Gateway and opens its call window (`fluxctrl-call`) with
everyone's camera or initials, who's speaking, microphone, camera (front/back), speaker and leave.
Calls in direct messages ring the others. A call in Fluxer's peer-to-peer mode is moved to LiveKit
when FluxCtrl joins (any participant may do that). Server-issued call encryption (`e2ee_key`) is
passed to LiveKit's E2EE when the engine supports it.

**Your account**: status (online, away, do not disturb, invisible), custom status, friends, sign out
(ends the session on the server).

**The series' usual**: app lock with its own PIN (PBKDF2, 600,000 rounds) and fingerprint (fprintd);
"Forgot PIN?" signs you out instead of opening the chats. Theme System/Light/Dark/Black, "Colour from
wallpaper" (the phone's accent colour, on by default), Reduce transparency, 24-hour clock, settings
backup and restore (never the sign-in, push keys, PIN or messages), You page, English, Dutch, French
and German, app-grid actions (Chats, Communities, Inbox), `--channel`, `--tab`, `--invite`.

## Install on the phone

```
sudo apk add gtk4.0 libadwaita gnome-keyring
tar xzf FluxCtrl-Linux-1.0.0-aarch64-alpine.tar.gz
cd FluxCtrl-Linux-1.0.0-aarch64-alpine
sh install.sh
```

Calls need the WebKitGTK with WebRTC that [ChatCtrl](https://github.com/VoidedKN0X/ChatCtrl-Linux)
installs in `/opt/chatctrl/webkit` (with `gst-plugins-good gst-plugins-bad`); everything else works
without it. `sh install.sh --uninstall` removes FluxCtrl.

## Build

Cross-compiled on a PC for aarch64 musl against a sysroot of the phone's libraries
(`scripts/make-sysroot.sh`; the call window also needs ChatCtrl's WebKit in the sysroot's
`/opt/chatctrl/webkit`): `sh scripts/build-phone.sh --release --bin fluxctrl`,
`sh scripts/build-phone.sh --release --features calls --bin fluxctrl-call`,
`sh scripts/make-release.sh` for the tarball, `scripts/install-phone.sh` to install over SSH.
Translations: `python3 -I scripts/i18n.py table . scripts/i18n-res` (tables from
`data/i18n/manual-*.json`). The icon: `python3 -I scripts/make-icon.py data/icons/com.vknxworks.FluxCtrl.png`.
`cargo test` checks the markdown, the ALTCHA solver, Web Push decryption (RFC 8291's own example)
and the emoji names.

## Testing hooks

`FLUXCTRL_TEST=1` runs a separate instance (app id `com.vknxworks.FluxCtrl.Test`, its own keyring
items, never at login); point `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME` and `HOME` at
temporary folders. `FLUXCTRL_LOGIN="<server> <login> <password>"` signs a test instance in by itself,
`FLUXCTRL_TAB=chats|communities|inbox`, `FLUXCTRL_PAGE=` steps separated by `;` (`you`, `settings`,
`settings:end`, `friends`, `newdm`, `join`, `emoji`, `guild:<id>`, `chat:<id>`, `members:<guild>`,
`profile:<user>`, `pins:<channel>`, `threads:<channel>`, `search:<guild>`, `notif:<guild>`,
`chansheet:<channel>`, `send:<channel>:<text>`, `menu:<channel>`, `react:<channel>:<emoji>`, `upload:<channel>:<file>`, `edit:<channel>:<text>`, `delete:<channel>`, `lockon`, `lockoff`,
`lockchange`), `FLUXCTRL_THEME`, `FLUXCTRL_PIN`, `FLUXCTRL_SNAPSHOT="file.png:ms;…"` (the window drawn
by FluxCtrl itself, on any display backend), `FLUXCTRL_CALL_DEBUG=1` (WebKit's inspector in the call
window). `fluxctrl --test-forget-keys` removes a test instance's keyring items.

`tools/fluxrec.py` records a session with a throwaway self-hosted Fluxer (HTTP answers and Gateway
frames) and `tools/fluxmock.py` replays it on `127.0.0.1` without a server, with a real ALTCHA
challenge at sign-in, messages, reactions and typing echoed back, and `/mock/say`, `/mock/typing`,
`/mock/ring` to make someone else write, type or call.

## Licence

GPL-3.0-only, like the other Ctrl apps. The call page bundles LiveKit's JavaScript client
(livekit-client, Apache-2.0, `data/licenses/LICENSE.livekit-client`); the emoji list comes from the
Unicode Consortium's emoji data (Unicode License v3, `data/licenses/UNICODE-LICENSE.txt`). Fluxer is
AGPL-3.0 software by its own authors; FluxCtrl only talks to it over its documented API.

## Not possible on Phosh

Passkeys (WebAuthn) can't be used for signing in on a Linux phone, and single sign-on happens in a
browser that can't hand the session back: accounts that only have those need a password or an
authenticator app set on the website. Profile pictures, banners and account security are edited on
the website (the You page links there). Notifications can't take a typed reply on Phosh, so Reply
opens the chat. Custom emoji inside a sentence show as `:name:` (a GTK label can't hold pictures in
its text); emoji on their own and in reactions show as pictures. Animated avatars, emoji and GIFs
show their first frame. Fluxer's peer-to-peer calls and stage channels aren't joined natively (a
peer-to-peer call is moved to LiveKit; stages are hidden, as Fluxer advises for clients without
them), screen sharing isn't offered, and calls need ChatCtrl's WebKitGTK with WebRTC because the
phone's own WebKitGTK and GStreamer have none; the call window is a window of its own. Push through
ntfy needs a public ntfy server that the Fluxer server can reach. Android's battery exemptions,
lock-screen-only notifications and per-channel notification sounds have no counterpart; Phosh
decides sound and vibration from each notification's urgency and category.
