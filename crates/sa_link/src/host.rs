//! # The host's end of the link: who is connected, and their messages in and out (M7, G-0017)
//!
//! **What it's for.** The host's game window runs the real server. [`NetHost`] sits between that server and renet:
//! - it turns each renet connection into a **player id** (the host is 0; a guest gets the number that is theirs in
//!   this world for good, HS-0: `sa_net` `people.rs`; the list is the world's, lent through [`NetHost::people`]);
//! - it reads the first message, `Hello`, and **refuses a different build** with `Bye("a different build: …")`
//!   (two different builds would decode each other's bytes wrongly), or a full game;
//! - it **overwrites the player id** in every `Input` with the connection's own, so a guest can only ever move its
//!   own player; a guest's input history (`Inputs`, step C) becomes one `Input` per tick (`inputs.rs`);
//! - it turns messages into bytes and back (`sa_net::codec`) and hands the session plain [`HostEvent`]s.
//!
//! It never decides what to send: the session asks the server's outbox for each guest's messages (inside the byte
//! budget, telling it the bytes the link can still take, [`NetHost::room`]) and passes them to [`NetHost::send`],
//! then [`NetHost::flush`].
//!
//! **Transports.** renet itself only turns messages into packets. Packets move by memory (`memory.rs`: the
//! harness's two clients in one process, exactly repeatable) or over UDP on 127.0.0.1 (`udp.rs`, renet_netcode,
//! [`NetHost::udp`]), behind the same functions.

use crate::config::{FAST, WORLD, channel_id, connection_config};
use crate::inputs::InputMerge;
use crate::udp::{self, HostUdp};
use renet::{ClientId, RenetServer, ServerEvent};
use sa_net::{
    Channel, ClientMsg, PROTOCOL_VERSION, People, PersonKey, PlayerId, Room, ServerMsg, codec,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

/// What a guest is told when the host closes its window (shown on the guest's screen).
pub const HOST_LEFT: &str = "the host has left";

/// Something that happened on the host's side of the link.
#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    /// A guest said `Hello` with the same build: give it this player (the session adds it to the server).
    Joined(PlayerId),
    /// A guest left: closed its window, timed out, or was disconnected.
    Left(PlayerId),
    /// A message from a guest (an `Input`'s player id is already the guest's own).
    Message(PlayerId, ClientMsg),
}

/// renet's own numbers for one guest (F3 and F5): round-trip time, packet loss and bytes per second (renet's
/// packets with its headers, averaged over a few seconds), next to our own payload count.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LinkStats {
    /// Round-trip time, seconds.
    pub rtt_s: f64,
    /// Share of packets lost, 0–1.
    pub loss: f64,
    /// renet's count of bytes sent and received per second.
    pub renet_sent_per_s: f64,
    pub renet_received_per_s: f64,
    /// Our payload bytes sent so far.
    pub payload_total: u64,
}

/// The host's end of the link (see the file header).
pub struct NetHost {
    pub(crate) server: RenetServer,
    /// This build's name (the build stamp); a guest must say the same in its `Hello`.
    build: String,
    /// renet connection → player id, once its `Hello` was accepted.
    players: BTreeMap<ClientId, PlayerId>,
    /// Connections that haven't said `Hello` yet.
    pending: BTreeSet<ClientId>,
    /// Refused connections: their `Bye` goes out first, then they're disconnected on a later update.
    closing: BTreeMap<ClientId, u32>,
    events: VecDeque<HostEvent>,
    /// Most players, the host included.
    max_players: u32,
    /// The next renet id for an in-memory guest.
    pub(crate) next_memory_id: ClientId,
    /// Payload bytes sent to each player (our count, for comparing with renet's).
    sent: BTreeMap<PlayerId, u64>,
    /// Each guest's newest input tick applied (`inputs.rs`).
    inputs: InputMerge,
    /// The input each guest's messages in this update came to (handed to the session at the end of the update).
    fresh_inputs: BTreeMap<PlayerId, sa_net::PlayerInput>,
    /// The UDP socket (None = in memory).
    udp: Option<HostUdp>,
    /// HS-0: whose player number is whose. The list belongs to the world: whoever holds both swaps the world's in before
    /// [`NetHost::update`] and back after it, so there is only ever one.
    pub people: People,
    /// The key each accepted connection said, for giving everyone their number in another world
    /// ([`NetHost::renumber`]).
    keys: BTreeMap<ClientId, PersonKey>,
}

