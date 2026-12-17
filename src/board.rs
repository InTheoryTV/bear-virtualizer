use std::collections::HashSet;

use crate::color::{lerp_ramp, mix, BARS, NIGHT, PaletteWash};
use crate::rng::Rng;
use crate::term::Frame;

enum Undo {
    Row {
        r: usize,
        d: i32,
        org: bool,
    },
    Col {
        c: usize,
        d: i32,
        org: bool,
    },
    Diag {
        dx: i32,
        dy: i32,
        org: bool,
    },
    Lane {
        path: Vec<(usize, usize)>,
        d: i32,
        org: bool,
    },
    Swap {
        a: (usize, usize),
        b: (usize, usize),
        org: bool,
    },
}

// The creatures. Coordinates relative to an origin; the grid is a torus, so
// patterns near an edge wrap whole and keep flying.
const GLIDER: [(i32, i32); 5] = [(0, 0), (1, 0), (2, 0), (1, 1), (0, 2)];
const BLINKER: [(i32, i32); 3] = [(0, 0), (1, 0), (2, 0)];
const TOAD: [(i32, i32); 6] = [(1, 0), (2, 0), (3, 0), (0, 1), (1, 1), (2, 1)];
const BEACON: [(i32, i32); 8] = [(0, 0), (1, 0), (0, 1), (1, 1), (2, 2), (3, 2), (2, 3), (3, 3)];
const RPENT: [(i32, i32); 5] = [(1, 0), (2, 0), (0, 1), (1, 1), (1, 2)];

/// Rule sets, switched with hysteresis. Conway held is the baseline;
/// HighLife (B36/S23) is the replicator rule and needs sustained treble
/// AND time to actually produce one.
const RULES: [(&[usize], &[usize]); 3] = [
    (&[3], &[2, 3]),    // 0 Conway
    (&[3, 6], &[2, 3]), // 1 HighLife
    (&[2, 3], &[3]),    // 2 seeds (the old unstable mirror rule)
];

pub struct Board {
    tw: usize,
    th: usize,
    nx: usize,
    ny: usize,
    ox: usize,
    oy: usize,
    perm: Vec<(usize, usize)>,
    alive: Vec<u8>,
    // Two-generation history for stability detection: states and neighbor
    // counts from one and two ticks ago. A cell whose own state and count
    // match two generations ago is inside a still life or an oscillator.
    a1: Vec<u8>,
    a2: Vec<u8>,
    c1: Vec<u8>,
    c2: Vec<u8>,
    crystall: Vec<u8>,
    flash: Vec<u8>,
    ghost: Vec<f64>,
    prev_e: f64,
    prev_peak: f64,
    prev_bars: Vec<f64>,
    last_fire: i64,
    cool: i32,
    bang_cool: i32,
    gen_acc: i32,
    rule: usize,
    rule_since: i64,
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
            a1: Vec::new(),
            a2: Vec::new(),
            c1: Vec::new(),
            c2: Vec::new(),
            crystall: Vec::new(),
            flash: Vec::new(),
            ghost: Vec::new(),
            prev_e: 0.0,
            prev_peak: 0.0,
            prev_bars: Vec::new(),
            last_fire: 0,
            cool: 0,
            bang_cool: 0,
            gen_acc: 0,
            rule: 0,
            rule_since: 0,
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
        // Criticality, not soup: Life grows creatures around 10% density and
        // eats anything recognizable at 28%.
        self.alive = (0..nx * ny)
            .map(|_| if self.rng.chance(0.10) { 1 } else { 0 })
            .collect();
        let len = nx * ny;
        self.a1 = vec![0; len];
        self.a2 = vec![0; len];
        self.c1 = vec![0; len];
        self.c2 = vec![0; len];
        self.crystall = vec![0; len];
        self.flash = vec![0; len];
        self.ghost = vec![0.0; len];
        self.undo.clear();
        self.shock_cells.clear();
        self.shock_left = 0;
        self.ripples.clear();
        self.rule = 0;
        self.rule_since = self.tick;
        self.set_rules(RULES[0].0, RULES[0].1);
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

