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

use std::io;
use std::os::unix::io::RawFd;

/// `BEAR_VIZ_DBUS_DEBUG=1` prints each step to stderr. A hand-rolled protocol
/// with silent best-effort failure is otherwise impossible to diagnose.
fn trace() -> bool {
    std::env::var("BEAR_VIZ_DBUS_DEBUG").is_ok()
}

macro_rules! t {
    ($($arg:tt)*) => {
        if trace() {
            eprintln!("[inhibit] {}", format_args!($($arg)*));
        }
    };
}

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
    let (addr, abstract_ns) = match bus_address() {
        Some(v) => v,
        None => {
            t!("no usable DBUS_SESSION_BUS_ADDRESS");
            return None;
        }
    };
    t!("bus at {} (abstract={})", addr, abstract_ns);
    let fd = match connect(&addr, abstract_ns) {
        Some(fd) => fd,
        None => {
            t!("connect failed: {}", io::Error::last_os_error());
            return None;
        }
    };
    if !authenticate(fd) {
        t!("auth failed: {}", io::Error::last_os_error());
        unsafe {
            libc::close(fd);
        }
        return None;
    }
    t!("authenticated as uid {}", unsafe { libc::geteuid() });
    // The bus refuses every other message until we are registered.
    let hello = method_call(1, "org.freedesktop.DBus", "/org/freedesktop/DBus",
                            "org.freedesktop.DBus", "Hello", None, &[]);
    if write_all(fd, &hello).is_none() {
        t!("Hello write failed: {}", io::Error::last_os_error());
        unsafe {
            libc::close(fd);
        }
        return None;
    }
    let mut body = Vec::new();
    put_body_string(&mut body, app);
    put_body_string(&mut body, reason);
    let call = method_call(2, BUS_NAME, OBJ_PATH, BUS_NAME, "Inhibit", Some("ss"), &body);
    if write_all(fd, &call).is_none() {
        t!("Inhibit write failed: {}", io::Error::last_os_error());
        unsafe {
            libc::close(fd);
        }
        return None;
    }
    // Consume whatever comes back for a moment: an error reply (unknown
    // method, malformed message, no such name) arrives right away, and seeing
    // it is the difference between "inhibited" and "quietly not".
    drain_replies(fd);
    t!("Inhibit sent, holding the connection");
    // Replies are never read after this. Nothing is matched, so nothing unsolicited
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
///
/// The payload is the hex of the *decimal uid as text* - uid 1000 is "31303030",
/// hex of '1','0','0','0'. Hex of the number ("3e8") is rejected.
fn authenticate(fd: RawFd) -> bool {
    let uid = unsafe { libc::geteuid() }.to_string();
    let hex: String = uid.bytes().map(|b| format!("{b:02x}")).collect();
    let mut greeting = Vec::with_capacity(32 + hex.len());
    greeting.push(0u8); // the mandatory initial NUL byte
    greeting.extend_from_slice(b"AUTH EXTERNAL ");
    greeting.extend_from_slice(hex.as_bytes());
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
    if trace() {
        t!("auth reply: {}", reply.trim_end());
    }
    if !reply.starts_with("OK") {
        return false;
    }
    write_all(fd, b"BEGIN\r\n").is_some()
}

