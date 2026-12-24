//! # UDP on this PC: renet_netcode under `NetHost` and `NetJoin` (M7 step C, G-0017)
//!
//! **What it's for.** The second game window talks to the first over real UDP packets on `127.0.0.1` (this PC
//! only), using renet's own transport, `renet_netcode` 2.0.1 (the netcode 1.02 standard; MIT OR Apache-2.0). This
//! file is the only place that touches sockets. `NetHost` and `NetJoin` keep the same functions as in memory, so the
//! sessions don't care which one they have.
//!
//! **Choices, and why:**
//! - **127.0.0.1 only.** The host binds `127.0.0.1:<port>`, never every network card, so nothing outside this PC can
//!   reach it (and Windows has no reason to ask about its firewall). Playing over a LAN or the internet is Not now
//!   (I-0017).
//! - **Unsecure mode.** netcode normally needs connect tokens from a web server. In unsecure mode the guest just names
//!   the host's address; packets are still encrypted, but with an all-zero key, so this is not security. Fine on one
//!   PC (G-0017 Libraries).
//! - **Port 7777, then the next ones.** If the port is busy (another game, a second host), the next is tried, up to
//!   `tries` ports in all (settings `net.port` and `net.port_tries`). The port actually used shows in F3 and F5.
//! - **A random netcode client id per guest.** netcode refuses two guests with the same id, so each guest picks 8
//!   random bytes.
//! - **The real clock.** In memory renet only sees the durations we pass, so runs repeat exactly. On a real socket its
//!   timers (resending, round-trip time, the 15 s silence timeout) must follow the real clock: a window that runs
//!   faster or slower than 60 ticks a second would otherwise make its peer time out wrongly. [`RealClock`] measures it.

use renet_netcode::{
    ClientAuthentication, NetcodeClientTransport, NetcodeDisconnectReason, NetcodeError,
    NetcodeServerTransport, NetcodeTransportError, ServerAuthentication, ServerConfig,
    generate_random_bytes,
};
use sa_net::PROTOCOL_VERSION;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// netcode's "which game is this": the letters STARSA and our protocol version. A program with another number
/// is turned away before it can even say `Hello`.
pub const PROTOCOL_ID: u64 = 0x5354_4152_5341_0000 + PROTOCOL_VERSION as u64;

/// The most guests netcode will hold a place for. Our own limit (F5 "most players") is checked at `Hello`, with a
/// reason the guest can show; this one only has to be at least as big (F5 allows 8 players, so 7 guests).
pub const MOST_GUESTS: usize = 8;

/// Random bytes for a new person's key (HS-0, `sa_net` `people.rs`). Never 0, which means "no key".
pub fn new_person_key() -> sa_net::PersonKey {
    u128::from_le_bytes(generate_random_bytes::<16>()).max(1)
}

/// The default port (setting `net.port`).
pub const DEFAULT_PORT: u16 = 7777;

/// The time since the last call, from the real clock (see the file header).
#[derive(Debug)]
pub(crate) struct RealClock {
    last: Instant,
}

impl RealClock {
    pub(crate) fn new() -> RealClock {
        RealClock {
            last: Instant::now(),
        }
    }

    /// Seconds since the last call (or since it was made).
    pub(crate) fn tick(&mut self) -> Duration {
        let now = Instant::now();
        let dt = now - self.last;
        self.last = now;
        dt
    }
}

/// The host's socket and netcode server.
pub(crate) struct HostUdp {
    pub(crate) transport: NetcodeServerTransport,
    pub(crate) clock: RealClock,
    /// The address guests join (127.0.0.1 and the port actually used).
    pub(crate) addr: SocketAddr,
    /// What went wrong with the socket, if anything (for F3 and F5).
    pub(crate) problem: Option<String>,
}

/// A guest's socket and netcode client.
pub(crate) struct JoinUdp {
    pub(crate) transport: NetcodeClientTransport,
    pub(crate) clock: RealClock,
    pub(crate) server: SocketAddr,
    /// Why the connection ended, in a sentence (None while it's fine).
    pub(crate) problem: Option<String>,
}

/// The time since 1970: netcode stamps its connect token with it (the token is good for 5 minutes).
fn wall_clock() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
}

