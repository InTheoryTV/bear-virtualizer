use crate::color::{lerp_ramp, mix, PaletteWash, BARS, NIGHT, Rgb};
use crate::term::Frame;

/// The radial-spectrum mandala.
///
/// The whole mode is one scalar field sampled on the cell grid, built from
/// elementary functions only:
///
/// ```text
/// I(r, a) = petal(r, a) + rim(r, a) + core(r)
/// ```
///
/// * `petal` - a smoothstep falloff from the inner radius out to
///   `reach(a) = R_IN + (1 - R_IN) * (0.16 + 0.84 * S(a))`, where `S` is the
///   angular spectrum: the 36 cava bands mirrored around the circle, so the
///   field is symmetric on both axes and reads as one object, not a fan.
/// * `rim` - a Gaussian living at the outer tip of each petal, so the
///   spectrum edge glows instead of fading into nothing.
/// * `core` - a Gaussian at the center whose width breathes with the bass.
///
/// Geometry exists only in `resize`. Every half-cell precomputes its
/// normalized radius `rn` and angle `a` and nothing else; `step` conditions
/// the signal and advances time; `draw` maps the tables through the field.
/// Because the terminal cell is twice as tall as it is wide, sampling two
/// half-cells per row makes the sample lattice square, and a circle in this
/// space draws as a circle. The radius is derived from the tile each resize,
/// so any tile dimension works: the disc shrinks, the math does not change.
pub struct Mandala {
    cols: usize,
    rows: usize,
    pts: Vec<Pt>,
    env: Vec<f64>,
    spec: Vec<f64>,
    bass: f64,
    spin: f64,
    t: f64,
    wash: PaletteWash,
}

/// One sample point of the field, in disc coordinates: `rn` is the radius
/// normalized to the disc (dead points carry `rn >= 1`), `a` is the angle as
/// a fraction of the full turn.
#[derive(Clone, Copy)]
struct Pt {
    rn: f64,
    a: f64,
}

const OUT: Pt = Pt { rn: 2.0, a: 0.0 };

/// Samples of the angular spectrum around one turn.
const LUT: usize = 144;
const DT: f64 = 1.0 / 30.0;
/// Per-band envelopes: fast attack, slow release, so the field is continuous
/// in time even though the spectrum arrives in bursts.
const ATTACK: f64 = 0.55;
const RELEASE: f64 = 0.10;
/// Constant rotation, in turns per second. The field turns; music does not
/// steer it.
const SPIN: f64 = 0.022;
/// Inner radius as a fraction of the disc: the hole the petals grow from.
const R_IN: f64 = 0.14;

impl Mandala {
    pub fn new() -> Self {
        Self {
            cols: 0,
            rows: 0,
            pts: Vec::new(),
            env: vec![0.0; BARS],
            spec: vec![0.0; LUT],
            bass: 0.0,
            spin: 0.0,
            t: 0.0,
            wash: PaletteWash::new(19.0, 0.0),
        }
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        // Sample lattice: one point per half-cell, in cell-width units. The
        // cell is ~2x taller than wide, so a half-cell is ~square and the
        // disc below is isotropic on screen.
        let n = cols * rows * 2;
        // Must clear first: every entry is a coordinate under THIS tile's
        // center and radius, and `resize` alone keeps old entries in place.
        // Survivors kept the old geometry (and with cols changed, the row
        // stride shifted), which drew ghost discs and sheared frames.
        self.pts.clear();
        self.pts.resize(n, OUT);
        // Normalizing on an ellipse fitted to the tile (not a circle on the
        // short side) makes the image fill any tile: wide tiles get a wide
        // rosette, square-ish tiles stay circular. The field itself does not
        // know about this; it only sees rn in 0..1.
        let cx = cols as f64 / 2.0;
        let cy = rows as f64 / 2.0;
        let rx = cx * 0.98;
        let ry = cy * 0.98;
        for ty in 0..rows {
            for k in 0..2 {
                let yw = (ty * 2 + k) as f64 / 2.0 + 0.25 - cy;
                for tx in 0..cols {
                    let xw = tx as f64 + 0.5 - cx;
                    let ux = xw / rx;
                    let uy = yw / ry;
                    let d = (ux * ux + uy * uy).sqrt();
                    let i = (ty * 2 + k) * cols + tx;
                    if d < 1.0 {
                        self.pts[i] = Pt {
                            rn: d,
                            a: frac(yw.atan2(xw) / std::f64::consts::TAU + 0.25),
                        };
                    }
                }
            }
        }
    }

