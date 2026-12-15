#!/bin/sh
# Builds the phone release tarball: FluxCtrl-Linux-<version>-aarch64-alpine.tar.gz
# (fluxctrl, the call window fluxctrl-call, icon, desktop entry, licences, install.sh).
set -eu
cd "$(dirname "$0")/.."
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
sh scripts/build-phone.sh --release --bin fluxctrl
sh scripts/build-phone.sh --release --features calls --bin fluxctrl-call
R=target/release-pkg/FluxCtrl-Linux-$V-aarch64-alpine
rm -rf "$R"; mkdir -p "$R"
cp target/aarch64-unknown-linux-musl/release/fluxctrl target/aarch64-unknown-linux-musl/release/fluxctrl-call "$R/"
cp -R data/com.vknxworks.FluxCtrl.desktop data/com.vknxworks.FluxCtrl.metainfo.xml data/icons/com.vknxworks.FluxCtrl.png data/licenses LICENSE "$R/"
cp scripts/install.sh.in "$R/install.sh"
chmod +x "$R/install.sh"
tar -czf "$R.tar.gz" -C target/release-pkg "$(basename "$R")"
sha256sum "$R.tar.gz" | sed 's# .*/#  #' > "$R.tar.gz.sha256"
echo "$R.tar.gz"
