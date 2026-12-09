# bear-virtualizer-rs

Bear Radio's terminal visualizer, in Rust. This is the one that runs on the
laptop: `Super+Shift+R` (or `Super+Play`, or the **Virtualizer** entry in the
Bear Radio picker) opens it in a tiled foot window, and `Super+Next` cycles the
modes. It is personal, listener-radio furniture, not a plugin — SomaFM's terms
refuse third-party clients, so this stays off any public registry.

## What it is

One process, one thread, one loop:

```
cava (PipeWire -> 36 raw 16-bit bars, 30 fps)  ->  step(bars)  ->  draw(frame)  ->  present()
```

`present()` diffs the cell grid against what the terminal is showing and emits
only the runs that changed, colour state tracked across the whole frame. Modes
draw into a `Frame` and never talk to the terminal. Modes: `bars`, `campfire`,
`board`, `beams`, `tron`.

State it reads, all under `~/.local/state/somafm/` (HOME):

| file | what |
| --- | --- |
| `virtualizer-mode` | which mode; `SIGUSR1` re-reads it (that is how the keybind cycles) |
| `station`, `song`, `source` | Beams' title cards (station, artist, track) |

The picker's Bass / Mid / High EQ is not read here — it is applied to the mpv
that plays the stream, not to the visualizer.
| `virtualizer-rs.pid` | written at start; the cycle keybind sends `SIGUSR1` to it |

`SIGUSR1` reloads the mode. Any key except an escape sequence (function keys,
arrow keys) closes the window — music keeps playing, because mpv is a separate
`setsid` process. The stay-awake file and `omarchy-shell idle disable` are the
launcher's job, in `~/.config/omarchy/bin/somafm`, not this program's.

Its own cava config goes to `$XDG_RUNTIME_DIR/bear-virtualizer-rs-cava.conf` so
it cannot collide with a Python visualizer or a user cava.

## Build

```bash
cargo build --release      # -> target/release/bear-virtualizer-rs
```

`~/.config/omarchy/bin/somafm` runs exactly that path and falls back to the
Python copy in `~/.config/omarchy/bin/bear-virtualizer` only if the binary is
missing. Rust is what this machine uses; the Python tree in
[InTheoryTV/bear-radio](https://github.com/InTheoryTV/bear-radio) is the
fallback, and its board is older than upstream — see that repo's notes.

## Performance

`bench/` is the reason anything here is fast. Short version: the expensive
process was never the visualizer, it was **foot** parsing 24 KB of escape codes
per frame that repainted pixels which had not moved. Real foot window, real
stream, before → after: bars 20.2 → 1.5%, board 23.2 → 6.8%, campfire
19.2 → 6.2%, beams 19.5 → 1.7%, tron 19.5 → 5.2% CPU. Read
[`bench/README.md`](bench/README.md) before changing the encoder.

```bash
bench/run.sh before && cargo build --release && bench/run.sh after && bench/compare.sh before after
bench/footbench.py target/release/bear-virtualizer-rs board --real-cava   # includes foot
bench/capture.py target/release/bear-virtualizer-rs beams /tmp/shot --at 4,11,19
bench/versus.sh campfire <binA> <binB>          # side by side, real audio
```

`bench/bin/cava` is a deterministic stub, so benching is silent and reproducible;
`BEAR_VIZ_SEED=<n>` pins the visual RNG.