/// Read what the bus answered and describe every frame in it. An error reply
/// names itself, which is the difference between "inhibited" and "quietly not" -
/// the first version of this only looked at the first frame's type byte and
/// missed an error that arrived behind the Hello reply.
fn drain_replies(fd: RawFd) {
    // The bus has to schedule a reply; reading immediately after the write saw
    // zero bytes and made a working inhibit look like a silent failure.
    std::thread::sleep(std::time::Duration::from_millis(150));
    let mut acc: Vec<u8> = Vec::with_capacity(4096);
    let mut buf = [0u8; 2048];
    for _ in 0..6 {
        let n = unsafe { libc::recv(fd, buf.as_mut_ptr() as *mut _, buf.len(), 0) };
        if n <= 0 {
            break;
        }
        acc.extend_from_slice(&buf[..n as usize]);
    }
    if !trace() {
        return;
    }
    let mut rest = &acc[..];
    let mut shown = 0;
    while let Some((kind, serial, fields, _body_at, total)) = read_frame(rest) {
        let name = match kind {
            TYPE_METHOD_RETURN => "RETURN".to_string(),
            TYPE_ERROR => format!(
                "ERROR {}",
                field_value(&fields, FIELD_ERROR_NAME).unwrap_or("?")
            ),
            _ => format!("type {kind}"),
        };
        let _ = &fields;
        t!("reply: serial {serial} {name} ({total} bytes)");
        rest = &rest[total.min(rest.len())..];
        shown += 1;
        if rest.is_empty() || shown > 4 {
            break;
        }
    }
    if shown == 0 {
        t!("reply: {} bytes, none of it a frame I can parse", acc.len());
    }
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

/// Minimal spec-faithful reader. One implementation, two users: the tests check
/// the encoder against it, and `BEAR_VIZ_DBUS_DEBUG` prints what the bus
/// actually answered. It is deliberately independent of the builder above - the
/// first version of `method_call` was self-consistent and rejected by the bus,
/// which is exactly what a shared-assumption test cannot catch.
///
/// Returns (message type, serial, header fields, body offset, total frame
/// length). None when the buffer does not hold a whole frame yet.
fn read_frame(b: &[u8]) -> Option<(u8, u32, Vec<(u8, String)>, usize, usize)> {
    fn u32_at(b: &[u8], o: usize) -> u32 {
        u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
    }
    fn up(o: usize, n: usize) -> usize {
        (o + n - 1) / n * n
    }
    if b.len() < 16 || b[0] != b'l' {
        return None;
    }
    let msg_type = b[1];
    let body_len = u32_at(b, 4) as usize;
    let serial = u32_at(b, 8);
    let fields_len = u32_at(b, 12) as usize;
    let fields_start = up(16, 8);
    let end = fields_start + fields_len;
    let mut o = fields_start;
    let mut fields = Vec::new();
    while o < end {
        // Padding before a field is inside the array; the padding that aligns
        // the body is not. Stop when aligning would run past the end.
        o = up(o, 8);
        if o >= end {
            break;
        }
        let code = b[o];
        o += 1;
        let sig_len = b[o] as usize;
        let sig = String::from_utf8_lossy(&b[o + 1..o + 1 + sig_len]).into_owned();
        o += 1 + sig_len + 1;
        let value = match sig.as_str() {
            "s" | "o" => {
                o = up(o, 4);
                let n = u32_at(b, o) as usize;
                o += 4;
                let v = String::from_utf8_lossy(&b[o..o + n]).into_owned();
                o += n + 1;
                v
            }
            "g" => {
                let n = b[o] as usize;
                o += 1;
                let v = String::from_utf8_lossy(&b[o..o + n]).into_owned();
                o += n + 1;
                v
            }
            // 'u' shows up in REPLY_SERIAL, 'b' in real payloads. Anything else
            // is not something this client sends or needs.
            "u" | "i" => {
                o = up(o, 4);
                let v = u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]).to_string();
                o += 4;
                v
            }
            "b" => {
                o = up(o, 4);
                let v = if b[o] != 0 { "true" } else { "false" }.to_string();
                o += 4;
                v
            }
            other => format!("<unhandled {other}>"),
        };
        fields.push((code, value));
    }
    let body_at = up(end, 8);
    let total = body_at + body_len;
    if b.len() < total {
        return None;
    }
    Some((msg_type, serial, fields, body_at, total))
}

fn field_value(fields: &[(u8, String)], code: u8) -> Option<&str> {
    fields.iter().find(|(c, _)| *c == code).map(|(_, v)| v.as_str())
}

const TYPE_METHOD_RETURN: u8 = 2;
const TYPE_ERROR: u8 = 3;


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

