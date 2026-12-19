use std::fs;
use std::path::PathBuf;

pub const BARS: usize = 36;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Snap to a 6-bit grid (steps of 4). The palette wash blends every cell's
    /// colour a hair each frame for 40 frames; those one- or two-count moves
    /// are invisible at terminal cell size but they made the cell differ, so
    /// present() re-sent an SGR and foot repainted it. See bench/.
    pub const fn q(self) -> Rgb {
        Rgb(self.0 & !3, self.1 & !3, self.2 & !3)
    }
}

pub const NIGHT: Rgb = Rgb(8, 6, 5);
pub const VOID: Rgb = Rgb(0, 0, 0);
pub const SPARK: Rgb = Rgb(255, 236, 180);
pub const SPARK_POP: Rgb = Rgb(220, 28, 22);
pub const BARS_BG: Rgb = Rgb(8, 10, 12);
pub const MAGENTA_GRID: Rgb = Rgb(199, 80, 180);

pub const JUNK: &[u8] = b"#$%&*+/=?@\\^";
pub const SPARK_POPS: &[char] = &['+', 'x', '·', '°', 'o', '✦', '`', '✶'];

pub const RAMP: [Rgb; 9] = [
    Rgb(42, 18, 64),
    Rgb(90, 36, 120),
    Rgb(180, 55, 110),
    Rgb(232, 90, 70),
    Rgb(45, 140, 150),
    Rgb(45, 213, 183),
    Rgb(174, 217, 178),
    Rgb(222, 242, 203),
    Rgb(255, 255, 255),
];

pub const FIRE_RAMP: [Rgb; 10] = [
    Rgb(8, 5, 4),
    Rgb(48, 10, 2),
    Rgb(110, 18, 2),
    Rgb(170, 32, 4),
    Rgb(210, 58, 8),
    Rgb(240, 100, 14),
    Rgb(255, 148, 28),
    Rgb(255, 196, 58),
    Rgb(255, 232, 130),
    Rgb(255, 250, 210),
];

#[derive(Clone, Copy)]
pub struct Palette {
    pub ramp: &'static [Rgb],
    pub grid: Rgb,
    pub ghost: Rgb,
    pub fill: Rgb,
}

const fn hex(h: u32) -> Rgb {
    Rgb(((h >> 16) & 0xFF) as u8, ((h >> 8) & 0xFF) as u8, (h & 0xFF) as u8)
}

pub const PALETTES: [Palette; 7] = [
    Palette {
        ramp: &RAMP,
        grid: MAGENTA_GRID,
        ghost: Rgb(35, 55, 43),
        fill: Rgb(174, 217, 178),
    },
    Palette {
        ramp: &[hex(0x8A008A), hex(0x00D1FF), hex(0xFFFFFF)],
        grid: hex(0x00D1FF),
        ghost: hex(0x2A0033),
        fill: hex(0x00D1FF),
    },
    Palette {
        ramp: &[hex(0x88F7E2), hex(0x44D492), hex(0xF5EB67), hex(0xFFA15C), hex(0xFA233E)],
        grid: hex(0xFA233E),
        ghost: hex(0x3A1020),
        fill: hex(0xF5EB67),
    },
    Palette {
        ramp: &[
            hex(0xE81416),
            hex(0xFFA500),
            hex(0xFAEB36),
            hex(0x79C314),
            hex(0x487DE7),
            hex(0x4B369D),
            hex(0x70369D),
        ],
        grid: hex(0x70369D),
        ghost: hex(0x1A1030),
        fill: hex(0xFAEB36),
    },
    Palette {
        ramp: &[hex(0xFFFFFF), hex(0xFFF75D), hex(0xFE650D), hex(0x8A003C), hex(0x00C3FF)],
        grid: hex(0xFE650D),
        ghost: hex(0x2A0808),
        fill: hex(0xFFF75D),
    },
    Palette {
        ramp: &[hex(0x00315C), hex(0x0075DB), hex(0x78B9F2), hex(0xB2E7DE), hex(0x57EAF7)],
        grid: hex(0x57EAF7),
        ghost: hex(0x0A1A28),
        fill: hex(0xB2E7DE),
    },
    Palette {
        ramp: &[hex(0x008000), hex(0x00CB00), hex(0x00FF00), hex(0xEDA000)],
        grid: hex(0x00FF00),
        ghost: hex(0x0A180A),
        fill: hex(0xEDA000),
    },
];

pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    Rgb(
        (a.0 as f64 + (b.0 as f64 - a.0 as f64) * t) as u8,
        (a.1 as f64 + (b.1 as f64 - a.1 as f64) * t) as u8,
        (a.2 as f64 + (b.2 as f64 - a.2 as f64) * t) as u8,
    )
}

