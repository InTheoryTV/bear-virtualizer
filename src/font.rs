pub const GLYPH_W: usize = 5;
pub const GLYPH_H: usize = 7;
pub const LETTER_GAP: usize = 2;
pub const LINE_GAP: usize = 2;
pub const LINE_STRIDE: usize = GLYPH_H + LINE_GAP;

fn glyph(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x13, 0x11, 0x11, 0x0E],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x01, 0x01, 0x01, 0x01, 0x11, 0x11, 0x0E],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0E, 0x11, 0x10, 0x0E, 0x01, 0x11, 0x0E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x0E, 0x11, 0x01, 0x06, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        _ => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}

fn known(ch: char) -> bool {
    matches!(ch, 'A'..='Z' | '0'..='9' | '-' | ' ')
}

pub fn clean_mark(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        let u = ch.to_ascii_uppercase();
        if known(u) {
            out.push(u);
        } else if ch.is_ascii_alphanumeric() {
            out.push(' ');
        } else if matches!(ch, '-' | '_' | '/') {
            out.push('-');
        } else if matches!(ch, ' ' | '.' | ',' | ':' | ';' | '\'') {
            out.push(' ');
        }
    }
    while out.contains("  ") {
        out = out.replace("  ", " ");
    }
    let s = out.trim().to_string();
    if s.is_empty() {
        "BEAR".into()
    } else {
        s
    }
}

pub fn split_icy(raw: &str) -> (String, String) {
    let raw = raw.trim();
    for sep in [" - ", " – ", " — "] {
        if let Some((a, t)) = raw.split_once(sep) {
            let a = a.trim();
            let t = t.trim();
            if !a.is_empty() && !t.is_empty() {
                return (clean_mark(a), clean_mark(t));
            }
        }
    }
    (
        String::new(),
        if raw.is_empty() {
            String::new()
        } else {
            clean_mark(raw)
        },
    )
}

fn wrap_mark(text: &str, max_chars: usize) -> Vec<String> {
    let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return vec!["BEAR".into()];
    }
    let max_chars = max_chars.max(3);
    let mut lines = Vec::new();
    let mut cur = String::new();
    for mut w in words {
        while w.len() > max_chars {
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
            }
            lines.push(w[..max_chars].to_string());
            w = &w[max_chars..];
        }
        let trial = if cur.is_empty() {
            w.to_string()
        } else {
            format!("{cur} {w}")
        };
        if trial.len() <= max_chars {
            cur = trial;
        } else {
            if !cur.is_empty() {
                lines.push(cur);
            }
            cur = w.to_string();
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines.truncate(4);
    lines
}

fn stamp(lines: &[String], letter_gap: usize, line_gap: usize) -> Vec<Vec<u8>> {
    let mut rows: Vec<Vec<u8>> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            for _ in 0..line_gap {
                rows.push(Vec::new());
            }
        }
        let mut row_bits: Vec<Vec<u8>> = vec![Vec::new(); GLYPH_H];
        for (ci, ch) in line.chars().enumerate() {
            let g = glyph(ch);
            for gy in 0..GLYPH_H {
                if ci > 0 {
                    row_bits[gy].extend(std::iter::repeat(0).take(letter_gap));
                }
                for gx in 0..GLYPH_W {
                    let bit = if g[gy] & (1 << (4 - gx)) != 0 { 1 } else { 0 };
                    row_bits[gy].push(bit);
                }
            }
        }
        rows.extend(row_bits);
    }
    if rows.is_empty() {
        return vec![vec![1]];
    }
    let width = rows.iter().map(|r| r.len()).max().unwrap_or(1);
    rows.into_iter()
        .map(|r| {
            let pad = (width - r.len()) / 2;
            let mut c = vec![0; pad];
            c.extend_from_slice(&r);
            c.resize(width, 0);
            c
        })
        .collect()
}

pub struct MarkLayout {
    pub occ: Vec<Vec<u8>>,
    pub tw: usize,
    pub th: usize,
    pub ox: usize,
    pub oy: usize,
    pub gw: usize,
    pub gh: usize,
    pub stride: usize,
}

pub fn layout_mark(text: &str, cols: usize, rows: usize) -> MarkLayout {
    let cols = cols.max(20);
    let rows = rows.max(10);
    let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    let words = if words.is_empty() { vec!["BEAR"] } else { words };
    let longest = words.iter().map(|w| w.len()).max().unwrap_or(4);
    let attempts: [(usize, usize, usize, usize, usize); 8] = [
        (2, 18, 22, 2, 2),
        (2, 12, 16, 2, 2),
        (2, 8, 10, 2, 2),
        (1, 18, 22, 2, 2),
        (1, 12, 16, 2, 2),
        (1, 8, 10, 2, 1),
        (1, 6, 8, 1, 1),
        (1, 2, 2, 1, 1),
    ];
    for (cell, mx_pct, my_pct, lgap, line_gap) in attempts {
        let mx = (cols * mx_pct / 100).max(1);
        let my = (rows * my_pct / 100).max(1);
        let max_w = cols.saturating_sub(2 * mx);
        let max_h = rows.saturating_sub(2 * my);
        let pitch = (GLYPH_W + lgap) * cell;
        if longest * pitch - lgap * cell > max_w {
            continue;
        }
        let max_chars = longest.max((max_w / pitch).max(4));
        let lines = if text.len() <= max_chars {
            vec![text.to_string()]
        } else {
            wrap_mark(text, max_chars)
        };
        let max_lines = ((max_h + line_gap) / (GLYPH_H + line_gap)).max(1);
        if lines.len() > max_lines {
            continue;
        }
        let occ = stamp(&lines, lgap, line_gap);
        let gh = occ.len();
        let gw = occ.first().map(|r| r.len()).unwrap_or(1);
        if gw * cell > max_w || gh * cell > max_h {
            continue;
        }
        let tw = cell;
        let th = cell;
        let ox = cols.saturating_sub(gw * tw) / 2;
        let oy = rows.saturating_sub(gh * th) / 2;
        return MarkLayout {
            occ,
            tw,
            th,
            ox,
            oy,
            gw,
            gh,
            stride: GLYPH_H + line_gap,
        };
    }
    let mut lines = wrap_mark(text, (cols / (GLYPH_W + 1)).max(4));
    lines.truncate(2);
    let mut occ = stamp(&lines, 1, 1);
    let gw = occ.first().map(|r| r.len().min(cols)).unwrap_or(1);
    occ.truncate(rows.max(1));
    for r in &mut occ {
        r.truncate(gw);
    }
    let gh = occ.len();
    let gw = occ.first().map(|r| r.len()).unwrap_or(1);
    MarkLayout {
        occ,
        tw: 1,
        th: 1,
        ox: cols.saturating_sub(gw) / 2,
        oy: rows.saturating_sub(gh) / 2,
        gw,
        gh,
        stride: GLYPH_H + 1,
    }
}
