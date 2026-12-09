use crate::color::{fire_color, NIGHT, SPARK, SPARK_POP, SPARK_POPS};
use crate::rng::Rng;
use crate::term::Frame;

struct Spark {
    x: f64,
    y: f64,
    vy: f64,
    life: f64,
    glyph: char,
    popped: bool,
}

pub struct Campfire {
    w: usize,
    h: usize,
    grid: Vec<f64>,
    sparks: Vec<Spark>,
    stars: Vec<(usize, usize, u8)>,
    t: f64,
    rng: Rng,
}

impl Campfire {
    pub fn new() -> Self {
        Self {
            w: 0,
            h: 0,
            grid: Vec::new(),
            sparks: Vec::new(),
            stars: Vec::new(),
            t: 0.0,
            rng: Rng::from_entropy(),
        }
    }

    fn at(&self, x: usize, y: usize) -> f64 {
        self.grid[y * self.w + x]
    }

    fn set(&mut self, x: usize, y: usize, v: f64) {
        self.grid[y * self.w + x] = v;
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let w = cols.max(24);
        let h = (rows * 2).max(16);
        if w == self.w && h == self.h {
            return;
        }
        self.w = w;
        self.h = h;
        self.grid.clear();
        self.grid.resize(w * h, 0.0);
        self.sparks.clear();
        self.stars.clear();
        let mut rng = Rng::new((w as u64).wrapping_mul(1009).wrapping_add(h as u64));
        let n_stars = (w / 8).max(8);
        for _ in 0..n_stars {
            self.stars.push((
                rng.randrange(w),
                rng.randrange((h / 2).max(1)),
                rng.randint(70, 140) as u8,
            ));
        }
    }

    pub fn step(&mut self, bars: &[f64]) {
        let w = self.w;
        let h = self.h;
        if w < 8 || h < 8 || bars.is_empty() {
            return;
        }
        self.t += 1.0 / 30.0;
        let n = bars.len();
        let energy = bars.iter().sum::<f64>() / n as f64;
        let lo = (n / 6).max(1);
        let hi0 = n * 2 / 3;
        let bass = bars[..lo].iter().sum::<f64>() / lo as f64;
        let treble = bars[hi0..].iter().sum::<f64>() / (n - hi0).max(1) as f64;
        let wind = (self.t * 1.6).sin() * (0.35 + energy * 0.9);

        for x in 0..w {
            let u = x as f64 / (w - 1).max(1) as f64 * (n - 1) as f64;
            let i = u as usize;
            let f = u - i as f64;
            let v = bars[i] * (1.0 - f) + bars[(i + 1).min(n - 1)] * f;
            let flicker = 0.5 + 0.5 * self.rng.random();
            let heat = ((0.22 + 0.9 * v) * flicker * (0.65 + 0.7 * bass)).min(1.0);
            self.set(x, h - 1, heat);
            let mid = heat * (0.82 + 0.18 * self.rng.random());
            self.set(x, h - 2, mid);
        }

        for y in (0..h.saturating_sub(2)).rev() {
            let cool = 0.028 + (1.0 - y as f64 / h as f64) * (0.068 + 0.06 * (1.0 - energy));
            for x in 0..w {
                let src = x as i32 + (wind + (self.rng.random() - 0.5) * 1.15).round() as i32;
                let src = src.clamp(0, w as i32 - 1) as usize;
                let xl = if src > 0 { src - 1 } else { 0 };
                let xr = if src < w - 1 { src + 1 } else { w - 1 };
                let y2 = (y + 2).min(h - 1);
                let val = (self.at(xl, y + 1) + self.at(src, y + 1) + self.at(xr, y + 1) + self.at(src, y2))
                    * 0.25;
                let val = val - cool * (0.55 + 0.45 * self.rng.random());
                self.set(x, y, if val > 0.004 { val } else { 0.0 });
            }
        }

        let n_spawn = if treble > 0.18 {
            ((1.0 + treble * 5.0) * 0.5).round() as usize
        } else {
            0
        };
        if n_spawn > 0 && self.sparks.len() < 64 {
            for _ in 0..n_spawn {
                let sx = self.rng.random() * (w - 1) as f64;
                self.sparks.push(Spark {
                    x: sx,
                    y: h as f64 * (0.42 + self.rng.random() * 0.40),
                    vy: -(0.18 + treble * 0.58 + self.rng.random() * 0.28),
                    life: 0.85 + 0.15 * self.rng.random(),
                    glyph: '*',
                    popped: false,
                });
            }
        }
        let mut alive = Vec::new();
        let wind = wind;
        for mut s in self.sparks.drain(..) {
            let drift = if s.popped { 0.55 } else { 0.28 };
            s.x += wind * (if s.popped { 0.7 } else { 0.35 }) + (self.rng.random() - 0.5) * drift;
            s.y += s.vy;
            s.life -= if s.popped { 0.028 } else { 0.018 };
            if !s.popped && self.rng.chance(0.14) {
                s.popped = true;
                s.glyph = SPARK_POPS[self.rng.randrange(SPARK_POPS.len())];
                s.vy *= 2.6;
            } else if s.popped && self.rng.chance(0.18) {
                s.glyph = SPARK_POPS[self.rng.randrange(SPARK_POPS.len())];
            }
            if s.life > 0.0 && s.y > 0.0 {
                let xi = s.x as isize;
                let yi = s.y as isize;
                if xi >= 0 && yi >= 0 && (xi as usize) < w && (yi as usize) < h {
                    let i = yi as usize * w + xi as usize;
                    self.grid[i] = self.grid[i].max(s.life * 0.45);
                }
                alive.push(s);
            }
        }
        self.sparks = alive;
    }

    pub fn draw(&self, frame: &mut Frame, cols: usize, rows: usize) {
        frame.resize(cols, rows, NIGHT);
        frame.fill(NIGHT);
        let h = self.h;
        let w = self.w;
        let mut spark_at: Vec<Option<(char, bool)>> = vec![None; cols * rows];
        for s in &self.sparks {
            let tx = s.x as isize;
            let ty = (s.y as isize) / 2;
            if tx >= 0 && ty >= 0 && (tx as usize) < cols && (ty as usize) < rows {
                spark_at[ty as usize * cols + tx as usize] = Some((s.glyph, s.popped));
            }
        }
        for ty in 0..rows {
            let yu = (ty * 2).min(h.saturating_sub(1));
            let yl = (ty * 2 + 1).min(h.saturating_sub(1));
            for tx in 0..cols {
                if let Some((glyph, popped)) = spark_at[ty * cols + tx] {
                    let fg = if popped { SPARK_POP } else { SPARK };
                    frame.put(tx, ty, glyph, fg, NIGHT);
                    continue;
                }
                let x = if tx < w { tx } else { w - 1 };
                let up = fire_color(self.at(x, yu));
                let lo = fire_color(self.at(x, yl));
                if up == NIGHT && lo == NIGHT {
                    let mut star = false;
                    for &(sx, sy, g) in &self.stars {
                        if sx == tx && sy == yu {
                            frame.put(tx, ty, '·', crate::color::Rgb(g, g, g.saturating_add(12)), NIGHT);
                            star = true;
                            break;
                        }
                    }
                    if !star {
                        frame.put(tx, ty, ' ', NIGHT, NIGHT);
                    }
                } else {
                    frame.put(tx, ty, '▄', lo, up);
                }
            }
        }
    }
}
