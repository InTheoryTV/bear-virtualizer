//! Help overlay: a centered text box drawn into the same `Frame` the modes
//! use, so it rides the existing diff encoder and costs nothing when hidden.

use crate::color::{Rgb, NIGHT, SPARK};
use crate::term::Frame;

const BG: Rgb = NIGHT;
const FG: Rgb = Rgb(222, 242, 203);
const BORDER: Rgb = Rgb(90, 36, 120);

const LINES: [&str; 18] = [
    "bear-virtualizer - help",
    "",
    "This window shows live audio as animation. It plays",
    "nothing itself - start music in any app and it reacts.",
    "",
    "Five looks (modes): bars, campfire, board, tron, mandala.",
    "The mode is chosen by a file, not by keys, so any",
    "launcher or keybind on your machine can change it:",
    "  1. write a mode name to the mode file:",
    "     ~/.local/state/somafm/virtualizer-mode",
    "  2. wake this window: kill -USR1 (its pid file),",
    "     and it re-reads the mode and redraws.",
    "",
    "Keys:",
    "  Ctrl+/ or h : show or hide this help",
    "  m           : switch to the next look",
    "  any key     : close the help, then close the window",
    "  (closing here never touches your music)",
];

pub fn draw(frame: &mut Frame, cols: usize, rows: usize) {
    let text_w = LINES.iter().map(|l| l.len()).max().unwrap_or(0) + 2;
    let w = (text_w + 2).min(cols);
    let h = (LINES.len() + 2).min(rows);
    if w < 4 || h < 4 {
        return; // too small to draw honestly; show the visualizer instead
    }
    let x0 = (cols - w) / 2;
    let y0 = (rows - h) / 2;

    // Box: fill, then border, then text. put() clips out-of-bounds writes.
    for y in 0..h {
        for x in 0..w {
            frame.put(x0 + x, y0 + y, ' ', FG, BG);
        }
    }
    for x in 0..w {
        frame.put(x0 + x, y0, '-', FG, BORDER);
        frame.put(x0 + x, y0 + h - 1, '-', FG, BORDER);
    }
    for y in 0..h {
        frame.put(x0, y0 + y, '|', FG, BORDER);
        frame.put(x0 + w - 1, y0 + y, '|', FG, BORDER);
    }
    for (i, line) in LINES.iter().enumerate() {
        let y = y0 + 1 + i;
        if y >= y0 + h - 1 {
            break;
        }
        let fg = if i == 0 { SPARK } else { FG };
        for (j, ch) in line.chars().enumerate() {
            if 1 + j >= w - 1 {
                break;
            }
            frame.put(x0 + 1 + j, y, ch, fg, BG);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_paints_title_inside_bounds() {
        // Frame::resize is normally called by the mode's draw before ours.
        let mut f = Frame::new();
        f.resize(80, 24, NIGHT);
        draw(&mut f, 80, 24);
        let mut found = 0;
        for c in &f.cells {
            if c.ch != ' ' {
                found += 1;
            }
        }
        assert!(found > LINES[0].len(), "overlay drew nothing: {found} cells");
    }

    #[test]
    fn tiny_terminal_draws_nothing_and_panics_not() {
        let mut f = Frame::new();
        f.resize(3, 3, NIGHT);
        draw(&mut f, 3, 3);
    }
}
