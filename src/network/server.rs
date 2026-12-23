//! Network layer: Tokio TCP server for Minecraft client connections (M2).

use crate::authentication::{AesEncryption, Authenticator, COMPRESSION_THRESHOLD, VerifyToken};
use crate::chunk::{Chunk, ChunkCoord};
use crate::error::{ConnectionState, EngineError, Result};
use crate::protocol::codec;
use crate::protocol::versions::v1_20_1::packets::{
    DecodedPacket, EncryptionRequestPacket, HandshakePacket, JoinGamePacket, LoginSuccessPacket,
    MapChunkPacket, PlayerPositionAndLookPacket, SpawnPositionPacket,
};
use crate::EngineManager;
use bytes::{Buf, BytesMut};
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::io::Write;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tracing::{debug, error, info, warn};

/// Kompressions-Zustand pro Verbindung.
struct CompressionState {
    threshold: i32,
    enabled: bool,
}

/// Ein einzelner Verbindungs-Kontext.
struct ConnectionCtx {
    protocol_state: ConnectionState,
    encryption: Option<AesEncryption>,
    compression: CompressionState,
    username: Option<String>,
    uuid: Option<String>,
    pending_verify_token: Option<VerifyToken>,
    pending_teleport_id: Option<i32>,
    entity_id: Option<i32>,
    current_chunk: Option<ChunkCoord>,
}

impl ConnectionCtx {
    fn new() -> Self {
        Self {
            protocol_state: ConnectionState::Handshake,
            encryption: None,
            compression: CompressionState {
                threshold: COMPRESSION_THRESHOLD,
                enabled: false,
            },
            username: None,
            uuid: None,
            pending_verify_token: None,
            pending_teleport_id: None,
            entity_id: None,
            current_chunk: None,
        }
    }
}

/// TCP server that accepts Minecraft client connections.
pub struct TcpServer {
    listener: Option<TcpListener>,
    engine: std::sync::Arc<crate::EngineManager>,
}

impl TcpServer {
    pub fn new(engine: std::sync::Arc<crate::EngineManager>) -> Self {
        Self {
            listener: None,
            engine,
        }
    }

    pub async fn bind(&mut self, addr: std::net::SocketAddr) -> Result<()> {
        let listener = TcpListener::bind(addr).await?;
        info!("TCP server listening on {}", addr);
        self.listener = Some(listener);
        Ok(())
    }

    pub async fn run(&mut self) -> Result<()> {
        let listener = self.listener.take().ok_or_else(|| {
            EngineError::Internal("server not bound".to_string())
        })?;

        self.engine.set_running(true);

        loop {
            let (socket, peer_addr) = listener.accept().await?;
            debug!("New connection from {}", peer_addr);
            let engine = self.engine.clone();
            tokio::spawn(async move {
                if let Err(e) = handle_connection(socket, engine).await {
                    error!("Connection error from {}: {}", peer_addr, e);
                }
            });
        }
    }
}

