//! # The guest's end of the link (M7, G-0017)
//!
//! **What it's for.** A second window (or the harness's second client) has no server of its own. [`NetJoin`] is its
//! end of the renet connection: it says `Hello` (which build it is) as soon as it's connected, sends the player's
//! input and anything else the session wants, and hands back the host's messages, decoded, world changes first.
//! It also counts the bytes it receives (an exact 1 s window, like the host's meter) for the guest's F3 line.
//!
//! In memory (`memory.rs`) the packets are carried by [`crate::exchange`]; over UDP ([`NetJoin::udp`], `udp.rs`)
//! [`NetJoin::update`] reads them from the socket and [`NetJoin::flush`] sends ours, behind the same functions.

use crate::config::{FAST, WORLD, connection_config};
use crate::udp::{self, JoinUdp};
use renet::{ClientId, RenetClient};
use sa_net::budget::ByteMeter;
use sa_net::{ClientMsg, PROTOCOL_VERSION, PersonKey, ServerMsg, client_channel_of, codec};
use std::net::SocketAddr;
use std::time::Duration;

/// The guest's end of the link (see the file header).
pub struct NetJoin {
    pub(crate) client: RenetClient,
    /// renet's id for this connection (in memory: given by the host; UDP: netcode's random id).
    pub(crate) id: ClientId,
    build: String,
    hello_sent: bool,
    /// Why the host said goodbye, if it did.
    bye: Option<String>,
    /// Payload bytes received per tick.
    received: ByteMeter,
    ticks: u64,
    /// The UDP socket (None = in memory).
    udp: Option<JoinUdp>,
    /// HS-0: whose window this is ([`NetJoin::as_person`]).
    person: PersonKey,
}

impl NetJoin {
    pub(crate) fn new(client: RenetClient, id: ClientId, build: impl Into<String>) -> NetJoin {
        NetJoin {
            client,
            id,
            build: build.into(),
            hello_sent: false,
            bye: None,
            received: ByteMeter::default(),
            ticks: 0,
            udp: None,
            person: 0,
        }
    }

    /// Join as the person with this key (HS-0, `sa_net` `people.rs`): the host gives them the player number they had
    /// here before. Say it before the first [`NetJoin::update`]. Without it the guest is a new stranger every time.
    pub fn as_person(mut self, key: PersonKey) -> NetJoin {
        self.person = key;
        self
    }

    /// Join the game hosted at `server` (127.0.0.1 only) over UDP, as this build. `budget_bytes_per_s` must be the
    /// host's renet allowance (both ends need the same channels; the sessions pass the same number). Connecting
    /// takes a few ticks of [`NetJoin::update`]; then `Hello` goes out by itself.
    pub fn udp(
        build: impl Into<String>,
        server: SocketAddr,
        budget_bytes_per_s: u32,
    ) -> Result<NetJoin, String> {
        let link = JoinUdp::new(server)?;
        let client = RenetClient::new(connection_config(budget_bytes_per_s));
        let mut join = NetJoin::new(client, link.client_id(), build);
        join.udp = Some(link);
        Ok(join)
    }

    /// One tick: renet's clock (the real clock on UDP), packets in; the first time we're connected, `Hello`.
    pub fn update(&mut self, dt: Duration) {
        self.ticks += 1;
        let dt = self.udp.as_mut().map_or(dt, |u| u.clock.tick());
        self.client.update(dt);
        if let Some(u) = self.udp.as_mut()
            && let Err(e) = u.transport.update(dt, &mut self.client)
            && u.problem.is_none()
        {
            u.problem = Some(udp::describe(&e, u.server));
        }
        if !self.hello_sent && self.client.is_connected() {
            self.hello_sent = true;
            self.send(&ClientMsg::Hello {
                build: self.build.clone(),
                protocol: PROTOCOL_VERSION,
                person: self.person,
            });
        }
    }

    /// Send everything queued this tick (UDP: the packets go out now; in memory [`crate::exchange`] carries them).
    pub fn flush(&mut self) {
        if let Some(u) = self.udp.as_mut() {
            // An error here means the connection is over; `update` has already said why.
            let _ = u.transport.send_packets(&mut self.client);
        }
    }

    /// Send a message to the host, on its lane (input fast, the rest reliable).
    pub fn send(&mut self, m: &ClientMsg) {
        if self.client.is_connected() {
            let ch = match client_channel_of(m) {
                sa_net::Channel::Fast => FAST,
                sa_net::Channel::World => WORLD,
            };
            self.client.send_message(ch, codec::encode_client(m));
        }
    }

    /// Everything the host sent since the last call, world changes first (they're in order), then positions. A
    /// message this build can't read is dropped (`Hello` already made sure both ends are the same build).
    pub fn receive(&mut self) -> Vec<ServerMsg> {
        let mut out = Vec::new();
        let mut bytes = 0;
        for ch in [WORLD, FAST] {
            while let Some(b) = self.client.receive_message(ch) {
                bytes += b.len();
                if let Ok(m) = codec::decode_server(&b) {
                    if let ServerMsg::Bye(why) = &m {
                        self.bye = Some(why.clone());
                    }
                    out.push(m);
                }
            }
        }
        self.received.add(self.ticks, bytes);
        out
    }

    /// Still connected (not refused, not disconnected)?
    pub fn is_connected(&self) -> bool {
        self.client.is_connected()
    }

    /// The connection is over (the host left, refused us, or we left).
    pub fn is_disconnected(&self) -> bool {
        self.client.is_disconnected()
    }

    /// Why the host said goodbye (None if it hasn't).
    pub fn bye_reason(&self) -> Option<&str> {
        self.bye.as_deref()
    }

    /// Bytes received: in the last second, the peak, in total.
    pub fn received(&self) -> &ByteMeter {
        &self.received
    }

    /// renet's round-trip time (s) and packet loss (0–1), for the guest's F3 line.
    pub fn rtt_and_loss(&self) -> (f64, f64) {
        (self.client.rtt(), self.client.packet_loss())
    }

    /// renet's own count of bytes received per second (its packets with their headers, averaged over a few seconds;
    /// for comparing with ours).
    pub fn renet_received_per_s(&self) -> f64 {
        self.client.bytes_received_per_sec()
    }

    /// The host's address (None in memory).
    pub fn server_addr(&self) -> Option<SocketAddr> {
        self.udp.as_ref().map(|u| u.server)
    }

    /// Why the UDP connection ended, as a sentence (None while it's fine, and always in memory).
    pub fn link_problem(&self) -> Option<&str> {
        self.udp.as_ref().and_then(|u| u.problem.as_deref())
    }

    /// How long since the host's last packet (UDP only): the guest shows "the host isn't answering" after a moment.
    pub fn quiet_for(&self) -> Option<Duration> {
        self.udp
            .as_ref()
            .map(|u| u.transport.time_since_last_received_packet())
    }

    /// Leave: tell the host (`Bye`), send it now, and close the connection (UDP: netcode's goodbye packet too, so
    /// the host knows at once instead of after 15 s of silence).
    pub fn leave(&mut self) {
        self.send(&ClientMsg::Bye);
        self.flush();
        self.client.disconnect();
        if let Some(u) = self.udp.as_mut() {
            u.transport.disconnect();
        }
    }
}
