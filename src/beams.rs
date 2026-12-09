use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use crate::color::{lerp_ramp, mix, JUNK, PALETTES, TTE_BEAMS_I, VOID, Palette, Rgb};
use crate::font::{clean_mark, layout_mark, split_icy, LINE_STRIDE};
use crate::rng::Rng;
use crate::term::Frame;

const ROW_BEAM: [char; 3] = ['▂', '▁', '_'];
const COL_BEAM: [char; 4] = ['▌', '▐', '▎', '▏'];

pub struct Beams {
    cols: usize,
    rows: usize,
    occ: Vec<u8>,
    reveal: Vec<f64>,
    junk: Vec<Option<char>>,
    tw: usize,
    th: usize,
    ox: usize,
    oy: usize,
    gw: usize,
    gh: usize,
    text: String,
    station: String,
    artist: String,
    title_name: String,
    phase: &'static str,
    assemble: f64,
    sweep: f64,
    prev_e: f64,
    poll_i: u32,
    row_band: Vec<f64>,
    vbeams: Vec<[f64; 3]>,
    ink_cols: Vec<usize>,
    dissolve: i32,
    pending_text: Option<String>,
    line_stride: usize,
    rng: Rng,
    state: PathBuf,
    atlas: PathBuf,
    started: Instant,
    next_flip: f64,
    next_palette: f64,
    palette_i: usize,
    palette_from: Palette,
    palette_to: Palette,
    palette_mix: f64,
    ramp: [Rgb; 8],
    grid: Rgb,
    ghost: Rgb,
    fill: Rgb,
}

