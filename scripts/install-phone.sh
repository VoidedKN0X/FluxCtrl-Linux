#!/bin/sh
# Build FluxCtrl for the phone here, then install it into the phone user's ~/.local (no root needed).
#   PHONE=user@172.16.42.1 scripts/install-phone.sh
set -eu
cd "$(dirname "$0")/.."
PHONE="${PHONE:-user@172.16.42.1}"
SSH_OPTS="${SSH_OPTS:-}"
PROFILE="${PROFILE:-release}"
sh scripts/build-phone.sh --profile "$PROFILE" --bin fluxctrl
sh scripts/build-phone.sh --profile "$PROFILE" --features calls --bin fluxctrl-call
T=target/aarch64-unknown-linux-musl/$PROFILE
tar -cf - -C "$T" fluxctrl fluxctrl-call -C "$PWD/data" com.vknxworks.FluxCtrl.desktop licenses -C "$PWD/data/icons" com.vknxworks.FluxCtrl.png -C "$PWD/scripts" install.sh.in |
ssh $SSH_OPTS "$PHONE" 'set -e
  d=$(mktemp -d); tar -xf - -C "$d"; mv "$d/install.sh.in" "$d/install.sh"
  sh "$d/install.sh"
  rm -rf "$d"'
