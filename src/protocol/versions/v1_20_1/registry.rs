//! Packet registry for protocol version 763.
//! Maps (ConnectionState, packet_id) -> decoded packet.

use crate::error::ConnectionState;
use crate::protocol::codec;
use crate::protocol::versions::v1_20_1::packets::*;
use bytes::BytesMut;

/// Resolve and decode a packet for the given state and ID.
pub fn resolve(
    state: ConnectionState,
    id: i32,
    data: &mut BytesMut,
) -> Option<DecodedPacket> {
    match state {
        ConnectionState::Handshake => match id {
            0x00 => HandshakePacket::decode(data).ok().map(DecodedPacket::Handshake),
            _ => None,
        },
        ConnectionState::Status => match id {
            0x00 => StatusRequestPacket::decode(data).ok().map(DecodedPacket::StatusRequest),
            0x01 => StatusPingPacket::decode(data).ok().map(DecodedPacket::StatusPing),
            _ => None,
        },
        ConnectionState::Login => match id {
            0x00 => LoginStartPacket::decode(data).ok().map(DecodedPacket::LoginStart),
            0x01 => EncryptionResponsePacket::decode(data).ok().map(DecodedPacket::EncryptionResponse),
            _ => None,
        },
        ConnectionState::Play => match id {
            0x00 => TeleportConfirmPacket::decode(data).ok().map(DecodedPacket::TeleportConfirm),
            0x05 => ChatMessagePacket::decode(data).ok().map(DecodedPacket::ChatMessage),
            0x14 => PlayerPositionPacket::decode(data).ok().map(DecodedPacket::PlayerPosition),
            0x15 => PlayerPositionAndRotationPacket::decode(data).ok().map(DecodedPacket::PlayerPositionAndRotation),
            0x16 => PlayerRotationPacket::decode(data).ok().map(DecodedPacket::PlayerRotation),
            0x1E => EntityActionPacket::decode(data).ok().map(DecodedPacket::EntityAction),
            0x1D => PlayerActionPacket::decode(data).ok().map(DecodedPacket::PlayerAction),
            0x2F => UseItemPacket::decode(data).ok().map(DecodedPacket::UseItem),
            _ => None,
        },
        ConnectionState::Configuration => match id {
            0x00 => FinishConfigurationPacket::decode(data).ok().map(DecodedPacket::FinishConfiguration),
            _ => None,
        },
        _ => None,
    }
}

/// Build a StatusResponse packet as payload bytes [id: VarInt][data].
pub fn build_status_response(
    motd: &str,
    protocol: i32,
    version_name: &str,
    max_players: i32,
    online: i32,
) -> Vec<u8> {
    let json = format!(
        r#"{{"version":{{"name":"{}","protocol":{}}},"players":{{"max":{},"online":{}}},"description":{{"text":"{}"}}}}"#,
        version_name, protocol, max_players, online, motd
    );
    let packet = StatusResponsePacket { json };
    let mut payload = BytesMut::new();
    codec::write_varint(&mut payload, StatusResponsePacket::PACKET_ID);
    packet.encode(&mut payload).expect("encode status response");
    payload.to_vec()
}

/// Build a StatusPong packet as payload bytes [id: VarInt][data].
pub fn build_status_pong(payload: i64) -> Vec<u8> {
    let packet = StatusPongPacket { payload };
    let mut payload_buf = BytesMut::new();
    codec::write_varint(&mut payload_buf, StatusPongPacket::PACKET_ID);
    packet.encode(&mut payload_buf).expect("encode status pong");
    payload_buf.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authentication::Authenticator;

    #[test]
    fn test_build_status_response() {
        let bytes = build_status_response("NexHost Engine", 763, "1.20.1", 20, 0);
        assert!(!bytes.is_empty());
        let mut reader = &bytes[..];
        let id = crate::protocol::codec::read_varint(&mut reader).unwrap();
        assert_eq!(id, StatusResponsePacket::PACKET_ID);
    }

    #[test]
    fn test_build_status_pong() {
        let bytes = build_status_pong(42);
        assert!(!bytes.is_empty());
        let mut reader = &bytes[..];
        let id = crate::protocol::codec::read_varint(&mut reader).unwrap();
        assert_eq!(id, StatusPongPacket::PACKET_ID);
    }

    #[test]
    fn test_build_encryption_request() {
        let auth = Authenticator::new().unwrap();
        let token = Authenticator::generate_verify_token();
        let mut payload = BytesMut::new();
        crate::protocol::codec::write_varint(&mut payload, EncryptionRequestPacket::PACKET_ID);
        let enc_req = EncryptionRequestPacket {
            server_id: String::new(),
            public_key: auth.public_key_der(),
            verify_token: token.to_vec(),
        };
        enc_req.encode(&mut payload).unwrap();
        let bytes = payload.to_vec();
        assert!(!bytes.is_empty());
        let mut reader = &bytes[..];
        let id = crate::protocol::codec::read_varint(&mut reader).unwrap();
        assert_eq!(id, EncryptionRequestPacket::PACKET_ID);
    }

    #[test]
    fn test_build_login_success() {
        let mut payload = BytesMut::new();
        crate::protocol::codec::write_varint(&mut payload, LoginSuccessPacket::PACKET_ID);
        let success = LoginSuccessPacket {
            uuid: uuid::Uuid::parse_str("123e4567-e89b-12d3-a456-426614174000").unwrap(),
            username: "TestPlayer".to_string(),
            properties: Vec::new(),
        };
        success.encode(&mut payload).unwrap();
        let bytes = payload.to_vec();
        assert!(!bytes.is_empty());
        let mut reader = &bytes[..];
        let id = crate::protocol::codec::read_varint(&mut reader).unwrap();
        assert_eq!(id, LoginSuccessPacket::PACKET_ID);
    }

    #[test]
    fn test_encryption_request_roundtrip() {
        let auth = Authenticator::new().unwrap();
        let der = auth.public_key_der();
        let token = [1u8, 2u8, 3u8, 4u8];
        let mut payload = BytesMut::new();
        let enc_req = EncryptionRequestPacket {
            server_id: String::new(),
            public_key: der.clone(),
            verify_token: token.to_vec(),
        };
        enc_req.encode(&mut payload).unwrap();

        // Dekodiere das Paket zurück
        let mut data = payload.clone();
        let packet = EncryptionRequestPacket::decode(&mut data).unwrap();
        assert_eq!(packet.public_key, der);
        assert_eq!(packet.verify_token, token);
        assert_eq!(packet.server_id, "");
    }
}