    fn tick_life(&mut self) {
        let nx = self.nx;
        let ny = self.ny;
        let old = self.alive.clone();
        let mut new = vec![0u8; nx * ny];
        let mut cnt = vec![0u8; nx * ny];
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
                let i = y * nx + x;
                cnt[i] = n as u8;
                let a = old[i];
                if a != 0 {
                    if self.survive[n] {
                        new[i] = (a + 1).min(36);
                    }
                } else if self.birth[n] {
                    new[i] = 1;
                    self.flash[i] = 4;
                }
                // Deaths leave a ghost that fades on the draw side.
                if a != 0 && new[i] == 0 {
                    self.ghost[i] = 1.0;
                }
            }
        }
        // Crystallization: alive now, and identical to two generations ago
        // in both own state and neighbor count. Still lifes and oscillator
        // cells both qualify; gliders (which move) mostly do not.
        for i in 0..nx * ny {
            let same = new[i] != 0 && self.a2[i] != 0 && cnt[i] == self.c2[i];
            self.crystall[i] = if same {
                (self.crystall[i] + 1).min(10)
            } else {
                0
            };
        }
        self.a2.clone_from(&self.a1);
        self.a1.clone_from(&old);
        self.c2.clone_from(&self.c1);
        self.c1 = cnt;
        self.alive = new;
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

    fn loudest(bars: &[f64]) -> usize {
        bars.iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    /// Place a named pattern with an orientation. The torus wraps it whole,
    /// so a glider launched near an edge keeps flying on the other side.
    fn inject_pattern(
        &mut self,
        pat: &[(i32, i32)],
        mx: i32,
        my: i32,
        x0: usize,
        y0: usize,
    ) -> Vec<(usize, usize)> {
        let nx = self.nx as i32;
        let ny = self.ny as i32;
        let mut out = Vec::new();
        for &(dx, dy) in pat {
            let x = (x0 as i32 + dx * mx).rem_euclid(nx) as usize;
            let y = (y0 as i32 + dy * my).rem_euclid(ny) as usize;
            let i = self.idx(x, y);
            if self.alive[i] == 0 {
                self.alive[i] = 1;
                self.flash[i] = 4;
                out.push((x, y));
            }
        }
        out
    }

    /// Transients seed creatures, not lone cells: a single cell dies next
    /// generation, so the old rain was invisible by construction. Bass
    /// launches gliders upward from the loudest band; a very loud peak
    /// drops an R-pentomino; otherwise oscillators.
    fn seed_creature(&mut self, bars: &[f64], peak: f64, bass: f64) {
        let n = bars.len().max(2);
        let nx = self.nx;
        let ny = self.ny;
        let k = Self::loudest(bars);
        let x = ((k as f64 / (n - 1) as f64) * (nx - 1) as f64) as usize;
        let y = (ny - 1 - (bars[k] * (ny as f64 * 0.4)) as usize).min(ny - 1);
        let mx = if x * 2 < nx { 1 } else { -1 };
        if peak > 0.85 {
            self.inject_pattern(&RPENT, mx, 1, x, y);
            self.add_ripples(&[(x, y)], 1);
        } else if bass > 0.40 && nx >= 5 && ny >= 5 {
            self.inject_pattern(&GLIDER, mx, -1, x, y);
            if peak > 0.7 {
                self.add_ripples(&[(x, y)], 1);
            }
        } else {
            let pick = self.rng.randrange(3);
            match pick {
                0 => self.inject_pattern(&BLINKER, mx, 1, x, y),
                1 => self.inject_pattern(&TOAD, mx, 1, x, y),
                _ => self.inject_pattern(&BEACON, mx, 1, x, y),
            };
        }
    }

    /// Extinction is an event, not a slump: when the board has died out and
    /// the music is still playing, a constellation of gliders plus an
    /// R-pentomino detonates from the loudest band.
    fn big_bang(&mut self, bars: &[f64]) {
        let n = bars.len().max(2);
        let nx = self.nx;
        let ny = self.ny;
        let k = Self::loudest(bars);
        let x = ((k as f64 / (n - 1) as f64) * (nx - 1) as f64) as usize;
        self.inject_pattern(&GLIDER, 1, -1, x, ny - 1);
        self.inject_pattern(&GLIDER, -1, -1, x, ny - 1);
        if nx >= 5 && ny >= 5 {
            self.inject_pattern(&RPENT, 1, 1, (x + nx / 2) % nx, ny / 2);
        }
        self.add_ripples(&[(x, ny / 2)], 1);
        self.shock_cells = (0..ny)
            .flat_map(|y| (0..nx).map(move |x| (x, y)))
            .collect();
        self.shock_left = 10;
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

    /// The same moves applied to `alive` itself: on a bass hit the beat
    /// shoves the organism, not just the paint.
    fn shove_row(&mut self, r: usize, d: i32) {
        let nx = self.nx;
        let start = r * nx;
        let row = &mut self.alive[start..start + nx];
        if d > 0 {
            row.rotate_right(1);
        } else {
            row.rotate_left(1);
        }
    }

    fn shove_col(&mut self, c: usize, d: i32) {
        let ny = self.ny;
        let nx = self.nx;
        let mut col: Vec<u8> = (0..ny).map(|y| self.alive[y * nx + c]).collect();
        if d > 0 {
            col.rotate_right(1);
        } else {
            col.rotate_left(1);
        }
        for y in 0..ny {
            self.alive[y * nx + c] = col[y];
        }
    }

    fn shove_diag(&mut self, dx: i32, dy: i32) {
        let nx = self.nx as i32;
        let ny = self.ny as i32;
        let src = self.alive.clone();
        for y in 0..self.ny {
            for x in 0..self.nx {
                let sy = (y as i32 - dy).rem_euclid(ny) as usize;
                let sx = (x as i32 - dx).rem_euclid(nx) as usize;
                self.alive[y * self.nx + x] = src[sy * self.nx + sx];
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

    fn cycle_alive(&mut self, cells: &[(usize, usize)], d: i32) {
        if cells.len() < 2 {
            return;
        }
        let mut vals: Vec<u8> = cells
            .iter()
            .map(|&(x, y)| self.alive[y * self.nx + x])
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
            self.alive[y * self.nx + x] = v;
        }
    }

    fn swap_alive(&mut self, a: (usize, usize), b: (usize, usize)) {
        let nx = self.nx;
        let i = a.1 * nx + a.0;
        let j = b.1 * nx + b.0;
        self.alive.swap(i, j);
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

    fn slide(&mut self, bars: &[f64], bass: f64, _treble: f64) {
        let nx = self.nx;
        let ny = self.ny;
        let k = Self::loudest(bars);
        let nbar = (bars.len() - 1).max(1);
        let nmoves = 1 + if bars[k] > 0.75 { 1 } else { 0 };
        // On a real bass hit the slide grabs the organism too, not just the
        // picture painted over it.
        let org = bass > 0.33;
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
                if org {
                    self.shove_row(r, d);
                }
                self.undo.push(Undo::Row { r, d: -d, org });
                self.shock((0..nx).map(|x| (x, r)));
            } else if roll < 0.40 {
                let c = ((k as f64 / nbar as f64 * (nx - 1) as f64) as i32 + self.rng.randint(-2, 2))
                    .rem_euclid(nx as i32) as usize;
                self.slide_col(c, d);
                if org {
                    self.shove_col(c, d);
                }
                self.undo.push(Undo::Col { c, d: -d, org });
                self.shock((0..ny).map(|y| (c, y)));
            } else if roll < 0.72 {
                let (dx, dy) = dirs4[self.rng.randrange(4)];
                self.slide_diag(dx, dy);
                if org {
                    self.shove_diag(dx, dy);
                }
                self.undo.push(Undo::Diag { dx: -dx, dy: -dy, org });
                self.shock((0..ny).flat_map(|y| (0..nx).filter(move |x| (x + y) % 2 == 0).map(move |x| (x, y))));
            } else if roll < 0.90 {
                let (dx, dy) = dirs4[self.rng.randrange(4)];
                let x0 = self.rng.randrange(nx);
                let y0 = self.rng.randrange(ny);
                let path = self.diag_path(x0, y0, dx, dy);
                self.cycle_cells(&path, d);
                if org {
                    self.cycle_alive(&path, d);
                }
                self.undo.push(Undo::Lane {
                    path: path.clone(),
                    d: -d,
                    org,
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
                if org {
                    self.swap_alive((x1, y1), (x2, y2));
                }
                self.undo.push(Undo::Swap {
                    a: (x1, y1),
                    b: (x2, y2),
                    org,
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
            Undo::Row { r, d, org } => {
                self.slide_row(r, d);
                if org {
                    self.shove_row(r, d);
                }
                self.shock((0..self.nx).map(|x| (x, r)));
            }
            Undo::Col { c, d, org } => {
                self.slide_col(c, d);
                if org {
                    self.shove_col(c, d);
                }
                self.shock((0..self.ny).map(|y| (c, y)));
            }
            Undo::Diag { dx, dy, org } => {
                self.slide_diag(dx, dy);
                if org {
                    self.shove_diag(dx, dy);
                }
                let cells: Vec<(usize, usize)> = (0..self.ny)
                    .flat_map(|y| {
                        (0..self.nx)
                            .filter(move |x| (x + y) % 2 == 0)
                            .map(move |x| (x, y))
                    })
                    .collect();
                self.shock(cells);
            }
            Undo::Lane { path, d, org } => {
                self.cycle_cells(&path, d);
                if org {
                    self.cycle_alive(&path, d);
                }
                self.shock(path);
            }
            Undo::Swap { a, b, org } => {
                let (x1, y1) = a;
                let (x2, y2) = b;
                let nx = self.nx;
                let va = self.perm[y1 * nx + x1];
                let vb = self.perm[y2 * nx + x2];
                self.perm[y1 * nx + x1] = vb;
                self.perm[y2 * nx + x2] = va;
                if org {
                    self.swap_alive(a, b);
                }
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
        let onset = (energy > 0.16 && energy > self.prev_e + 0.042)
            || (peak > self.prev_peak + 0.09)
            || (flux > 0.09);
        self.prev_e = energy * 0.35 + self.prev_e * 0.65;
        self.prev_peak = peak * 0.35 + self.prev_peak * 0.65;
        let playing = energy > 0.05;

        // Per-frame buffers: birth flash and death ghosts fade every frame,
        // not every generation.
        for f in &mut self.flash {
            *f = f.saturating_sub(1);
        }
        for g in &mut self.ghost {
            *g *= 0.82;
            if *g < 0.02 {
                *g = 0.0;
            }
        }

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

        // Rule hysteresis: a candidate rule only takes over after it has
        // been wanted for at least ten seconds AND a moment of musical
        // significance arrives, and the takeover is announced like the wash
        // crossing is. Creatures need one rule held long enough to exist.
        let cand = if treble > 0.55 && bass < 0.35 {
            2
        } else if treble > 0.35 {
            1
        } else {
            0
        };
        if cand != self.rule && self.tick - self.rule_since >= 300 && onset {
            self.rule = cand;
            self.rule_since = self.tick;
            self.set_rules(RULES[cand].0, RULES[cand].1);
            self.shock_cells = (0..self.ny)
                .flat_map(|y| (0..self.nx).map(move |x| (x, y)))
                .collect();
            self.shock_left = 10;
            self.add_ripples(&[(self.nx / 2, self.ny / 2)], 1);
        }

        // Generations run on the music, inside readable limits: a steady
        // 3.75/s when calm, up to 7.5/s when loud, and every onset pushes
        // the next generation out immediately.
        let gen_every: i32 = if energy > 0.22 {
            4
        } else if energy > 0.10 {
            6
        } else {
            8
        };
        self.gen_acc += if onset { gen_every } else { 1 };
        if self.gen_acc >= gen_every {
            self.gen_acc = 0;
            self.tick_life();
        }

        // Density governor: creatures are seeded into room to grow, and the
        // sparse forced-reseed rain is gone. Extinction becomes an event.
        let live = self.live_count();
        let crowded = live * 6 > nx * ny;
        if self.bang_cool > 0 {
            self.bang_cool -= 1;
        }
        if onset && !crowded {
            self.seed_creature(bars, peak, bass);
        }
        let near_dead = live < (nx * ny / 40).max(2);
        let stale = self.tick - self.last_fire;
        let heartbeat = playing && stale > if energy > 0.22 { 90 } else { 135 };
        if playing && near_dead && self.bang_cool <= 0 {
            self.big_bang(bars);
            self.bang_cool = 60;
            self.last_fire = self.tick;
            self.cool = 9;
        } else if self.cool > 0 {
            self.cool -= 1;
        } else if onset || heartbeat {
            self.slide(bars, bass, treble);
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
                let t = tile_y_c * nx + tile_x;
                let (sx, sy) = self.perm[t];
                let pic = self.tile_color(sx, sy);
                let age = self.alive[t];
                let mut col = if age != 0 {
                    mix(
                        pic,
                        lerp_ramp(&self.wash.ramp, (0.55 + age as f64 / 40.0).min(0.95)),
                        0.28,
                    )
                } else {
                    mix(pic, NIGHT, 0.28)
                };
                // Dynamics over paint: newborns flash hot, settled cells
                // crystallize toward the fill color, and the recently dead
                // hold a fading ghost of themselves.
                let cr = self.crystall[t];
                if cr >= 5 && age != 0 {
                    col = mix(col, self.wash.fill, (cr as f64 / 10.0).min(0.55));
                }
                if age != 0 && self.flash[t] > 0 {
                    let hot = lerp_ramp(&self.wash.ramp, 0.97);
                    col = mix(col, hot, 0.85);
                }
                if age == 0 && self.ghost[t] > 0.02 {
                    col = mix(col, self.wash.ghost, (self.ghost[t] * 0.6).min(0.6));
                }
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
