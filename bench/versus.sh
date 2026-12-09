#!/usr/bin/env bash
# Two builds, side by side, on the real audio. Look test, not a measurement.
#
#   bench/versus.sh <mode> <binaryA> <binaryB> [envB]
#
# Example - continuous fire on the left, 12 heat levels on the right:
#
#   bench/versus.sh campfire target/release/bear-virtualizer-rs \
#       target/release/bear-virtualizer-rs "BEAR_VIZ_FIRE_LEVELS=12"
#
# Uses the real cava, so start Bear Radio first (Super+Alt+R). HOME is a throwaway
# so the two instances cannot fight over the live pidfile in
# ~/.local/state/somafm, and Super+Next will not USR1 them. XDG_RUNTIME_DIR stays
# real: foot needs the Wayland socket, and cava's conf is the same text either way.
#
# Do not press Super+Next expecting a mode cycle while these are up; the live
# cycle keybind looks at the pidfile these instances do not own.
#
set -euo pipefail
cd "$(dirname "$0")/.."

MODE=${1:?usage: versus.sh mode binaryA binaryB [envB]}
A=${2:?binary A}
B=${3:?binary B}
ENVB=${4:-}

HOME_SANDBOX=$(mktemp -d /tmp/bearversus.XXXXXX)
mkdir -p "$HOME_SANDBOX/.local/state/somafm"
printf '%s' "$MODE" >"$HOME_SANDBOX/.local/state/somafm/virtualizer-mode"
for f in song station source eq; do
  [[ -f $HOME/.local/state/somafm/$f ]] &&
    cp "$HOME/.local/state/somafm/$f" "$HOME_SANDBOX/.local/state/somafm/" || true
done

open_one() {
  local title=$1 bin=$2 extra=$3
  HOME="$HOME_SANDBOX" env $extra foot \
    --app-id=bear-virtualizer --title="$title" -e "$bin" &
}

open_one "A $MODE" "$A" ""
open_one "B $MODE $ENVB" "$B" "$ENVB"

PIDS=$(pgrep -f "$A|$B" | tr '\n' ' ')
echo "mode=$MODE  A=$A  B=$B ($ENVB)"
echo "windows: $PIDS"
echo "close with:  kill $PIDS"
echo "sandbox home: $HOME_SANDBOX  (rm -rf when done)"
