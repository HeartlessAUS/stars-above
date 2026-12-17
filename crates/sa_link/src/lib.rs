//! # sa_link: the network link between the host's server and its guests (M7, G-0017)
//!
//! **The only crate that knows renet** (renet 2.0.1, MIT OR Apache-2.0). Everything else talks in `sa_net`'s
//! messages; this crate carries them as bytes. The server never sees a socket: the host's session asks the server
//! for each guest's messages (the outbox, inside the byte budget) and hands them to [`NetHost`]; a guest's session
//! reads them from [`NetJoin`].
//!
//! ```text
//!   host session ── Server (outbox per player) ── NetHost ══ renet ══ NetJoin ── guest session
//!                                                     (in memory for tests; UDP on 127.0.0.1 for a second window)
//! ```
//!
//! Files:
//! - `config.rs`: the two channels (fast and unreliable; world, reliable and in order) and their sizes.
//! - `host.rs`: [`NetHost`]: connections → player ids, `Hello` and refusing other builds, input ids overwritten.
//! - `join.rs`: [`NetJoin`]: the guest's end; says `Hello`, sends input, receives and counts bytes.
//! - `memory.rs`: the in-memory pair the test harness uses ([`exchange`]): no sockets, the same bytes every run.
//! - `udp.rs` (step C): renet_netcode's UDP transport on 127.0.0.1 behind the same functions ([`NetHost::udp`],
//!   [`NetJoin::udp`]): port 7777 or the next free one, unsecure mode, a random netcode id per guest, the real clock.
//! - `inputs.rs` (step C): a guest's last few inputs in every message, each tick applied once ([`InputMerge`]).
//!
//! Tests below: the memory pair (joining, refusing, leaving, a 6 MB catch-up) and the **UDP smoke test** (a real
//! socket on 127.0.0.1, any free port). `tests/udp_bytes.rs` counts every byte on the wire through a relay.

pub mod config;
mod host;
mod inputs;
mod join;
mod memory;
pub mod udp;

pub use host::{HOST_LEFT, HostEvent, LinkStats, NetHost};
pub use inputs::InputMerge;
pub use join::NetJoin;
pub use memory::{exchange, leave};

/// One 60 Hz tick, as renet's clock sees it.
pub const TICK: std::time::Duration = std::time::Duration::from_nanos(16_666_667);

#[cfg(test)]
mod tests {
    use super::*;
    use sa_net::{Channel, ClientMsg, PlayerInput, ServerMsg};

    /// One tick of the harness's order for every guest: guest update, packets, host update.
    fn tick(host: &mut NetHost, guests: &mut [&mut NetJoin]) -> Vec<HostEvent> {
        for g in guests.iter_mut() {
            g.update(TICK);
            exchange(host, g);
        }
        host.update(TICK);
        let mut events = Vec::new();
        while let Some(e) = host.poll() {
            events.push(e);
        }
        events
    }

    #[test]
    fn two_memory_guests_join_as_players_1_and_2() {
        let mut host = NetHost::new("abc123", 90_000, 4);
        let mut a = host.add_memory_guest("abc123");
        let mut b = host.add_memory_guest("abc123");
        let events = tick(&mut host, &mut [&mut a, &mut b]);
        assert_eq!(events, vec![HostEvent::Joined(1), HostEvent::Joined(2)]);
        assert_eq!(host.players(), vec![1, 2]);
        // And the host's messages reach them.
        host.send(2, &ServerMsg::PlayerJoined { id: 1 });
        exchange(&mut host, &mut b);
        assert_eq!(b.receive(), vec![ServerMsg::PlayerJoined { id: 1 }]);
        assert!(a.receive().is_empty());
    }

    #[test]
    fn a_different_build_is_refused_with_its_reason() {
        let mut host = NetHost::new("abc123", 90_000, 4);
        let mut g = host.add_memory_guest("def456");
        let events = tick(&mut host, &mut [&mut g]);
        assert!(events.is_empty(), "never joins: {events:?}");
        exchange(&mut host, &mut g);
        let got = g.receive();
        assert!(
            matches!(&got[..], [ServerMsg::Bye(why)] if why.contains("abc123") && why.contains("def456")),
            "{got:?}"
        );
        for _ in 0..3 {
            tick(&mut host, &mut [&mut g]);
        }
        assert!(g.is_disconnected(), "and is disconnected after its goodbye");
        assert!(g.bye_reason().unwrap().contains("different build"));
    }

