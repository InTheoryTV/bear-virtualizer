#!/usr/bin/env python3
"""Measure a build inside a real foot window: viz CPU plus foot's CPU.

The pty bench measures the viz alone. It cannot tell you what the terminal pays
to parse what we send, and that is the other half of the bill: foot re-parses
every escape sequence and repaints every cell we touch. This runs the given
binary in a real foot window (throwaway HOME, stubbed cava, so it is silent and
deterministic) and samples /proc for both processes over a fixed window.

usage: footbench.py <binary> <mode> [--seconds 15]
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import signal
import subprocess
import sys
import time

REAL_STATE = os.path.expanduser("~/.local/state/somafm")
BENCH = os.path.dirname(os.path.abspath(__file__))
CLK = os.sysconf("SC_CLK_TCK")
APP_ID = "bear-virt-bench"


def children(pid: int) -> list[int]:
    out = subprocess.run(["pgrep", "-P", str(pid)], capture_output=True, text=True)
    return [int(x) for x in out.stdout.split()]


def jiffies(pid: int) -> int | None:
    try:
        with open(f"/proc/{pid}/stat", encoding="utf-8") as fh:
            fields = fh.read().rsplit(")", 1)[1].split()
        return int(fields[11]) + int(fields[12])  # utime + stime
    except (OSError, IndexError):
        return None


def wbytes(pid: int) -> int:
    try:
        with open(f"/proc/{pid}/io", encoding="utf-8") as fh:
            for line in fh:
                if line.startswith("wchar:"):
                    return int(line.split()[1])
    except OSError:
        pass
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("binary")
    ap.add_argument("mode")
    ap.add_argument("--seconds", type=float, default=15.0)
    ap.add_argument("--seed", type=int, default=7)
    ap.add_argument("--real-cava", action="store_true",
                    help="use the installed cava (live audio) instead of bench/bin/cava")
    ap.add_argument("--cols", type=int, default=100)
    ap.add_argument("--rows", type=int, default=36)
    args = ap.parse_args()
    binary = os.path.abspath(args.binary)

    home = f"/tmp/bearfoot-{os.getpid()}-home"
    runtime = f"/tmp/bearfoot-{os.getpid()}-run"
    for d in (home, runtime):
        shutil.rmtree(d, ignore_errors=True)
    state = os.path.join(home, ".local/state/somafm")
    os.makedirs(state, exist_ok=True)
    open(os.path.join(state, "virtualizer-mode"), "w").write(args.mode)
    for name in ("song", "station", "source", "eq"):
        src = os.path.join(REAL_STATE, name)
        if os.path.exists(src):
            shutil.copy(src, state)

    env = dict(os.environ)
    env.update(HOME=home, XDG_RUNTIME_DIR=runtime, BEAR_VIZ_SEED=str(args.seed))
    if not args.real_cava:
        # bench/bin/cava shadows the real one: same protocol, replayable, silent
        env["PATH"] = os.path.join(BENCH, "bin") + os.pathsep + env.get("PATH", "")
    # foot itself must keep the real HOME (theme include) and the real
    # XDG_RUNTIME_DIR (the Wayland socket). Only the viz gets the sandbox.
    inner = (
        f"exec env HOME={home} XDG_RUNTIME_DIR={runtime} "
        f"PATH={os.path.join(BENCH, 'bin')}:{env.get('PATH', '')} {binary}"
    )
    proc = subprocess.Popen(
        [
            "foot",
            f"--app-id={APP_ID}",
            "--title=Bench",
            f"--window-size-chars={args.cols}x{args.rows}",
            "-e",
            "bash",
            "-c",
            inner,
        ]
    )

    # foot is its own terminal process here (no foot server on this laptop), so
    # proc.pid is the terminal and the viz is its direct child.
    viz = None
    for _ in range(100):
        out = subprocess.run(["pgrep", "-P", str(proc.pid)], capture_output=True, text=True)
        ids = [int(x) for x in out.stdout.split()]
        if ids:
            viz = ids[0]
            break
        time.sleep(0.1)
    if viz is None:
        print(f"viz never started (foot rc={proc.poll()})", file=sys.stderr)
        shutil.rmtree(home, ignore_errors=True)
        shutil.rmtree(runtime, ignore_errors=True)
        return 1

    time.sleep(1.5)  # let startup and the first palette settle
    ft = proc.pid
    def kids_cpu(pids: list[int]) -> float:
        total = 0.0
        for p in pids:
            j = jiffies(p)
            total += j if j else 0
        return total

    kids = children(viz)  # cava (real or stub) is a child of the viz
    k0 = kids_cpu(kids)
    v0, f0, w0 = jiffies(viz), jiffies(ft) if ft else 0, wbytes(viz)
    t0 = time.perf_counter()
    time.sleep(args.seconds)
    wall = time.perf_counter() - t0
    v1, f1, w1 = jiffies(viz), jiffies(ft) if ft else 0, wbytes(viz)
    k1 = kids_cpu(kids)

    os.kill(viz, signal.SIGTERM)
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()
    for d in (home, runtime):
        shutil.rmtree(d, ignore_errors=True)

    print(
        json.dumps(
            {
                "mode": args.mode,
                "foot": ft,
                "viz_cpu_pct": round((v1 - v0) / CLK / wall * 100, 2),
                "cava_cpu_pct": round((k1 - k0) / CLK / wall * 100, 2),
                "foot_cpu_pct": round((f1 - f0) / CLK / wall * 100, 2) if ft else None,
                "pty_kib_s": round((w1 - w0) / 1024 / wall, 1),
            }
        )
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
