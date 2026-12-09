mod bars;
mod beams;
mod board;
mod campfire;
mod color;
mod font;
mod rng;
mod term;
mod tron;

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::io::AsRawFd;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use bars::draw_bars;
use beams::Beams;
use board::Board;
use campfire::Campfire;
use color::{cava_conf, pid_path_rs, read_mode, BARS};
use term::{fd_ready, read_key, term_size, Frame, Key, RawTerm};
use tron::Tron;

static MODE_RELOAD: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_usr1(_: libc::c_int) {
    MODE_RELOAD.store(true, Ordering::Relaxed);
}

extern "C" fn on_stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

fn install_signals() {
    unsafe {
        libc::signal(libc::SIGUSR1, on_usr1 as usize);
        libc::signal(libc::SIGINT, on_stop as usize);
        libc::signal(libc::SIGTERM, on_stop as usize);
        libc::signal(libc::SIGHUP, on_stop as usize);
    }
}

fn write_pid() {
    let path = pid_path_rs();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&path, format!("{}\n", std::process::id()));
}

fn clear_pid() {
    let _ = fs::remove_file(pid_path_rs());
}

fn alt_on() {
    let _ = io::stdout().write_all(b"\x1b[?1049h\x1b[?25l\x1b[48;2;8;6;5m\x1b[2J");
    let _ = io::stdout().flush();
}

fn alt_off() {
    let _ = io::stdout().write_all(b"\x1b[?25h\x1b[0m\x1b[?1049l");
    let _ = io::stdout().flush();
}

fn main() {
    install_signals();
    write_pid();
    alt_on();
    let _raw = match RawTerm::cbreak() {
        Ok(t) => t,
        Err(e) => {
            alt_off();
            clear_pid();
            eprintln!("tty: {e}");
            std::process::exit(1);
        }
    };

    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let conf = format!("{runtime}/bear-virtualizer-rs-cava.conf");
    cava_conf(&conf);

    let mut cava = match Command::new("cava")
        .arg("-p")
        .arg(&conf)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => {
            let _ = io::stdout().write_all(b"\x1b[H\x1b[2Jcava is not installed. Any key to close.\n");
            let _ = io::stdout().flush();
            while !fd_ready(0, 500_000) && !STOP.load(Ordering::Relaxed) {}
            alt_off();
            clear_pid();
            std::process::exit(1);
        }
    };

    let mut cava_out = cava.stdout.take().expect("cava stdout");
    let cava_fd = cava_out.as_raw_fd();
    let mut mode = read_mode();
    let mut fire = Campfire::new();
    let mut board = Board::new();
    let mut beams = Beams::new();
    let mut tron = Tron::new();
    let mut frame = Frame::new();
    let (mut cols, mut rows) = term_size();
    fire.resize(cols, rows);
    board.resize(cols, rows);
    beams.resize(cols, rows);
    tron.resize(cols, rows);

    let frame_n = BARS * 2;
    let mut blob = vec![0u8; frame_n];
    let running = Arc::new(AtomicBool::new(true));

    let mut exit_code = 0;
    loop {
        if STOP.load(Ordering::Relaxed) {
            break;
        }
        if MODE_RELOAD.swap(false, Ordering::Relaxed) {
            mode = read_mode();
            let _ = io::stdout().write_all(b"\x1b[2J");
            let _ = io::stdout().flush();
        }
        if fd_ready(0, 0) {
            match read_key(0) {
                Key::Close => break,
                Key::IgnoreCsi | Key::None => {}
            }
        }
        if !fd_ready(cava_fd, 50_000) {
            if cava.try_wait().ok().flatten().is_some() {
                break;
            }
            continue;
        }
        match cava_out.read_exact(&mut blob) {
            Ok(()) => {}
            Err(_) => {
                exit_code = 1;
                break;
            }
        }
        let mut bars = [0.0f64; BARS];
        for i in 0..BARS {
            let v = u16::from_le_bytes([blob[i * 2], blob[i * 2 + 1]]) as f64;
            bars[i] = (v / 65535.0).min(1.0).powf(0.7);
        }
        let (ncols, nrows) = term_size();
        if ncols != cols || nrows != rows {
            cols = ncols;
            rows = nrows;
            fire.resize(cols, rows);
            board.resize(cols, rows);
            beams.resize(cols, rows);
            tron.resize(cols, rows);
            let _ = io::stdout().write_all(b"\x1b[2J");
        }
        match mode {
            "campfire" => {
                fire.step(&bars);
                fire.draw(&mut frame, cols, rows);
            }
            "board" => {
                board.step(&bars);
                board.draw(&mut frame, cols, rows);
            }
            "beams" => {
                beams.step(&bars);
                beams.draw(&mut frame, cols, rows);
            }
            "tron" => {
                tron.step(&bars);
                tron.draw(&mut frame, cols, rows);
            }
            _ => draw_bars(&mut frame, &bars, cols, rows),
        }
        let _ = frame.present();
    }

    let _ = cava.kill();
    let _ = cava.wait();
    alt_off();
    clear_pid();
    let _ = running;
    std::process::exit(exit_code);
}
