use crate::color::{mix, VOID, Rgb};
use crate::rng::Rng;
use crate::term::Frame;

const CYAN: Rgb = Rgb(0, 209, 255);
const ORANGE: Rgb = Rgb(255, 120, 20);
const MAGENTA: Rgb = Rgb(220, 40, 180);
const DOT_HOT: Rgb = Rgb(255, 70, 255);
const WHITE: Rgb = Rgb(230, 250, 255);
const GRID: Rgb = Rgb(0, 36, 48);
const HEADS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

const BLADE_HOT: [char; 16] = [
    '▪', '━', '┃', '┓', '━', '━', '┏', '┳', '┃', '┛', '┃', '┫', '┗', '┻', '┣', '╋',
];
const BLADE: [char; 16] = [
    '•', '─', '│', '┐', '─', '─', '┌', '┬', '│', '┘', '│', '┤', '└', '┴', '├', '┼',
];

fn head_ch(dx: i32, dy: i32) -> char {
    match (dx, dy) {
        (1, 0) => '▶',
        (-1, 0) => '◀',
        (0, 1) => '▼',
        (0, -1) => '▲',
        _ => '◆',
    }
}

struct Cycle {
    id: usize,
    x: i32,
    y: i32,
    dx: i32,
    dy: i32,
    dead: i32,
    flash: i32,
    path: Vec<(i32, i32)>,
    color: Rgb,
}

pub struct Tron {
    w: usize,
    h: usize,
    wall: Vec<i32>,
    age: Vec<i32>,
    cycles: Vec<Cycle>,
    ema: f64,
    bass_ema: f64,
    sub_ema: f64,
    prev_sub: f64,
    pulse: f64,
    pending_turn: bool,
    beat_n: u32,
    beat_hold: i32,
    accum: f64,
    t: u32,
    rng: Rng,
    palette: [Rgb; 4],
}

impl Tron {
    pub fn new() -> Self {
        Self {
            w: 0,
            h: 0,
            wall: Vec::new(),
            age: Vec::new(),
            cycles: Vec::new(),
            ema: 0.0,
            bass_ema: 0.0,
            sub_ema: 0.0,
            prev_sub: 0.0,
            pulse: 0.0,
            pending_turn: false,
            beat_n: 0,
            beat_hold: 0,
            accum: 0.0,
            t: 0,
            rng: Rng::from_entropy(),
            palette: [CYAN, ORANGE, MAGENTA, WHITE],
        }
    }

    fn wi(&self, x: usize, y: usize) -> usize {
        y * self.w + x
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let w = cols.max(24);
        let h = rows.max(12);
        if w == self.w && h == self.h {
            return;
        }
        self.w = w;
        self.h = h;
        self.reset();
    }

    fn reset(&mut self) {
        let n = self.w * self.h;
        self.wall = vec![0; n];
        self.age = vec![0; n];
        self.cycles.clear();
        self.accum = 0.0;
        self.pending_turn = false;
        self.beat_n = 0;
        self.beat_hold = 0;
        self.bass_ema = 0.0;
        self.sub_ema = 0.0;
        self.prev_sub = 0.0;
        self.spawn(0);
        self.spawn(1);
    }

    fn spawn(&mut self, cid: usize) {
        let w = self.w as i32;
        let h = self.h as i32;
        if w < 8 || h < 8 {
            return;
        }
        for _ in 0..24 {
            let x = self.rng.randint(2, w - 3);
            let y = self.rng.randint(2, h - 3);
            if self.wall[self.wi(x as usize, y as usize)] != 0 {
                continue;
            }
            let (dx, dy) = HEADS[self.rng.randrange(4)];
            let nx = x + dx;
            let ny = y + dy;
            if nx < 0 || ny < 0 || nx >= w || ny >= h || self.wall[self.wi(nx as usize, ny as usize)] != 0
            {
                continue;
            }
            self.cycles.push(Cycle {
                id: cid,
                x,
                y,
                dx,
                dy,
                dead: 0,
                flash: 0,
                path: vec![(x, y)],
                color: self.palette[cid % 4],
            });
            let i = self.wi(x as usize, y as usize);
            self.wall[i] = cid as i32 + 1;
            self.age[i] = 1;
            return;
        }
    }