/// Bind the host's socket on 127.0.0.1: `port`, or if that's busy the next one, up to `tries` ports in all. Port 0 =
/// any free port (the tests). Returns the socket, or why none could be had.
pub fn bind_host(port: u16, tries: u16) -> Result<UdpSocket, String> {
    let mut last_error = String::new();
    for i in 0..tries.max(1) {
        let Some(p) = port.checked_add(i) else {
            break;
        };
        match UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, p)) {
            Ok(s) => return Ok(s),
            Err(e) => last_error = format!("port {p}: {e}"),
        }
        if port == 0 {
            break; // "any free port" either works or doesn't
        }
    }
    Err(format!(
        "couldn't host on 127.0.0.1 ports {port} to {} ({last_error})",
        port.saturating_add(tries.max(1) - 1)
    ))
}

impl HostUdp {
    /// A netcode server on `socket`, telling guests to join `public` (normally the socket's own address; a test can
    /// put a relay in between).
    pub(crate) fn new(socket: UdpSocket, public: SocketAddr) -> Result<HostUdp, String> {
        let config = ServerConfig {
            current_time: wall_clock(),
            max_clients: MOST_GUESTS,
            protocol_id: PROTOCOL_ID,
            public_addresses: vec![public],
            authentication: ServerAuthentication::Unsecure,
        };
        let transport = NetcodeServerTransport::new(config, socket)
            .map_err(|e| format!("couldn't start hosting: {e}"))?;
        Ok(HostUdp {
            transport,
            clock: RealClock::new(),
            addr: public,
            problem: None,
        })
    }
}

impl JoinUdp {
    /// A netcode client on a socket of its own (127.0.0.1, any free port), joining `server`.
    pub(crate) fn new(server: SocketAddr) -> Result<JoinUdp, String> {
        if !server.ip().is_loopback() {
            return Err(format!(
                "{server}: only games on this PC (127.0.0.1) can be joined for now; playing over a network comes later"
            ));
        }
        let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
            .map_err(|e| format!("couldn't open a socket to join with: {e}"))?;
        let auth = ClientAuthentication::Unsecure {
            protocol_id: PROTOCOL_ID,
            client_id: u64::from_le_bytes(generate_random_bytes::<8>()),
            server_addr: server,
            user_data: None,
        };
        let transport = NetcodeClientTransport::new(wall_clock(), auth, socket)
            .map_err(|e| format!("couldn't join {server}: {e}"))?;
        Ok(JoinUdp {
            transport,
            clock: RealClock::new(),
            server,
            problem: None,
        })
    }

    /// netcode's random id for this guest (renet uses it as the connection's id).
    pub(crate) fn client_id(&self) -> u64 {
        self.transport.client_id()
    }
}

/// Why a guest's connection ended, as a sentence for its window.
pub(crate) fn describe(e: &NetcodeTransportError, server: SocketAddr) -> String {
    use NetcodeDisconnectReason as R;
    match e {
        NetcodeTransportError::Netcode(NetcodeError::Disconnected(why)) => match why {
            R::ConnectionTimedOut => "the host stopped answering (nothing for 15 s)".into(),
            R::DisconnectedByServer => "the host closed the connection".into(),
            R::DisconnectedByClient => "you left".into(),
            R::ConnectionDenied => "the host turned the connection down".into(),
            R::ConnectTokenExpired
            | R::ConnectionRequestTimedOut
            | R::ConnectionResponseTimedOut => {
                format!("no game answered at {server}")
            }
        },
        other => format!("the connection broke: {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_port_moves_on_to_the_next_and_gives_up_with_a_reason() {
        let first = bind_host(0, 1).unwrap();
        let busy = first.local_addr().unwrap().port();
        let next = bind_host(busy, 10).unwrap();
        let got = next.local_addr().unwrap();
        assert!(got.ip().is_loopback(), "this PC only");
        assert_ne!(got.port(), busy, "the busy port was skipped");
        let err = bind_host(busy, 1).err().unwrap();
        assert!(err.contains(&busy.to_string()), "{err}");
    }

    #[test]
    fn only_this_pc_can_be_joined() {
        let far = "192.168.1.5:7777".parse().unwrap();
        let err = JoinUdp::new(far).err().unwrap();
        assert!(err.contains("only games on this PC"), "{err}");
    }
}
