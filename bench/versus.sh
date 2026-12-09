#!/usr/bin/env bash
# Two builds side by side, on the real audio. A look test, not a measurement.
#
#   bench/versus.sh <mode> <binaryA> <binaryB> [envB]
#
# Example - current build on the left, 12 heat levels on the right:
#
#   bench/versus.sh campfire target/release/bear-virtualizer-rs \
#       target/release/bear-virtualizer-rs "BEAR_VIZ_FIRE_LEVELS=12"
#
# Start Bear Radio first (Super+Alt+R) - this uses the real cava.
#
# HOME is a throwaway so the two instances cannot fight over the live pidfile in
# ~/.local/state/somafm. XDG_RUNTIME_DIR stays real: foot needs the Wayland
# socket, and cava's conf is the same text either way. Do not expect Super+Next
# to cycle these windows; the live keybind USR1s the pidfile, and these
# instances deliberately do not own it.
#
# Stop with: bench/versus.sh stop
#
# Windows are detached and their output goes nowhere, so this script returns
# immediately instead of holding the caller's pipe open.
#
set -euo pipefail
cd "$(dirname "$0")/.."

PIDS_FILE=/tmp/bearversus.pids

if [[ ${1:-} == stop ]]; then
  if [[ -f $PIDS_FILE ]]; then
    # Kill the recorded pids only. pkill -f bear-virtualizer is the wrong tool
    # here: it also matches this script, the bash wrapper, and any shell whose
    # command line mentions the viz.
    xargs -r kill <"$PIDS_FILE" 2>/dev/null || true
    rm -f "$PIDS_FILE"
    echo "stopped"
  else
    echo "no $PIDS_FILE"
  fi
  exit 0
fi

MODE=${1:?usage: versus.sh mode binaryA binaryB [envB] | versus.sh stop}
A=${2:?binary A}
B=${3:?binary B}
ENVB=${4:-}
A=$(realpath "$A")
B=$(realpath "$B")

HOME_SANDBOX=$(mktemp -d /tmp/bearversus.XXXXXX)
mkdir -p "$HOME_SANDBOX/.local/state/somafm"
printf '%s' "$MODE" >"$HOME_SANDBOX/.local/state/somafm/virtualizer-mode"
for f in song station source eq; do
  if [[ -f $HOME/.local/state/somafm/$f ]]; then
    cp "$HOME/.local/state/somafm/$f" "$HOME_SANDBOX/.local/state/somafm/"
  fi
done

PIDS=()
open_one() {
  local title=$1 bin=$2 extra=$3
  # foot keeps the real HOME (theme include) and the real Wayland socket; only
  # the viz gets the sandbox.
  foot --app-id=bear-virt-versus --title="$title" -e bash -c \
    "exec env HOME=$HOME_SANDBOX $extra $bin" >/dev/null 2>&1 &
  PIDS+=($!)
  disown
}

open_one "A $MODE" "$A" ""
open_one "B $MODE $ENVB" "$B" "$ENVB"

printf '%s\n' "${PIDS[@]}" >"$PIDS_FILE"
echo "mode=$MODE"
echo "A = $A"
echo "B = $B  ${ENVB:-}"
echo "foot pids: ${PIDS[*]}  (also in $PIDS_FILE)"
echo "stop: bench/versus.sh stop   rm -rf $HOME_SANDBOX when done"
