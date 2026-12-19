mod bars;
mod board;
mod campfire;
mod color;
mod font;
mod help;
mod mandala;
mod inhibit;
mod rng;
mod term;
mod tron;

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::io::AsRawFd;
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use bars::draw_bars;
use board::Board;
use campfire::Campfire;
use color::{cava_conf, next_mode, pid_path_rs, read_mode, write_mode, BARS};
use help::draw as draw_help;
use mandala::Mandala;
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
        // Cast through a pointer first: a bare `fn as usize` is the
        // function_casts_as_integer lint.
        libc::signal(libc::SIGUSR1, on_usr1 as *const () as usize);
        libc::signal(libc::SIGINT, on_stop as *const () as usize);
        libc::signal(libc::SIGTERM, on_stop as *const () as usize);
        libc::signal(libc::SIGHUP, on_stop as *const () as usize);
    }
}

fn write_pid() {
    let path = pid_path_rs();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&path, format!("{}\n", std::process::id()));
}

/// The pid file is shared state: a second instance that overwrites it and
/// then exits deletes the first instance's record, so `somafm` loses track
/// of the open tile and opens another. Remove the file only while it names
/// us.
fn clear_pid() {
    let path = pid_path_rs();
    if let Ok(s) = fs::read_to_string(&path) {
        if s.trim().parse::<u32>() == Ok(std::process::id()) {
            let _ = fs::remove_file(&path);
        }
    }
}

/// True when the pid file names a live process that is not us. The somafm
/// script already tries to be single-instance; this makes the binary refuse
/// to clobber that bookkeeping if it is launched anyway.
fn already_running() -> bool {
    match fs::read_to_string(pid_path_rs()) {
        Ok(s) => match s.trim().parse::<i32>() {
            Ok(pid) => pid > 0 && pid != std::process::id() as i32 && unsafe { libc::kill(pid, 0) } == 0,
            Err(_) => false,
        },
        Err(_) => false,
    }
}

fn alt_on() {
    let _ = io::stdout().write_all(b"\x1b[?1049h\x1b[?25l\x1b[48;2;8;6;5m\x1b[2J");
    let _ = io::stdout().flush();
}

fn alt_off() {
    let _ = io::stdout().write_all(b"\x1b[?25h\x1b[0m\x1b[?1049l");
    let _ = io::stdout().flush();
}

/// Everything that can fail lives in `run`, and `main` only exits after `run`
/// returns. `std::process::exit()` does not unwind, so a `process::exit` with a
/// live `RawTerm` skipped its Drop and left the tty `-icanon -echo`: run the
/// binary straight from a shell, press a key, and the shell stopped echoing.
fn main() -> ExitCode {
    if already_running() {
        // Do not touch alt-screen or the pid file; the live instance owns
        // both. This tile shows one line and closes on a key.
        println!("bear-virtualizer is already running; this tile can close.");
        let _ = io::stdout().flush();
        while !fd_ready(0, 500_000) && !STOP.load(Ordering::Relaxed) {}
        return ExitCode::SUCCESS;
    }
    install_signals();
    write_pid();
    alt_on();
    let code = run();
    alt_off();
    clear_pid();
    ExitCode::from(code as u8)
}