    #[test]
    fn a_guests_input_can_never_move_player_0() {
        let mut host = NetHost::new("b", 90_000, 4);
        let mut g = host.add_memory_guest("b");
        tick(&mut host, &mut [&mut g]);
        let sneaky = PlayerInput {
            move_x: 1,
            ..PlayerInput::default()
        };
        g.send(&ClientMsg::Input(0, sneaky)); // pretends to be the host
        let events = tick(&mut host, &mut [&mut g]);
        assert_eq!(
            events,
            vec![HostEvent::Message(1, ClientMsg::Input(1, sneaky))],
            "rewritten to the guest's own player"
        );
    }

    #[test]
    fn a_full_game_refuses_the_next_guest() {
        let mut host = NetHost::new("b", 90_000, 2); // the host + 1 guest
        let mut a = host.add_memory_guest("b");
        let mut b = host.add_memory_guest("b");
        let events = tick(&mut host, &mut [&mut a, &mut b]);
        assert_eq!(events, vec![HostEvent::Joined(1)]);
        exchange(&mut host, &mut b);
        assert!(
            b.receive()
                .iter()
                .any(|m| matches!(m, ServerMsg::Bye(w) if w.contains("full")))
        );
    }

    #[test]
    fn leaving_is_seen_by_the_host() {
        let mut host = NetHost::new("b", 90_000, 4);
        let mut g = host.add_memory_guest("b");
        tick(&mut host, &mut [&mut g]);
        leave(&mut host, &mut g);
        host.update(TICK);
        assert_eq!(host.poll(), Some(HostEvent::Left(1)));
        assert!(host.players().is_empty() && g.is_disconnected());
    }

    /// The planning probe saw renet disconnect a client when 5.6 MB were queued at once on a reliable channel. A
    /// sender that asks `can_send` first (as the outbox does) moves 6 MB without ever tripping it.
    #[test]
    fn a_six_megabyte_catch_up_never_trips_renets_memory_limit() {
        let mut host = NetHost::new("b", 1_000_000, 4);
        let mut g = host.add_memory_guest("b");
        tick(&mut host, &mut [&mut g]);
        let chunk = ServerMsg::ChunkRle {
            cx: 0,
            cy: 0,
            data: vec![0; 4097], // the biggest a packed chunk can be
        };
        let (mut queued, mut got) = (0usize, 0usize);
        for _ in 0..2000 {
            // Try to dump far more than renet can hold, every tick; only what it has room for goes.
            for _ in 0..200 {
                if queued >= 1500 || !host.can_send(1, Channel::World, 4110) {
                    break;
                }
                host.send(1, &chunk);
                queued += 1;
            }
            tick(&mut host, &mut [&mut g]);
            exchange(&mut host, &mut g);
            got += g.receive().len();
            assert!(g.is_connected(), "disconnected after {got} of {queued}");
            if got == 1500 {
                break;
            }
        }
        assert_eq!(got, 1500, "all {} MB arrived", 1500 * 4110 / 1_000_000);
        assert!(host.bytes_sent(1) > 6_000_000);
    }

    /// The same run twice sends exactly the same bytes (the harness relies on it).
    #[test]
    fn in_memory_runs_repeat_exactly() {
        let run = || {
            let mut host = NetHost::new("b", 90_000, 4);
            let mut g = host.add_memory_guest("b");
            let mut log = Vec::new();
            for t in 0..120u64 {
                tick(&mut host, &mut [&mut g]);
                host.send(1, &ServerMsg::PieceRemoved { id: t as u32 });
                host.send(
                    1,
                    &ServerMsg::Players {
                        tick: t,
                        players: vec![],
                    },
                );
                exchange(&mut host, &mut g);
                log.push(g.receive());
            }
            (log, host.bytes_sent(1))
        };
        assert_eq!(run(), run());
    }

    // ---- Real UDP on 127.0.0.1 (step C) ----

    /// One real-time tick over UDP: the guest's clock and packets, the host's, and whatever happened on the host.
    fn udp_tick(host: &mut NetHost, g: &mut NetJoin, events: &mut Vec<HostEvent>) {
        g.update(TICK);
        g.flush();
        host.update(TICK);
        while let Some(e) = host.poll() {
            events.push(e);
        }
        host.flush();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }

