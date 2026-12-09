#!/usr/bin/env bash
# Compare two bench runs: bench/compare.sh before after
set -euo pipefail
cd "$(dirname "$0")/.."
A=${1:?usage: compare.sh before after}
B=${2:?usage: compare.sh before after}
python3 - "$A" "$B" <<'PY'
import json, sys
a_label, b_label = sys.argv[1], sys.argv[2]
def load(p):
    out = {}
    with open(p, encoding="utf-8") as fh:
        for line in fh:
            if line.strip():
                d = json.loads(line)
                out[d["mode"]] = d
    return out
a, b = load(f"bench/results/{a_label}.jsonl"), load(f"bench/results/{b_label}.jsonl")
grid = next(iter(a.values()))
print(f"{a_label} -> {b_label}  {grid['cols']}x{grid['rows']}, {grid['seconds']}s/mode")
print(f"{'mode':<10} {'cpu%':>16} {'B/frame':>18} {'sgr/f':>16}")
tc_a = tc_b = tb_a = tb_b = 0.0
for m in a:
    if m not in b:
        continue
    x, y = a[m], b[m]
    def pct(p, q):
        return f"{p:6.1f} ->{q:6.1f} {100*(q-p)/max(p,1e-9):+5.0f}%"
    def abs_(p, q, unit=""):
        return f"{p:7.0f} ->{q:7.0f}{unit} {100*(q-p)/max(p,1e-9):+5.0f}%"
    tc_a += x["cpu_pct"]; tc_b += y["cpu_pct"]
    tb_a += x["bytes_per_frame"]; tb_b += y["bytes_per_frame"]
    print(f"{m:<10} {pct(x['cpu_pct'], y['cpu_pct']):>16} "
          f"{abs_(x['bytes_per_frame'], y['bytes_per_frame']):>18} "
          f"{pct(x['sgr_per_frame'], y['sgr_per_frame']):>16}")
print(f"{'TOTAL':<10} {tc_a:6.1f} ->{tc_b:6.1f} {100*(tc_b-tc_a)/tc_a:+5.0f}%   "
      f"{tb_a:7.0f} ->{tb_b:7.0f} {100*(tb_b-tb_a)/tb_a:+5.0f}% pty bytes/frame")
PY
