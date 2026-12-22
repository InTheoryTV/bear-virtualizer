#!/usr/bin/env python3
"""Does a campfire colour change alter how bright the fire looks? Averaged.

A single screenshot of a fire is one instant of a chaotic sim, so two windows
never look comparable frame to frame. This shoots the same window repeatedly and
reports the share of pixels above three grey levels, which is the honest way to
ask whether a build dimmed or blew out the fire. The old heat-level knobs
are gone; continuous fire is the look.

  bench/bright.py target/release/bear-virtualizer-rs

--env is repeatable, for a variable the binary still reads such as
BEAR_VIZ_SEED. Uses the stubbed cava, so every variant sees identical
audio. Run it once per variant and compare the rows.
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import time

BENCH = os.path.dirname(os.path.abspath(__file__))
REAL_STATE = os.path.expanduser("~/.local/state/somafm")
TITLE = "VizBright"


def geometry(pid: int):
    out = subprocess.run(["hyprctl", "-j", "clients"], capture_output=True, text=True)
    for c in json.loads(out.stdout):
        if c.get("title") == TITLE and c.get("pid") == pid and c.get("visible"):
            x, y = c["at"]
            w, h = c["size"]
            return int(x), int(y), int(w), int(h)
    return None


def frac(path: str, thr: int) -> float:
    r = subprocess.run(
        ["magick", path, "-colorspace", "Gray", "-threshold", f"{thr}%",
         "-format", "%[fx:mean]", "info:"],
        capture_output=True, text=True,
    )
    return float(r.stdout.strip())


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("binary")
    ap.add_argument("--mode", default="campfire")
    ap.add_argument("--env", action="append", default=[])
    ap.add_argument("--shots", type=int, default=10)
    ap.add_argument("--interval", type=float, default=0.7)
    ap.add_argument("--warmup", type=float, default=3.0)
    ap.add_argument("--cols", type=int, default=110)
    ap.add_argument("--rows", type=int, default=40)
    ap.add_argument("--seed", type=int, default=7)
    ap.add_argument("--real-cava", action="store_true")
    args = ap.parse_args()
    binary = os.path.abspath(args.binary)

    home = f"/tmp/bearbright-{os.getpid()}"
    shutil.rmtree(home, ignore_errors=True)
    state = os.path.join(home, ".local/state/somafm")
    os.makedirs(state, exist_ok=True)
    open(os.path.join(state, "virtualizer-mode"), "w").write(args.mode)
    for name in ("song", "station", "source", "eq"):
        src = os.path.join(REAL_STATE, name)
        if os.path.exists(src):
            shutil.copy(src, state)

    inner = (
        f"exec env HOME={home} BEAR_VIZ_SEED={args.seed} "
        f"{'PATH=' + os.path.join(BENCH, 'bin') + ':' if not args.real_cava else os.environ.get('PATH', '')} " if False else ''
        f"{'PATH=' + os.path.join(BENCH, 'bin') + ':' + os.environ.get('PATH','') if not args.real_cava else 'PATH=' + os.environ.get('PATH','')} "
        f"{' '.join(args.env)} {binary}"
    )
    proc = subprocess.Popen(
        ["foot", "--app-id=bear-virt-bright", f"--title={TITLE}",
         f"--window-size-chars={args.cols}x{args.rows}", "-e", "bash", "-c", inner],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    shots = {60: [], 85: [], 95: []}
    try:
        time.sleep(args.warmup)
        png = "/tmp/bearbright.png"
        for _ in range(args.shots):
            geo = geometry(proc.pid)
            if geo is None:
                print(f"no window for pid {proc.pid}", file=sys.stderr)
                break
            x, y, w, h = geo
            subprocess.run(["grim", "-g", f"{x},{y} {w}x{h}", png],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            for thr in shots:
                shots[thr].append(frac(png, thr))
            time.sleep(args.interval)
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
        shutil.rmtree(home, ignore_errors=True)

    if not shots[60]:
        return 1
    print(json.dumps({
        "label": " ".join(args.env) or "default",
        "above60_pct": round(100 * sum(shots[60]) / len(shots[60]), 3),
        "above85_pct": round(100 * sum(shots[85]) / len(shots[85]), 3),
        "above95_pct": round(100 * sum(shots[95]) / len(shots[95]), 4),
        "peak95_pct": round(100 * max(shots[95]), 4),
    }))
    return 0


if __name__ == "__main__":
    sys.exit(main())
