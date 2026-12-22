# bear-virtualizer-rs

A terminal audio visualizer in Rust for Omarchy. It reads live audio through
cava (PipeWire), draws one of five modes into the terminal cell grid at 30 fps,
and writes only the cells that actually changed.

## What it is

One process, one thread, one loop:

```
cava (PipeWire -> 36 raw 16-bit bars, 30 fps)  ->  step(bars)  ->  draw(frame)  ->  present()
```

`present()` diffs the cell grid against what the terminal is showing and
emits only the runs that changed, with colour state tracked across the whole
frame. Modes draw into a `Frame` and never talk to the terminal.

Modes, in cycle order: `bars`, `campfire`, `board`, `tron`, `mandala`, then
back to `bars`. If `virtualizer-mode` is missing or names anything else, the
window starts on `bars`.

The visualizer plays nothing. Closing it leaves the music running.

## Requirements

- Linux with PipeWire (cava's raw output is the audio source)
- `cava` on `PATH`, built with the PipeWire input
- A truecolor terminal (anything handling `CSI 38;2` / `48;2`). The
  measurements were taken on foot; the figures are in
  [`bench/README.md`](bench/README.md)

On Omarchy, launch it inside foot. A bare `exec` of the binary has no
terminal, so it prints a tty error and exits.

## Run

```bash
cargo build --release
install -m 0755 target/release/bear-virtualizer-rs ~/.local/bin/
foot --app-id=bear-virtualizer --title=Virtualizer -e bear-virtualizer-rs
```

The app-id `bear-virtualizer` is the window class to match. Bear Radio's
launcher uses that same class.

Launch the binary itself. A wrapper that runs `omarchy-shell idle enable` or
`idle disable` on exit deletes the stay-awake toggle in
`~/.local/state/omarchy/indicators/stay-awake`. The process holds its own
`org.freedesktop.ScreenSaver` inhibit under the name Bear Radio, released
when the process exits. If the session bus is unavailable, the window still
runs and the idle settings stay as they were.

Hyprland binding:

```ini
bind = $mainMod SHIFT, V, exec, foot --app-id=bear-virtualizer --title=Virtualizer -e bear-virtualizer-rs
```

## Controls

For the first 4 seconds the help card is on screen. A key during that splash
dismisses the card and leaves the window open. `m` during the splash also
moves to the next mode.

After the splash:

| key | action |
| --- | --- |
| `h`, `H`, or Ctrl+/ | toggle the help card |
| `m` | write the next mode and reload it |
| any other key | close the window, or close the card if it is open |
| arrows and other escape sequences | ignored |

The card is 64 columns by 19 rows. A narrower tile clips the lines.

A second launch, while the pid file names a live process, prints one line and
waits for Enter. It does not take the alt screen or replace the pid file.

## Changing the mode from outside

`SIGUSR1` re-reads `virtualizer-mode`. It does not cycle. Write the mode
name, then signal the pid:

```bash
printf 'campfire\n' > ~/.local/state/somafm/virtualizer-mode
kill -USR1 "$(cat ~/.local/state/somafm/virtualizer-rs.pid)"
```

`m` writes that same file, so a launcher and the key stay on the same mode.
Accepted names are `bars`, `campfire`, `board`, `tron`, and `mandala`.

## State

All state lives under `~/.local/state/somafm/` (`$HOME`):

| file | what |
| --- | --- |
| `virtualizer-mode` | mode name; `SIGUSR1` re-reads it |
| `virtualizer-rs.pid` | pid of the live instance |

The generated cava config goes to `$XDG_RUNTIME_DIR/bear-virtualizer-rs-cava.conf`
(or `/tmp` when `XDG_RUNTIME_DIR` is unset) so it cannot collide with a user
cava config.

## Performance

`bench/` is the reason anything here is fast. The expensive process was foot
parsing a full-grid repaint of cells that had not moved. Read
[`bench/README.md`](bench/README.md) before changing the encoder.

```bash
bench/run.sh before && cargo build --release && bench/run.sh after && bench/compare.sh before after
bench/footbench.py target/release/bear-virtualizer-rs board --real-cava   # includes foot
bench/capture.py target/release/bear-virtualizer-rs mandala /tmp/shot --at 4,11,19
bench/versus.sh campfire <binA> <binB>          # side by side, real audio
```

`bench/bin/cava` is a deterministic stub, so benching is silent and
reproducible. `BEAR_VIZ_SEED=<n>` pins the visual RNG.

## License

MIT. See [LICENSE](LICENSE).