    fn blade_mask(&self, x: usize, y: usize, cid: i32) -> usize {
        let w = self.w;
        let h = self.h;
        let n = y > 0 && self.wall[(y - 1) * w + x] == cid;
        let e = x + 1 < w && self.wall[y * w + x + 1] == cid;
        let s = y + 1 < h && self.wall[(y + 1) * w + x] == cid;
        let west = x > 0 && self.wall[y * w + x - 1] == cid;
        ((n as usize) << 3) | ((e as usize) << 2) | ((s as usize) << 1) | west as usize
    }

    fn ahead(&self, c: &Cycle, dx: Option<i32>, dy: Option<i32>) -> bool {
        let dx = dx.unwrap_or(c.dx);
        let dy = dy.unwrap_or(c.dy);
        let x = c.x + dx;
        let y = c.y + dy;
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return true;
        }
        self.wall[self.wi(x as usize, y as usize)] != 0
    }

    fn turn(c: &mut Cycle, left: bool) {
        if left {
            let (dx, dy) = (c.dx, c.dy);
            c.dx = dy;
            c.dy = -dx;
        } else {
            let (dx, dy) = (c.dx, c.dy);
            c.dx = -dy;
            c.dy = dx;
        }
    }

    fn side_clear(&self, c: &Cycle, left: bool) -> bool {
        let (ndx, ndy) = if left {
            (c.dy, -c.dx)
        } else {
            (-c.dy, c.dx)
        };
        !self.ahead(c, Some(ndx), Some(ndy))
    }

    fn pick_turn_at(&mut self, x: i32, y: i32, dx: i32, dy: i32) -> Option<bool> {
        let c = Cycle {
            id: 0,
            x,
            y,
            dx,
            dy,
            dead: 0,
            flash: 0,
            path: Vec::new(),
            color: CYAN,
        };
        let left_ok = self.side_clear(&c, true);
        let right_ok = self.side_clear(&c, false);
        if left_ok && right_ok {
            Some(self.rng.chance(0.5))
        } else if left_ok {
            Some(true)
        } else if right_ok {
            Some(false)
        } else {
            None
        }
    }

    fn can_steer_at(&mut self, x: i32, y: i32, dx: i32, dy: i32) -> bool {
        let c = Cycle {
            id: 0,
            x,
            y,
            dx,
            dy,
            dead: 0,
            flash: 0,
            path: Vec::new(),
            color: CYAN,
        };
        if !self.ahead(&c, None, None) {
            return true;
        }
        self.pick_turn_at(x, y, dx, dy).is_some()
    }

    fn crash(&mut self, idx: usize) {
        let cid = self.cycles[idx].id as i32 + 1;
        self.cycles[idx].dead = 18;
        self.cycles[idx].flash = 0;
        self.cycles[idx].path.clear();
        for i in 0..self.wall.len() {
            if self.wall[i] == cid {
                self.wall[i] = -1;
                self.age[i] = 8;
            }
        }
    }

    fn bounce_or_die(&mut self, idx: usize) {
        let path = self.cycles[idx].path.clone();
        if path.len() < 2 {
            self.crash(idx);
            return;
        }
        let (ox, oy) = path[0];
        let (x1, y1) = path[1];
        let rdx = ox - x1;
        let rdy = oy - y1;
        let saved = (
            self.cycles[idx].x,
            self.cycles[idx].y,
            self.cycles[idx].dx,
            self.cycles[idx].dy,
        );
        self.cycles[idx].x = ox;
        self.cycles[idx].y = oy;
        self.cycles[idx].dx = rdx;
        self.cycles[idx].dy = rdy;
        let (sx, sy, sdx, sdy) = {
            let c = &self.cycles[idx];
            (c.x, c.y, c.dx, c.dy)
        };
        let steer = self.can_steer_at(sx, sy, sdx, sdy);
        if steer {
            let ahead = {
                let c = &self.cycles[idx];
                self.ahead(c, None, None)
            };
            if ahead {
                let choice = self.pick_turn_at(sx, sy, sdx, sdy);
                if let Some(left) = choice {
                    Self::turn(&mut self.cycles[idx], left);
                }
            }
            self.cycles[idx].path = path.into_iter().rev().collect();
            self.cycles[idx].flash = 12;
            return;
        }
        self.cycles[idx].x = saved.0;
        self.cycles[idx].y = saved.1;
        self.cycles[idx].dx = saved.2;
        self.cycles[idx].dy = saved.3;
        self.crash(idx);
    }

    pub fn step(&mut self, bars: &[f64]) {
        let w = self.w;
        let h = self.h;
        if w < 8 || h < 8 || bars.is_empty() {
            return;
        }
        let n = bars.len();
        let energy = bars.iter().sum::<f64>() / n as f64;
        let lo = (n / 6).max(1);
        let sub_n = (n / 12).max(1);
        let bass = bars[..lo].iter().sum::<f64>() / lo as f64;
        let sub = bars[..sub_n].iter().sum::<f64>() / sub_n as f64;
        self.ema = self.ema * 0.8 + energy * 0.2;
        let kick = (energy - self.ema).max(0.0);
        self.bass_ema = self.bass_ema * 0.88 + bass * 0.12;
        self.sub_ema = self.sub_ema * 0.9 + sub * 0.1;
        let sub_rise = sub - self.prev_sub;
        self.prev_sub = sub;
        self.pulse = (bass * 1.1 + kick * 2.5).min(1.0);
        if self.beat_hold > 0 {
            self.beat_hold -= 1;
        } else if sub_rise > 0.02 && sub > self.sub_ema + 0.015 {
            self.beat_n += 1;
            self.beat_hold = 10;
            if self.beat_n % 4 == 0 {
                self.pending_turn = true;
            }
        }
        self.t += 1;
        for c in &mut self.cycles {
            if c.flash > 0 {
                c.flash -= 1;
            }
        }
        if self.t % 4 == 0 {
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    if self.wall[i] > 0 {
                        self.age[i] += 1;
                        if self.age[i] > 90 && energy < 0.18 {
                            self.wall[i] = 0;
                            self.age[i] = 0;
                        }
                    } else if self.wall[i] < 0 {
                        self.age[i] -= 1;
                        if self.age[i] <= 0 {
                            self.wall[i] = 0;
                        }
                    }
                }
            }
        }
        self.accum += (0.35 + energy * 1.55 + bass * 0.8) * 0.5;
        let mut steps = 0;
        while self.accum >= 1.0 && steps < 3 {
            self.accum -= 1.0;
            steps += 1;
            self.move_cycles();
        }
        let used: Vec<usize> = self.cycles.iter().map(|c| c.id).collect();
        let live = self.cycles.iter().filter(|c| c.dead == 0).count();
        if !used.contains(&0) {
            self.spawn(0);
        }
        if bass > 0.55 && live < 4 && used.len() < 4 && self.rng.chance(0.12) {
            if let Some(nxt) = (0..4).find(|i| !used.contains(i)) {
                self.spawn(nxt);
            }
        }
    }

    fn move_cycles(&mut self) {
        let mut respawn = Vec::new();
        for (i, c) in self.cycles.iter_mut().enumerate() {
            if c.dead > 0 {
                c.dead -= 1;
                if c.dead == 0 {
                    respawn.push((i, c.id));
                    c.dead = -1;
                }
            }
        }
        for (_, id) in &respawn {
            self.spawn(*id);
        }
        self.cycles.retain(|c| c.dead != -1);
        let snap = self.pending_turn;
        if snap {
            self.pending_turn = false;
        }
        let n = self.cycles.len();
        for i in 0..n {
            if self.cycles[i].dead > 0 {
                continue;
            }
            if snap {
                let (x, y, dx, dy) = {
                    let c = &self.cycles[i];
                    (c.x, c.y, c.dx, c.dy)
                };
                if let Some(left) = self.pick_turn_at(x, y, dx, dy) {
                    Self::turn(&mut self.cycles[i], left);
                }
            }
            let ahead = {
                let c = &self.cycles[i];
                self.ahead(c, None, None)
            };
            if ahead {
                let (x, y, dx, dy) = {
                    let c = &self.cycles[i];
                    (c.x, c.y, c.dx, c.dy)
                };
                if let Some(left) = self.pick_turn_at(x, y, dx, dy) {
                    Self::turn(&mut self.cycles[i], left);
                } else {
                    self.bounce_or_die(i);
                    continue;
                }
            }
            let (nx, ny) = {
                let c = &self.cycles[i];
                (c.x + c.dx, c.y + c.dy)
            };
            if nx < 0
                || ny < 0
                || nx >= self.w as i32
                || ny >= self.h as i32
                || self.wall[self.wi(nx as usize, ny as usize)] != 0
            {
                self.bounce_or_die(i);
                continue;
            }
            self.cycles[i].x = nx;
            self.cycles[i].y = ny;
            self.cycles[i].path.push((nx, ny));
            let id = self.cycles[i].id as i32 + 1;
            let wi = self.wi(nx as usize, ny as usize);
            self.wall[wi] = id;
            self.age[wi] = 1;
        }
    }

    pub fn draw(&self, frame: &mut Frame, cols: usize, rows: usize) {
        frame.resize(cols, rows, VOID);
        frame.fill(VOID);
        let w = cols.min(self.w);
        let h = rows.min(self.h);
        let grid_col = mix(GRID, DOT_HOT, (self.pulse * 0.9).min(1.0));
        let colors = [CYAN, ORANGE, MAGENTA, WHITE];
        for y in 0..h {
            for x in 0..w {
                if let Some(head) = self
                    .cycles
                    .iter()
                    .find(|c| c.dead == 0 && c.x == x as i32 && c.y == y as i32)
                {
                    let glyph = head_ch(head.dx, head.dy);
                    let hot = if head.flash > 0 { 0.85 } else { 0.45 };
                    let col = mix(head.color, WHITE, hot);
                    frame.put(x, y, glyph, col, VOID);
                    continue;
                }
                let cell = self.wall[y * self.w + x];
                if cell > 0 {
                    let base = colors[((cell - 1) as usize) % 4];
                    let age = self.age[y * self.w + x];
                    let t = (age as f64 / 40.0).min(1.0);
                    let mut col = mix(base, mix(base, VOID, 0.65), t);
                    let mask = self.blade_mask(x, y, cell);
                    let flash = self
                        .cycles
                        .iter()
                        .any(|c| c.flash > 0 && c.id as i32 + 1 == cell);
                    let glyph = if flash || age <= 2 {
                        col = mix(col, WHITE, if flash { 0.5 } else { 0.12 });
                        BLADE_HOT[mask]
                    } else {
                        BLADE[mask]
                    };
                    if !flash && self.pulse > 0.04 {
                        col = mix(col, WHITE, self.pulse * 0.18);
                    }
                    frame.put(x, y, glyph, col, VOID);
                } else if cell < 0 {
                    let col = mix(ORANGE, VOID, 0.55);
                    frame.put(x, y, '░', col, VOID);
                } else if x % 4 == 0 && y % 2 == 0 {
                    frame.put(x, y, '·', grid_col, VOID);
                } else {
                    frame.put(x, y, ' ', VOID, VOID);
                }
            }
        }
    }
}
