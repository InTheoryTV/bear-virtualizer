# bench/

How to make the visualizer cheaper, and how to tell whether you did.

## Where the cost actually was

The viz process is not the expensive part. Before any of this, at 100x36 in a
real foot window with the frame source running:

Beams was removed on 2026-12-17. The beams rows are from before that, and the
five-mode total further down includes them.

    bars       viz 0.6%   foot 20.2%
    board      viz 1.8%   foot 23.3%
    campfire   viz 1.1%   foot 19.8%
    beams      viz 0.8%   foot 19.3%
    tron       viz 0.7%   foot 19.3%

`present()` repainted the whole grid every frame: cursor home, then for every
cell an SGR for background and another for foreground whenever either differed
from the *previous cell*, plus the character. About 24 KB of escape codes per
frame in bars mode, 720 KB/s into foot, redrawing pixels that had not moved.
foot pays to parse all of it and repaint all of it. The viz barely noticed;
the laptop did.

`cava` is a separate cost again (3-6%, and it is a whole process with a
PipeWire capture). Lowering `[general] framerate` in `color.rs::cava_conf`
trades smoothness for that.

## What landed

1. **Diffed present()** (`src/term.rs`). `sent` mirrors what the terminal is
   showing; only runs of changed cells are emitted, with a cursor move between
   them, colour state tracked across the whole frame. Nothing changed, nothing
   written. `full` forces a repaint when the terminal no longer matches `sent`
   (resize, mode switch).
2. **Drain to the newest frame** (`src/main.rs`). The loop used to `read_exact`
   one frame per iteration, so any stretch where foot was slow left a backlog
   that got replayed frame by frame - drawing audio that had already happened.
   Now it drains everything queued and keeps the newest complete frame.
3. **6-bit colours** (`Rgb::q`, applied in `put` and `Cell::blank`). The 19 s
   palette wash re-blends every cell a hair per frame; sub-perceptual moves
   were re-emitting SGRs. Quantizing at put time, not encode time, is the point.

Measured, real foot window, 100x36, 12 s per mode, before -> after:

    mode        foot CPU          viz CPU        KiB/s to the pty
    bars        20.2 ->  1.4      0.6 -> 0.3     388 ->   8
    board       23.3 ->  6.8      1.8 -> 1.3     515 -> 116
    campfire    19.8 ->  5.8      1.1 -> 1.0     376 -> 302
    beams       19.3 ->  1.9      0.8 -> 0.6     205 ->  23
    tron        19.3 ->  7.1      0.7 -> 0.6     327 -> 131

pty traffic per frame, all five modes summed: 107.6 KB -> 28.8 KB (-73%).

## Campfire is the one left

Fire changes in about 81% of cells every frame by construction, so a diff finds
nothing to skip. A temporary knob, `BEAR_VIZ_FIRE_LEVELS`, quantized that heat
onto a short palette. The knob is gone. Continuous fire is the look that ships.
The table is the measurement that decided it (0 is continuous):

| heat levels | 8 | 10 | 14 | 24 | 0 (continuous) |
| --- | --- | --- | --- | --- | --- |
| pty bytes | -74% | -69% | -60% | -45% | — |

Quantizing puts the flame on a palette ramp like the classic ASCII fire demos.
At terminal cell size it posterizes into flat blocks with hard edges. The
diffed `present()` had already taken campfire's foot CPU from about 19.5% to
5.8%, and the look was worth more than the remaining traffic. The knob is in
git history (`518ff7c`) if someone wants to revisit it. Compare looks with
`versus.sh`, below.

## Tools

`cava` in `bench/bin/` is a stub: it parses `-p <conf>` for framerate and bars
and writes the same synthetic spectrum every run (kick on the half second, a
harmonic walking the range, a hiss floor). Real audio cannot be replayed
identically, so it cannot be used for an A/B. It also means benching is silent.

    bench/run.sh <label> [--binary path] [--seconds n] [--cols n] [--rows n]
        # viz alone, on a pty. Per mode: cpu%, bytes/frame, escapes/frame.
        # Writes bench/results/<label>.jsonl
    bench/compare.sh <labelA> <labelB>
    bench/footbench.py <binary> <mode> [--seconds n]
        # the number that matters: a real foot window, both CPUs sampled
    bench/capture.py <binary> <mode> <out-prefix> --at 4,11,19
        # grim shots of the window. A diffing encoder's bug is a cell that
        # changed but was skipped: look late, not just at startup.
    bench/versus.sh <mode> <binA> <binB> [envB]   # side by side, real audio
    bench/versus.sh stop

`BEAR_VIZ_SEED=<n>` pins the RNG. Board's life sim is seeded from entropy, so
without it board's byte counts move 13% between two runs of the same binary.

To compare two builds, keep the old one around:

    git worktree add /tmp/bvr-x <sha>
    (cd /tmp/bvr-x && cargo build --release --target-dir /tmp/bvr-x-target)
    cp /tmp/bvr-x-target/release/bear-virtualizer-rs bench/binaries/x

`bench/binaries/` and `bench/results/` are not tracked.

## Caveats

- The stub's spectrum is not music. It exercises every mode; it is not a song.
- foot CPU measured by `footbench.py` is a private foot instance, not your
  window, and not the shell, the island, or the globe.
- Board is a simulation; run it several times or pin the seed.
- This is a pty and a CPU measurement, not a benchmark suite.
