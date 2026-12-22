use crate::color::Rgb;
use std::io::{self, Write};
use std::mem::MaybeUninit;
use std::os::unix::io::RawFd;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: Rgb,
    pub bg: Rgb,
}

impl Cell {
    pub const fn blank(bg: Rgb) -> Self {
        let bg = bg.q();
        Self { ch: ' ', fg: bg, bg }
    }
}

/// Cell grid the modes draw into, plus the diff-encoded write to foot.
///
/// `sent` mirrors what the terminal is showing right now. `present` walks the
/// grid and emits only the cells that differ, jumping between runs with a
/// cursor move. Repainting the whole grid every frame cost about 24 KB of
/// escape codes per frame in bars mode at 100x36; foot has to parse all of it,
/// and most of it redraws pixels that did not change.
pub struct Frame {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
    sent: Vec<Cell>,
    ansi: Vec<u8>,
    /// Set when the terminal's contents no longer match `sent` (resize, clear),
    /// so the next present repaints every cell.
    full: bool,
}

impl Frame {
    pub fn new() -> Self {
        Self {
            cols: 0,
            rows: 0,
            cells: Vec::new(),
            sent: Vec::new(),
            ansi: Vec::with_capacity(16 * 1024),
            full: true,
        }
    }

    pub fn resize(&mut self, cols: usize, rows: usize, bg: Rgb) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        if cols == self.cols && rows == self.rows && self.cells.len() == cols * rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        self.cells.clear();
        self.cells.resize(cols * rows, Cell::blank(bg));
        self.sent.clear();
        self.sent.resize(cols * rows, Cell::blank(bg));
        self.full = true;
    }

    /// Erase the screen; the next present repaints all of it.
    pub fn clear(&mut self) {
        self.full = true;
        let mut out = io::stdout().lock();
        let _ = out.write_all(b"\x1b[2J");
        let _ = out.flush();
    }

    pub fn fill(&mut self, bg: Rgb) {
        let blank = Cell::blank(bg);
        for c in &mut self.cells {
            *c = blank;
        }
    }

    pub fn put(&mut self, x: usize, y: usize, ch: char, fg: Rgb, bg: Rgb) {
        if x >= self.cols || y >= self.rows {
            return;
        }
        self.cells[y * self.cols + x] = Cell {
            ch,
            fg: fg.q(),
            bg: bg.q(),
        };
    }

    pub fn present(&mut self) -> io::Result<()> {
        self.ansi.clear();
        let cols = self.cols;
        let rows = self.rows;
        let force = self.full;
        self.full = false;
        // Colour state is tracked across the whole frame, not reset per row:
        // a run that starts under the same colours as the last one ended with
        // needs no SGR at all.
        let mut last_fg: Option<Rgb> = None;
        let mut last_bg: Option<Rgb> = None;
        let mut touched = false;
        for y in 0..rows {
            let row = y * cols;
            let mut x = 0;
            while x < cols {
                while x < cols && !force && self.cells[row + x] == self.sent[row + x] {
                    x += 1;
                }
                if x >= cols {
                    break;
                }
                push_cup(&mut self.ansi, y, x);
                while x < cols && (force || self.cells[row + x] != self.sent[row + x]) {
                    let cell = self.cells[row + x];
                    if last_bg != Some(cell.bg) {
                        push_sgr(&mut self.ansi, 48, cell.bg);
                        last_bg = Some(cell.bg);
                    }
                    if last_fg != Some(cell.fg) {
                        push_sgr(&mut self.ansi, 38, cell.fg);
                        last_fg = Some(cell.fg);
                    }
                    push_char(&mut self.ansi, cell.ch);
                    self.sent[row + x] = cell;
                    x += 1;
                }
                touched = true;
            }
        }
        if !touched {
            return Ok(());
        }
        self.ansi.extend_from_slice(b"\x1b[0m");
        let mut out = io::stdout().lock();
        out.write_all(&self.ansi)?;
        out.flush()
    }
}

/// Cursor position, 1-based rows and columns.
fn push_cup(buf: &mut Vec<u8>, y: usize, x: usize) {
    buf.extend_from_slice(b"\x1b[");
    push_usize(buf, y + 1);
    buf.push(b';');
    push_usize(buf, x + 1);
    buf.push(b'H');
}

fn push_usize(buf: &mut Vec<u8>, n: usize) {
    if n >= 10 {
        push_usize(buf, n / 10);
    }
    buf.push(b'0' + (n % 10) as u8);
}

fn push_sgr(buf: &mut Vec<u8>, kind: u8, c: Rgb) {
    buf.extend_from_slice(b"\x1b[");
    push_u8(buf, kind);
    buf.extend_from_slice(b";2;");
    push_u8(buf, c.0);
    buf.push(b';');
    push_u8(buf, c.1);
    buf.push(b';');
    push_u8(buf, c.2);
    buf.push(b'm');
}