pub fn lerp_ramp(ramp: &[Rgb], i: f64) -> Rgb {
    if ramp.is_empty() {
        return Rgb(255, 255, 255);
    }
    if ramp.len() == 1 {
        return ramp[0];
    }
    let i = i.clamp(0.0, 0.999);
    let n = (ramp.len() - 1) as f64;
    let x = i * n;
    let a = x as usize;
    let t = x - a as f64;
    let c0 = ramp[a];
    let c1 = ramp[(a + 1).min(ramp.len() - 1)];
    mix(c0, c1, t)
}

/// Continuous, by decision (2026-12-09). Quantizing heat to 10-24 levels cut
/// campfire's terminal traffic 42-72% - the fire changes in about 81% of cells
/// every frame, so a diff has nothing to skip there - but at terminal cell size
/// the flame posterizes into flat blocks with hard step edges. Campfire already
/// went 19.5% -> 5.8% foot CPU from the diffed present(), and the look is worth
/// more than the last point. Numbers in bench/README.md; the knob itself is
/// git log 518ff7c if anyone wants to revisit it.
pub fn fire_color(heat: f64) -> Rgb {
    if heat <= 0.004 {
        return NIGHT;
    }
    lerp_ramp(&FIRE_RAMP, 0.08 + 0.92 * heat.min(1.0))
}

pub struct PaletteWash {
    interval: f64,
    next_at: f64,
    i: usize,
    src: Palette,
    dst: Palette,
    mix_t: f64,
    pub ramp: [Rgb; 8],
    pub grid: Rgb,
    pub ghost: Rgb,
    pub fill: Rgb,
}

impl PaletteWash {
    pub fn new(interval: f64, now: f64) -> Self {
        let p = PALETTES[0];
        let mut w = Self {
            interval,
            next_at: now + interval,
            i: 0,
            src: p,
            dst: p,
            mix_t: 1.0,
            ramp: [Rgb(0, 0, 0); 8],
            grid: p.grid,
            ghost: p.ghost,
            fill: p.fill,
        };
        w.apply();
        w
    }

    fn apply(&mut self) {
        let t = self.mix_t.min(1.0);
        self.grid = mix(self.src.grid, self.dst.grid, t);
        self.ghost = mix(self.src.ghost, self.dst.ghost, t);
        self.fill = mix(self.src.fill, self.dst.fill, t);
        let n = 8.0;
        for i in 0..8 {
            self.ramp[i] = mix(
                lerp_ramp(self.src.ramp, i as f64 / (n - 1.0)),
                lerp_ramp(self.dst.ramp, i as f64 / (n - 1.0)),
                t,
            );
        }
    }

    pub fn step(&mut self, now: f64) -> bool {
        let mut started = false;
        if now >= self.next_at {
            self.next_at = now + self.interval;
            self.src = self.dst;
            self.i = (self.i + 1) % PALETTES.len();
            self.dst = PALETTES[self.i];
            self.mix_t = 0.0;
            started = true;
        }
        if self.mix_t < 1.0 {
            self.mix_t = (self.mix_t + 1.0 / 40.0).min(1.0);
            self.apply();
        }
        started
    }
}

pub fn mode_path() -> PathBuf {
    home_state().join("virtualizer-mode")
}

pub fn pid_path_rs() -> PathBuf {
    home_state().join("virtualizer-rs.pid")
}

pub fn home_state() -> PathBuf {
    dirs_state()
}

fn dirs_state() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(home).join(".local/state/somafm")
}

/// Modes in cycle order. Keep in sync with the help overlay copy.
pub const MODES: [&str; 5] = ["bars", "campfire", "board", "tron", "mandala"];

/// Next mode after `cur`, wrapping around. Unknown names restart at bars.
pub fn next_mode(cur: &str) -> &'static str {
    MODES
        .iter()
        .position(|m| *m == cur)
        .map_or(MODES[0], |i| MODES[(i + 1) % MODES.len()])
}

#[cfg(test)]
mod cycle_tests {
    use super::{next_mode, MODES};

    #[test]
    fn cycling_visits_every_mode_once_then_repeats() {
        let mut seen = Vec::new();
        let mut m = "bars";
        for _ in 0..MODES.len() {
            m = next_mode(m);
            seen.push(m);
        }
        assert_eq!(seen, vec!["campfire", "board", "tron", "mandala", "bars"]);
        assert_eq!(next_mode("nonsense"), "bars");
    }
}

/// Persist the mode so launchers and `kill -USR1` readers stay in sync.
pub fn write_mode(mode: &str) {
    let _ = fs::write(mode_path(), format!("{mode}\n"));
}

pub fn read_mode() -> &'static str {
    match fs::read_to_string(mode_path()) {
        Ok(s) => match s.trim() {
            "campfire" => "campfire",
            "board" => "board",
            "tron" => "tron",
            "mandala" => "mandala",
            _ => "bars",
        },
        Err(_) => "bars",
    }
}

pub fn cava_conf(path: &str) {
    let body = format!(
        "[general]
framerate = 30
bars = {BARS}
autosens = 1
[input]
method = pipewire
source = auto
[output]
method = raw
channels = mono
raw_target = /dev/stdout
bit_format = 16bit
"
    );
    let _ = fs::write(path, body);
}