    pub fn step(&mut self, bars: &[f64]) {
        self.t += DT;
        self.wash.step(self.t);
        self.spin = frac(self.spin + DT * SPIN);

        let n = bars.len().min(self.env.len());
        if n == 0 {
            return;
        }
        let mut bass = 0.0;
        for i in 0..n {
            let v = bars[i];
            let e = &mut self.env[i];
            let k = if v > *e { ATTACK } else { RELEASE };
            *e += (v - *e) * k;
            if i < n / 6 {
                bass += *e;
            }
        }
        bass /= (n / 6).max(1) as f64;
        self.bass += (bass - self.bass) * 0.2;

        // The angular spectrum: the envelope mirrored once around the circle
        // (M[i] = env[i] for the first half, reversed for the second) and
        // cosine-interpolated to LUT samples, so the turn is continuous and
        // bilaterally symmetric with no seam and no extra state.
        let m = 2 * n;
        for j in 0..LUT {
            let u = j as f64 / LUT as f64 * m as f64;
            let i0 = u as usize;
            let f = u - i0 as f64;
            let w = (1.0 - (std::f64::consts::PI * f).cos()) * 0.5;
            let v0 = self.env[mirror(i0, n)];
            let v1 = self.env[mirror(i0 + 1, n)];
            self.spec[j] = v0 + (v1 - v0) * w;
        }
    }

    fn spectrum(&self, a: f64) -> f64 {
        let u = frac(self.spin + a) * LUT as f64;
        let j0 = u as usize % LUT;
        let f = u - u as usize as f64;
        let j1 = (j0 + 1) % LUT;
        self.spec[j0] + (self.spec[j1] - self.spec[j0]) * f
    }

    fn field(&self, p: Pt) -> f64 {
        if p.rn >= 1.0 {
            return 0.0;
        }
        let s = self.spectrum(p.a);
        let reach = R_IN + (1.0 - R_IN) * (0.16 + 0.84 * s);
        let u = (p.rn - R_IN) / (reach - R_IN);

        let petal = if u >= 1.0 {
            0.0
        } else {
            let q = (1.0 - u).clamp(0.0, 1.0);
            // Inside the inner hole the radial fade is saturated, so the
            // angular contrast would show through as radial spokes around
            // the core. Fade the spectrum part of the amplitude to nothing
            // across the hole: plain web under the sun, spokes only where
            // petals actually grow.
            let t = (p.rn / R_IN).clamp(0.0, 1.0);
            let w = t * t * (3.0 - 2.0 * t);
            (q * q * (3.0 - 2.0 * q)).powf(1.4) * (0.25 + 0.75 * s * w)
        };
        let d = u - 0.82;
        let rim = if u > 1.05 { 0.0 } else { (-36.0 * d * d).exp() * s };
        let sig = 0.11 + 0.16 * self.bass;
        let q = p.rn / sig;
        let core = (-q * q).exp() * (0.45 + 0.55 * self.bass);

        (petal + 0.8 * rim + core).min(1.0)
    }

    pub fn draw(&self, frame: &mut Frame, cols: usize, rows: usize) {
        frame.resize(cols, rows, NIGHT);
        frame.fill(NIGHT);
        let ramp = self.wash.ramp;
        for ty in 0..rows {
            for tx in 0..cols {
                let up = self.field(self.pts[(ty * 2) * cols + tx]);
                let lo = self.field(self.pts[(ty * 2 + 1) * cols + tx]);
                if up <= 0.004 && lo <= 0.004 {
                    frame.put(tx, ty, ' ', NIGHT, NIGHT);
                } else {
                    frame.put(tx, ty, '▄', tint(&ramp, up), tint(&ramp, lo));
                }
            }
        }
    }
}

impl Default for Mandala {
    fn default() -> Self {
        Self::new()
    }
}

fn tint(ramp: &[Rgb; 8], i: f64) -> Rgb {
    if i <= 0.004 {
        NIGHT
    } else {
        mix(NIGHT, lerp_ramp(ramp, i), i)
    }
}

/// Index into the mirrored circle: first turn forward, second turn reversed.
fn mirror(i: usize, n: usize) -> usize {
    let m = 2 * n;
    let i = i % m;
    if i < n {
        i
    } else {
        m - 1 - i
    }
}

fn frac(x: f64) -> f64 {
    x - x.floor()
}
