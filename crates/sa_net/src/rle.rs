//! # Run-length packing: how chunk and piece pixels get small enough to send (M7)
//!
//! **What it's for.** A chunk is 4,096 pixel bytes, and most of it is long stretches of the same byte (air, stone,
//! water). Sending all 4,096 bytes every time a chunk changes would cost megabytes a second (measured in the M7
//! plan, G-0017). This file packs a run of equal bytes into a few bytes, and is used for:
//! - whole chunks (`ServerMsg::ChunkRle`), the first time a chunk goes to a client or when that's smallest;
//! - **XOR deltas** (`ServerMsg::ChunkDelta`): the new chunk XOR the copy the client already has. Unchanged pixels
//!   become 0, so a chunk where only a few pixels moved packs into a few bytes;
//! - a piece's pixels in `ServerMsg::PieceAdded` (V-0010 M5: they used to go raw, 25.6 KB for a 20 × 20 slab).
//!
//! **The format** (made up for Stars Above; the measurements showed lz4 was no smaller here, so no library):
//! ```text
//!  byte 0 = 0: RAW.  The rest is the bytes as they are (used when runs don't pay: noisy sand).
//!  byte 0 = 1: RUNS. Then the total length (varint), then tokens until the end:
//!     token = varint(count × 2 + 1), one byte   → `count` copies of that byte (a run)
//!     token = varint(count × 2),     count bytes → those bytes as they are (a literal stretch)
//! ```
//! A varint is 7 bits per byte, low bits first, top bit = "more follows" (the same as postcard's). So a whole chunk
//! of air is 6 bytes: `1`, `128 32` (4,096 long), `129 64` (a run of 4,096), `0` (air). Packing never costs more
//! than the input plus one byte (the RAW fallback), which a unit test checks.
//!
//! Pure functions, no world: `sa_server/src/clients.rs` (the outbox) packs, and whoever receives unpacks.

/// Why a packed buffer couldn't be unpacked (a broken or hostile message).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RleError {
    /// The buffer was empty (not even the mode byte).
    Empty,
    /// The first byte wasn't 0 (raw) or 1 (runs).
    UnknownMode(u8),
    /// A varint ran off the end of the buffer or was too long.
    BadVarint,
    /// The tokens ran out early, or there were more bytes than the length said.
    WrongLength { expected: usize, got: usize },
}

impl std::fmt::Display for RleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RleError::Empty => write!(f, "empty packed buffer"),
            RleError::UnknownMode(m) => write!(f, "unknown packing mode {m}"),
            RleError::BadVarint => write!(f, "broken length in packed buffer"),
            RleError::WrongLength { expected, got } => {
                write!(
                    f,
                    "packed buffer unpacks to {got} bytes, expected {expected}"
                )
            }
        }
    }
}

const MODE_RAW: u8 = 0;
const MODE_RUNS: u8 = 1;

/// A run shorter than this goes inside a literal stretch instead. WHY 3: a run token costs at least 2 bytes (header
/// and value), so a run of 2 saves nothing and would split the literal stretch round it (one more header).
const MIN_RUN: usize = 3;

/// Pack `bytes` (see the file header). Never longer than `bytes.len() + 1`.
pub fn encode(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16);
    out.push(MODE_RUNS);
    push_varint(&mut out, bytes.len() as u64);
    let mut literal_start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let run = run_length(bytes, i);
        if run >= MIN_RUN {
            push_literal(&mut out, &bytes[literal_start..i]);
            push_varint(&mut out, (run as u64) << 1 | 1);
            out.push(bytes[i]);
            i += run;
            literal_start = i;
        } else {
            i += run;
        }
        // Give up early on noise: once the runs are already longer than raw, raw wins.
        if out.len() > bytes.len() + 1 {
            return raw(bytes);
        }
    }
    push_literal(&mut out, &bytes[literal_start..]);
    if out.len() > bytes.len() + 1 {
        return raw(bytes);
    }
    out
}

