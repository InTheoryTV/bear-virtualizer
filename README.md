# bear-virtualizer-rs

A terminal audio visualizer in Rust. It reads live audio through cava
(PipeWire), draws one of five modes into the terminal cell grid at 30 fps,
and writes only the cells that actually changed.

## What it is

One process, one thread, one loop:

```
cava (PipeWire -> 36 raw 16-bit bars, 30 fps)  ->  step(bars)  ->  draw(frame)  ->  present()
```

`present()` diffs the cell grid against what the terminal is showing and
emits only the runs that changed, with colour state tracked across the whole
frame. Modes draw into a `Frame` and never talk to the terminal.

Modes: `bars`, `campfire`, `board`, `tron`, `mandala`.

## Requirements

- Linux with PipeWire (cava's raw output is the audio source)
- `cava` on `PATH`
- A truecolor terminal (anything handling `CSI 38;2` / `48;2`; the bench
  numbers below were measured on foot)

The visualizer never produces or intercepts audio itself — play music in
whatever app you like, and PipeWire gives cava whatever is playing.

## Controls and keybindings

Keybindings differ per machine, so the program keeps its own interface small
and scriptable instead of assuming a window manager.

**Inside the window:** any key closes it (escape sequences like the arrow
keys are ignored). Nothing else to learn.

**From anywhere (the portable protocol):** mode changes are a file plus a
signal, so a binding on *any* desktop, window manager, or tmux can drive it:

```bash
# pick a mode
printf 'campfire' > ~/.local/state/somafm/virtualizer-mode
# tell the running instance to re-read it
kill -USR1 "$(cat ~/.local/state/somafm/virtualizer-rs.pid)"
```

Examples — pick your own keys, these are just bindings on three setups:

```ini
# Hyprland (hyprland.conf)
bind = $mainMod SHIFT, V, exec, bear-virtualizer-rs
bind = $mainMod, N, exec, printf 'campfire' > ~/.local/state/somafm/virtualizer-mode && kill -USR1 "$(cat ~/.local/state/somafm/virtualizer-rs.pid)"
```

```bash
# GNOME / KDE: add the same two shell lines as custom keyboard shortcuts.
# tmux:  bind-key v new-window bear-virtualizer-rs
```

While the pid file names a live instance, a second launch prints one line
and exits without touching the terminal or the pid file.

## State

All state lives under `~/.local/state/somafm/` (`$HOME`):

| file | what |
| --- | --- |
| `virtualizer-mode` | which mode is active; `SIGUSR1` re-reads it |
| `station`, `song`, `source` | optional title-card text, written by your stream/launcher scripts |
| `virtualizer-rs.pid` | written at start; send `SIGUSR1` here to cycle modes |

The generated cava config goes to `$XDG_RUNTIME_DIR/bear-virtualizer-rs-cava.conf`
so it cannot collide with a user cava config.

While it runs, the binary holds an `org.freedesktop.ScreenSaver` inhibit
(best effort, released automatically when it exits), so a visualizer window
won't fight your idle settings or leave them changed afterward.

## Build

```bash
cargo build --release      # -> target/release/bear-virtualizer-rs
```

## Performance

`bench/` is the reason anything here is fast. Short version: the expensive
process was never the visualizer, it was **foot** parsing 24 KB of escape
codes per frame that repainted pixels which had not moved. Real foot window,
real stream, before → after: bars 20.2 → 1.5%, board 23.2 → 6.8%, campfire
19.2 → 6.2%, tron 19.5 → 5.2% CPU. Read
[`bench/README.md`](bench/README.md) before changing the encoder.

```bash
bench/run.sh before && cargo build --release && bench/run.sh after && bench/compare.sh before after
bench/footbench.py target/release/bear-virtualizer-rs board --real-cava   # includes foot
bench/capture.py target/release/bear-virtualizer-rs mandala /tmp/shot --at 4,11,19
bench/versus.sh campfire <binA> <binB>          # side by side, real audio
```

`bench/bin/cava` is a deterministic stub, so benching is silent and
reproducible; `BEAR_VIZ_SEED=<n>` pins the visual RNG.
