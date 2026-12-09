//! Hold an `org.freedesktop.ScreenSaver` inhibit for the life of the process.
//!
//! This is the supported way for an app to say "do not screensaver or lock
//! right now": Omarchy's idle service owns that bus name and feeds its
//! `appInhibited` flag from the inhibitor list, which cancels the idle cycle
//! without touching anything the user set.
//!
//! The alternative, which this program used to do through its launcher, is
//! `omarchy-shell idle disable`. That is *not* an app inhibit. It calls
//! `applyStayAwake(true, persist = true)` - it writes the user's stay-awake
//! toggle at `~/.local/state/omarchy/indicators/stay-awake`, the one the bar
//! shows - and the matching `idle enable` on exit **deletes it**. So a visualizer
//! window was quietly able to turn off a preference the user had set on purpose.
//!
//! An inhibit is bound to our unique bus name, so it disappears when this
//! process dies. No cleanup, no stale file, nothing to race with the next
//! launch.
//!
//! Minimal client, hand-rolled: no crate and no helper process. The whole job
//! is connect, authenticate as our uid, `Hello`, `Inhibit`, then hold the
//! socket open. Best effort throughout: if anything fails, the visualizer just
//! runs without the inhibit, same as any other window.

use std::os::unix::io::RawFd;

const BUS_NAME: &str = "org.freedesktop.ScreenSaver";
const OBJ_PATH: &str = "/org/freedesktop/ScreenSaver";

pub struct Inhibit {
    fd: RawFd,
}

impl Drop for Inhibit {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.fd);
        }
    }
}

/// Ask the session bus for the inhibit and keep the connection open.
/// Returns None quietly when there is no session bus or the call fails.
pub fn hold(app: &str, reason: &str) -> Option<Inhibit> {
    let (addr, abstract_ns) = bus_address()?;
    let fd = connect(&addr, abstract_ns)?;
    if !authenticate(fd) {
        unsafe {
            libc::close(fd);
        }
        return None;
    }
    // The bus refuses every other message until we are registered.
    let hello = method_call(1, "org.freedesktop.DBus", "/org/freedesktop/DBus",
                            "org.freedesktop.DBus", "Hello", None, &[]);
    if write_all(fd, &hello).is_none() {
        unsafe {
            libc::close(fd);
        }
        return None;
    }
    let mut body = Vec::new();
    put_string(&mut body, app);
    put_string(&mut body, reason);
    let call = method_call(2, BUS_NAME, OBJ_PATH, BUS_NAME, "Inhibit", Some("ss"), &body);
    if write_all(fd, &call).is_none() {
        unsafe {
            libc::close(fd);
        }
        return None;
    }
    // Replies are never read. Nothing is matched, so nothing unsolicited
    // arrives either, and we write exactly twice. Holding the fd is the whole
    // protocol from here.
    Some(Inhibit { fd })
}

/// `DBUS_SESSION_BUS_ADDRESS` -> (path, is_abstract). Handles the
/// `unix:path=...` and `unix:abstract=...` forms and percent-escapes.
fn bus_address() -> Option<(String, bool)> {
    let addr = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok()?;
    let unix = addr.find("unix:")? + "unix:".len();
    let tail = &addr[unix..];
    for kv in tail.split(',') {
        let (k, v) = kv.split_once('=')?;
        if k == "path" {
            return Some((unescape(v), false));
        }
        if k == "abstract" {
            return Some((unescape(v), true));
        }
    }
    None
}

fn unescape(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(n) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(n);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn connect(path: &str, abstract_ns: bool) -> Option<RawFd> {
    unsafe {
        let fd = libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0);
        if fd < 0 {
            return None;
        }
        let mut addr: libc::sockaddr_un = std::mem::zeroed();
        addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
        let name = path.as_bytes();
        let offset = if abstract_ns { 1 } else { 0 };
        if name.is_empty() || name.len() + offset >= addr.sun_path.len() {
            libc::close(fd);
            return None;
        }
        if abstract_ns {
            addr.sun_path[0] = 0;
        }
        for (i, b) in name.iter().enumerate() {
            addr.sun_path[offset + i] = *b as libc::c_char;
        }
        let len = std::mem::size_of::<libc::sa_family_t>() + name.len() + offset;
        let rc = libc::connect(
            fd,
            &addr as *const libc::sockaddr_un as *const libc::sockaddr,
            len as libc::socklen_t,
        );
        if rc != 0 {
            libc::close(fd);
            return None;
        }
        // Auth and the two calls are tiny; do not hang the visualizer if the
        // bus is wedged.
        let tv = libc::timeval {
            tv_sec: 0,
            tv_usec: 500_000,
        };
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_SNDTIMEO,
            &tv as *const _ as *const libc::c_void,
            std::mem::size_of::<libc::timeval>() as libc::socklen_t,
        );
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            &tv as *const _ as *const libc::c_void,
            std::mem::size_of::<libc::timeval>() as libc::socklen_t,
        );
        Some(fd)
    }
}

