//! # Messages as bytes: postcard (M7)
//!
//! **What it's for.** Over the network every [`ServerMsg`] and [`ClientMsg`] travels as bytes. This file turns them
//! into bytes and back with [postcard](https://crates.io/crates/postcard) 1.2 (MIT/Apache-2.0): small integers
//! take one byte, numbers are written low byte first, and nothing describes itself, so a message is about as small
//! as the data in it. Both ends must run the same build (`Hello` checks [`crate::PROTOCOL_VERSION`] and the build).
//!
//! It also measures: [`encoded_len`] is exactly how many bytes a message takes, without making them. The outbox
//! (`sa_server/src/clients.rs`) counts every message with it, the local player's too, so "bytes per second" in F3
//! is the same number a guest would cost.
//!
//! Two serde helpers live here for byte fields:
//! - [`bytes`]: write a `Vec<u8>` as one block (postcard would otherwise write it element by element: same size,
//!   but slower);
//! - [`rle_bytes`]: write a `Vec<u8>` run-length packed ([`crate::rle`]) and unpack it when read. A piece's pixels
//!   (`ServerMsg::PieceAdded`) use it: in memory they stay plain bytes, on the wire they're packed (V-0010 M5).

use crate::{ClientMsg, ServerMsg};
use serde::Serialize;

/// Why bytes couldn't be read as a message (a broken packet or a different build).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodecError(pub String);

impl std::fmt::Display for CodecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "couldn't read a message: {}", self.0)
    }
}

/// A server message as bytes.
pub fn encode_server(m: &ServerMsg) -> Vec<u8> {
    // WHY expect: postcard only fails on types it can't write (maps with odd keys, unknown lengths); our messages
    // have none, and the round-trip test covers every variant.
    postcard::to_stdvec(m).expect("every ServerMsg can be written")
}

/// Bytes back into a server message.
pub fn decode_server(bytes: &[u8]) -> Result<ServerMsg, CodecError> {
    postcard::from_bytes(bytes).map_err(|e| CodecError(e.to_string()))
}

/// A client message as bytes.
pub fn encode_client(m: &ClientMsg) -> Vec<u8> {
    postcard::to_stdvec(m).expect("every ClientMsg can be written")
}

/// Bytes back into a client message.
pub fn decode_client(bytes: &[u8]) -> Result<ClientMsg, CodecError> {
    postcard::from_bytes(bytes).map_err(|e| CodecError(e.to_string()))
}

/// Exactly how many bytes `m` takes as postcard, without making them (piece pixels are packed first, as they
/// would be on the wire).
pub fn encoded_len<T: Serialize + ?Sized>(m: &T) -> usize {
    // The "Size" flavour counts the bytes as they would be written, without keeping them.
    postcard::serialize_with_flavor::<T, postcard::ser_flavors::Size, usize>(
        m,
        postcard::ser_flavors::Size::default(),
    )
    .unwrap_or(0)
}

/// Any value as postcard bytes (M7 step C: the host's `Tuning` inside `ServerMsg::Tuning`, whose type this crate
/// can't name). Empty if the value can't be written (only odd types fail; see [`encode_server`]).
pub fn to_bytes<T: Serialize + ?Sized>(v: &T) -> Vec<u8> {
    postcard::to_stdvec(v).unwrap_or_default()
}

/// Bytes made by [`to_bytes`] back into a value.
pub fn from_bytes<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, CodecError> {
    postcard::from_bytes(bytes).map_err(|e| CodecError(e.to_string()))
}

/// Serde helper: a `Vec<u8>` written as one block of bytes (see the file header).
pub mod bytes {
    use serde::{Deserializer, Serializer};

    /// Write the bytes as one block.
    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(v)
    }

    /// Read a block of bytes (or a list of numbers, for text formats).
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        d.deserialize_byte_buf(super::BytesVisitor)
    }
}

/// Serde helper: a `Vec<u8>` written run-length packed (see the file header and [`crate::rle`]).
pub mod rle_bytes {
    use serde::de::Error;
    use serde::{Deserializer, Serializer};

    /// Pack, then write as one block.
    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(&crate::rle::encode(v))
    }

    /// Read a block and unpack it.
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let packed = d.deserialize_byte_buf(super::BytesVisitor)?;
        crate::rle::decode(&packed).map_err(D::Error::custom)
    }
}

/// Reads a block of bytes in whichever form the format offers.
struct BytesVisitor;