fn push_u8(buf: &mut Vec<u8>, n: u8) {
    if n >= 100 {
        buf.push(b'0' + n / 100);
        let n = n % 100;
        buf.push(b'0' + n / 10);
        buf.push(b'0' + n % 10);
    } else if n >= 10 {
        buf.push(b'0' + n / 10);
        buf.push(b'0' + n % 10);
    } else {
        buf.push(b'0' + n);
    }
}

fn push_char(buf: &mut Vec<u8>, ch: char) {
    let mut tmp = [0u8; 4];
    let s = ch.encode_utf8(&mut tmp);
    buf.extend_from_slice(s.as_bytes());
}

pub fn term_size() -> (usize, usize) {
    unsafe {
        let mut ws = MaybeUninit::<libc::winsize>::zeroed();
        if libc::ioctl(1, libc::TIOCGWINSZ, ws.as_mut_ptr()) == 0 {
            let ws = ws.assume_init();
            (
                (ws.ws_col as usize).max(24),
                (ws.ws_row as usize).max(12),
            )
        } else {
            (80, 24)
        }
    }
}

pub struct RawTerm {
    fd: RawFd,
    old: libc::termios,
}

impl RawTerm {
    pub fn cbreak() -> io::Result<Self> {
        let fd = 0;
        unsafe {
            let mut old = MaybeUninit::<libc::termios>::zeroed();
            if libc::tcgetattr(fd, old.as_mut_ptr()) != 0 {
                return Err(io::Error::last_os_error());
            }
            let old = old.assume_init();
            let mut raw = old;
            raw.c_lflag &= !(libc::ICANON | libc::ECHO);
            raw.c_cc[libc::VMIN] = 1;
            raw.c_cc[libc::VTIME] = 0;
            if libc::tcsetattr(fd, libc::TCSADRAIN, &raw) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { fd, old })
        }
    }

    pub fn restore(&self) {
        unsafe {
            libc::tcsetattr(self.fd, libc::TCSADRAIN, &self.old);
        }
    }
}

impl Drop for RawTerm {
    fn drop(&mut self) {
        self.restore();
    }
}

pub enum Key {
    None,
    Close,
    IgnoreCsi,
    Help,
    Cycle,
}

/// Which command a keypress buffer means. Split out of `read_key` so it is
/// testable without a tty.
pub fn classify(buf: &[u8]) -> Key {
    if buf.is_empty() {
        return Key::None;
    }
    if buf.starts_with(b"\x1b[") || buf.starts_with(b"\x1bO") {
        return Key::IgnoreCsi;
    }
    // 0x1f is what most Linux terminals (foot included) deliver for Ctrl+/;
    // Ctrl+? itself sends nothing portable, so h and H are the fallback.
    if buf[0] == 0x1f || buf[0] == b'h' || buf[0] == b'H' {
        return Key::Help;
    }
    if buf[0] == b'm' {
        return Key::Cycle;
    }
    Key::Close
}

pub fn read_key(fd: RawFd) -> Key {
    let mut buf = [0u8; 32];
    let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut _, buf.len()) };
    if n <= 0 {
        return Key::None;
    }
    let n = n as usize;
    classify(&buf[..n])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_slash_and_h_are_help() {
        assert!(matches!(classify(&[0x1f]), Key::Help));
        assert!(matches!(classify(b"h"), Key::Help));
        assert!(matches!(classify(b"H"), Key::Help));
        assert!(matches!(classify(b"m"), Key::Cycle));
    }

    #[test]
    fn escape_sequences_are_ignored_other_keys_close() {
        assert!(matches!(classify(b"\x1b[A"), Key::IgnoreCsi));
        assert!(matches!(classify(b"\x1bOP"), Key::IgnoreCsi));
        assert!(matches!(classify(b"q"), Key::Close));
        assert!(matches!(classify(b" "), Key::Close));
        assert!(matches!(classify(b""), Key::None));
    }
}

pub fn fd_ready(fd: RawFd, timeout_us: i64) -> bool {
    unsafe {
        let mut set = MaybeUninit::<libc::fd_set>::zeroed();
        libc::FD_ZERO(set.as_mut_ptr());
        libc::FD_SET(fd, set.as_mut_ptr());
        let mut tv = libc::timeval {
            tv_sec: timeout_us / 1_000_000,
            tv_usec: timeout_us % 1_000_000,
        };
        let rc = libc::select(
            fd + 1,
            set.as_mut_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut tv,
        );
        rc > 0
    }
}