fn run() -> i32 {
    let _raw = match RawTerm::cbreak() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("tty: {e}");
            return 1;
        }
    };
    // Held for the whole process: the screensaver/lock inhibit is bound to our
    // bus name, so it dies with us. Best effort - None just means the shell's
    // idle timers stay as they are.
    let _inhibit = inhibit::hold("Bear Radio", "visualizer");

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
            return 1;
        }
    };

    let mut cava_out = cava.stdout.take().expect("cava stdout");
    let cava_fd = cava_out.as_raw_fd();
    let mut mode = read_mode();
    let mut fire = Campfire::new();
    let mut board = Board::new();
    let mut tron = Tron::new();
    let mut mandala = Mandala::new();
    let mut frame = Frame::new();
    let (mut cols, mut rows) = term_size();
    fire.resize(cols, rows);
    board.resize(cols, rows);
    tron.resize(cols, rows);
    mandala.resize(cols, rows);

    let frame_n = BARS * 2;
    let mut tmp = [0u8; 4096];
    let mut acc: Vec<u8> = Vec::with_capacity(frame_n * 8);
    let mut bars = [0.0f64; BARS];

    let mut help_open = false;
    // Splash: show the help card for the first seconds so a fresh window
    // explains itself. Any touched key ends the splash early; the splash
    // alone can never close the window.
    let mut splash = true;
    let boot = std::time::Instant::now();
    let mut exit_code = 0;
    'run: loop {
        if STOP.load(Ordering::Relaxed) {
            break;
        }
        if MODE_RELOAD.swap(false, Ordering::Relaxed) {
            mode = read_mode();
            frame.clear();
        }
        if fd_ready(0, 0) {
            let key = read_key(0);
            // Any touched key takes the splash off; it counts as "help is
            // on screen" while up, so it never eats a window-closing key.
            let help_visible = help_open || splash;
            match key {
                // With help open, any key closes the overlay instead of the
                // window; the next key then closes the window as usual.
                Key::Close => {
                    if help_visible {
                        help_open = false;
                        splash = false;
                    } else {
                        break;
                    }
                }
                Key::Help => {
                    if splash {
                        // h on the splash dismisses it, not opens-then-closes.
                        splash = false;
                    } else {
                        help_open = !help_open;
                    }
                }
                // m cycles the look: persist to the mode file (the same one
                // launchers and SIGUSR1 use), then take the reload path.
                Key::Cycle => {
                    splash = false;
                    write_mode(next_mode(mode));
                    MODE_RELOAD.store(true, Ordering::Relaxed);
                }
                Key::IgnoreCsi => splash = false,
                Key::None => {}
            }
        }
        if splash && boot.elapsed().as_secs_f64() >= 4.0 {
            splash = false;
        }
        // cava pushes one raw frame every 1/framerate. Wait for one, then drain
        // whatever else has queued and keep only the newest complete frame.
        // Writing to foot blocks while foot is mid-repaint, so the backlog is
        // what makes a laggy stretch get worse: replaying stale frames one by
        // one spends the next second drawing audio that already happened.
        if !fd_ready(cava_fd, 50_000) {
            if cava.try_wait().ok().flatten().is_some() {
                break;
            }
            continue;
        }
        let mut fresh = false;
        loop {
            match cava_out.read(&mut tmp) {
                Ok(0) => {
                    exit_code = 1;
                    break 'run;
                }
                Ok(n) => {
                    acc.extend_from_slice(&tmp[..n]);
                    if acc.len() >= frame_n {
                        let whole = (acc.len() / frame_n) * frame_n;
                        let newest = whole - frame_n;
                        for i in 0..BARS {
                            let v = u16::from_le_bytes([acc[newest + i * 2], acc[newest + i * 2 + 1]])
                                as f64;
                            bars[i] = (v / 65535.0).min(1.0).powf(0.7);
                        }
                        acc.drain(..whole);
                        fresh = true;
                    }
                }
                Err(ref e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => {
                    exit_code = 1;
                    break 'run;
                }
            }
            if !fd_ready(cava_fd, 0) {
                break;
            }
        }
        if !fresh {
            continue;
        }
        let (ncols, nrows) = term_size();
        if ncols != cols || nrows != rows {
            cols = ncols;
            rows = nrows;
            fire.resize(cols, rows);
            board.resize(cols, rows);
            tron.resize(cols, rows);
            mandala.resize(cols, rows);
            frame.clear();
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
            "tron" => {
                tron.step(&bars);
                tron.draw(&mut frame, cols, rows);
            }
            "mandala" => {
                mandala.step(&bars);
                mandala.draw(&mut frame, cols, rows);
            }
            _ => draw_bars(&mut frame, &bars, cols, rows),
        }
        if help_open || splash {
            draw_help(&mut frame, cols, rows);
        }
        let _ = frame.present();
    }

    let _ = cava.kill();
    let _ = cava.wait();
    exit_code
}
