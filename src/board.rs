use std::collections::HashSet;

use crate::color::{lerp_ramp, mix, BARS, NIGHT, PaletteWash};
use crate::rng::Rng;
use crate::term::Frame;

enum Undo {
    Row { r: usize, d: i32 },
    Col { c: usize, d: i32 },
    Diag { dx: i32, dy: i32 },
    Lane { path: Vec<(usize, usize)>, d: i32 },
    Swap { a: (usize, usize), b: (usize, usize) },
}

pub struct Board {
    tw: usize,
    th: usize,
    nx: usize,
    ny: usize,
    ox: usize,
    oy: usize,
    perm: Vec<(usize, usize)>,
    alive: Vec<u8>,
    prev_e: f64,
    prev_peak: f64,
    prev_bars: Vec<f64>,
    last_fire: i64,
    cool: i32,
    life_phase: i32,
    undo: Vec<Undo>,
    rng: Rng,
    birth: [bool; 9],
    survive: [bool; 9],
    shock_cells: HashSet<(usize, usize)>,
    shock_left: i32,
    ripples: Vec<[f64; 4]>,
    tick: i64,
    wash: PaletteWash,
}

impl Board {
    pub fn new() -> Self {
        let mut birth = [false; 9];
        birth[3] = true;
        let mut survive = [false; 9];
        survive[2] = true;
        survive[3] = true;
        Self {
            tw: 4,
            th: 2,
            nx: 0,
            ny: 0,
            ox: 0,
            oy: 0,
            perm: Vec::new(),
            alive: Vec::new(),
            prev_e: 0.0,
            prev_peak: 0.0,
            prev_bars: Vec::new(),
            last_fire: 0,
            cool: 0,
            life_phase: 0,
            undo: Vec::new(),
            rng: Rng::from_entropy(),
            birth,
            survive,
            shock_cells: HashSet::new(),
            shock_left: 0,
            ripples: Vec::new(),
            tick: 0,
            wash: PaletteWash::new(19.0, monotonic()),
        }
    }

    fn idx(&self, x: usize, y: usize) -> usize {
        y * self.nx + x
    }

    fn tile_color(&self, x: usize, y: usize) -> crate::color::Rgb {
        let nx = self.nx.max(2);
        let ny = self.ny.max(2);
        let u = x as f64 / (nx - 1) as f64;
        let v = y as f64 / (ny - 1) as f64;
        let t = (u * 0.70 + v * 0.30 + 0.16 * (u * 5.2).sin() + 0.10 * (v * 4.1).sin()).rem_euclid(1.0);
        lerp_ramp(&self.wash.ramp, 0.10 + 0.88 * t)
    }

    fn frame_size(&self) -> (usize, usize) {
        (self.nx * self.tw + 1, self.ny * self.th + 1)
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let mut nx = ((cols - 1) / 8).clamp(8, 16);
        let mut ny = ((rows - 1) / 4).clamp(6, 11);
        let tw = ((cols - 1) / nx).max(4);
        let th = ((rows - 1) / ny).max(2);
        nx = ((cols - 1) / tw).max(4);
        ny = ((rows - 1) / th).max(4);
        while nx > 4 && nx * tw + 1 > cols {
            nx -= 1;
        }
        while ny > 4 && ny * th + 1 > rows {
            ny -= 1;
        }
        let ox = cols.saturating_sub(nx * tw + 1) / 2;
        let oy = rows.saturating_sub(ny * th + 1) / 2;
        if nx == self.nx && ny == self.ny && tw == self.tw && th == self.th {
            self.ox = ox;
            self.oy = oy;
            return;
        }
        self.tw = tw;
        self.th = th;
        self.nx = nx;
        self.ny = ny;
        self.ox = ox;
        self.oy = oy;
        self.perm = (0..ny)
            .flat_map(|y| (0..nx).map(move |x| (x, y)))
            .collect();
        self.alive = (0..nx * ny)
            .map(|_| if self.rng.chance(0.28) { 1 } else { 0 })
            .collect();
        self.undo.clear();
        self.shock_cells.clear();
        self.shock_left = 0;
        self.ripples.clear();
        for _ in 0..14 {
            let dummy: Vec<f64> = (0..BARS).map(|_| self.rng.random()).collect();
            let b = self.rng.random();
            let t = self.rng.random();
            self.slide(&dummy, b, t);
        }
    }

    fn set_rules(&mut self, birth: &[usize], survive: &[usize]) {
        self.birth = [false; 9];
        self.survive = [false; 9];
        for &b in birth {
            if b < 9 {
                self.birth[b] = true;
            }
        }
        for &s in survive {
            if s < 9 {
                self.survive[s] = true;
            }
        }
    }

