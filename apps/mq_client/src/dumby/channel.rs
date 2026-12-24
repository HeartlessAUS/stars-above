//! # Dumby's command channel: one localhost TCP connection, one line per action
//!
//! **What it's for.** The Dumby driver (`bench/dumby/dumby.py`) connects to the game window on `127.0.0.1:<port>` and
//! sends one menu line at a time; the window answers each with a few lines of text ending in a line `end`. This file
//! is only the plumbing: listen, accept one driver, collect whole lines, send replies. It never blocks the game's
//! frame (non-blocking sockets, polled once a frame).
//!
//! **Safety rules** (Hearty: "strict rules, sandboxed"): the window listens on 127.0.0.1 ONLY (nothing on the
//! network can reach it), only on ports 7810-7829 (7777 is Hearty's game, 7790-7799 the two-window checks), one driver
//! at a time, and a line longer than [`MAX_LINE`] is thrown away. Lines are only ever parsed into the action menu
//! (`command.rs`): there is no other way in.
//!
//! ```text
//!  driver ──"dig_at 0 20\n"──► poll() ──► lines ──► dumby.rs runs the action over its ticks
//!  driver ◄──"ok dig_at …\n<view lines>\nend\n"── reply()
//! ```

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};

/// The ports a Dumby window may use. Stage 1b: 7810-7819 for nights, 7820-7829 for builders' checks beside a
/// running night (so a check never meets the night's window).
pub const PORTS: std::ops::RangeInclusive<u16> = 7810..=7829;

/// The longest line (bytes) the window reads; anything longer is dropped with an error reply.
pub const MAX_LINE: usize = 512;

/// The listening socket and the one connected driver.
pub struct Channel {
    listener: TcpListener,
    driver: Option<TcpStream>,
    /// Bytes received that don't make a whole line yet.
    partial: Vec<u8>,
}

impl Channel {
    /// Listen on 127.0.0.1:`port` (only 7810-7829).
    pub fn open(port: u16) -> Result<Channel, String> {
        if !PORTS.contains(&port) {
            return Err(format!(
                "Dumby's port must be {}-{}, not {port}",
                PORTS.start(),
                PORTS.end()
            ));
        }
        let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let listener =
            TcpListener::bind(addr).map_err(|e| format!("can't listen on {addr}: {e}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("can't make the channel non-blocking: {e}"))?;
        Ok(Channel {
            listener,
            driver: None,
            partial: Vec::new(),
        })
    }

    /// Once a frame: accept a driver if none is connected, and return every whole line received since the last
    /// call. A driver that goes away is forgotten (the next one may connect).
    pub fn poll(&mut self) -> Vec<String> {
        self.accept();
        let mut lines = Vec::new();
        let Some(stream) = self.driver.as_mut() else {
            return lines;
        };
        let mut buf = [0u8; 1024];
        loop {
            match stream.read(&mut buf) {
                Ok(0) => {
                    self.drop_driver();
                    break;
                }
                Ok(n) => self.partial.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => {
                    self.drop_driver();
                    break;
                }
            }
        }
        split_lines(&mut self.partial, &mut lines);
        lines
    }

    /// Send one reply: its lines, then `end`. A driver that can't be written to is forgotten.
    pub fn reply(&mut self, text: &str) {
        let Some(stream) = self.driver.as_mut() else {
            return;
        };
        let mut out = text.trim_end().to_string();
        out.push_str("\nend\n");
        // WHY blocking for the write only: a reply is a few hundred bytes; a non-blocking write could stop half-way.
        let _ = stream.set_nonblocking(false);
        let ok = stream.write_all(out.as_bytes()).is_ok();
        let _ = stream.set_nonblocking(true);
        if !ok {
            self.drop_driver();
        }
    }

    fn accept(&mut self) {
        if self.driver.is_some() {
            return;
        }
        if let Ok((stream, peer)) = self.listener.accept() {
            // Belt and braces: the socket is bound to 127.0.0.1, so this can only be this PC.
            if !peer.ip().is_loopback() || stream.set_nonblocking(true).is_err() {
                return;
            }
            let _ = stream.set_nodelay(true);
            self.partial.clear();
            self.driver = Some(stream);
        }
    }

    fn drop_driver(&mut self) {
        self.driver = None;
        self.partial.clear();
    }
}

/// Move every whole line out of `partial` into `lines` (without the line end; `\r\n` too). A line over [`MAX_LINE`]
/// bytes, or one that isn't UTF-8, becomes a marker the parser refuses (so the driver still gets one reply per line).
pub fn split_lines(partial: &mut Vec<u8>, lines: &mut Vec<String>) {
    while let Some(i) = partial.iter().position(|&b| b == b'\n') {
        let raw: Vec<u8> = partial.drain(..=i).collect();
        let raw = &raw[..raw.len() - 1];
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        let line = if raw.len() > MAX_LINE {
            "\u{1}line too long".to_string()
        } else {
            String::from_utf8(raw.to_vec()).unwrap_or_else(|_| "\u{1}not UTF-8".into())
        };
        lines.push(line);
    }
    if partial.len() > MAX_LINE * 4 {
        // A flood without any line end: throw it away.
        partial.clear();
        lines.push("\u{1}line too long".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_lines_come_out_and_the_rest_waits() {
        let mut partial = b"wait 30\r\njump\ndig_".to_vec();
        let mut lines = Vec::new();
        split_lines(&mut partial, &mut lines);
        assert_eq!(lines, vec!["wait 30", "jump"]);
        assert_eq!(partial, b"dig_");
    }

    #[test]
    fn a_too_long_line_is_refused_not_cut() {
        let mut partial = vec![b'a'; MAX_LINE + 1];
        partial.push(b'\n');
        let mut lines = Vec::new();
        split_lines(&mut partial, &mut lines);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with('\u{1}'));
        // The parser refuses the marker (a control character).
        assert!(super::super::command::parse(&lines[0], 600).is_err());
    }

    #[test]
    fn only_the_dumby_ports_open() {
        assert!(Channel::open(7777).is_err());
        assert!(Channel::open(7790).is_err());
        assert!(Channel::open(7830).is_err());
    }

    #[test]
    fn a_driver_on_localhost_sends_a_line_and_gets_a_reply() {
        // Port 7829, the last of the range, so a test doesn't meet a night on 7810 or a builder's check on 7820.
        let Ok(mut ch) = Channel::open(7829) else {
            return; // the port is busy on this PC (a Dumby window is running): nothing to test
        };
        let mut driver = TcpStream::connect(("127.0.0.1", 7829)).unwrap();
        driver.write_all(b"wait 30\n").unwrap();
        let mut got = Vec::new();
        for _ in 0..200 {
            got.extend(ch.poll());
            if !got.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(got, vec!["wait 30"]);
        ch.reply("ok wait 30");
        let mut buf = [0u8; 64];
        let n = driver.read(&mut buf).unwrap();
        assert_eq!(&buf[..n], b"ok wait 30\nend\n");
    }
}