/// A string argument in a body. Alignment is counted from the start of the
/// message, and every body this client sends starts 8-aligned, so aligning
/// inside the body is the same thing. gdbus does this: its Inhibit body is
/// "Bear Radio" then a pad byte then "visualizer". Without the pad the second
/// length is read from an unaligned offset and the broker silently never
/// delivers the call - no error, no reply, just a visualizer that did not ask.
fn put_body_string(buf: &mut Vec<u8>, s: &str) {
    align(buf, 4);
    put_string(buf, s);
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

const FIELD_PATH: u8 = 1;
const FIELD_INTERFACE: u8 = 2;
const FIELD_MEMBER: u8 = 3;
const FIELD_ERROR_NAME: u8 = 4;
const FIELD_DESTINATION: u8 = 6;
const FIELD_SIGNATURE: u8 = 8;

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

    // Header fields are an array of struct(byte code, variant value), and an
    // array is a uint32 byte-length followed by 8-aligned elements: offset 12 is
    // that length, the elements start at 16. There is no "header length" field -
    // a reader walks the array - and the first version of this wrote a made-up
    // header length at offset 12, which is exactly what made dbus-broker log
    // "sent a message with an invalid header" and drop the connection.
    put_u32(&mut msg, 0);
    align(&mut msg, 8);
    let fields_start = msg.len();

    let mut field = |code: u8, encode: &mut dyn FnMut(&mut Vec<u8>)| {
        align(&mut msg, 8);
        // The struct is (byte code, variant value): one byte, not a uint32.
        msg.push(code);
        encode(&mut msg);
    };
    field(FIELD_DESTINATION, &mut |b| variant_string(b, "s", dest));
    field(FIELD_PATH, &mut |b| variant_string(b, "o", path));
    field(FIELD_INTERFACE, &mut |b| variant_string(b, "s", iface));
    field(FIELD_MEMBER, &mut |b| variant_string(b, "s", member));
    if let Some(sig) = body_sig {
        field(FIELD_SIGNATURE, &mut |b| variant_signature(b, sig));
    }

    let fields_len = msg.len() - fields_start;
    msg[12..16].copy_from_slice(&(fields_len as u32).to_le_bytes());
    align(&mut msg, 8); // body is 8-aligned
    msg.extend_from_slice(body);
    msg
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u32_at(b: &[u8], o: usize) -> u32 {
        u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
    }

    fn up(o: usize, n: usize) -> usize {
        (o + n - 1) / n * n
    }

    fn parse(b: &[u8]) -> (u8, u32, Vec<(u8, String)>, usize) {
        let (kind, serial, fields, body_at, total) =
            read_frame(b).expect("frame did not parse");
        assert_eq!(total, b.len(), "frame length did not match the buffer");
        (kind, serial, fields, body_at)
    }

    fn inhibit_frame() -> Vec<u8> {
        let mut body = Vec::new();
        put_body_string(&mut body, "Bear Radio");
        put_body_string(&mut body, "visualizer");
        method_call(2, BUS_NAME, OBJ_PATH, BUS_NAME, "Inhibit", Some("ss"), &body)
    }

    #[test]
    fn parses_session_bus_address() {
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus");
        assert_eq!(bus_address(), Some(("/run/user/1000/bus".into(), false)));
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", "unix:abstract=dbus-test,guid=abc");
        assert_eq!(bus_address(), Some(("dbus-test".into(), true)));
    }

    #[test]
    fn hello_frame_round_trips_through_the_reader() {
        let f = method_call(
            1,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Hello",
            None,
            &[],
        );
        let (kind, serial, fields, body_at) = parse(&f);
        assert_eq!(kind, 1, "METHOD_CALL");
        assert_eq!(serial, 1);
        assert_eq!(
            fields,
            vec![
                (6, "org.freedesktop.DBus".to_string()),
                (1, "/org/freedesktop/DBus".to_string()),
                (2, "org.freedesktop.DBus".to_string()),
                (3, "Hello".to_string()),
            ]
        );
        assert_eq!(body_at, f.len(), "Hello has an empty body");
    }

    #[test]
    fn inhibit_frame_carries_the_call_and_its_two_strings() {
        let f = inhibit_frame();
        let (kind, serial, fields, body_at) = parse(&f);
        assert_eq!(kind, 1);
        assert_eq!(serial, 2);
        assert_eq!(fields[0], (6, BUS_NAME.to_string()));
        assert_eq!(fields[1], (1, OBJ_PATH.to_string()));
        assert_eq!(fields[3], (3, "Inhibit".to_string()));
        assert_eq!(fields[4], (8, "ss".to_string()));
        assert!(body_at % 8 == 0, "body must start 8-aligned");
        let n1 = u32_at(&f, body_at) as usize;
        assert_eq!(&f[body_at + 4..body_at + 4 + n1], b"Bear Radio");
        // second string starts on the next 4-byte boundary after "Bear Radio\0",
        // which is 15 -> 16: the pad byte gdbus emits too.
        let o2 = up(body_at + 4 + n1 + 1, 4);
        assert_eq!(o2 % 4, 0, "second body string must be 4-aligned");
        let n2 = u32_at(&f, o2) as usize;
        assert_eq!(&f[o2 + 4..o2 + 4 + n2], b"visualizer");
        // No trailing pad: the body length is exact, padding only goes before an
        // argument that needs it.
        assert_eq!(o2 + 4 + n2 + 1, f.len(), "body length accounting");
    }

    /// The SASL payload is the hex of the decimal uid as text: uid 1000 is
    /// "31303030". Hex of the number ("3e8") gets the connection refused.
    #[test]
    fn sasl_external_payload_is_hex_of_decimal_text() {
        let uid = 1000u32;
        let hex: String = uid.to_string().bytes().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "31303030");
    }
}