    /// Tick until `done` (at most 5 s of real time); panics with `what` if it never is.
    fn udp_until(
        host: &mut NetHost,
        g: &mut NetJoin,
        events: &mut Vec<HostEvent>,
        what: &str,
        mut done: impl FnMut(&mut NetJoin, &[HostEvent]) -> bool,
    ) -> u32 {
        let started = std::time::Instant::now();
        let mut ticks = 0;
        while !done(g, events) {
            assert!(
                started.elapsed().as_secs() < 5,
                "{what}: not within 5 s ({events:?}, guest: {:?})",
                g.link_problem()
            );
            udp_tick(host, g, events);
            ticks += 1;
        }
        ticks
    }

    /// The plan's UDP smoke test: a host on 127.0.0.1 (any free port), a guest joins, 60 messages of 4 KB arrive in
    /// order, the guest's input history reaches the host as its own player's input, and leaving is seen at once.
    #[test]
    fn udp_smoke_test_on_any_free_port() {
        let mut host = NetHost::udp("b", 1_000_000, 4, 0, 1).unwrap();
        let addr = host.addr().unwrap();
        assert!(
            addr.ip().is_loopback() && addr.port() != 0,
            "this PC only: {addr}"
        );
        let mut g = NetJoin::udp("b", addr, 1_000_000).unwrap();
        assert_eq!(g.server_addr(), Some(addr));
        let mut events = Vec::new();
        let joined = udp_until(&mut host, &mut g, &mut events, "joined", |_, ev| {
            ev.contains(&HostEvent::Joined(1))
        });
        println!("UDP smoke test: joined in {joined} ticks");
        for i in 0..60 {
            let chunk = ServerMsg::ChunkRle {
                cx: i,
                cy: 0,
                data: vec![(i % 7) as u8; 4000],
            };
            host.send(1, &chunk);
        }
        let mut got = Vec::new();
        udp_until(&mut host, &mut g, &mut events, "60 chunks", |g, _| {
            got.extend(g.receive());
            got.len() >= 60
        });
        let order: Vec<i64> = (got.iter())
            .filter_map(|m| match m {
                ServerMsg::ChunkRle { cx, .. } => Some(*cx),
                _ => None,
            })
            .collect();
        assert_eq!(
            order,
            (0..60).collect::<Vec<i64>>(),
            "all of them, in order"
        );
        let dig = PlayerInput {
            dig: true,
            ..PlayerInput::default()
        };
        g.send(&ClientMsg::Inputs {
            tick: 5,
            inputs: vec![PlayerInput::default(), dig, PlayerInput::default()],
        });
        udp_until(&mut host, &mut g, &mut events, "the input", |_, ev| {
            ev.iter()
                .any(|e| matches!(e, HostEvent::Message(1, ClientMsg::Input(1, i)) if i.dig))
        });
        let (rtt, loss) = g.rtt_and_loss();
        println!(
            "UDP smoke test: rtt {:.1} ms, loss {:.1}%",
            rtt * 1000.0,
            loss * 100.0
        );
        assert!(rtt < 0.5, "a round trip on one PC: {rtt} s");
        g.leave();
        udp_until(&mut host, &mut g, &mut events, "left", |_, ev| {
            ev.contains(&HostEvent::Left(1))
        });
        assert!(host.players().is_empty());
    }

    /// Over UDP too, a different build is told why and the connection ends; and a host that closes tells its guest
    /// "the host has left".
    #[test]
    fn udp_refuses_another_build_and_says_when_the_host_leaves() {
        let mut host = NetHost::udp("b", 1_000_000, 4, 0, 1).unwrap();
        let addr = host.addr().unwrap();
        let mut other = NetJoin::udp("x", addr, 1_000_000).unwrap();
        let mut events = Vec::new();
        let mut bye = None;
        udp_until(&mut host, &mut other, &mut events, "refused", |g, _| {
            for m in g.receive() {
                if let ServerMsg::Bye(why) = m {
                    bye = Some(why);
                }
            }
            bye.is_some()
        });
        assert!(bye.unwrap().contains("different build"));
        assert!(events.is_empty(), "never joined: {events:?}");
        let mut g = NetJoin::udp("b", addr, 1_000_000).unwrap();
        udp_until(&mut host, &mut g, &mut events, "joined", |_, ev| {
            ev.contains(&HostEvent::Joined(1))
        });
        host.shutdown();
        let mut told = false;
        udp_until(&mut host, &mut g, &mut events, "host left", |g, _| {
            told |= g.receive().contains(&ServerMsg::Bye(HOST_LEFT.into()));
            told && g.link_problem().is_some()
        });
        assert_eq!(g.link_problem(), Some("the host closed the connection"));
    }
}