impl NetHost {
    /// A host for this build, whose guests get `budget_bytes_per_s` (renet's own allowance is set from it once,
    /// here) and at most `max_players` players including the host. In memory: guests join with
    /// [`NetHost::add_memory_guest`].
    pub fn new(build: impl Into<String>, budget_bytes_per_s: u32, max_players: u32) -> NetHost {
        NetHost {
            server: RenetServer::new(connection_config(budget_bytes_per_s)),
            build: build.into(),
            players: BTreeMap::new(),
            pending: BTreeSet::new(),
            closing: BTreeMap::new(),
            events: VecDeque::new(),
            max_players,
            next_memory_id: 1001,
            sent: BTreeMap::new(),
            inputs: InputMerge::default(),
            fresh_inputs: BTreeMap::new(),
            udp: None,
            people: People::default(),
            keys: BTreeMap::new(),
        }
    }

    /// A host on UDP, on 127.0.0.1 `port` (or the next free one, `tries` ports in all; 0 = any free port). Guests
    /// join it with [`crate::NetJoin::udp`] at [`NetHost::addr`].
    pub fn udp(
        build: impl Into<String>,
        budget_bytes_per_s: u32,
        max_players: u32,
        port: u16,
        tries: u16,
    ) -> Result<NetHost, String> {
        let socket = udp::bind_host(port, tries)?;
        let addr = socket
            .local_addr()
            .map_err(|e| format!("couldn't read the host's address: {e}"))?;
        NetHost::udp_on(build, budget_bytes_per_s, max_players, socket, addr)
    }

    /// A host on an already-bound UDP socket, telling guests to join `public` (normally the socket's own address;
    /// the byte-count test puts a counting relay in between).
    pub fn udp_on(
        build: impl Into<String>,
        budget_bytes_per_s: u32,
        max_players: u32,
        socket: UdpSocket,
        public: SocketAddr,
    ) -> Result<NetHost, String> {
        let mut host = NetHost::new(build, budget_bytes_per_s, max_players);
        host.udp = Some(HostUdp::new(socket, public)?);
        Ok(host)
    }

    /// The address guests join (None in memory).
    pub fn addr(&self) -> Option<SocketAddr> {
        self.udp.as_ref().map(|u| u.addr)
    }

    /// What went wrong with the host's socket, if anything.
    pub fn link_problem(&self) -> Option<&str> {
        self.udp.as_ref().and_then(|u| u.problem.as_deref())
    }

    /// Change the most players allowed (F5; joins already made stay).
    pub fn set_max_players(&mut self, n: u32) {
        self.max_players = n;
    }

    /// One tick: renet's clock (the real clock on UDP, `udp.rs`), packets in, connections coming and going, and every
    /// message the guests sent (decoded, ids overwritten). Read what happened with [`NetHost::poll`].
    pub fn update(&mut self, dt: Duration) {
        let dt = self.udp.as_mut().map_or(dt, |u| u.clock.tick());
        self.server.update(dt);
        if let Some(u) = self.udp.as_mut()
            && let Err(e) = u.transport.update(dt, &mut self.server)
        {
            u.problem = Some(format!("the host's socket: {e}"));
        }
        self.close_refused();
        if self.udp.is_none() {
            // WHY sorted: renet keeps connections in a HashMap, whose order changes from run to run; two guests'
            // Hellos must always be handled in the same order, or they'd swap player ids between runs. (On UDP the
            // transport tidies these up itself, telling netcode too, so the guest hears about it at once.)
            let mut gone = self.server.disconnections_id();
            gone.sort_unstable();
            for id in gone {
                self.server.remove_connection(id); // in memory nothing else tidies these up
            }
        }
        while let Some(e) = self.server.get_event() {
            match e {
                ServerEvent::ClientConnected { client_id } => {
                    self.pending.insert(client_id);
                }
                ServerEvent::ClientDisconnected { client_id, .. } => self.forget(client_id),
            }
        }
        let mut ids = self.server.clients_id();
        ids.sort_unstable();
        for id in ids {
            for ch in [WORLD, FAST] {
                while let Some(bytes) = self.server.receive_message(id, ch) {
                    match codec::decode_client(&bytes) {
                        Ok(m) => self.handle_guest_msg(id, m),
                        Err(_) => self.refuse(id, "a message this build can't read".into()),
                    }
                }
            }
        }
        // Each guest's input history, one input per guest per tick (a guest that left meanwhile is skipped).
        for (player, input) in std::mem::take(&mut self.fresh_inputs) {
            if self.players.values().any(|&p| p == player) {
                self.events
                    .push_back(HostEvent::Message(player, ClientMsg::Input(player, input)));
            }
        }
    }