/// Pack `new` as a change from `old` (the copy the receiver already has): `encode(old XOR new)`. Unchanged pixels
/// are 0, so a few moving pixels pack into a few bytes. `old` and `new` must be the same length.
pub fn encode_xor(old: &[u8], new: &[u8]) -> Vec<u8> {
    debug_assert_eq!(old.len(), new.len(), "XOR needs equal lengths");
    let x: Vec<u8> = old.iter().zip(new).map(|(a, b)| a ^ b).collect();
    encode(&x)
}

/// Unpack a buffer made by [`encode`] into a new Vec.
pub fn decode(packed: &[u8]) -> Result<Vec<u8>, RleError> {
    match packed.first() {
        None => Err(RleError::Empty),
        Some(&MODE_RAW) => Ok(packed[1..].to_vec()),
        Some(&MODE_RUNS) => {
            let mut pos = 1;
            let len = read_varint(packed, &mut pos)? as usize;
            // WHY the cap: a hostile length must not make us reserve gigabytes before the tokens prove it.
            let mut out = Vec::with_capacity(len.min(1 << 20));
            decode_tokens(packed, pos, len, &mut out)?;
            check_len(len, out.len())?;
            Ok(out)
        }
        Some(&m) => Err(RleError::UnknownMode(m)),
    }
}

/// Unpack into `out`, which must be exactly the packed length (a chunk's 4,096 bytes). `out` is only changed if
/// the whole buffer is good.
pub fn decode_into(packed: &[u8], out: &mut [u8]) -> Result<(), RleError> {
    let bytes = decode(packed)?;
    check_len(out.len(), bytes.len())?;
    out.copy_from_slice(&bytes);
    Ok(())
}

/// Apply a delta made by [`encode_xor`] to `base` in place: afterwards `base` is the sender's new bytes. `base` is
/// only changed if the whole delta is good.
pub fn apply_xor(packed: &[u8], base: &mut [u8]) -> Result<(), RleError> {
    let x = decode(packed)?;
    check_len(base.len(), x.len())?;
    for (b, d) in base.iter_mut().zip(&x) {
        *b ^= d;
    }
    Ok(())
}

/// How many bytes from `i` on equal `bytes[i]` (at least 1).
fn run_length(bytes: &[u8], i: usize) -> usize {
    let v = bytes[i];
    bytes[i..].iter().take_while(|&&b| b == v).count()
}

/// The RAW form: mode byte, then the bytes.
fn raw(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 1);
    out.push(MODE_RAW);
    out.extend_from_slice(bytes);
    out
}

/// A literal token (nothing if `lit` is empty).
fn push_literal(out: &mut Vec<u8>, lit: &[u8]) {
    if !lit.is_empty() {
        push_varint(out, (lit.len() as u64) << 1);
        out.extend_from_slice(lit);
    }
}

/// Walk the tokens from `pos` to the end, appending what they say to `out`. Stops with an error as soon as `out`
/// would grow past `len` (so a hostile run can't fill the memory).
fn decode_tokens(
    packed: &[u8],
    mut pos: usize,
    len: usize,
    out: &mut Vec<u8>,
) -> Result<(), RleError> {
    while pos < packed.len() {
        let head = read_varint(packed, &mut pos)?;
        let n = usize::try_from(head >> 1).map_err(|_| RleError::BadVarint)?;
        if out.len().checked_add(n).is_none_or(|total| total > len) {
            return Err(RleError::WrongLength {
                expected: len,
                got: out.len().saturating_add(n),
            });
        }
        if head & 1 == 1 {
            let v = *packed.get(pos).ok_or(RleError::BadVarint)?;
            pos += 1;
            out.resize(out.len() + n, v);
        } else {
            let end = pos.checked_add(n).filter(|&e| e <= packed.len());
            let end = end.ok_or(RleError::WrongLength {
                expected: n,
                got: packed.len() - pos,
            })?;
            out.extend_from_slice(&packed[pos..end]);
            pos = end;
        }
    }
    Ok(())
}