    fn tick_life(&mut self) -> Vec<(usize, usize)> {
        let nx = self.nx;
        let ny = self.ny;
        let old = self.alive.clone();
        let mut new = vec![0u8; nx * ny];
        let mut born = Vec::new();
        for y in 0..ny {
            for x in 0..nx {
                let mut n = 0;
                for dy in [-1isize, 0, 1] {
                    let yy = ((y as isize + dy).rem_euclid(ny as isize)) as usize;
                    for dx in [-1isize, 0, 1] {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let xx = ((x as isize + dx).rem_euclid(nx as isize)) as usize;
                        if old[yy * nx + xx] != 0 {
                            n += 1;
                        }
                    }
                }
                let a = old[y * nx + x];
                if a != 0 {
                    if self.survive[n] {
                        new[y * nx + x] = (a + 1).min(36);
                    }
                } else if self.birth[n] {
                    new[y * nx + x] = 1;
                    born.push((x, y));
                }
            }
        }
        self.alive = new;
        born
    }

    fn add_ripples(&mut self, origins: &[(usize, usize)], limit: usize) {
        if origins.is_empty() || self.ripples.len() >= 6 {
            return;
        }
        let mut o = origins.to_vec();
        self.rng.shuffle(&mut o);
        for &(x, y) in o.iter().take(limit) {
            if self.ripples.len() >= 6 {
                break;
            }
            self.ripples.push([x as f64, y as f64, 0.0, 0.0]);
        }
    }

    fn step_ripples(&mut self) {
        let mut nxt = Vec::new();
        for r in &self.ripples {
            let age = r[3] + 1.0;
            let radius = age / 12.5;
            if radius <= 8.0 {
                nxt.push([r[0], r[1], radius, age]);
            }
        }
        self.ripples = nxt;
    }

    fn ripple_mix(&self, tx: usize, ty: usize) -> f64 {
        let mut best: f64 = 0.0;
        for r in &self.ripples {
            let d = ((tx as f64 - r[0]).hypot(ty as f64 - r[1])).abs();
            let band = (d - r[2]).abs();
            if band < 0.8 {
                best = best.max(1.0 - band / 0.8);
            }
        }
        best
    }

    fn live_count(&self) -> usize {
        self.alive.iter().filter(|&&a| a != 0).count()
    }