/// Handles a single client connection through the protocol state machine.
async fn handle_connection(
    mut socket: tokio::net::TcpStream,
    engine: std::sync::Arc<EngineManager>,
) -> Result<()> {
    let mut read_buf = BytesMut::with_capacity(4096);
    let mut pending = BytesMut::new();
    let mut ctx = ConnectionCtx::new();

    while let Some((packet_id, mut data)) = try_read_frame(&mut pending, &mut socket, &mut read_buf, &mut ctx).await? {
        // Für Handshake: next_state aus dem Paket peeken
        let resolved_state = if ctx.protocol_state == ConnectionState::Handshake
            && packet_id == 0x00
        {
            let mut d = data.clone();
            let _pv = match codec::read_varint(&mut d) {
                Ok(v) => v,
                Err(_) => ctx.protocol_state as i32, // Can't parse, stay
            };
            let _addr_len = match codec::read_varint(&mut d)? as usize {
                l if d.remaining() >= l => l,
                _ => return Err(EngineError::from(crate::error::ProtocolError::UnexpectedEof)),
            };
            d.advance(_addr_len);
            if d.remaining() < 2 {
                return Err(EngineError::from(crate::error::ProtocolError::UnexpectedEof));
            }
            d.advance(2); // port
            let next_state = match codec::read_varint(&mut d) {
                Ok(ns) => match ns {
                    1 => ConnectionState::Status,
                    2 => ConnectionState::Login,
                    _ => ConnectionState::Handshake,
                },
                Err(_) => ctx.protocol_state,
            };
            next_state
        } else {
            ctx.protocol_state
        };

        let packet = if ctx.protocol_state == ConnectionState::Handshake && packet_id == 0x00 {
            // Handshake-Paket direkt dekodieren (nicht über Registry mit geändertem State)
            match HandshakePacket::decode(&mut data) {
                Ok(hs) => DecodedPacket::Handshake(hs),
                Err(_) => {
                    warn!(
                        "Failed to decode Handshake packet, data_len={}",
                        data.len()
                    );
                    continue;
                }
            }
        } else {
            match DecodedPacket::resolve(resolved_state, packet_id, &mut data) {
                Some(p) => p,
                None => {
                    warn!(
                        "Unknown packet: state={:?}, id={}, data_len={}",
                        resolved_state,
                        packet_id,
                        data.len()
                    );
                    continue;
                }
            }
        };
        ctx.protocol_state = resolved_state;

        handle_packet(&mut socket, &mut ctx, packet, &engine).await?;

        if ctx.protocol_state == ConnectionState::Closed {
            break;
        }
    }

    Ok(())
}

