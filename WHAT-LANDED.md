> **Historical.** Snapshot of 2026-09-20, when this was an unwired sidecar being
> tried next to the Python visualizer. It is kept because it records the CPU
> comparison that justified the port and what was deliberately not touched then.
> [README.md](README.md) is current; `bench/README.md` has the real numbers.

# Bear Virtualizer RS (sidecar)

Crate: `/home/intheory/src/bear-virtualizer-rs`  
Binary: `/home/intheory/src/bear-virtualizer-rs/target/release/bear-virtualizer-rs`  
(`cargo build --release` succeeded; ELF x86-64, 677K)

## How to run

Wired: Super+Shift+R / Super+Play / Super+Alt+Next, picker **Virtualizer**, and Super+Next to cycle. Same foot class `bear-virtualizer` as before.

Manual sidecar class (optional):

```bash
foot --app-id=bear-virtualizer-rs --title='Virtualizer RS' \
  -e /home/intheory/src/bear-virtualizer-rs/target/release/bear-virtualizer-rs
```

Reads `~/.local/state/somafm/virtualizer-mode` (default `bars`).  
Own cava conf: `$XDG_RUNTIME_DIR/bear-virtualizer-rs-cava.conf`  
Own pid: `~/.local/state/somafm/virtualizer-rs.pid`  
SIGUSR1 reloads the mode file. Any key except CSI/function-key leaks closes. Music keeps playing.

## Live wiring (chosen 2026-09-20)

User is sticking with Rust. Super+Shift+R / Super+Next / picker **Virtualizer** exec the Rust binary. Foot class is still `bear-virtualizer`. Python sources were not deleted. Fallback: `~/.config/omarchy/bin/bear-virtualizer` if the Rust binary is missing.

## Proven 2026-09-20 (sidecar, before wiring)

- Groove Salad was already on mpv.
- Sidecar window class `bear-virtualizer-rs`, title `Virtualizer RS`.
- SomaFM still launches Python: class `bear-virtualizer` running `python3 ~/.config/omarchy/bin/bear-virtualizer`.
- Python pidfile `virtualizer.pid` and Rust pidfile `virtualizer-rs.pid` stayed separate.

## What was not touched

- `~/.config/omarchy/bin/bear-virtualizer` (Python launcher still there)
- `~/.config/omarchy/bin/bear_viz/` (all Python modes still there)
- Hyprland keybinds (still `somafm virtualizer` / `virtualizer-switch`)
- systemd, PATH

Rewired: `~/.config/omarchy/bin/somafm` `open_virtualizer` now prefers the Rust binary. Python is the fallback.
- Sidecar does not toggle stay-awake / idle inhibit (Python viz still does that)

## CPU guess vs Python

Same machine, both in **bars**, each with its own `cava`:

| process | CPU (ps snapshot) | RSS |
|---|---|---|
| `bear-virtualizer-rs` | ~1.0% | ~3.3 MB |
| `python3 …/bear-virtualizer` | ~3.5% | ~15.7 MB |
| each `cava` | ~3–6% | ~14 MB |

Guess: the Rust process is about **2–4× cheaper** than the Python process on this Ivy Bridge box in bars mode. Most of the wall cost is still **cava**, which both sides spawn. Board/beams/tron were ported but not timed. Not a benchmark: one `ps` sample, two windows open at once, two cavas fighting the same PipeWire source.