impl Beams {
    pub fn new() -> Self {
        let hero = PALETTES[TTE_BEAMS_I];
        let mut s = Self {
            cols: 0,
            rows: 0,
            occ: Vec::new(),
            reveal: Vec::new(),
            junk: Vec::new(),
            tw: 1,
            th: 1,
            ox: 0,
            oy: 0,
            gw: 1,
            gh: 1,
            text: String::new(),
            station: "BEAR".into(),
            artist: String::new(),
            title_name: String::new(),
            phase: "station",
            assemble: 0.0,
            sweep: -8.0,
            prev_e: 0.0,
            poll_i: 0,
            row_band: Vec::new(),
            vbeams: Vec::new(),
            ink_cols: Vec::new(),
            dissolve: 0,
            pending_text: None,
            line_stride: LINE_STRIDE,
            rng: Rng::from_entropy(),
            state: crate::color::home_state(),
            atlas: {
                let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
                PathBuf::from(runtime).join("omarchy-radio-atlas/status.json")
            },
            started: Instant::now(),
            next_flip: 19.0,
            next_palette: 19.0,
            palette_i: TTE_BEAMS_I,
            palette_from: hero,
            palette_to: hero,
            palette_mix: 1.0,
            ramp: [Rgb(0, 0, 0); 8],
            grid: hero.grid,
            ghost: hero.ghost,
            fill: hero.fill,
        };
        s.apply_palette();
        s
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    fn gidx(&self, x: usize, y: usize) -> usize {
        y * self.gw + x
    }

    fn read_label(&self) -> (String, String, String) {
        let mut station = "BEAR".to_string();
        let mut song = String::new();
        let mut extra = String::new();
        let src = fs::read_to_string(self.state.join("source"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "soma".into());
        if src == "atlas" {
            match fs::read_to_string(&self.atlas) {
                Ok(raw) => {
                    if let Some((st, so, ex)) = parse_atlas(&raw) {
                        station = st;
                        song = so;
                        extra = ex;
                    } else {
                        station = "RADIO ATLAS".into();
                    }
                }
                Err(_) => station = "RADIO ATLAS".into(),
            }
        } else {
            if let Ok(s) = fs::read_to_string(self.state.join("station")) {
                let s = s.trim();
                if !s.is_empty() {
                    station = s.to_string();
                }
            }
            if let Ok(s) = fs::read_to_string(self.state.join("song")) {
                song = s.trim().to_string();
            }
        }
        let (mut artist, mut title) = split_icy(&song);
        let station_c = clean_mark(&station);
        if artist.is_empty() && !extra.is_empty() {
            artist = clean_mark(&extra);
        }
        if title == station_c {
            title.clear();
        }
        if artist == station_c {
            artist.clear();
        }
        if !artist.is_empty() && artist == title {
            artist.clear();
        }
        (station_c, artist, title)
    }

    fn phase_hold(&self) -> f64 {
        match self.phase {
            "artist" => 9.0,
            "title" => 10.0,
            _ => 19.0,
        }
    }

    fn phase_text(&self) -> String {
        match self.phase {
            "artist" => {
                if !self.artist.is_empty() {
                    self.artist.clone()
                } else if !self.title_name.is_empty() {
                    self.title_name.clone()
                } else {
                    self.station.clone()
                }
            }
            "title" => {
                if !self.title_name.is_empty() {
                    self.title_name.clone()
                } else if !self.artist.is_empty() {
                    self.artist.clone()
                } else {
                    self.station.clone()
                }
            }
            _ => self.station.clone(),
        }
    }

    fn next_phase(&self) -> &'static str {
        match self.phase {
            "station" => {
                if !self.artist.is_empty() {
                    "artist"
                } else if !self.title_name.is_empty() {
                    "title"
                } else {
                    "station"
                }
            }
            "artist" => {
                if !self.title_name.is_empty() {
                    "title"
                } else {
                    "station"
                }
            }
            _ => "station",
        }
    }

    fn apply_palette(&mut self) {
        let t = self.palette_mix.min(1.0);
        let a = self.palette_from;
        let b = self.palette_to;
        self.grid = mix(a.grid, b.grid, t);
        self.ghost = mix(a.ghost, b.ghost, t);
        self.fill = mix(a.fill, b.fill, t);
        for i in 0..8 {
            self.ramp[i] = mix(
                lerp_ramp(a.ramp, i as f64 / 7.0),
                lerp_ramp(b.ramp, i as f64 / 7.0),
                t,
            );
        }
    }

    fn begin_flip(&mut self, text: String) {
        if text.is_empty() || text == self.text {
            return;
        }
        self.pending_text = Some(text);
        self.dissolve = 18;
        self.sweep = 0.0;
        for y in 0..self.gh {
            for x in 0..self.gw {
                let i = self.gidx(x, y);
                if self.occ.get(i).copied().unwrap_or(0) != 0 {
                    self.junk[i] = Some(JUNK[self.rng.randrange(JUNK.len())] as char);
                    self.reveal[i] = 1.0;
                }
            }
        }
    }

    fn set_text(&mut self, text: &str, decrypt: bool) {
        let lay = layout_mark(text, self.cols.max(20), self.rows.max(10));
        self.tw = lay.tw;
        self.th = lay.th;
        self.ox = lay.ox;
        self.oy = lay.oy;
        self.gw = lay.gw;
        self.gh = lay.gh;
        self.line_stride = lay.stride;
        self.occ = lay.occ.into_iter().flatten().collect();
        let n = self.gw * self.gh;
        self.reveal = vec![0.0; n];
        self.junk = vec![None; n];
        for y in 0..self.gh {
            for x in 0..self.gw {
                let i = self.gidx(x, y);
                if self.occ.get(i).copied().unwrap_or(0) != 0 {
                    self.reveal[i] = 0.18;
                }
            }
        }
        self.text = text.to_string();
        self.row_band = vec![0.0; self.gh];
        self.vbeams.clear();
        self.ink_cols = (0..self.gw)
            .filter(|&x| (0..self.gh).any(|y| self.occ.get(self.gidx(x, y)).copied().unwrap_or(0) != 0))
            .collect();
        if decrypt {
            self.assemble = 1.0;
            for y in 0..self.gh {
                for x in 0..self.gw {
                    let i = self.gidx(x, y);
                    if self.occ.get(i).copied().unwrap_or(0) != 0 {
                        self.junk[i] = Some(JUNK[self.rng.randrange(JUNK.len())] as char);
                    }
                }
            }
        }
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        self.cols = cols;
        self.rows = rows;
        if self.text.is_empty() {
            let (station, artist, title) = self.read_label();
            self.station = station.clone();
            self.artist = artist;
            self.title_name = title;
            self.phase = "station";
            self.set_text(&station, true);
            return;
        }
        let t = self.text.clone();
        self.set_text(&t, false);
    }

    pub fn step(&mut self, bars: &[f64]) {
        self.poll_i += 1;
        let now = self.now();
        if self.poll_i % 8 == 1 {
            let (station, artist, title) = self.read_label();
            let icy_changed = artist != self.artist || title != self.title_name;
            self.station = station.clone();
            self.artist = artist;
            self.title_name = title;
            if icy_changed && (!self.artist.is_empty() || !self.title_name.is_empty()) {
                self.phase = if !self.artist.is_empty() { "artist" } else { "title" };
                self.next_flip = now + self.phase_hold();
                let t = self.phase_text();
                self.begin_flip(t);
            } else if icy_changed && self.phase != "station" {
                self.phase = "station";
                self.next_flip = now + 19.0;
                self.begin_flip(station);
            }
        }
        if self.dissolve == 0 && now >= self.next_flip {
            self.phase = self.next_phase();
            self.next_flip = now + self.phase_hold();
            let t = self.phase_text();
            self.begin_flip(t);
        }
        if now >= self.next_palette {
            self.next_palette = now + 19.0;
            self.palette_from = self.palette_to;
            self.palette_i = (self.palette_i + 1) % PALETTES.len();
            self.palette_to = PALETTES[self.palette_i];
            self.palette_mix = 0.0;
            self.sweep = 0.0;
        }
        if self.palette_mix < 1.0 {
            self.palette_mix = (self.palette_mix + 1.0 / 40.0).min(1.0);
            self.apply_palette();
        }
        if self.dissolve > 0 {
            self.dissolve -= 1;
            for y in 0..self.gh {
                for x in 0..self.gw {
                    let i = self.gidx(x, y);
                    if self.occ.get(i).copied().unwrap_or(0) != 0 {
                        self.junk[i] = Some(JUNK[self.rng.randrange(JUNK.len())] as char);
                    }
                }
            }
            if self.dissolve == 0 {
                if let Some(text) = self.pending_text.take() {
                    self.set_text(&text, true);
                    self.sweep = 0.0;
                }
            }
        }

        let n = bars.len();
        if n < 2 || self.gh < 1 {
            return;
        }
        let energy = bars.iter().sum::<f64>() / n as f64;
        let lo = (n / 6).max(1);
        let bass = bars[..lo].iter().sum::<f64>() / lo as f64;
        let treble = bars[n * 2 / 3..].iter().sum::<f64>() / (n - n * 2 / 3).max(1) as f64;
        let onset = energy > 0.18 && energy > self.prev_e + 0.07;
        self.prev_e = energy * 0.4 + self.prev_e * 0.6;
        if onset {
            self.sweep = 0.0;
        }
        if self.sweep >= 0.0 {
            self.sweep += (2.4_f64).max(5.5 * energy);
            if self.sweep > self.gw as f64 + 12.0 {
                self.sweep = -8.0;
            }
        }
        if treble > 0.42 && self.vbeams.len() < 3 && !self.ink_cols.is_empty() && self.rng.chance(treble * 0.22)
        {
            let col = self.ink_cols[self.rng.randrange(self.ink_cols.len())] as f64;
            self.vbeams.push([col, -2.0, 0.5 + 1.1 * energy]);
        }
        if !self.vbeams.is_empty() {
            for b in &mut self.vbeams {
                b[1] += b[2];
            }
            let gh = self.gh as f64;
            self.vbeams.retain(|b| b[1] < gh + 6.0);
        }
        if self.assemble > 0.0 {
            self.assemble = (self.assemble - 1.0 / 28.0).max(0.0);
        }

        let gw = self.gw;
        let gh = self.gh;
        let written_frac = self.assemble;
        for y in 0..gh {
            let u = y as f64 / (gh - 1).max(1) as f64 * (n - 1) as f64;
            let i = u as usize;
            let f = u - i as f64;
            let band = bars[i] * (1.0 - f) + bars[(i + 1).min(n - 1)] * f;
            if y < self.row_band.len() {
                self.row_band[y] = self.row_band[y] * 0.6 + band * 0.4;
            }
            let audio_w = band * (0.42 + 0.85 * bass);
            let limit = if written_frac > 0.0 {
                audio_w.max(1.0 - written_frac)
            } else {
                audio_w
            };
            let written = limit * gw as f64;
            for x in 0..gw {
                let idx = y * gw + x;
                if self.occ.get(idx).copied().unwrap_or(0) == 0 {
                    self.reveal[idx] = 0.0;
                    self.junk[idx] = None;
                    continue;
                }
                let target = if (x as f64 + 0.5) <= written || self.junk[idx].is_some() {
                    1.0
                } else {
                    0.16
                };
                self.reveal[idx] += (target - self.reveal[idx]) * 0.28;
                let edge = x as f64 + 0.5 > written - 1.6;
                if written_frac > 0.04 && x as f64 / gw.max(1) as f64 > 1.0 - written_frac {
                    self.junk[idx] = Some(JUNK[self.rng.randrange(JUNK.len())] as char);
                } else if treble > 0.32 && edge && self.rng.chance(treble * 0.35) {
                    self.junk[idx] = Some(JUNK[self.rng.randrange(JUNK.len())] as char);
                } else if self.junk[idx].is_some() && self.rng.chance(0.25 + 0.5 * bass) {
                    self.junk[idx] = None;
                }
            }
        }
    }

    pub fn draw(&self, frame: &mut Frame, cols: usize, rows: usize) {
        frame.resize(cols, rows, VOID);
        frame.fill(VOID);
        let tw = self.tw.max(1);
        let th = self.th.max(1);
        let ox = self.ox;
        let oy = self.oy;
        let gw = self.gw;
        let gh = self.gh;
        let sweep = self.sweep;
        for ty in 0..rows {
            let gy = if ty >= oy { (ty - oy) / th } else { usize::MAX };
            let beam_row = th > 0
                && gy < gh
                && gy % self.line_stride == 3
                && ty >= oy
                && (ty - oy) % th == th / 2;
            let x0 = ox.saturating_sub(2);
            let x1 = (ox + gw * tw + 2).min(cols);
            let gyf = if ty >= oy {
                (ty - oy) as f64 / th as f64
            } else {
                -1.0
            };
            for tx in 0..cols {
                let gx = if tx >= ox { (tx - ox) / tw } else { usize::MAX };
                let in_g = gy < gh && gx < gw;
                let gxf = if tx >= ox {
                    (tx - ox) as f64 / tw as f64
                } else {
                    -1.0
                };
                let dd = if sweep >= 0.0 { Some(sweep - gxf) } else { None };
                let kick_head = dd.map(|d| d.abs() < 1.15).unwrap_or(false);
                let mut tail = 0.0;
                if let Some(d) = dd {
                    if (1.15..5.5).contains(&d) {
                        tail = 1.0 - (d - 1.15) / 4.35;
                    }
                }
                let mut col_hit = false;
                let mut col_tail: f64 = 0.0;
                let mut col_glyph = COL_BEAM[0];
                for b in &self.vbeams {
                    if b[0] as usize != gx {
                        continue;
                    }
                    let dv = b[1] - gyf;
                    if dv.abs() < 0.9 {
                        col_hit = true;
                        col_glyph = COL_BEAM[(b[1].abs() as usize) % COL_BEAM.len()];
                    } else if (0.9..4.0).contains(&dv) {
                        col_tail = col_tail.max(1.0 - (dv - 0.9) / 3.1);
                        col_glyph = COL_BEAM[(dv as usize).min(3)];
                    }
                }
                if in_g && self.occ.get(gy * gw + gx).copied().unwrap_or(0) != 0 {
                    let junk = self.junk.get(gy * gw + gx).copied().flatten();
                    let rev = self.reveal.get(gy * gw + gx).copied().unwrap_or(0.0);
                    let (col, ch) = if kick_head {
                        (Rgb(255, 255, 255), '█')
                    } else if col_hit {
                        (mix(self.grid, lerp_ramp(&self.ramp, 0.92), 0.55), col_glyph)
                    } else if let Some(j) = junk {
                        (mix(self.grid, self.fill, 0.35), j)
                    } else {
                        let mut col = mix(self.ghost, lerp_ramp(&self.ramp, 0.42 + 0.5 * rev), rev);
                        let beam_tail = tail.max(col_tail);
                        if beam_tail > 0.0 {
                            col = mix(col, lerp_ramp(&self.ramp, 0.96), 0.75 * beam_tail);
                            let ch = if col_tail >= tail && col_tail > 0.35 {
                                col_glyph
                            } else {
                                '█'
                            };
                            (col, ch)
                        } else {
                            (col, '█')
                        }
                    };
                    frame.put(tx, ty, ch, col, VOID);
                } else if in_g && dd.map(|d| d.abs() < 0.6).unwrap_or(false) {
                    let col = mix(VOID, self.grid, 0.30);
                    frame.put(tx, ty, '▎', col, VOID);
                } else if beam_row && tx >= x0 && tx < x1 {
                    let u = gy as f64 / (gh - 1).max(1) as f64;
                    let band = self.row_band.get(gy).copied().unwrap_or(0.0);
                    let glow = (0.16 + 0.22 * u + 0.38 * band).min(0.72);
                    let col = mix(VOID, self.grid, glow);
                    let ch = if glow > 0.55 {
                        ROW_BEAM[0]
                    } else if glow > 0.32 {
                        ROW_BEAM[1]
                    } else {
                        ROW_BEAM[2]
                    };
                    frame.put(tx, ty, ch, col, VOID);
                } else {
                    frame.put(tx, ty, ' ', VOID, VOID);
                }
            }
        }
    }
}

fn parse_atlas(raw: &str) -> Option<(String, String, String)> {
    // Tiny extractor: enough for Atlas status.json fields the Python reads.
    let station_name = json_str(raw, "name").or_else(|| json_str(raw, "title"));
    let mut station = station_name.unwrap_or_else(|| "RADIO ATLAS".into());
    if station.is_empty() {
        station = "RADIO ATLAS".into();
    }
    let mut song = String::new();
    for key in ["song", "now_playing", "title"] {
        if let Some(v) = json_str(raw, key) {
            if !v.trim().is_empty() {
                song = v;
                break;
            }
        }
    }
    let extra = json_str(raw, "artist")
        .filter(|s| !s.trim().is_empty())
        .or_else(|| json_str(raw, "country").filter(|s| !s.trim().is_empty()))
        .or_else(|| json_str(raw, "countryCode").filter(|s| !s.trim().is_empty()))
        .or_else(|| {
            json_str(raw, "tags").and_then(|t| {
                t.split(',').next().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
            })
        })
        .unwrap_or_default();
    Some((station, song, extra))
}

fn json_str(raw: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\"");
    let i = raw.find(&pat)?;
    let rest = &raw[i + pat.len()..];
    let rest = rest.trim_start();
    if !rest.starts_with(':') {
        return None;
    }
    let rest = rest[1..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let rest = &rest[1..];
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(n) = chars.next() {
                out.push(n);
            }
        } else if c == '"' {
            break;
        } else {
            out.push(c);
        }
    }
    Some(out)
}