/// Verarbeitet ein einzelnes Paket basierend auf dem Verbindungszustand.
async fn handle_packet(
    socket: &mut tokio::net::TcpStream,
    ctx: &mut ConnectionCtx,
    packet: DecodedPacket,
    engine: &crate::EngineManager,
) -> Result<()> {
    match ctx.protocol_state {
        ConnectionState::Handshake => {
            if let DecodedPacket::Handshake(hs) = &packet {
                info!(
                    "Handshake: proto={}, addr={}:{}, next_state={}",
                    hs.protocol_version, hs.server_address, hs.server_port, hs.next_state
                );
                if hs.protocol_version != engine.config().protocol_version {
                    warn!(
                        "Protocol version mismatch: expected {}, got {}",
                        engine.config().protocol_version,
                        hs.protocol_version
                    );
                }
            }
        }
        ConnectionState::Status => {
            match &packet {
                DecodedPacket::StatusRequest(_) => {
                    let response = crate::protocol::versions::v1_20_1::registry::build_status_response(
                        &engine.config().motd,
                        engine.config().protocol_version,
                        "1.20.1",
                        engine.config().max_players,
                        0,
                    );
                    send_payload(socket, ctx, crate::protocol::versions::v1_20_1::packets::StatusResponsePacket::PACKET_ID, &response).await?;
                }
                DecodedPacket::StatusPing(ping) => {
                    let pong =
                        crate::protocol::versions::v1_20_1::registry::build_status_pong(ping.payload);
                    send_payload(socket, ctx, crate::protocol::versions::v1_20_1::packets::StatusPongPacket::PACKET_ID, &pong).await?;
                }
                _ => {}
            }
        }
        ConnectionState::Login => {
            match &packet {
                DecodedPacket::LoginStart(login_start) => {
                    info!("Login: username={}", login_start.username);
                    ctx.username = Some(login_start.username.clone());

                    // Authenticator initialisieren (einmalig)
                    {
                        let mut auth_guard = engine.authenticator();
                        if auth_guard.is_none() {
                            *auth_guard = Some(crate::authentication::Authenticator::new()?);
                        }
                    }

                    // Verschlüsselung initialisieren: Token generieren, Encryption Request senden
                    let (token, public_key_der) = {
                        let auth_guard = engine.authenticator();
                        let auth = auth_guard.as_ref().unwrap();
                        let token = Authenticator::generate_verify_token();
                        let public_key = auth.public_key_der();
                        (token, public_key)
                    };

                    // Token für später speichern
                    ctx.pending_verify_token = Some(token);

                    // Encryption Request bauen (nur [id][data], kein Length)
                    let mut payload = BytesMut::new();
                    let enc_req = crate::protocol::versions::v1_20_1::packets::EncryptionRequestPacket {
                        server_id: String::new(),
                        public_key: public_key_der,
                        verify_token: token.to_vec(),
                    };
                    enc_req.encode(&mut payload)?;
                    send_payload(socket, ctx, EncryptionRequestPacket::PACKET_ID, &payload).await?;

                    // Bleibt in Login, wartet auf EncryptionResponse
                }
                DecodedPacket::EncryptionResponse(enc_resp) => {
                    let expected_token = ctx
                        .pending_verify_token
                        .ok_or_else(|| EngineError::Internal("no pending verify token".to_string()))?;

                    // Shared Secret und Verify Token entschlüsseln
                    let shared_secret = {
                        let auth_guard = engine.authenticator();
                        let auth = auth_guard.as_ref().unwrap();
                        auth.decrypt_shared_secret(
                            &enc_resp.shared_secret,
                            &enc_resp.verify_token,
                            &expected_token,
                        )?
                    };

                    // Token verbraucht
                    ctx.pending_verify_token = None;

                    // AES-Verschlüsselung aktivieren
                    ctx.encryption = Some(AesEncryption::new(&shared_secret));

                    // Spieler-Session anlegen (Guard vor await freigeben)
                    let (player_uuid, player_username, player_entity_id) = {
                        let username = ctx.username.take().unwrap_or_else(|| "Unknown".to_string());
                        let mut player_mgr = engine.player_manager();
                        let mut player = player_mgr.add_player(username.clone())?;
                        player.set_authenticated();
                        player.set_encrypted();
                        (player.uuid, player.username.clone(), player.entity_id)
                    };
                    ctx.uuid = Some(player_uuid.to_string());

                    info!(
                        "Player authenticated: {} (uuid={}, entity_id={})",
                        player_username, player_uuid, player_entity_id
                    );

                    // Login Success senden (S→C)
                    let mut success_payload = BytesMut::new();
                    let success =
                        crate::protocol::versions::v1_20_1::packets::LoginSuccessPacket {
                            uuid: player_uuid,
                            username: player_username,
                            properties: Vec::new(),
                        };
                    success.encode(&mut success_payload)?;
                    send_payload(
                        socket,
                        ctx,
                        LoginSuccessPacket::PACKET_ID,
                        &success_payload,
                    )
                    .await?;

                    // Für Protocol 763 (1.20.1): KEIN Configuration-Zustand!
                    // Direkt in Play-Zustand wechseln (Configuration kam erst in 1.20.2 / Protocol 764)
                    ctx.compression.enabled = false;
                    ctx.protocol_state = ConnectionState::Play;
                    ctx.entity_id = Some(player_entity_id);

                    // Initiale Play-Pakete senden (JoinGame, SpawnPosition, PlayerPositionAndLook)
                    send_initial_play_packets(socket, ctx, &engine).await?;
                }
                _ => {}
            }
        }

        ConnectionState::Play => {
            match &packet {
                DecodedPacket::TeleportConfirm(confirm) => {
                    if ctx.pending_teleport_id == Some(confirm.teleport_id) {
                        ctx.pending_teleport_id = None;
                    }
                    // TeleportConfirm empfangen → Start-Chunks senden
                    if ctx.current_chunk.is_some() {
                        send_chunks_around(socket, ctx, &engine).await?;
                    }
                }
                DecodedPacket::PlayerPosition(pos) => {
                    let new_chunk = ChunkCoord::from_block_pos(pos.x as i32, pos.z as i32);
                    if ctx.current_chunk != Some(new_chunk) {
                        ctx.current_chunk = Some(new_chunk);
                        send_chunks_around(socket, ctx, &engine).await?;
                    }
                }
                DecodedPacket::PlayerPositionAndRotation(pos) => {
                    let new_chunk = ChunkCoord::from_block_pos(pos.x as i32, pos.z as i32);
                    if ctx.current_chunk != Some(new_chunk) {
                        ctx.current_chunk = Some(new_chunk);
                        send_chunks_around(socket, ctx, &engine).await?;
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }

    Ok(())
}

/// Sendet die initialen Play-Pakete (JoinGame, SpawnPosition, PlayerPositionAndLook).
async fn send_initial_play_packets(
    socket: &mut tokio::net::TcpStream,
    ctx: &mut ConnectionCtx,
    engine: &crate::EngineManager,
) -> Result<()> {
    use crate::protocol::versions::v1_20_1::packets::{JoinGamePacket, SpawnPositionPacket, PlayerPositionAndLookPacket};
    use bytes::BytesMut;

    let player_entity_id = ctx.entity_id.unwrap_or(1);
    let max_players = engine.config().max_players;
    let view_distance = engine.config().view_distance;

    // JoinGame senden (S→C, Play)
    let mut join_payload = BytesMut::new();
    let join = JoinGamePacket::new_overworld(player_entity_id, max_players, view_distance);
    join.encode(&mut join_payload)?;
    info!("Sending JoinGame packet ({} bytes)", join_payload.len());
    send_payload(socket, ctx, JoinGamePacket::PACKET_ID, &join_payload).await?;
    info!("JoinGame sent successfully");

    // Spawn-Position kopieren (Guard sofort droppen)
    let spawn_pos = {
        let world_mgr = engine.world_manager();
        world_mgr.get_spawn_position()
    };
    info!("Spawn position: x={} y={} z={}", spawn_pos.x, spawn_pos.y, spawn_pos.z);

    // SpawnPosition senden (S→C, Play)
    let mut spawn_payload = BytesMut::new();
    let spawn_pkt = SpawnPositionPacket {
        x: spawn_pos.x as i32,
        y: spawn_pos.y as i32,
        z: spawn_pos.z as i32,
    };
    spawn_pkt.encode(&mut spawn_payload)?;
    info!("Sending SpawnPosition packet ({} bytes)", spawn_payload.len());
    send_payload(socket, ctx, SpawnPositionPacket::PACKET_ID, &spawn_payload).await?;
    info!("SpawnPosition sent successfully");

    let teleport_id = 1;
    ctx.pending_teleport_id = Some(teleport_id);
    let mut position_payload = BytesMut::new();
    let position = PlayerPositionAndLookPacket {
        x: spawn_pos.x,
        y: spawn_pos.y,
        z: spawn_pos.z,
        yaw: 0.0,
        pitch: 0.0,
        flags: 0,
        teleport_id,
        dismount_vehicle: false,
    };
    position.encode(&mut position_payload)?;
    send_payload(
        socket,
        ctx,
        PlayerPositionAndLookPacket::PACKET_ID,
        &position_payload,
    )
    .await?;

    // Aktuellen Chunk des Spielers setzen
    ctx.current_chunk = Some(crate::chunk::ChunkCoord::from_block_pos(
        spawn_pos.x as i32,
        spawn_pos.z as i32,
    ));
    info!("Current chunk set: {:?}", ctx.current_chunk);

    Ok(())
}

/// Sendet den Start-Chunk um den Spieler herum (nur der aktuelle Chunk für M3).
async fn send_chunks_around(
    socket: &mut tokio::net::TcpStream,
    ctx: &mut ConnectionCtx,
    engine: &crate::EngineManager,
) -> Result<()> {
    let current_chunk = match ctx.current_chunk {
        Some(c) => c,
        None => return Ok(()),
    };

    info!("send_chunks_around: sending only spawn chunk {:?}", current_chunk);

    // Chunk in Cache einfügen falls noch nicht vorhanden
    {
        let mut world_mgr = engine.world_manager();
        if world_mgr.get_chunk(&current_chunk).is_none() {
            let chunk = Chunk::new(current_chunk);
            world_mgr.insert_chunk(current_chunk, chunk);
        }
    }

    // Nur den einen Chunk senden
    info!("send_chunks_around: sending chunk {:?}", current_chunk);
    send_chunk_data(socket, ctx, &engine, current_chunk).await?;
    info!("send_chunks_around: chunk {:?} sent", current_chunk);

    Ok(())
}

/// Sendet einen einzelnen Chunk als MapChunkPacket an den Client.
async fn send_chunk_data(
    socket: &mut tokio::net::TcpStream,
    ctx: &mut ConnectionCtx,
    engine: &crate::EngineManager,
    coord: ChunkCoord,
) -> Result<()> {
    info!("send_chunk_data: coord={:?}", coord);

    let chunk = {
        let world_mgr = engine.world_manager();
        world_mgr.get_chunk(&coord).cloned()
    }; // world_mgr Guard wird hier automatisch dropped

    let _chunk = match chunk {
        Some(c) => c,
        None => {
            info!("send_chunk_data: no chunk found for {:?}", coord);
            return Ok(());
        }
    };

    // Einfache Bitmask: alle 16 Sektionen als "leer" markiert (für M3 keine echten Blockdaten)
    // Primary Bit Mask: Bit i = Sektion i enthält Daten
    let primary_bit_mask: i32 = 0; // Keine Sektionen mit Daten (leerer Chunk)

    // Komprimierte Daten: für M3 leere NBT (wird später mit named-binary-tag gefüllt)
    let compressed_data: Vec<u8> = Vec::new();

    info!(
        "send_chunk_data: encoding MapChunkPacket (x={}, z={}, bit_mask={}, data_len={})",
        coord.x, coord.z, primary_bit_mask, compressed_data.len()
    );

    let mut payload = BytesMut::new();
    let map_chunk = MapChunkPacket {
        chunk_x: coord.x,
        chunk_z: coord.z,
        full_chunk: false, // M3: keine echten Blockdaten, Client erwartet keine zusätzlichen Felder
        primary_bit_mask,
        compressed_data,
    };
    map_chunk.encode(&mut payload)?;
    info!(
        "send_chunk_data: payload len={}, sending...",
        payload.len()
    );
    send_payload(socket, ctx, MapChunkPacket::PACKET_ID, &payload).await?;
    info!("send_chunk_data: MapChunkPacket sent successfully for {:?}", coord);

    Ok(())
}

/// Sendet ein Paket-Payload [id: VarInt][data] als Frame (mit optionaler Kompression und Verschlüsselung).
async fn send_payload(
    socket: &mut tokio::net::TcpStream,
    ctx: &mut ConnectionCtx,
    packet_id: i32,
    payload: &[u8],
) -> Result<()> {
    // Frame bauen: [length: VarInt][id: VarInt][data]
    let mut inner = BytesMut::new();
    codec::write_varint(&mut inner, packet_id);
    inner.extend_from_slice(payload);

    // Kompression anwenden wenn aktiv und Paket > Schwelle
    let (final_bytes, _) = if ctx.compression.enabled && inner.len() > ctx.compression.threshold as usize {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&inner)?;
        let compressed = encoder.finish()?;
        // Minecraft komprimiertes Frame: [length: VarInt][uncompressed_len: VarInt][compressed_data]
        // length = varint_size(uncompressed_len) + compressed.len()
        let uncompressed_len_varint_size = codec::varint_size(inner.len() as i32);
        let total_frame_body_len = uncompressed_len_varint_size + compressed.len();
        let mut frame = BytesMut::new();
        codec::write_varint(&mut frame, total_frame_body_len as i32);
        codec::write_varint(&mut frame, inner.len() as i32);
        frame.extend_from_slice(&compressed);
        (frame, true)
    } else {
        // Unkomprimiertes Frame: [length][id][data]
        let mut frame = BytesMut::new();
        codec::write_varint(&mut frame, inner.len() as i32);
        frame.extend_from_slice(&inner);
        (frame, false)
    };

    // Detailliertes Byte-Dump Logging für Debugging
    let frame_len = final_bytes.len();
    let length_varint_size = codec::varint_size(inner.len() as i32);
    info!(
        "send_payload: packet_id={}, payload_len={}, inner_len={}, length_varint_size={}, frame_len={}",
        packet_id,
        payload.len(),
        inner.len(),
        length_varint_size,
        frame_len
    );
    // Logge den kompletten Frame als Hex-Dump
    let hex_dump: String = final_bytes.iter().map(|b| format!("{:02x}", b)).collect::<Vec<_>>().join(" ");
    info!("send_payload: frame_hex_full={}", hex_dump);
    // Logge die Roh-Payload (vor Kompression/Verschlüsselung) als String-Versuch
    let payload_hex: String = payload.iter().map(|b| format!("{:02x}", b)).collect::<Vec<_>>().join(" ");
    info!("send_payload: payload_hex_full={}", payload_hex);

    // Verschlüsselung anwenden wenn aktiv
    let mut to_send = final_bytes;
    if let Some(ref mut cipher) = ctx.encryption {
        let mut buf = to_send.to_vec();
        cipher.encrypt(&mut buf);
        to_send = BytesMut::from(buf.as_slice()).freeze().into();
    }

    socket.write_all(&to_send).await?;
    Ok(())
}

/// Versucht, einen kompletten Paket-Frame zu lesen (mit optionaler Entschlüsselung und Dekompression).
async fn try_read_frame(
    pending: &mut BytesMut,
    socket: &mut tokio::net::TcpStream,
    read_buf: &mut BytesMut,
    ctx: &mut ConnectionCtx,
) -> Result<Option<(i32, BytesMut)>> {
    loop {
        if !pending.is_empty() {
            let mut p = pending.clone();
            let length = match codec::read_varint(&mut p) {
                Ok(l) => l as usize,
                Err(_) => {
                    read_more(socket, read_buf, pending, ctx).await?;
                    continue;
                }
            };

            if length > codec::MAX_PACKET_SIZE {
                return Err(EngineError::from(
                    crate::error::ProtocolError::PacketTooLarge(
                        length,
                        codec::MAX_PACKET_SIZE,
                    ),
                ));
            }

            let len_varint_size = codec::varint_size(length as i32);
            let total_needed = len_varint_size + length;

            if pending.len() >= total_needed {
                let _ = pending.split_to(len_varint_size);
                let frame_data = pending.split_to(length);

                // Dekomprimieren wenn das Frame komprimiert ist
                let mut decompressed = if ctx.compression.enabled {
                    // Komprimiertes Frame: [length][uncompressed_len: VarInt][compressed_data]
                    let mut d = &frame_data[..];
                    let data_len = codec::read_varint(&mut d)? as usize;
                    if data_len == 0 {
                        // Unkomprimiertes Paket innerhalb des komprimierten Frames
                        frame_data
                    } else {
                        // Komprimiert: Dekomprimiere dann [id][payload] lesen
                        use std::io::Read;
                        let mut decoder = flate2::read::ZlibDecoder::new(&frame_data[..]);
                        let mut decompressed_vec: Vec<u8> = Vec::new();
                        decoder.read_to_end(&mut decompressed_vec)?;
                        BytesMut::from(decompressed_vec.as_slice())
                    }
                } else {
                    frame_data
                };

                let packet_id = codec::read_varint(&mut decompressed)?;
                let payload = decompressed;
                // Logge empfangenes Paket (nach Dekrypterung/Dekompression)
                let rx_hex: String = payload.iter().map(|b| format!("{:02x}", b)).collect::<Vec<_>>().join(" ");
                info!("try_read_frame: recv packet_id={}, payload_hex={}", packet_id, rx_hex);
                return Ok(Some((packet_id, payload)));
            } else {
                read_more(socket, read_buf, pending, ctx).await?;
            }
        } else {
            read_more(socket, read_buf, pending, ctx).await?;
        }
    }
}

async fn read_more(
    socket: &mut tokio::net::TcpStream,
    read_buf: &mut BytesMut,
    pending: &mut BytesMut,
    ctx: &mut ConnectionCtx,
) -> Result<()> {
    read_buf.clear();
    let n = socket.read_buf(read_buf).await?;
    if n == 0 {
        return Err(EngineError::ConnectionClosed);
    }
    if let Some(ref mut cipher) = ctx.encryption {
        cipher.decrypt(read_buf);
    }
    pending.extend_from_slice(read_buf);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_connection_ctx_new() {
        let ctx = ConnectionCtx::new();
        assert_eq!(ctx.protocol_state, ConnectionState::Handshake);
        assert!(ctx.encryption.is_none());
        assert!(!ctx.compression.enabled);
        assert_eq!(ctx.compression.threshold, COMPRESSION_THRESHOLD);
    }
}
