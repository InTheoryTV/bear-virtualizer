#!/usr/bin/env python3
"""Bench one bear-virtualizer-rs binary on a pty, with the stubbed cava.

Runs the given build for a fixed wall time at a fixed grid size, in a throwaway
HOME and XDG_RUNTIME_DIR so it cannot touch the live mode file, pidfile, or
song state. `bench/bin/cava` shadows the real cava so the frame cadence is
deterministic.

What it reports, and why:

  cpu%     the viz's own user+sys time from wait4(2). Most of this is encoding
           the frame into ANSI; the real cava is not running here.
  B/frame  bytes written to the pty per frame. foot has to parse every one of
           them and repaint, so this is a proxy for the terminal's cost too,
           which ps of the viz alone never shows.
  sgr/f    escape sequences per frame: how often the encoder changes colour or
           moves the cursor.

usage: ptybench.py <binary> <mode> [--cols 100] [--rows 36] [--seconds 15]
"""
from __future__ import annotations

import argparse
import fcntl
import json
import os
import pty
import shutil
import signal
import struct
import sys
import termios
import threading
import time

BENCH = os.path.dirname(os.path.abspath(__file__))
REAL_STATE = os.path.expanduser("~/.local/state/somafm")


def seed_state(home: str, runtime: str, mode: str) -> None:
    state = os.path.join(home, ".local/state/somafm")
    os.makedirs(state, exist_ok=True)
    with open(os.path.join(state, "virtualizer-mode"), "w", encoding="utf-8") as fh:
        fh.write(mode)
    # Beams draws a title card from these; copy the live ones so the card path
    # runs like it does on the bar.
    for name in ("song", "station", "source", "eq"):
        src = os.path.join(REAL_STATE, name)
        if os.path.exists(src):
            shutil.copy(src, os.path.join(state, name))
    os.makedirs(runtime, exist_ok=True)


class Reader(threading.Thread):
    """Drain the master side as fast as possible so the viz never blocks."""

    def __init__(self, fd: int) -> None:
        super().__init__(daemon=True)
        self.fd = fd
        self.nbytes = 0
        self.csi = 0
        self.stopped = False

    def run(self) -> None:
        while not self.stopped:
            try:
                chunk = os.read(self.fd, 262_144)
            except OSError:
                return  # EIO once the child is gone
            if not chunk:
                return
            self.nbytes += len(chunk)
            self.csi += chunk.count(b"\x1b[")

    def stop(self) -> None:
        self.stopped = True


def run_one(binary: str, mode: str, cols: int, rows: int, seconds: float, seed: int) -> dict:
    home = os.path.join("/tmp", f"bearbench-{os.getpid()}-{mode}-home")
    runtime = os.path.join("/tmp", f"bearbench-{os.getpid()}-{mode}-run")
    for d in (home, runtime):
        shutil.rmtree(d, ignore_errors=True)
    seed_state(home, runtime, mode)

    pid, master = pty.fork()
    if pid == 0:  # child: own the pty as the controlling terminal
        try:
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
            env = dict(os.environ)
            env.update(
                HOME=home,
                XDG_RUNTIME_DIR=runtime,
                TERM="xterm-256color",
                BEAR_VIZ_SEED=str(seed),
                PATH=os.path.join(BENCH, "bin") + os.pathsep + env.get("PATH", ""),
            )
            os.execve(binary, [binary], env)
        except Exception as exc:  # pragma: no cover - exec failed
            print(f"exec failed: {exc}", file=sys.stderr)
            os._exit(127)

    reader = Reader(master)
    reader.start()
    wall0 = time.perf_counter()
    time.sleep(seconds)
    os.kill(pid, signal.SIGTERM)
    _, status, ru = os.wait4(pid, 0)
    wall = time.perf_counter() - wall0
    reader.stop()
    try:
        os.close(master)
    except OSError:
        pass

    cpu = ru.ru_utime + ru.ru_stime
    frames = seconds * 30  # stub cava framerate
    # subtract the ~0.5s of startup the child spends before its first frame
    frames_run = max(1.0, frames)
    for d in (home, runtime):
        shutil.rmtree(d, ignore_errors=True)
    return {
        "mode": mode,
        "cols": cols,
        "rows": rows,
        "seconds": seconds,
        "cells": cols * rows,
        "cpu_pct": round(cpu / wall * 100, 1),
        "cpu_s": round(cpu, 2),
        "bytes_total": reader.nbytes,
        "bytes_per_frame": round(reader.nbytes / frames_run),
        "sgr_per_frame": round(reader.csi / frames_run, 1),
        "exited": os.WIFEXITED(status),
        "signal": os.WTERMSIG(status) if os.WIFSIGNALED(status) else 0,
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("binary")
    ap.add_argument("mode")
    ap.add_argument("--cols", type=int, default=100)
    ap.add_argument("--rows", type=int, default=36)
    ap.add_argument("--seconds", type=float, default=15.0)
    ap.add_argument("--seed", type=int, default=7)
    args = ap.parse_args()
    binary = os.path.abspath(args.binary)
    if not os.path.exists(binary):
        print(f"no such binary: {binary}", file=sys.stderr)
        return 2
    print(json.dumps(run_one(binary, args.mode, args.cols, args.rows, args.seconds, args.seed)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