fn check_len(expected: usize, got: usize) -> Result<(), RleError> {
    if expected == got {
        Ok(())
    } else {
        Err(RleError::WrongLength { expected, got })
    }
}

/// Append `v` as a varint (7 bits a byte, low first; top bit = more follows).
pub fn push_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let low = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(low);
            return;
        }
        out.push(low | 0x80);
    }
}

/// Read a varint at `*pos`, moving `*pos` past it.
pub fn read_varint(buf: &[u8], pos: &mut usize) -> Result<u64, RleError> {
    let mut v: u64 = 0;
    for shift in (0..64).step_by(7) {
        let b = *buf.get(*pos).ok_or(RleError::BadVarint)?;
        *pos += 1;
        v |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(RleError::BadVarint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_chunk_of_air_packs_into_six_bytes() {
        let air = vec![0u8; 4096];
        let p = encode(&air);
        assert_eq!(p, vec![1, 128, 32, 129, 64, 0]);
        assert_eq!(decode(&p).unwrap(), air);
    }

    #[test]
    fn noise_falls_back_to_raw_and_never_costs_more_than_one_byte() {
        let noise: Vec<u8> = (0..4096u32).map(|i| (i * 7919 % 251) as u8).collect();
        let p = encode(&noise);
        assert_eq!(p[0], 0, "raw");
        assert_eq!(p.len(), 4097);
        assert_eq!(decode(&p).unwrap(), noise);
    }

    #[test]
    fn a_few_changed_pixels_pack_small_as_a_delta() {
        let old: Vec<u8> = (0..4096u32).map(|i| (i % 5) as u8).collect();
        let mut new = old.clone();
        new[100] = 9;
        new[3000] = 7;
        let d = encode_xor(&old, &new);
        assert!(d.len() < 20, "{} bytes", d.len());
        let mut base = old.clone();
        apply_xor(&d, &mut base).unwrap();
        assert_eq!(base, new);
    }

    #[test]
    fn broken_buffers_are_refused_without_changing_anything() {
        let mut out = [5u8; 8];
        assert_eq!(decode_into(&[], &mut out), Err(RleError::Empty));
        assert_eq!(
            decode_into(&[7, 1], &mut out),
            Err(RleError::UnknownMode(7))
        );
        assert!(
            decode_into(&[1, 8, 0x81], &mut out).is_err(),
            "run without a value"
        );
        assert!(decode_into(&[1, 8, 9, 0], &mut out).is_err(), "too short");
        assert!(
            decode_into(&encode(&[1u8; 9]), &mut out).is_err(),
            "wrong length"
        );
        assert_eq!(out, [5u8; 8]);
    }

    proptest! {
        /// Any bytes round-trip, and packing never costs more than one extra byte.
        #[test]
        fn any_bytes_round_trip(bytes in prop::collection::vec(prop_oneof![Just(0u8), Just(3u8), any::<u8>()], 0..5000)) {
            let p = encode(&bytes);
            prop_assert!(p.len() <= bytes.len() + 1);
            prop_assert_eq!(decode(&p).unwrap(), bytes);
        }

        /// XOR deltas round-trip: base + delta = the new bytes.
        #[test]
        fn xor_round_trips(pairs in prop::collection::vec((any::<u8>(), prop_oneof![Just(None), any::<u8>().prop_map(Some)]), 0..3000)) {
            let old: Vec<u8> = pairs.iter().map(|p| p.0).collect();
            let new: Vec<u8> = pairs.iter().map(|p| p.1.unwrap_or(p.0)).collect();
            let d = encode_xor(&old, &new);
            let mut base = old.clone();
            apply_xor(&d, &mut base).unwrap();
            prop_assert_eq!(base, new);
        }
    }
}