impl<'de> serde::de::Visitor<'de> for BytesVisitor {
    type Value = Vec<u8>;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "a block of bytes")
    }

    fn visit_bytes<E: serde::de::Error>(self, v: &[u8]) -> Result<Vec<u8>, E> {
        Ok(v.to_vec())
    }

    fn visit_byte_buf<E: serde::de::Error>(self, v: Vec<u8>) -> Result<Vec<u8>, E> {
        Ok(v)
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<u8>, A::Error> {
        let mut out = Vec::new();
        while let Some(b) = seq.next_element::<u8>()? {
            out.push(b);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    /// One of every message, with realistic contents.
    fn every_server_msg() -> Vec<ServerMsg> {
        let pose = PiecePose {
            id: 7,
            x: 4096.5,
            y: 900.25,
            angle: 0.3,
        };
        let player = PlayerState {
            id: 1,
            x: 4100.0,
            y: 880.0,
            vx: -3.5,
            vy: 0.0,
            on_ground: true,
            facing: -1,
            riding: Some(7),          // M5: in ship 7's seat…
            flame: Some((0.0, 20.0)), // …with its thruster firing
            can_board: None,
            aboard: None,
        };
        // Spike 1 M3 (B4): a second player walking aboard ship 7, feet 3.5 px right of its middle on its roof.
        let aboard = PlayerState {
            id: 2,
            aboard: Some((7, 3.5, -20.0)),
            ..PlayerState::default()
        };
        vec![
            ServerMsg::Chunk {
                cx: 3,
                cy: 2,
                cells: vec![1; 4096],
            },
            ServerMsg::Players {
                tick: 99,
                players: vec![player, PlayerState::default(), aboard],
            },
            ServerMsg::PieceAdded {
                id: 7,
                w: 16,
                h: 8,
                cells: (0..128).map(|i| if i % 16 < 8 { 4 } else { 0 }).collect(),
                origin: (4088, 896),
                pose,
            },
            ServerMsg::PiecePoses {
                tick: 99,
                poses: vec![pose, pose],
            },
            ServerMsg::PieceRemoved { id: 7 },
            ServerMsg::ChunkRle {
                cx: 127,
                cy: 31,
                data: rle::encode(&[0; 4096]),
            },
            ServerMsg::ChunkDelta {
                cx: -1,
                cy: 0,
                data: vec![1, 2, 3],
            },
            ServerMsg::Welcome(Box::new(Welcome {
                player: 1,
                tick: 600,
                scenario_name: "collapse-lab".into(),
                scenario: "(seed: 1)".into(),
                materials: "(materials: {})".into(),
                start_fingerprint: 0x1234_5678_9abc_def0,
                catch_up_chunks: 40,
                catch_up_pieces: 2,
            })),
            ServerMsg::PlayerJoined { id: 1 },
            ServerMsg::PlayerLeft { id: 1, tick: 900 },
            ServerMsg::Bye("the host has left".into()),
            ServerMsg::ParticleFrame {
                tick: 99,
                dots: vec![
                    ParticleDot {
                        x: 8191,
                        y: 2047,
                        cell: 6,
                    },
                    ParticleDot::default(),
                ],
            },
            ServerMsg::Tuning { data: vec![7; 300] },
            ServerMsg::Materials("(materials: {})".into()),
            ServerMsg::Seats(vec![(7, -12.5, 4.0), (u32::MAX, 0.0, -0.25)]),
            ServerMsg::Stats(HostStats {
                tick: 6000,
                sent_per_s: 42_100,
                peak_per_s: 88_000,
                budget_per_s: 90_000,
                waiting_chunks: 12,
                oldest_wait: 24,
                active_chunks: 9,
                sim_us: 350,
                moved_px: 1200,
                pieces: 3,
                pieces_awake: 1,
                players: 2,
            }),
            // Spike 1 M3 run 4 (D6): a ship's room map and room water news.
            ServerMsg::ShipRooms {
                ship: 7,
                w: 136,
                h: 80,
                runs: vec![(0, 1000), (1, 384), (2, 9496)],
            },
            ServerMsg::RoomWater {
                tick: 600,
                ships: vec![RoomWaterNews {
                    ship: 7,
                    down: (-88, 240),
                    counts: vec![0, 1344, 37],
                    covered: vec![(4100, 16), (4236, 16)], // fix run 17: a crate's rows in the hold
                }],
            },
            // Background walls (G-0039): a chunk's back wall.
            ServerMsg::ChunkBack {
                cx: 12,
                cy: 9,
                data: rle::encode(&[3; 4096]),
            },
            ServerMsg::ShipBack {
                ship: 3,
                holes: vec![(20, 41), (21, 41)],
            },
            // Background walls part B (G-0039): a guest's collected tally.
            ServerMsg::Collected(crate::Tally {
                rows: vec![crate::TallyRow {
                    material: 2,
                    blocks: 3,
                    px: 192,
                }],
            }),
            // Gravity everywhere S2: wave kicks with the gravity they stepped at (the Moon's, 0.16 g).
            ServerMsg::Waves {
                tick: 99,
                kicks: vec![crate::WaveKick {
                    x: 40,
                    y: 300,
                    width: 6,
                    strength: -512,
                }],
                g: crate::wave_g_to_wire(0.16),
            },
            // Room cargo slice 4 (plan G-0056): one body's grains as runs, and a body emptied of them.
            ServerMsg::RoomCargo {
                tick: 400,
                bodies: vec![
                    crate::RoomCargoNews {
                        body: 7,
                        w: 136,
                        h: 72,
                        runs: vec![(0, 6000), (0x83, 24), (0, 3768)],
                    },
                    crate::RoomCargoNews {
                        body: 9,
                        w: 40,
                        h: 24,
                        runs: Vec::new(),
                    },
                ],
            },
        ]
    }

    /// Run 4 (the run 4 spec's "golden wire hash"): the bytes of one of every server message, as a short number,
    /// pinned together with [`PROTOCOL_VERSION`]. A change to any message's bytes fails this until the number is
    /// re-measured AND the protocol version moves, so two builds that can't understand each other never both say 16.
    #[test]
    fn the_wire_matches_its_protocol_version() {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for m in every_server_msg() {
            for b in encode_server(&m) {
                h ^= b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        assert_eq!(
            (PROTOCOL_VERSION, h),
            // 42 (I-0161 run 2 S1, after M4 slice 1's 41): only `Tuning` grew, which the sample carries as opaque bytes.
            // 45 (I-0161 run 2 S2): the same.
            // 46 (ship tests S4): the same, and a client message.
            // 47 (I-0161 run 2 S3): only `Tuning` grew.
            // 48 (Spike 1 M4 slice 4b): the same.
            // 49 (Spike 1 M4 slice 2): the same.
            // 50 (Spike 1 M4 slice 4c): the same, and a client message.
            // 51 (Spike 1 M4 slice 2b): only `Tuning` grew.
            // 52 (HS-0): `PlayerLeft` gained `tick`; `Tuning` and a client message too.
            (52, WIRE_HASH_52),
            "the wire changed: move PROTOCOL_VERSION and re-measure (new hash {h:#018x})"
        );
    }

    /// The wire hash for protocol version 52 (HS-0: `ServerMsg::PlayerLeft` gained `tick`). Measured by this test.
    ///
    /// Older numbers (kept as history; each later one that only grew `Tuning` reused the one before): 39 to 50 were
    /// 0x72c5_e737_8b2f_c446 (room cargo slice 4, plan G-0056: `ServerMsg::RoomCargo` appended, with the sample
    /// above). 37 (room cargo
    /// slices 2 and 3: only `Tuning.cargo` grew), 35 (room cargo slice 1: `Tuning.cargo` and a client message), 34 (fix
    /// run 18: only `Tuning.zone` grew) and 31 (fix run 15 after fix run 17: only `Tuning.floating` and `Tuning.sim`
    /// grew; 29, built beside 30, was 28's number) were all 30's number, 0xe8ae_3986_dce5_56b2. 30 (fix run 17:
    /// `RoomWaterNews` gained `covered`, the room pixels loose bodies
    /// cover, and the `RoomWater` sample above carries two runs; `Tuning.floating` grew too; 29 is fix run 15's, built
    /// beside it). 28 (fix run 16: only `Tuning.floating` grew, which this sample carries as
    /// opaque bytes, so it's 22's number). 27 (plan G-0045 slice 4: only `Tuning.bodies` grew) was 22's number. 26 (bodies slice 3: only `Tuning.bodies` grew), 25 (gravity
    /// everywhere S1: only `Tuning.floating` grew), 24
    /// (bodies slice 1) and 23 (crumbs rumble, I-0162: only
    /// `Tuning.crumbs` grew) were 22's number too. 22 measured 0xd2f4_f64a_3d44_e741 (gravity everywhere S2:
    /// `ServerMsg::Waves` gained `g`, and a `Waves` sample is appended above; before S2 the sample had none). 21
    /// measured 0x3aa6_4469_d9ff_2ba5 (fix runs 10a and 10c: only `Tuning` grew, which this sample carries as opaque
    /// bytes, so it's 20's number). 20 measured 0x3aa6_4469_d9ff_2ba5 (background walls part B:
    /// `ServerMsg::Collected` appended to the sample above). 19 measured 0xb9c5_fc2d_8c8b_f984 (background walls:
    /// `ChunkBack` and `ShipBack` appended); 18 measured 0x82d4_6c84_36bd_16ba (run 5b: the same as 16's; 18 moved for
    /// the `Tuning` bytes, which this sample carries as opaque bytes).
    const WIRE_HASH_52: u64 = 0x4001_0df7_85f1_6645;

    #[test]
    fn every_server_message_round_trips_and_encoded_len_is_exact() {
        for m in every_server_msg() {
            let b = encode_server(&m);
            assert_eq!(encoded_len(&m), b.len(), "{m:?}");
            assert_eq!(decode_server(&b).unwrap(), m);
        }
    }

    #[test]
    fn every_client_message_round_trips() {
        let all = vec![
            ClientMsg::Input(
                3,
                PlayerInput {
                    move_x: -1,
                    jump: true,
                    aim_x: 12.5,
                    aim_y: -3.0,
                    dig: true,
                    place: false,
                    place_material: 4,
                    place_tool: PlaceTool::Pour,
                    remove_tool: RemoveTool::Vacuum,
                    interact: true,
                    thrust: true,
                    tilt: -1,
                    ship_controls: crate::ShipControls::Mouse,
                },
            ),
            ClientMsg::Debug(DebugCmd::Ship(crate::ShipCmd::Thrust(1.5))),
            ClientMsg::Debug(DebugCmd::Ship(crate::ShipCmd::CrateCcd(false))),
            ClientMsg::Debug(DebugCmd::Gravity(0.38)),
            ClientMsg::Debug(DebugCmd::NetBudget(90)),
            ClientMsg::Debug(DebugCmd::Particles(ParticleCmd::SplashAmount(
                SplashAmount::High,
            ))),
            ClientMsg::Hello {
                build: "abc123".into(),
                protocol: PROTOCOL_VERSION,
                person: 0x0123_4567_89ab_cdef_0011_2233_4455_6677,
            },
            ClientMsg::ResyncAll,
            ClientMsg::Bye,
            ClientMsg::Inputs {
                tick: 99,
                inputs: vec![PlayerInput::default(); 3],
            },
        ];
        for m in all {
            assert_eq!(decode_client(&encode_client(&m)).unwrap(), m);
        }
    }

    /// The host's numbers for a guest's F3 stay small: once a second they cost next to nothing.
    #[test]
    fn a_stats_message_is_small() {
        let stats = every_server_msg()
            .into_iter()
            .find(|m| matches!(m, ServerMsg::Stats(_)))
            .unwrap();
        assert!(encoded_len(&stats) <= 40, "{} B", encoded_len(&stats));
    }

    #[test]
    fn piece_pixels_go_packed_and_come_back_plain() {
        // A 20 × 20 block slab of stone: 25,600 pixel bytes, almost all one run (V-0010 M5: was sent raw).
        let slab = ServerMsg::PieceAdded {
            id: 1,
            w: 160,
            h: 160,
            cells: vec![4; 160 * 160],
            origin: (0, 0),
            pose: PiecePose::default(),
        };
        let b = encode_server(&slab);
        assert!(b.len() < 60, "packed: {} bytes", b.len());
        assert_eq!(decode_server(&b).unwrap(), slab);
    }

    #[test]
    fn sizes_of_a_pose_and_of_two_players() {
        let poses = ServerMsg::PiecePoses {
            tick: 1000,
            poses: vec![PiecePose::default(); 10],
        };
        // 1 (which message) + 2 (tick) + 1 (count) + 10 × (1 id + 3 × 8 floats).
        assert_eq!(encoded_len(&poses), 4 + 10 * 25);
        let players = ServerMsg::Players {
            tick: 1000,
            players: vec![PlayerState::default(); 2],
        };
        // 1 + 2 + 1 + 2 × (1 id + 4 × 8 floats + 1 bool + 1 facing + 3 M5 options + Spike 1 M3's `aboard`, each 1
        // byte while None).
        assert_eq!(encoded_len(&players), 4 + 2 * 39);
        // A particle frame (M4 slices 3–4): a dot anywhere on the Spike 0 planet (x < 8,192, y < 2,048) is at most
        // `ParticleDot::WIRE_BYTES` (2 + 2 + 1), as the report and the outbox's burst share assume.
        let frame = ServerMsg::ParticleFrame {
            tick: 1000,
            dots: vec![
                ParticleDot {
                    x: 8191,
                    y: 2047,
                    cell: 255,
                };
                10
            ],
        };
        assert_eq!(encoded_len(&frame), 4 + 10 * ParticleDot::WIRE_BYTES);
    }

    #[test]
    fn garbage_is_an_error_not_a_crash() {
        assert!(decode_server(&[250, 1, 2]).is_err());
        assert!(decode_client(&[]).is_err());
    }
}
