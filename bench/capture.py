#!/usr/bin/env python3
"""Screenshot a build in a real foot window, on the stubbed cava.

A diffing encoder has a failure mode that a CPU number will never show: a cell
that changed but was skipped, so the terminal keeps a stale glyph. The way to
catch that is to look at the screen late in a run, not just at the start.

This opens a foot window (throwaway HOME, stub cava, so it is silent and the
same frames come out every time), grabs the window with grim at each --at time,
and closes it.

  bench/capture.py target/release/bear-virtualizer-rs mandala shots/new \
      --at 4,9,16

Writes shots/new-mandala-4s.png and so on. Compare against an older binary
kept under bench/binaries/ for the same mode by eye: the frame content is
seeded, so it will not be pixel-identical to the old build; you are looking for
garbled text, ghost cells, and colours that went wrong, not for equality.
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
TITLE = "VizCapture"


def window_geometry(pid: int) -> tuple[int, int, int, int] | None:
    """Top-left, width, height of our foot window, from Hyprland."""
    out = subprocess.run(["hyprctl", "-j", "clients"], capture_output=True, text=True)
    for c in json.loads(out.stdout):
        if c.get("title") == TITLE and c.get("pid") == pid and c.get("visible"):
            x, y = c["at"]
            w, h = c["size"]
            return int(x), int(y), int(w), int(h)
    return None


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("binary")
    ap.add_argument("mode")
    ap.add_argument("out", help="output prefix, -<mode>-<t>s.png appended")
    ap.add_argument("--at", default="5", help="comma separated seconds")
    ap.add_argument("--cols", type=int, default=100)
    ap.add_argument("--rows", type=int, default=36)
    ap.add_argument("--seed", type=int, default=7)
    args = ap.parse_args()
    binary = os.path.abspath(args.binary)

    home = f"/tmp/bearcap-{os.getpid()}-home"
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
        f"PATH={os.path.join(BENCH, 'bin')}:{os.environ.get('PATH', '')} {binary}"
    )
    proc = subprocess.Popen(
        [
            "foot",
            "--app-id=bear-virt-capture",
            f"--title={TITLE}",
            f"--window-size-chars={args.cols}x{args.rows}",
            "-e",
            "bash",
            "-c",
            inner,
        ],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )

    times = [float(t) for t in args.at.split(",")]
    shots = []
    try:
        t0 = time.perf_counter()
        for t in times:
            while time.perf_counter() - t0 < t:
                time.sleep(0.05)
            geo = window_geometry(proc.pid)
            if geo is None:
                print(f"no window titled {TITLE} at t={t}", file=sys.stderr)
                break
            x, y, w, h = geo
            path = f"{args.out}-{args.mode}-{int(t)}s.png"
            subprocess.run(
                ["grim", "-g", f"{x},{y} {w}x{h}", path], check=True,
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            )
            shots.append(path)
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
        shutil.rmtree(home, ignore_errors=True)
    print("\n".join(shots))
    return 0 if shots else 1


if __name__ == "__main__":
    sys.exit(main())
