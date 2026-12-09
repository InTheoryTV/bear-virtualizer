use crate::color::{lerp_ramp, BARS_BG, MAGENTA_GRID, RAMP};
use crate::term::Frame;

pub fn draw_bars(frame: &mut Frame, bars: &[f64], cols: usize, rows: usize) {
    frame.resize(cols, rows, BARS_BG);
    frame.fill(BARS_BG);
    let height = (rows - 1).max(8);
    let gap = 1;
    let cell = 2;
    let usable = cols.saturating_sub(2);
    let n = bars.len().min((usable / (cell + gap)).max(8));
    let left = cols.saturating_sub(n * (cell + gap) - gap) / 2;
    for y in 0..height.min(rows) {
        let from_bottom = height - 1 - y;
        for i in 0..n {
            let level = bars.get(i).copied().unwrap_or(0.0);
            let h = level * height as f64;
            let x0 = left + i * (cell + gap);
            if (from_bottom as f64) + 0.15 < h {
                let t = from_bottom as f64 / (height - 1).max(1) as f64;
                let col = lerp_ramp(&RAMP, t);
                frame.put(x0, y, '█', col, BARS_BG);
                frame.put(x0 + 1, y, '█', col, BARS_BG);
            } else if (from_bottom as f64) < h {
                let t = from_bottom as f64 / (height - 1).max(1) as f64;
                let col = lerp_ramp(&RAMP, t);
                frame.put(x0, y, '▄', col, BARS_BG);
                frame.put(x0 + 1, y, '▄', col, BARS_BG);
            }
            if i + 1 != n {
                let gx = x0 + 2;
                if y % 3 == 0 {
                    frame.put(gx, y, '│', MAGENTA_GRID, BARS_BG);
                }
            }
        }
    }
}