    /// Send everything queued this tick (UDP: the packets go out now; in memory [`crate::exchange`] carries them).
    pub fn flush(&mut self) {
        if let Some(u) = self.udp.as_mut() {
            u.transport.send_packets(&mut self.server);
        }
    }

    /// The host is closing (its window shut, or F5 "Stop hosting"): every guest is told [`HOST_LEFT`] and
    /// disconnected now.
    pub fn shutdown(&mut self) {
        let bye = codec::encode_server(&ServerMsg::Bye(HOST_LEFT.into()));
        for &id in self.players.keys() {
            self.server.send_message(id, WORLD, bye.clone());
        }
        self.flush();
        match self.udp.as_mut() {
            Some(u) => u.transport.disconnect_all(&mut self.server),
            None => self.server.disconnect_all(),
        }
        self.players.clear();
        self.pending.clear();
    }

    /// The next thing that happened, oldest first.
    pub fn poll(&mut self) -> Option<HostEvent> {
        self.events.pop_front()
    }

    /// Every guest's player id, smallest first.
    pub fn players(&self) -> Vec<PlayerId> {
        let mut v: Vec<PlayerId> = self.players.values().copied().collect();
        v.sort_unstable();
        v
    }

    /// How many bytes `player`'s link can still take on each lane (HS-0). Read once a tick and handed to the outbox, so
    /// nothing goes over: a reliable channel over its limit disconnects the guest. A player who isn't here: none.
    pub fn room(&self, player: PlayerId) -> Room {
        self.client_of(player).map_or(Room::default(), |id| Room {
            world: self.server.channel_available_memory(id, WORLD),
            fast: self.server.channel_available_memory(id, FAST),
        })
    }

    /// Can `player`'s link take a message of `bytes` on `channel` now?
    pub fn can_send(&self, player: PlayerId, channel: Channel, bytes: usize) -> bool {
        self.client_of(player)
            .is_some_and(|id| self.server.can_send_message(id, channel_id(channel), bytes))
    }

    /// Send `msg` to `player`, on its lane (see `sa_net::channel_of`).
    pub fn send(&mut self, player: PlayerId, msg: &ServerMsg) {
        if let Some(id) = self.client_of(player) {
            let bytes = codec::encode_server(msg);
            *self.sent.entry(player).or_default() += bytes.len() as u64;
            let ch = channel_id(sa_net::channel_of(msg));
            self.server.send_message(id, ch, bytes);
        }
    }

    /// Payload bytes sent to `player` so far (our own count).
    pub fn bytes_sent(&self, player: PlayerId) -> u64 {
        self.sent.get(&player).copied().unwrap_or(0)
    }

    /// renet's own numbers for `player`: round-trip time (s), packet loss (0–1), bytes per second (averaged over a
    /// few seconds, headers included).
    pub fn renet_stats(&self, player: PlayerId) -> Option<(f64, f64, f64)> {
        let id = self.client_of(player)?;
        Some((
            self.server.rtt(id),
            self.server.packet_loss(id),
            self.server.bytes_sent_per_sec(id),
        ))
    }

    /// renet's numbers for `player` next to our payload count (F3, F5, the byte-count test).
    pub fn link_stats(&self, player: PlayerId) -> Option<LinkStats> {
        let id = self.client_of(player)?;
        Some(LinkStats {
            rtt_s: self.server.rtt(id),
            loss: self.server.packet_loss(id),
            renet_sent_per_s: self.server.bytes_sent_per_sec(id),
            renet_received_per_s: self.server.bytes_received_per_sec(id),
            payload_total: self.bytes_sent(player),
        })
    }

    /// Say goodbye to `player` (`Bye(reason)`), then disconnect it.
    pub fn kick(&mut self, player: PlayerId, reason: &str) {
        if let Some(id) = self.client_of(player) {
            self.refuse(id, reason.to_string());
        }
    }

    /// The renet connection of `player`.
    fn client_of(&self, player: PlayerId) -> Option<ClientId> {
        (self.players.iter())
            .find(|&(_, &p)| p == player)
            .map(|(&id, _)| id)
    }

