# FluxCtrl for Linux phones

[![Tests](https://github.com/VoidedKN0X/FluxCtrl-Linux/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/VoidedKN0X/FluxCtrl-Linux/actions/workflows/ci.yml) [![Latest release](https://img.shields.io/github/v/release/VoidedKN0X/FluxCtrl-Linux?label=release)](https://github.com/VoidedKN0X/FluxCtrl-Linux/releases/latest) [![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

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

## Screenshots

<p>
  <img src="data/screenshots/1-chat.png" width="200" alt="A channel with replies, mentions, lists and reactions">
  <img src="data/screenshots/2-chats.png" width="200" alt="Direct and group chats">
  <img src="data/screenshots/3-community.png" width="200" alt="A community&#x27;s channels, threads and voice channels">
</p>

## Features

**Signing in**: fluxer.com or any self-hosted Fluxer (the instance is discovered from
`/.well-known/fluxer`, so its API, Gateway and media addresses, sign-in style (email or username),
limits and voice support are its own). Email or username and password; Fluxer's ALTCHA proof of work
is solved on the phone by itself, on all cores (no puzzle to click); second factor with an
authenticator code or a backup code; approving a sign-in from a new place by email (FluxCtrl waits
and continues by itself, with "send again"); creating an account (with the server's terms, date of
birth); password reset email. The session token lives only in the keyring; with the app lock
on it is encrypted there with the lock's key, so it can't be read before FluxCtrl was unlocked (push
notifications through ntfy still arrive; the live connection starts at the first unlock).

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
double-tap zoom, swipe to the next one; loaded always, not on mobile data, or only when tapped; JPEG XL pictures can't be shown), videos and audio in GTK's player, files to save, link previews and rich embeds with
their colour (their pictures load only through your instance's media proxy, never from the linked site), stickers, polls with voting, reactions (tap to add or remove, emoji picker with your
communities' custom emoji, recent ones first), the thread started from a message, system messages
(joins, pins, calls, renames), day separators and a "NEW" line at the first unread message, and older
messages as you scroll up. Long press a message for: quick reactions, reply (mention the author or
not), edit, copy text, copy link, pin/unpin, start a thread, mark unread, save, delete.

**Writing**: a growing composer with files (pictures shown as you attach them, pasted pictures
too), replies and edits, the emoji picker, `:shortcodes:` turned into emoji, autocomplete for
@people (asking the Gateway for members FluxCtrl hasn't seen), @roles, @everyone, #channels and
:emoji:, typing indicators (can be turned off), Enter sends (optional), sending shows at once and is
confirmed by the server (a failed send gives the text back), files marked as a spoiler, and the wait in slow-mode channels.

**More per channel**: pinned messages, search (in the channel, the community or everywhere, with
filters for pictures, files and links, as far as the server's search allows), threads (active and
archived, start, join, leave), forum posts (with their tags and first message, new posts), member lists,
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
"Forgot PIN?" asks for your phone's password, then signs you out instead of opening the chats. Theme System/Light/Dark/Black, "Colour from
wallpaper" (the phone's accent colour, on by default), Reduce transparency, 24-hour clock, settings
backup and restore (never the sign-in, push keys, PIN or messages), You page, English, Dutch, French
and German, app-grid actions (Chats, Communities, Inbox), `--channel`, `--tab`, `--invite`.

**Short vibrations** when you switch tabs, flip a switch, react to a message or type your PIN; a firmer one when you hold a chat, community, channel, thread or message, and after a wrong PIN. They follow the phone's own feedback setting (feedbackd): on silent nothing vibrates. The app has no switch of its own for them.

## Install on the phone

**With apk (recommended).** Add the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk) to the phone once (three commands, in its README), then:

```sh
sudo apk add fluxctrl
```

It installs in `/usr` with everything it needs, and updates with the rest of the system (`sudo apk upgrade`, or GNOME Software's updates).

**Or by hand, from a release:**

```
sudo apk add gtk4.0 libadwaita gnome-keyring
tar xzf FluxCtrl-Linux-<version>-aarch64-alpine.tar.gz
cd FluxCtrl-Linux-<version>-aarch64-alpine
sh install.sh
```

Calls need the WebKitGTK with WebRTC that [ChatCtrl](https://github.com/VoidedKN0X/ChatCtrl-Linux)
installs in `/opt/chatctrl/webkit` (with `gst-plugins-good gst-plugins-bad`); everything else works
without it. `sh install.sh --uninstall` removes FluxCtrl.

## Built by GitHub

**Built by GitHub, not on a personal computer.** Releases are built by [GitHub Actions](.github/workflows/ci.yml)
from the code in this repository, natively on aarch64 in Alpine edge, after the tests pass; the job that
builds has no secrets and the job that publishes runs none of the app's code.

**Check a download.** Compare `sha256sum FluxCtrl-Linux-<version>-aarch64-alpine.tar.gz` with the SHA-256 in
the release notes, and check where it was built with the [GitHub CLI](https://cli.github.com/):
`gh attestation verify FluxCtrl-Linux-<version>-aarch64-alpine.tar.gz -R VoidedKN0X/FluxCtrl-Linux --signer-workflow VoidedKN0X/ctrl-apk/.github/workflows/app-release.yml`
(the release workflow is shared by all Ctrl apps and lives in the Ctrl apk repository).

## Privacy

FluxCtrl has no server of its own and no analytics. It only talks to:

- **your Fluxer server**: its API, Gateway and media addresses
- **its LiveKit call server**, during a call
- **your ntfy server**, only when you turn on push

Pictures in link previews come through your Fluxer server, never from the linked site. The links on the
You page and the links you tap open in your browser.

## Security

Found a security problem? Please don't open a public issue: [report it privately](https://github.com/VoidedKN0X/FluxCtrl-Linux/security/advisories/new). [SECURITY.md](SECURITY.md) says what counts, which versions get fixes and how releases are built and protected.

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

Building from source and testing: see [DEVELOPMENT.md](DEVELOPMENT.md).

## Support the project

FluxCtrl is free and open source. If it's useful to you, you can support development on [GitHub Sponsors](https://github.com/sponsors/VoidedKN0X). Bugs and ideas are welcome in the [issue tracker](https://github.com/VoidedKN0X/FluxCtrl-Linux/issues). Starring the repo helps too.

## The Ctrl series

Native apps for self-hosted services and everyday tools, all with the same design. Most of them exist for Android and for Linux phones (postmarketOS / Phosh). The Android apps install from their Releases page or the [CtrlF-Droid](https://github.com/VoidedKN0X/CtrlF-Droid) F-Droid repo, the Linux apps with apk from the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk).

| App | What it's for | Android | Linux |
| --- | --- | --- | --- |
| AdCtrl | Control your AdGuard Home DNS server | [AdCtrl](https://github.com/VoidedKN0X/AdCtrl) | [AdCtrl-Linux](https://github.com/VoidedKN0X/AdCtrl-Linux) |
| ArrCtrl | Radarr, Sonarr, Prowlarr, Bazarr, qBittorrent, autobrr and Cleanuparr in one app | [ArrCtrl](https://github.com/VoidedKN0X/ArrCtrl) | [ArrCtrl-Linux](https://github.com/VoidedKN0X/ArrCtrl-Linux) |
| AskCtrl | Chat with Claude, OpenAI and your own AI servers, with your own keys | [AskCtrl](https://github.com/VoidedKN0X/AskCtrl) | [AskCtrl-Linux](https://github.com/VoidedKN0X/AskCtrl-Linux) |
| AuthCtrl | Offline two-factor authenticator with an encrypted vault | [AuthCtrl](https://github.com/VoidedKN0X/AuthCtrl) | [AuthCtrl-Linux](https://github.com/VoidedKN0X/AuthCtrl-Linux) |
| BeamCtrl | TV remote for phones with an IR blaster | [BeamCtrl](https://github.com/VoidedKN0X/BeamCtrl) | – |
| BinCtrl | Waste collection calendar for Belgium, with reminders | [BinCtrl](https://github.com/VoidedKN0X/BinCtrl) | [BinCtrl-Linux](https://github.com/VoidedKN0X/BinCtrl-Linux) |
| CallCtrl | Phone app: dialer, call history and in-call screen | [CallCtrl](https://github.com/VoidedKN0X/CallCtrl) | – |
| CameraCtrl | Private camera with RAW (DNG) on every lens | [CameraCtrl](https://github.com/VoidedKN0X/CameraCtrl) | [CameraCtrl-Linux](https://github.com/VoidedKN0X/CameraCtrl-Linux) |
| ChatCtrl | Matrix chat client for matrix.org and self-hosted Synapse | [ChatCtrl](https://github.com/VoidedKN0X/ChatCtrl) | [ChatCtrl-Linux](https://github.com/VoidedKN0X/ChatCtrl-Linux) |
| ClockCtrl | Alarms, timers, stopwatch and world clock | [ClockCtrl](https://github.com/VoidedKN0X/ClockCtrl) | [ClockCtrl-Linux](https://github.com/VoidedKN0X/ClockCtrl-Linux) |
| ContactCtrl | Contacts: browse, edit, import and export | [ContactCtrl](https://github.com/VoidedKN0X/ContactCtrl) | – |
| CordCtrl | Unofficial, native Discord client | [CordCtrl](https://github.com/VoidedKN0X/CordCtrl) | [CordCtrl-Linux](https://github.com/VoidedKN0X/CordCtrl-Linux) |
| CraftyCtrl | Manage Minecraft servers on Crafty Controller | [CraftyCtrl](https://github.com/VoidedKN0X/CraftyCtrl) | [CraftyCtrl-Linux](https://github.com/VoidedKN0X/CraftyCtrl-Linux) |
| DateCtrl | Calendar for the calendars on your phone and your accounts | [DateCtrl](https://github.com/VoidedKN0X/DateCtrl) | [DateCtrl-Linux](https://github.com/VoidedKN0X/DateCtrl-Linux) |
| DiagCtrl | Offline phone tests and reports | [DiagCtrl](https://github.com/VoidedKN0X/DiagCtrl) | – |
| DocCtrl | Private, offline viewer for PDFs, e-books and comics | [DocCtrl](https://github.com/VoidedKN0X/DocCtrl) | [DocCtrl-Linux](https://github.com/VoidedKN0X/DocCtrl-Linux) |
| FilesCtrl | File manager with NFS, SMB, SFTP, FTP and WebDAV | [FilesCtrl](https://github.com/VoidedKN0X/FilesCtrl) | [FilesCtrl-Linux](https://github.com/VoidedKN0X/FilesCtrl-Linux) |
| **FluxCtrl** (this app) | Native Fluxer chat client with voice and video calls | [FluxCtrl](https://github.com/VoidedKN0X/FluxCtrl) | [FluxCtrl-Linux](https://github.com/VoidedKN0X/FluxCtrl-Linux) |
| FrigateCtrl | Watch and review your Frigate NVR cameras | [FrigateCtrl](https://github.com/VoidedKN0X/FrigateCtrl) | [FrigateCtrl-Linux](https://github.com/VoidedKN0X/FrigateCtrl-Linux) |
| GalleryCtrl | Private, offline gallery with an encrypted vault | [GalleryCtrl](https://github.com/VoidedKN0X/GalleryCtrl) | [GalleryCtrl-Linux](https://github.com/VoidedKN0X/GalleryCtrl-Linux) |
| HomeCtrl | Native app for your Home Assistant | [HomeCtrl](https://github.com/VoidedKN0X/HomeCtrl) | [HomeCtrl-Linux](https://github.com/VoidedKN0X/HomeCtrl-Linux) |
| ImmichCtrl | Photos and backup for your Immich server | [ImmichCtrl](https://github.com/VoidedKN0X/ImmichCtrl) | [ImmichCtrl-Linux](https://github.com/VoidedKN0X/ImmichCtrl-Linux) |
| JellyCtrl | Movies, shows, music and Live TV from Jellyfin | [JellyCtrl](https://github.com/VoidedKN0X/JellyCtrl) | [JellyCtrl-Linux](https://github.com/VoidedKN0X/JellyCtrl-Linux) |
| LijnCtrl | Live De Lijn bus and tram departures | [LijnCtrl](https://github.com/VoidedKN0X/LijnCtrl) | [LijnCtrl-Linux](https://github.com/VoidedKN0X/LijnCtrl-Linux) |
| LinkCtrl | Connect your phone and computer (KDE Connect) | [LinkCtrl](https://github.com/VoidedKN0X/LinkCtrl) | [LinkCtrl-Linux](https://github.com/VoidedKN0X/LinkCtrl-Linux) |
| LumenCtrl | Private, offline photo and video editor | [LumenCtrl](https://github.com/VoidedKN0X/LumenCtrl) | [LumenCtrl-Linux](https://github.com/VoidedKN0X/LumenCtrl-Linux) |
| MailCtrl | Email for Gmail and Proton Mail | [MailCtrl](https://github.com/VoidedKN0X/MailCtrl) | [MailCtrl-Linux](https://github.com/VoidedKN0X/MailCtrl-Linux) |
| MapsCtrl | Private, offline maps and navigation | [MapsCtrl](https://github.com/VoidedKN0X/MapsCtrl) | [MapsCtrl-Linux](https://github.com/VoidedKN0X/MapsCtrl-Linux) |
| MemoCtrl | Notes on your Memos server | [MemoCtrl](https://github.com/VoidedKN0X/MemoCtrl) | [MemoCtrl-Linux](https://github.com/VoidedKN0X/MemoCtrl-Linux) |
| NaviCtrl | Music player for Navidrome servers | [NaviCtrl](https://github.com/VoidedKN0X/NaviCtrl) | [NaviCtrl-Linux](https://github.com/VoidedKN0X/NaviCtrl-Linux) |
| NtfyCtrl | Shared ntfy push service for the Ctrl apps, with topics and history | – | [NtfyCtrl-Linux](https://github.com/VoidedKN0X/NtfyCtrl-Linux) |
| PaperCtrl | Scan and browse documents on Paperless-ngx | [PaperCtrl](https://github.com/VoidedKN0X/PaperCtrl) | [PaperCtrl-Linux](https://github.com/VoidedKN0X/PaperCtrl-Linux) |
| PrintCtrl | Bambu Lab printers through Bambuddy, and Spoolman spools | [PrintCtrl](https://github.com/VoidedKN0X/PrintCtrl) | [PrintCtrl-Linux](https://github.com/VoidedKN0X/PrintCtrl-Linux) |
| ProxCtrl | Manage your Proxmox VE server | [ProxCtrl](https://github.com/VoidedKN0X/ProxCtrl) | [ProxCtrl-Linux](https://github.com/VoidedKN0X/ProxCtrl-Linux) |
| RecorderCtrl | Private, offline voice recorder | [RecorderCtrl](https://github.com/VoidedKN0X/RecorderCtrl) | [RecorderCtrl-Linux](https://github.com/VoidedKN0X/RecorderCtrl-Linux) |
| ReelCtrl | Video and music player for the files on your phone and network streams | [ReelCtrl](https://github.com/VoidedKN0X/ReelCtrl) | [ReelCtrl-Linux](https://github.com/VoidedKN0X/ReelCtrl-Linux) |
| RideCtrl | Offline maintenance, fuel and mod log for your vehicles | [RideCtrl](https://github.com/VoidedKN0X/RideCtrl) | [RideCtrl-Linux](https://github.com/VoidedKN0X/RideCtrl-Linux) |
| SeerrCtrl | Request movies and shows on Seerr / Jellyseerr | [SeerrCtrl](https://github.com/VoidedKN0X/SeerrCtrl) | [SeerrCtrl-Linux](https://github.com/VoidedKN0X/SeerrCtrl-Linux) |
| SendCtrl | Send files and text to nearby devices with LocalSend | [SendCtrl](https://github.com/VoidedKN0X/SendCtrl) | [SendCtrl-Linux](https://github.com/VoidedKN0X/SendCtrl-Linux) |
| ShutterCtrl | Remote control and photo transfer for Canon cameras | [ShutterCtrl](https://github.com/VoidedKN0X/ShutterCtrl) | – |
| SkyCtrl | Weather, air quality, pollen and warnings for your places | [SkyCtrl](https://github.com/VoidedKN0X/SkyCtrl) | [SkyCtrl-Linux](https://github.com/VoidedKN0X/SkyCtrl-Linux) |
| SoundCtrl | JBL headphones and speakers, without the account | [SoundCtrl](https://github.com/VoidedKN0X/SoundCtrl) | – |
| SumCtrl | Offline calculator, unit converter and work tools | [SumCtrl](https://github.com/VoidedKN0X/SumCtrl) | [SumCtrl-Linux](https://github.com/VoidedKN0X/SumCtrl-Linux) |
| SynapseCtrl | Administer your Matrix Synapse server | [SynapseCtrl](https://github.com/VoidedKN0X/SynapseCtrl) | [SynapseCtrl-Linux](https://github.com/VoidedKN0X/SynapseCtrl-Linux) |
| TalkCtrl | Cardo intercom settings, radio and updates | [TalkCtrl](https://github.com/VoidedKN0X/TalkCtrl) | – |
| TapoCtrl | Tapo plugs, bulbs and cameras on your home network | [TapoCtrl](https://github.com/VoidedKN0X/TapoCtrl) | [TapoCtrl-Linux](https://github.com/VoidedKN0X/TapoCtrl-Linux) |
| TextCtrl | Private SMS and MMS messaging | [TextCtrl](https://github.com/VoidedKN0X/TextCtrl) | – |
| TrueCtrl | Monitor and manage your TrueNAS server | [TrueCtrl](https://github.com/VoidedKN0X/TrueCtrl) | [TrueCtrl-Linux](https://github.com/VoidedKN0X/TrueCtrl-Linux) |
| TubeCtrl | YouTube without ads, with SponsorBlock, Return YouTube Dislike and DeArrow | [TubeCtrl](https://github.com/VoidedKN0X/TubeCtrl) | [TubeCtrl-Linux](https://github.com/VoidedKN0X/TubeCtrl-Linux) |
| VaultCtrl | Bitwarden and Vaultwarden password manager | [VaultCtrl](https://github.com/VoidedKN0X/VaultCtrl) | [VaultCtrl-Linux](https://github.com/VoidedKN0X/VaultCtrl-Linux) |
| WakeCtrl | Keep the screen awake, per app or while charging | [WakeCtrl](https://github.com/VoidedKN0X/WakeCtrl) | – |
| WrtCtrl | Manage your OpenWrt router | [WrtCtrl](https://github.com/VoidedKN0X/WrtCtrl) | [WrtCtrl-Linux](https://github.com/VoidedKN0X/WrtCtrl-Linux) |

## License

GPL-3.0-only, like the other Ctrl apps. The call page bundles LiveKit's JavaScript client
(livekit-client, Apache-2.0, `data/licenses/LICENSE.livekit-client`); the emoji list comes from the
Unicode Consortium's emoji data (Unicode License v3, `data/licenses/UNICODE-LICENSE.txt`). Fluxer is
AGPL-3.0 software by its own authors; FluxCtrl only talks to it over its documented API.
