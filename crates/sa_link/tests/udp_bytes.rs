//! # Every byte on the wire: our count, renet's, and what UDP really carries (M7 step C, G-0017 report)
//!
//! **What it's for.** The byte budget counts our message bytes (the payload). On the wire each message also gets
//! renet's headers, netcode's (a packet type, a sequence number and a 16-byte seal) and UDP/IP's 28 bytes per packet.
//! The plan guessed about 5% on top ("100 KB less 5%"). This test measures it: a small **relay** sits between the
//! guest and the host on 127.0.0.1 and counts every UDP packet and byte that passes, while the host streams about
//! what a guest gets during a sandfall (chunks of ~450 B, three a tick, plus everyone's positions).
//!
//! Run it with `cargo test -p sa_link --test udp_bytes -- --nocapture` to see the numbers.

use sa_link::{HostEvent, NetHost, NetJoin, TICK};
use sa_net::{PlayerState, ServerMsg};
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// IPv4 (20 B) and UDP (8 B) headers on every packet, which a socket never sees.
const IP_UDP_HEADER: u64 = 28;

/// What the relay counted, each way.
#[derive(Clone, Copy, Debug, Default)]
struct Counts {
    to_guest_bytes: u64,
    to_guest_packets: u64,
    to_host_bytes: u64,
    to_host_packets: u64,
}

/// A UDP relay on 127.0.0.1: packets from the host go to the guest, everything else to the host, all counted.
struct Relay {
    addr: SocketAddr,
    counts: Arc<Mutex<Counts>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Relay {
    fn start(host: SocketAddr) -> Relay {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(5)))
            .unwrap();
        let addr = socket.local_addr().unwrap();
        let counts = Arc::new(Mutex::new(Counts::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (c, s) = (counts.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            let mut guest: Option<SocketAddr> = None;
            while !s.load(Ordering::Relaxed) {
                let Ok((n, from)) = socket.recv_from(&mut buf) else {
                    continue;
                };
                let mut counts = c.lock().unwrap();
                if from == host {
                    if let Some(g) = guest {
                        counts.to_guest_bytes += n as u64;
                        counts.to_guest_packets += 1;
                        let _ = socket.send_to(&buf[..n], g);
                    }
                } else {
                    guest = Some(from);
                    counts.to_host_bytes += n as u64;
                    counts.to_host_packets += 1;
                    let _ = socket.send_to(&buf[..n], host);
                }
            }
        });
        Relay {
            addr,
            counts,
            stop,
            thread: Some(thread),
        }
    }

    fn counts(&self) -> Counts {
        *self.counts.lock().unwrap()
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// One tick for both ends, at about 60 a second of real time.
fn tick(host: &mut NetHost, g: &mut NetJoin, events: &mut Vec<HostEvent>) {
    g.update(TICK);
    g.flush();
    host.update(TICK);
    while let Some(e) = host.poll() {
        events.push(e);
    }
    host.flush();
}

#[test]
fn our_bytes_against_renets_and_the_wire() {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let host_addr = socket.local_addr().unwrap();
    let relay = Relay::start(host_addr);
    let mut host = NetHost::udp_on("b", 1_000_000, 4, socket, relay.addr).unwrap();
    let mut g = NetJoin::udp("b", relay.addr, 1_000_000).unwrap();
    let mut events = Vec::new();
    let started = Instant::now();
    while !events.contains(&HostEvent::Joined(1)) {
        assert!(started.elapsed().as_secs() < 5, "joined: {events:?}");
        tick(&mut host, &mut g, &mut events);
        std::thread::sleep(Duration::from_millis(2));
    }
    // Let the joining packets pass, then count only the stream.
    for _ in 0..10 {
        tick(&mut host, &mut g, &mut events);
        g.receive();
        std::thread::sleep(Duration::from_millis(16));
    }
    let before = relay.counts();
    let ours_before = host.bytes_sent(1);
    let players = vec![PlayerState::default(); 2];
    let ticks = 180u64; // 3 s
    let stream_started = Instant::now();
    for t in 0..ticks {
        for k in 0..3 {
            let chunk = ServerMsg::ChunkRle {
                cx: (t * 3 + k) as i64 % 128,
                cy: 10,
                data: (0..450u32).map(|i| (i * 7 + t as u32) as u8).collect(),
            };
            host.send(1, &chunk);
        }
        host.send(
            1,
            &ServerMsg::Players {
                tick: t,
                players: players.clone(),
            },
        );
        tick(&mut host, &mut g, &mut events);
        g.receive();
        std::thread::sleep(Duration::from_millis(15));
    }
    // A moment for the last packets and acknowledgements.
    for _ in 0..20 {
        tick(&mut host, &mut g, &mut events);
        g.receive();
        std::thread::sleep(Duration::from_millis(5));
    }
    let seconds = stream_started.elapsed().as_secs_f64();
    let after = relay.counts();
    let ours = host.bytes_sent(1) - ours_before;
    let udp_payload = after.to_guest_bytes - before.to_guest_bytes;
    let packets = after.to_guest_packets - before.to_guest_packets;
    let wire = udp_payload + packets * IP_UDP_HEADER;
    let renet = host.link_stats(1).unwrap();
    let pct = |x: u64| (x as f64 / ours as f64 - 1.0) * 100.0;
    println!(
        "UDP bytes to the guest over {seconds:.1} s: ours {ours} B ({:.1} KB/s); UDP payloads {udp_payload} B in {packets} \
         packets (+{:.1}%); on the wire with IP/UDP headers {wire} B (+{:.1}%); renet's own average {:.1} KB/s; \
         back to the host {} B in {} packets; rtt {:.2} ms, loss {:.1}%",
        ours as f64 / seconds / 1000.0,
        pct(udp_payload),
        pct(wire),
        renet.renet_sent_per_s / 1000.0,
        after.to_host_bytes - before.to_host_bytes,
        after.to_host_packets - before.to_host_packets,
        renet.rtt_s * 1000.0,
        renet.loss * 100.0
    );
    assert!(ours > 200_000, "the stream was sent: {ours} B");
    assert!(udp_payload > ours, "headers cost something");
    // Measured 2026-12-16: +8% in UDP payloads, +16% on the wire with IP/UDP headers (the plan guessed 5%): a tick's
    // few small messages travel in 4 packets, each paying ~56 B. Reported, not fixed (G-0017 "Report, don't fix");
    // this bound only catches something going badly wrong.
    assert!(
        pct(wire) < 30.0,
        "headers stay a small share: +{:.1}%",
        pct(wire)
    );
}
