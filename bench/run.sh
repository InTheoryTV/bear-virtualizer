#!/usr/bin/env bash
# Bench a bear-virtualizer-rs build across all five modes.
#
#   bench/run.sh [label] [--binary path] [--seconds n] [--cols n] [--rows n]
#
# Writes bench/results/<label>.json (one JSON object per mode) and prints a
# table. Compare two builds:
#
#   bench/run.sh before
#   ...change code...
#   bench/run.sh after
#   bench/compare.sh before after
#
set -euo pipefail
cd "$(dirname "$0")/.."

LABEL="run"
BIN="target/release/bear-virtualizer-rs"
SECONDS_RUN=15
COLS=100
ROWS=36
SEED=7
MODES="bars campfire board tron mandala"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --binary) BIN=$2; shift 2 ;;
    --seconds) SECONDS_RUN=$2; shift 2 ;;
    --cols) COLS=$2; shift 2 ;;
    --rows) ROWS=$2; shift 2 ;;
    --modes) MODES=$2; shift 2 ;;
    --seed) SEED=$2; shift 2 ;;
    *) LABEL=$1; shift ;;
  esac
done

mkdir -p bench/results
OUT="bench/results/${LABEL}.jsonl"
: >"$OUT"

if [[ ! -x $BIN ]]; then
  echo "build first: cargo build --release" >&2
  exit 2
fi

echo "label=$LABEL bin=$BIN ${COLS}x${ROWS} ${SECONDS_RUN}s"
printf '%-10s %7s %10s %8s %8s\n' mode cpu% B/frame sgr/f cpu_s
for m in $MODES; do
  line=$(python3 bench/ptybench.py "$BIN" "$m" --cols "$COLS" --rows "$ROWS" --seconds "$SECONDS_RUN" --seed "$SEED")
  echo "$line" >>"$OUT"
  python3 -c '
import json,sys
d=json.loads(sys.argv[1])
print("%-10s %6.1f%% %10d %8.1f %7.2f" % (d["mode"], d["cpu_pct"], d["bytes_per_frame"], d["sgr_per_frame"], d["cpu_s"]))
' "$line"
done