/// SASL EXTERNAL as our own uid, then BEGIN.
fn authenticate(fd: RawFd) -> bool {
    let uid = unsafe { libc::geteuid() };
    let hex = format!("{:x}", uid).into_bytes();
    let mut greeting = Vec::with_capacity(32 + hex.len());
    greeting.push(0u8); // the mandatory initial NUL byte
    greeting.extend_from_slice(b"AUTH EXTERNAL ");
    greeting.extend_from_slice(&hex);
    greeting.extend_from_slice(b"\r\n");
    if write_all(fd, &greeting).is_none() {
        return false;
    }
    let mut buf = [0u8; 256];
    let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut _, buf.len()) };
    if n <= 0 {
        return false;
    }
    let reply = String::from_utf8_lossy(&buf[..n as usize]);
    if !reply.starts_with("OK") {
        return false;
    }
    write_all(fd, b"BEGIN\r\n").is_some()
}

fn write_all(fd: RawFd, buf: &[u8]) -> Option<()> {
    let mut done = 0;
    while done < buf.len() {
        let n = unsafe {
            libc::write(
                fd,
                buf[done..].as_ptr() as *const libc::c_void,
                buf.len() - done,
            )
        };
        if n <= 0 {
            return None;
        }
        done += n as usize;
    }
    Some(())
}

// --- message encoding ----------------------------------------------------
//
// Little-endian only, which is what a client on this machine speaks. Header
// fields are structs of (byte code, variant value) and each one starts on an
// 8-byte boundary counted from the start of the message; the body starts on the
// next 8-byte boundary after the header.

fn align(buf: &mut Vec<u8>, n: usize) {
    while buf.len() % n != 0 {
        buf.push(0);
    }
}

fn put_u32(buf: &mut Vec<u8>, n: u32) {
    buf.extend_from_slice(&n.to_le_bytes());
}

fn put_string(buf: &mut Vec<u8>, s: &str) {
    put_u32(buf, s.len() as u32);
    buf.extend_from_slice(s.as_bytes());
    buf.push(0);
}

fn put_signature(buf: &mut Vec<u8>, s: &str) {
    buf.push(s.len() as u8);
    buf.extend_from_slice(s.as_bytes());
    buf.push(0);
}

/// A variant holding a string-ish value ('s' or 'o').
fn variant_string(buf: &mut Vec<u8>, ty: &str, s: &str) {
    put_signature(buf, ty);
    align(buf, 4);
    put_string(buf, s);
}

/// A variant holding a signature value ('g').
fn variant_signature(buf: &mut Vec<u8>, s: &str) {
    put_signature(buf, "g");
    put_signature(buf, s);
}

const FIELD_PATH: u32 = 1;
const FIELD_INTERFACE: u32 = 2;
const FIELD_MEMBER: u32 = 3;
const FIELD_DESTINATION: u32 = 6;
const FIELD_SIGNATURE: u32 = 8;

fn method_call(
    serial: u32,
    dest: &str,
    path: &str,
    iface: &str,
    member: &str,
    body_sig: Option<&str>,
    body: &[u8],
) -> Vec<u8> {
    let mut msg = Vec::with_capacity(128 + body.len());
    msg.push(b'l'); // little endian
    msg.push(1); // METHOD_CALL
    msg.push(0); // no flags
    msg.push(1); // protocol version
    put_u32(&mut msg, body.len() as u32);
    put_u32(&mut msg, serial);

    align(&mut msg, 8);
    let mut field = |code: u32, encode: &mut dyn FnMut(&mut Vec<u8>)| {
        align(&mut msg, 8);
        put_u32(&mut msg, code);
        encode(&mut msg);
    };
    field(FIELD_DESTINATION, &mut |b| variant_string(b, "s", dest));
    field(FIELD_PATH, &mut |b| variant_string(b, "o", path));
    field(FIELD_INTERFACE, &mut |b| variant_string(b, "s", iface));
    field(FIELD_MEMBER, &mut |b| variant_string(b, "s", member));
    if let Some(sig) = body_sig {
        field(FIELD_SIGNATURE, &mut |b| variant_signature(b, sig));
    }

    let header_len = msg.len() as u32;
    align(&mut msg, 8);
    msg[12..16].copy_from_slice(&header_len.to_le_bytes());
    msg.extend_from_slice(body);
    msg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_session_bus_address() {
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus");
        assert_eq!(bus_address(), Some(("/run/user/1000/bus".into(), false)));
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", "unix:abstract=dbus-test,guid=abc");
        assert_eq!(bus_address(), Some(("dbus-test".into(), true)));
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus");
    }

    #[test]
    fn header_layout_is_eight_byte_aligned() {
        let mut body = Vec::new();
        put_string(&mut body, "Bear Radio");
        put_string(&mut body, "visualizer");
        let msg = method_call(2, BUS_NAME, OBJ_PATH, BUS_NAME, "Inhibit", Some("ss"), &body);
        // fixed header is 12 bytes, header length is a multiple of 8, and the
        // body starts exactly where the header says it does.
        let header = u32::from_le_bytes([msg[12], msg[13], msg[14], msg[15]]) as usize;
        assert_eq!(header % 8, 0);
        assert_eq!(header + body.len(), msg.len());
        assert_eq!(msg[0], b'l');
        assert_eq!(msg[1], 1);
        // first arg length: "Bear Radio" = 10
        let off = header;
        assert_eq!(u32::from_le_bytes([msg[off], msg[off + 1], msg[off + 2], msg[off + 3]]), 10);
    }
}