    fn seed_from_audio(&mut self, bars: &[f64], force: bool) -> Vec<(usize, usize)> {
        let nx = self.nx;
        let ny = self.ny;
        let n = bars.len();
        let mut injected = Vec::new();
        let thresh = if force { 0.38 } else { 0.42 };
        let chance = if force { 0.10 } else { 0.05 };
        for x in 0..nx {
            let u = x as f64 / (nx - 1).max(1) as f64 * (n - 1) as f64;
            let i = u as usize;
            let f = u - i as f64;
            let v = bars[i] * (1.0 - f) + bars[(i + 1).min(n - 1)] * f;
            if v > thresh && (force || self.rng.chance(v * chance)) {
                let mut y = ny - 1 - (v * (ny as f64 * 0.55)) as usize;
                let jitter = self.rng.randint(-1, 1);
                y = (y as i32 + jitter).clamp(0, ny as i32 - 1) as usize;
                if self.alive[self.idx(x, y)] == 0 {
                    injected.push((x, y));
                }
                let i = self.idx(x, y);
                self.alive[i] = self.alive[i].max(1);
            }
        }
        if force && injected.is_empty() {
            let k = bars
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(i, _)| i)
                .unwrap_or(0);
            let x = (k as f64 / (n - 1).max(1) as f64 * (nx - 1) as f64) as usize;
            let y = (ny - 1 - (bars[k] * (ny as f64 * 0.5)) as usize).min(ny - 1);
            injected.push((x, y));
            let i = self.idx(x, y);
            self.alive[i] = self.alive[i].max(1);
        }
        injected
    }

    fn slide_row(&mut self, r: usize, d: i32) {
        let nx = self.nx;
        let start = r * nx;
        let row = &mut self.perm[start..start + nx];
        if d > 0 {
            let last = row[nx - 1];
            for i in (1..nx).rev() {
                row[i] = row[i - 1];
            }
            row[0] = last;
        } else {
            let first = row[0];
            for i in 0..nx - 1 {
                row[i] = row[i + 1];
            }
            row[nx - 1] = first;
        }
    }

    fn slide_col(&mut self, c: usize, d: i32) {
        let ny = self.ny;
        let nx = self.nx;
        let mut col: Vec<(usize, usize)> = (0..ny).map(|y| self.perm[y * nx + c]).collect();
        if d > 0 {
            let last = col[ny - 1];
            for i in (1..ny).rev() {
                col[i] = col[i - 1];
            }
            col[0] = last;
        } else {
            let first = col[0];
            for i in 0..ny - 1 {
                col[i] = col[i + 1];
            }
            col[ny - 1] = first;
        }
        for y in 0..ny {
            self.perm[y * nx + c] = col[y];
        }
    }

    fn slide_diag(&mut self, dx: i32, dy: i32) {
        let nx = self.nx as i32;
        let ny = self.ny as i32;
        let src = self.perm.clone();
        for y in 0..self.ny {
            for x in 0..self.nx {
                let sy = (y as i32 - dy).rem_euclid(ny) as usize;
                let sx = (x as i32 - dx).rem_euclid(nx) as usize;
                self.perm[y * self.nx + x] = src[sy * self.nx + sx];
            }
        }
    }

    fn cycle_cells(&mut self, cells: &[(usize, usize)], d: i32) {
        if cells.len() < 2 {
            return;
        }
        let mut vals: Vec<(usize, usize)> = cells
            .iter()
            .map(|&(x, y)| self.perm[y * self.nx + x])
            .collect();
        if d > 0 {
            let last = *vals.last().unwrap();
            vals.pop();
            vals.insert(0, last);
        } else {
            let first = vals.remove(0);
            vals.push(first);
        }
        for (&(x, y), v) in cells.iter().zip(vals) {
            self.perm[y * self.nx + x] = v;
        }
    }

    fn diag_path(&self, x0: usize, y0: usize, dx: i32, dy: i32) -> Vec<(usize, usize)> {
        let nx = self.nx as i32;
        let ny = self.ny as i32;
        let mut cells = Vec::new();
        let mut seen = HashSet::new();
        let mut x = (x0 as i32).rem_euclid(nx);
        let mut y = (y0 as i32).rem_euclid(ny);
        while seen.insert((x as usize, y as usize)) {
            cells.push((x as usize, y as usize));
            x = (x + dx).rem_euclid(nx);
            y = (y + dy).rem_euclid(ny);
        }
        cells
    }

    fn shock<I: IntoIterator<Item = (usize, usize)>>(&mut self, cells: I) {
        self.shock_cells.extend(cells);
        self.shock_left = 10;
    }

    fn slide(&mut self, bars: &[f64], _bass: f64, _treble: f64) {
        let nx = self.nx;
        let ny = self.ny;
        let k = bars
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, _)| i)
            .unwrap_or(0);
        let nbar = (bars.len() - 1).max(1);
        let nmoves = 1 + if bars[k] > 0.75 { 1 } else { 0 };
        self.shock_cells.clear();
        let dirs4 = [(1, 1), (1, -1), (-1, 1), (-1, -1)];
        let dirs8 = [
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
            (1, 0),
            (0, 1),
            (-1, 0),
            (0, -1),
        ];
        for _ in 0..nmoves {
            let roll = self.rng.random();
            let d = if self.rng.chance(0.5) { 1 } else { -1 };
            if roll < 0.20 {
                let r = ((k as f64 / nbar as f64 * (ny - 1) as f64) as i32 + self.rng.randint(-2, 2))
                    .rem_euclid(ny as i32) as usize;
                self.slide_row(r, d);
                self.undo.push(Undo::Row { r, d: -d });
                self.shock((0..nx).map(|x| (x, r)));
            } else if roll < 0.40 {
                let c = ((k as f64 / nbar as f64 * (nx - 1) as f64) as i32 + self.rng.randint(-2, 2))
                    .rem_euclid(nx as i32) as usize;
                self.slide_col(c, d);
                self.undo.push(Undo::Col { c, d: -d });
                self.shock((0..ny).map(|y| (c, y)));
            } else if roll < 0.72 {
                let (dx, dy) = dirs4[self.rng.randrange(4)];
                self.slide_diag(dx, dy);
                self.undo.push(Undo::Diag { dx: -dx, dy: -dy });
                self.shock((0..ny).flat_map(|y| (0..nx).filter(move |x| (x + y) % 2 == 0).map(move |x| (x, y))));
            } else if roll < 0.90 {
                let (dx, dy) = dirs4[self.rng.randrange(4)];
                let x0 = self.rng.randrange(nx);
                let y0 = self.rng.randrange(ny);
                let path = self.diag_path(x0, y0, dx, dy);
                self.cycle_cells(&path, d);
                self.undo.push(Undo::Lane {
                    path: path.clone(),
                    d: -d,
                });
                self.shock(path);
            } else {
                let x1 = self.rng.randrange(nx);
                let y1 = self.rng.randrange(ny);
                let (dx, dy) = dirs8[self.rng.randrange(8)];
                let x2 = (x1 as i32 + dx).rem_euclid(nx as i32) as usize;
                let y2 = (y1 as i32 + dy).rem_euclid(ny as i32) as usize;
                let a = self.perm[y1 * nx + x1];
                let b = self.perm[y2 * nx + x2];
                self.perm[y1 * nx + x1] = b;
                self.perm[y2 * nx + x2] = a;
                self.undo.push(Undo::Swap {
                    a: (x1, y1),
                    b: (x2, y2),
                });
                self.shock([(x1, y1), (x2, y2)]);
            }
        }
        if self.undo.len() > 24 {
            let drop = self.undo.len() - 24;
            self.undo.drain(0..drop);
        }
        if !self.shock_cells.is_empty() {
            let xs: i32 = self.shock_cells.iter().map(|p| p.0 as i32).sum();
            let ys: i32 = self.shock_cells.iter().map(|p| p.1 as i32).sum();
            let n = self.shock_cells.len() as i32;
            self.add_ripples(&[((xs / n) as usize, (ys / n) as usize)], 1);
        }
    }

    fn undo_slide(&mut self) {
        let Some(kind) = self.undo.pop() else {
            return;
        };
        self.shock_cells.clear();
        match kind {
            Undo::Row { r, d } => {
                self.slide_row(r, d);
                self.shock((0..self.nx).map(|x| (x, r)));
            }
            Undo::Col { c, d } => {
                self.slide_col(c, d);
                self.shock((0..self.ny).map(|y| (c, y)));
            }
            Undo::Diag { dx, dy } => {
                self.slide_diag(dx, dy);
                let cells: Vec<(usize, usize)> = (0..self.ny)
                    .flat_map(|y| {
                        (0..self.nx)
                            .filter(move |x| (x + y) % 2 == 0)
                            .map(move |x| (x, y))
                    })
                    .collect();
                self.shock(cells);
            }
            Undo::Lane { path, d } => {
                self.cycle_cells(&path, d);
                self.shock(path);
            }
            Undo::Swap { a, b } => {
                let (x1, y1) = a;
                let (x2, y2) = b;
                let nx = self.nx;
                let va = self.perm[y1 * nx + x1];
                let vb = self.perm[y2 * nx + x2];
                self.perm[y1 * nx + x1] = vb;
                self.perm[y2 * nx + x2] = va;
                self.shock([a, b]);
            }
        }
    }

    pub fn step(&mut self, bars: &[f64]) {
        let nx = self.nx;
        let ny = self.ny;
        if nx < 4 || ny < 4 || bars.is_empty() {
            return;
        }
        let n = bars.len();
        let energy = bars.iter().sum::<f64>() / n as f64;
        let peak = bars.iter().copied().fold(0.0, f64::max);
        let lo = (n / 6).max(1);
        let bass = bars[..lo].iter().sum::<f64>() / lo as f64;
        let treble = bars[n * 2 / 3..].iter().sum::<f64>() / (n - n * 2 / 3).max(1) as f64;
        if treble > 0.55 && bass < 0.35 {
            self.set_rules(&[2, 3], &[3]);
        } else if bass > 0.48 {
            self.set_rules(&[3], &[2, 3]);
        } else {
            self.set_rules(&[3, 6], &[2, 3]);
        }
        let flux = if self.prev_bars.len() == n {
            bars.iter()
                .zip(&self.prev_bars)
                .map(|(a, b)| (a - b).max(0.0))
                .sum::<f64>()
                / n as f64
        } else {
            0.0
        };
        self.prev_bars = bars.to_vec();
        let mut injected = self.seed_from_audio(bars, false);
        self.life_phase += 1;
        if self.life_phase % 2 == 0 {
            self.tick_life();
        }
        let live = self.live_count();
        let sparse = live < 3.max(nx * ny / 28);
        self.tick += 1;
        self.step_ripples();
        if self.shock_left > 0 {
            self.shock_left -= 1;
            if self.shock_left == 0 {
                self.shock_cells.clear();
            }
        }
        if self.wash.step(monotonic()) && self.nx > 0 && self.ny > 0 {
            let cx = self.nx / 2;
            let cy = self.ny / 2;
            self.add_ripples(&[(cx, cy)], 1);
            self.shock_cells = (0..self.ny)
                .flat_map(|y| (0..self.nx).map(move |x| (x, y)))
                .collect();
            self.shock_left = 10;
            self.last_fire = self.tick;
        }
        let onset = (energy > 0.16 && energy > self.prev_e + 0.042)
            || (peak > self.prev_peak + 0.09)
            || (flux > 0.09);
        self.prev_e = energy * 0.35 + self.prev_e * 0.65;
        self.prev_peak = peak * 0.35 + self.prev_peak * 0.65;
        let playing = energy > 0.05;
        let stale = self.tick - self.last_fire;
        let heartbeat = playing && stale > if energy > 0.22 { 90 } else { 135 };
        if sparse && playing {
            injected.extend(self.seed_from_audio(bars, true));
        }
        if self.cool > 0 {
            self.cool -= 1;
        } else if onset || heartbeat {
            self.slide(bars, bass, treble);
            if heartbeat && !injected.is_empty() {
                self.shock(injected.iter().copied());
                self.add_ripples(&injected, 1);
            }
            self.last_fire = self.tick;
            self.cool = 9;
        } else if energy < 0.12 && !self.undo.is_empty() && self.rng.chance(0.08) {
            self.undo_slide();
            self.cool = 8;
            self.last_fire = self.tick;
        }
    }

    fn seam_char(&self, bx: isize, by: isize) -> Option<char> {
        let (bw, bh) = self.frame_size();
        if bx < 0 || by < 0 || bx >= bw as isize || by >= bh as isize {
            return None;
        }
        let tw = self.tw as isize;
        let th = self.th as isize;
        let v = bx % tw == 0;
        let h = by % th == 0;
        if !v && !h {
            return None;
        }
        let left = bx == 0;
        let right = bx == bw as isize - 1;
        let top = by == 0;
        let bottom = by == bh as isize - 1;
        if v && h {
            return Some(match (top, bottom, left, right) {
                (true, _, true, _) => '┌',
                (true, _, _, true) => '┐',
                (_, true, true, _) => '└',
                (_, true, _, true) => '┘',
                (true, _, _, _) => '┬',
                (_, true, _, _) => '┴',
                (_, _, true, _) => '├',
                (_, _, _, true) => '┤',
                _ => '┼',
            });
        }
        Some(if v { '│' } else { '─' })
    }

    pub fn draw(&self, frame: &mut Frame, cols: usize, rows: usize) {
        frame.resize(cols, rows, NIGHT);
        frame.fill(NIGHT);
        let nx = self.nx;
        let ny = self.ny;
        if nx == 0 || ny == 0 {
            return;
        }
        let tw = self.tw;
        let th = self.th;
        let ox = self.ox as isize;
        let oy = self.oy as isize;
        let (bw, bh) = self.frame_size();
        for ty in 0..rows {
            let by = ty as isize - oy;
            for tx in 0..cols {
                let bx = tx as isize - ox;
                if by < 0 || bx < 0 || by >= bh as isize || bx >= bw as isize {
                    frame.put(tx, ty, ' ', NIGHT, NIGHT);
                    continue;
                }
                let tile_x = ((bx as usize) / tw).min(nx - 1);
                let tile_y_c = ((by as usize) / th).min(ny - 1);
                let (sx, sy) = self.perm[tile_y_c * nx + tile_x];
                let pic = self.tile_color(sx, sy);
                let age = self.alive[tile_y_c * nx + tile_x];
                let mut col = if age != 0 {
                    mix(
                        pic,
                        lerp_ramp(&self.wash.ramp, (0.55 + age as f64 / 40.0).min(0.95)),
                        0.28,
                    )
                } else {
                    mix(pic, NIGHT, 0.28)
                };
                let rip = self.ripple_mix(tile_x, tile_y_c);
                if rip > 0.0 {
                    col = mix(col, self.wash.fill, 0.5 * rip);
                }
                if let Some(ch) = self.seam_char(bx, by) {
                    let shocked = self.shock_left > 0
                        && (self.shock_cells.contains(&(tile_x, tile_y_c))
                            || (bx as usize % tw == 0
                                && tile_x > 0
                                && self.shock_cells.contains(&(tile_x - 1, tile_y_c)))
                            || (by as usize % th == 0
                                && tile_y_c > 0
                                && self.shock_cells.contains(&(tile_x, tile_y_c - 1)))
                            || (bx == bw as isize - 1 && self.shock_cells.contains(&(nx - 1, tile_y_c)))
                            || (by == bh as isize - 1 && self.shock_cells.contains(&(tile_x, ny - 1))));
                    let g = if shocked {
                        crate::color::Rgb(255, 210, 90)
                    } else {
                        self.wash.grid
                    };
                    frame.put(tx, ty, ch, g, NIGHT);
                } else {
                    frame.put(tx, ty, '█', col, col);
                }
            }
        }
    }
}

fn monotonic() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}