    /// A message from connection `id`: `Hello` decides whether it joins; after that its messages go to the session.
    fn handle_guest_msg(&mut self, id: ClientId, m: ClientMsg) {
        if self.closing.contains_key(&id) {
            return;
        }
        let Some(&player) = self.players.get(&id) else {
            if let ClientMsg::Hello {
                build,
                protocol,
                person,
            } = m
            {
                self.hello(id, build, protocol, person);
            }
            return; // anything before Hello is ignored
        };
        match m {
            ClientMsg::Input(_, input) => {
                // WHY overwrite: the id in the message is whatever the guest wrote; the connection is who it is.
                self.events
                    .push_back(HostEvent::Message(player, ClientMsg::Input(player, input)));
            }
            ClientMsg::Inputs { tick, inputs } => {
                // Only the ticks not applied yet (`inputs.rs`); the id is the connection's. Folded with any other
                // message that arrived in this same update, so packets that bunch up never lose a click.
                if let Some(input) = self.inputs.merge(player, tick, &inputs) {
                    let joined = match self.fresh_inputs.get(&player) {
                        Some(older) => sa_net::PlayerInput {
                            jump: older.jump || input.jump,
                            dig: older.dig || input.dig,
                            place: older.place || input.place,
                            ..input
                        },
                        None => input,
                    };
                    self.fresh_inputs.insert(player, joined);
                }
            }
            ClientMsg::Hello { .. } => {}
            ClientMsg::Bye => {
                self.server.disconnect(id);
            }
            other => self.events.push_back(HostEvent::Message(player, other)),
        }
    }

    /// A guest's `Hello`: the same build and protocol and room for one more → it joins; otherwise `Bye(why)`.
    fn hello(&mut self, id: ClientId, build: String, protocol: u32, person: PersonKey) {
        if protocol != PROTOCOL_VERSION || build != self.build {
            let why = format!(
                "a different build: the host is {} (protocol {PROTOCOL_VERSION}), you are {build} (protocol {protocol})",
                self.build
            );
            self.refuse(id, why);
            return;
        }
        if self.players.len() as u32 + 1 >= self.max_players {
            self.refuse(
                id,
                format!("the game is full ({} players)", self.max_players),
            );
            return;
        }
        let used: BTreeSet<PlayerId> = self.players.values().copied().collect();
        // HS-0: their own number if they've been here before, else one nobody has ever had.
        let Some(player) = self.people.number_for(person, &used) else {
            self.refuse(id, "this world has no player numbers left".into());
            return;
        };
        self.pending.remove(&id);
        self.players.insert(id, player);
        self.keys.insert(id, person);
        self.inputs.forget(player); // a new guest counts its ticks from the start
        self.events.push_back(HostEvent::Joined(player));
    }

    /// Another world was loaded, and these guests stay: give each connection the number that is theirs in THAT world
    /// (its list must be in [`NetHost::people`]). In the order they have now, so runs repeat exactly.
    pub fn renumber(&mut self) {
        let mut was: Vec<(PlayerId, ClientId)> =
            self.players.iter().map(|(&c, &p)| (p, c)).collect();
        was.sort_unstable();
        self.players.clear();
        self.fresh_inputs.clear(); // typed in the old world
        let mut moved = Vec::new();
        let sent = std::mem::take(&mut self.sent);
        for (old, id) in was {
            let used: BTreeSet<PlayerId> = self.players.values().copied().collect();
            let key = self.keys.get(&id).copied().unwrap_or(0);
            match self.people.number_for(key, &used) {
                Some(new) => {
                    self.players.insert(id, new);
                    self.sent.insert(new, sent.get(&old).copied().unwrap_or(0));
                    moved.push((old, new));
                }
                None => self.refuse(id, "this world has no player numbers left".into()),
            }
        }
        self.inputs.renumber(&moved);
    }

    /// Send `Bye(reason)` now and disconnect on a later update (so the goodbye goes out first). A player who had
    /// joined is reported as left at once.
    fn refuse(&mut self, id: ClientId, reason: String) {
        let bye = codec::encode_server(&ServerMsg::Bye(reason));
        self.server.send_message(id, WORLD, bye);
        self.closing.insert(id, 2);
        self.pending.remove(&id);
        if let Some(p) = self.players.remove(&id) {
            self.inputs.forget(p);
            self.events.push_back(HostEvent::Left(p));
        }
    }

    /// Count down the refused connections; disconnect the ones whose goodbye has had time to go.
    fn close_refused(&mut self) {
        let mut done = Vec::new();
        for (id, n) in self.closing.iter_mut() {
            *n = n.saturating_sub(1);
            if *n == 0 {
                done.push(*id);
            }
        }
        for id in done {
            self.closing.remove(&id);
            self.server.disconnect(id);
        }
    }

    /// Connection `id` is gone: if it was a player, say so.
    fn forget(&mut self, id: ClientId) {
        self.pending.remove(&id);
        self.closing.remove(&id);
        self.keys.remove(&id);
        if let Some(p) = self.players.remove(&id) {
            self.inputs.forget(p);
            self.events.push_back(HostEvent::Left(p));
        }
    }
}
