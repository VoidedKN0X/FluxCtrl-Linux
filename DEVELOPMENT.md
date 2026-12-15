# FluxCtrl for Linux phones: development

Notes for building and testing FluxCtrl. For what the app does and how to install it, see README.md.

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

Test hooks exist only in builds with the `testhooks` feature (`sh scripts/build-phone.sh --release --features testhooks --bin fluxctrl`); release builds never have them. `FLUXCTRL_TEST=1` runs a separate instance (app id `com.vknxworks.FluxCtrl.Test`, its own keyring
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

Blur (blurbar.rs, shared by every Ctrl app) in test builds: `FLUXCTRL_TEST_FRAMES=<s>[,<s>]` scrolls the biggest list under the floating bar and prints frame times; `CTRL_BLUR=0` (no blur), `CTRL_BLUR_RADIUS=<dp>`, `CTRL_BLUR_DOWNSCALE=<n>`.

`FLUXCTRL_TEST_SOAK=<s>` steps through the screens every <s> seconds for long runs (memory, threads, file descriptors; `FLUXCTRL_TEST_SOAK_ONLY=a,b` for some of them) and `CTRL_TEST_RELEASE=1` reports whether each closed screen was freed (shared `src/ui/soak.rs` and `src/ui/release.rs`). `FLUXCTRL_TEST_FONT=1.25` (or `CTRL_FONT_SCALE=1.25`) makes the text as large as the phone's 1.25 text size and reports what sticks out of the window. `FLUXCTRL_TEST_AUTOSTART=1` lets a test instance write its autostart entry (temporary HOME only) and `FLUXCTRL_TEST_CLOSE=<s>` closes the window after <s> seconds, for checking "Run in the background" both ways. `FLUXCTRL_TEST_SOAK_IDS=<guild>,<channel>,<dm>,<user>` adds those screens to the soak.

## Releases

Releases are built by GitHub Actions, not on the PC (`.github/workflows/ci.yml`): bump `version` in
`Cargo.toml`, write the release note as the commit message's body, push to main. The tests run first;
then `scripts/make-release.sh` builds the tarball natively on aarch64 in Alpine edge, and the release is
published with the tarball, its SHA-256 and a build attestation.
