//! # Links: how messages get from the server to a player and back
//!
//! The server never sees a socket (G-0017, "Architecture"): it hands each player a list of messages, and whoever
//! holds the link delivers them.
//! - [`LocalLink`] (here): two in-process queues, for the player on the same PC as the server (single-player, and
//!   the host). No bytes are made; the outbox still counts what they would be.
//! - `sa_link` (its own crate, the only one that knows renet): the same messages as bytes over renet, in memory for
//!   the test harness or over UDP for a second window (M7 step C).
//!
//! **Channels** ([`Channel`]): renet gives each message one of two lanes. World changes go **reliable and in
//! order** (a delta only makes sense on top of the exact copy the client has, and a removed piece must not
//! overtake the chunks it settled into). Positions go **fast and unreliable**: a lost one is replaced by the next.

use crate::{ClientMsg, ServerMsg};
use std::collections::VecDeque;

/// Which lane a message travels in (see the file header).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Channel {
    /// Reliable, in order: chunks, pieces added or removed, joins, Welcome.
    World,
    /// Unreliable, newest wins: player positions, piece poses, input.
    Fast,
}

/// The lane a server message belongs in. Particle frames (M4 slices 3–4) are fast: purely cosmetic, and a lost one
/// is replaced by the next (where the particles land arrives as chunk changes on the world lane).
pub fn channel_of(m: &ServerMsg) -> Channel {
    match m {
        // Fast: positions, the host's numbers (M7 step C) and particle frames (M4 slices 3–4).
        ServerMsg::Players { .. }
        | ServerMsg::PiecePoses { .. }
        | ServerMsg::ParticleFrame { .. }
        | ServerMsg::Stats(_) => Channel::Fast,
        _ => Channel::World,
    }
}

/// The lane a client message belongs in: input is fast (sent every tick, so a lost one only loses a tick), the rest
/// reliable.
pub fn client_channel_of(m: &ClientMsg) -> Channel {
    match m {
        ClientMsg::Input(..) | ClientMsg::Inputs { .. } => Channel::Fast,
        _ => Channel::World,
    }
}

/// The in-process link: two queues. The front end owns both ends and passes messages across each tick.
#[derive(Debug, Default)]
pub struct LocalLink {
    to_server: VecDeque<ClientMsg>,
    to_client: VecDeque<ServerMsg>,
}

impl LocalLink {
    pub fn send_to_server(&mut self, m: ClientMsg) {
        self.to_server.push_back(m);
    }
    pub fn send_to_client(&mut self, m: ServerMsg) {
        self.to_client.push_back(m);
    }
    /// Everything waiting for the server, oldest first.
    pub fn drain_for_server(&mut self) -> Vec<ClientMsg> {
        self.to_server.drain(..).collect()
    }
    /// Everything waiting for the client, oldest first.
    pub fn drain_for_client(&mut self) -> Vec<ServerMsg> {
        self.to_client.drain(..).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PlayerInput;

    #[test]
    fn messages_arrive_in_order_and_only_once() {
        let mut link = LocalLink::default();
        link.send_to_server(ClientMsg::Input(
            0,
            PlayerInput {
                move_x: 1,
                ..Default::default()
            },
        ));
        link.send_to_server(ClientMsg::Input(
            0,
            PlayerInput {
                move_x: -1,
                ..Default::default()
            },
        ));
        let got = link.drain_for_server();
        assert_eq!(got.len(), 2);
        assert!(matches!(
            got[0],
            ClientMsg::Input(0, PlayerInput { move_x: 1, .. })
        ));
        assert!(link.drain_for_server().is_empty());
    }

    #[test]
    fn positions_go_fast_and_world_changes_reliable() {
        let players = ServerMsg::Players {
            tick: 1,
            players: vec![],
        };
        assert_eq!(channel_of(&players), Channel::Fast);
        assert_eq!(
            channel_of(&ServerMsg::PieceRemoved { id: 1 }),
            Channel::World
        );
        assert_eq!(client_channel_of(&ClientMsg::ResyncAll), Channel::World);
        // M7 step C: the host's F3 numbers and the guest's input history are replaced by the next ones.
        assert_eq!(
            channel_of(&ServerMsg::Stats(crate::HostStats::default())),
            Channel::Fast
        );
        let inputs = ClientMsg::Inputs {
            tick: 1,
            inputs: vec![],
        };
        assert_eq!(client_channel_of(&inputs), Channel::Fast);
    }
}
