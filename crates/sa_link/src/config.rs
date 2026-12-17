//! # Channels and sizes: how renet is set up for Stars Above (M7, G-0017)
//!
//! renet sends messages in **channels**. We use two in each direction:
//! - **fast** (id 0, unreliable): player positions, piece poses, input. A lost one is simply replaced by the next.
//!   Listed first, so renet never lets world changes starve it.
//! - **world** (id 1, reliable and in order): chunks, pieces added or removed, Welcome, joins and leaves. A delta only
//!   makes sense on top of the exact copy the client has, so these must all arrive, in order.
//!
//! **Our budget decides, not renet's.** renet has its own per-tick allowance; we set it to 4× our byte budget (and at
//! least 8 × 1,200 B, because a reliable message cut into 1,200 B slices needs room for a whole slice at once), so it
//! never throttles: the outbox on the server (`sa_server/src/clients.rs`) does. The world channel holds up to 8 MiB
//! unacknowledged; going over that makes renet DISCONNECT the client (seen in the planning probe), so nothing reaches
//! renet without the outbox first asking `can_send_message`.

use renet::{ChannelConfig, ConnectionConfig, SendType};
use sa_net::Channel;
use std::time::Duration;

/// renet's channel number for each of our lanes.
pub const FAST: u8 = 0;
pub const WORLD: u8 = 1;

/// Most unacknowledged bytes the server's world channel may hold before renet disconnects (we never let it get there).
pub const WORLD_CHANNEL_BYTES: usize = 8 * 1024 * 1024;
/// Most bytes the fast channel may hold (unreliable: renet drops new messages past this; renet's own default).
pub const FAST_CHANNEL_BYTES: usize = 5 * 1024 * 1024;
/// The client's channels carry little (input, the odd debug command).
pub const CLIENT_CHANNEL_BYTES: usize = 1024 * 1024;
/// How long a reliable message waits for its acknowledgement before renet sends it again.
pub const RESEND: Duration = Duration::from_millis(300);
/// renet's slice size: messages bigger than this are cut up.
pub const SLICE_BYTES: u64 = 1200;

/// The renet channel number of one of our lanes.
pub fn channel_id(c: Channel) -> u8 {
    match c {
        Channel::Fast => FAST,
        Channel::World => WORLD,
    }
}

/// The connection settings for a host whose guests get `budget_bytes_per_s` (see the file header). Both ends must
/// use the same settings; the in-memory guest copies the server's.
pub fn connection_config(budget_bytes_per_s: u32) -> ConnectionConfig {
    let per_tick = budget_bytes_per_s as u64 / 60;
    ConnectionConfig {
        available_bytes_per_tick: (4 * per_tick).max(8 * SLICE_BYTES),
        server_channels_config: vec![fast(FAST_CHANNEL_BYTES), world(WORLD_CHANNEL_BYTES)],
        client_channels_config: vec![fast(CLIENT_CHANNEL_BYTES), world(CLIENT_CHANNEL_BYTES)],
    }
}

fn fast(bytes: usize) -> ChannelConfig {
    ChannelConfig {
        channel_id: FAST,
        max_memory_usage_bytes: bytes,
        send_type: SendType::Unreliable,
    }
}

fn world(bytes: usize) -> ChannelConfig {
    ChannelConfig {
        channel_id: WORLD,
        max_memory_usage_bytes: bytes,
        send_type: SendType::ReliableOrdered {
            resend_time: RESEND,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renets_allowance_is_four_times_our_budget_but_never_below_eight_slices() {
        assert_eq!(connection_config(90_000).available_bytes_per_tick, 9_600);
        assert_eq!(connection_config(600_000).available_bytes_per_tick, 40_000);
        let c = connection_config(90_000);
        assert_eq!(c.server_channels_config[0].channel_id, FAST, "fast first");
    }
}
