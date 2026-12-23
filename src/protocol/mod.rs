//! Minecraft protocol layer: states, codec, registry.

use crate::error::ConnectionState;
use crate::protocol::versions::v1_20_1::packets::DecodedPacket;
use bytes::BytesMut;

pub mod codec;
pub mod versions;

/// Resolves a packet by state and ID, returning a decoded packet enum.
pub fn resolve_packet(
    state: ConnectionState,
    id: i32,
    data: &mut BytesMut,
) -> Option<DecodedPacket> {
    versions::v1_20_1::registry::resolve(state, id, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_state_display() {
        assert_eq!(ConnectionState::Handshake.to_string(), "handshake");
        assert_eq!(ConnectionState::Status.to_string(), "status");
        assert_eq!(ConnectionState::Login.to_string(), "login");
        assert_eq!(ConnectionState::Play.to_string(), "play");
        assert_eq!(ConnectionState::Closed.to_string(), "closed");
    }
}
