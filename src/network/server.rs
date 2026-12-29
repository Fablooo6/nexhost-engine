//! Network layer: Tokio TCP server for Minecraft client connections (M2).

use crate::authentication::{
    AesEncryption, Authenticator, COMPRESSION_THRESHOLD, VerifyToken, compute_server_id_hash,
    fetch_mojang_profile,
};
use crate::block_changes::{pack_position, unpack_position};
use crate::chunk::ChunkCoord;
use crate::error::{ConnectionState, EngineError, Result};
use crate::network::events::{EventBroadcaster, PlayerEvent};
use crate::nbt_chunk;
use crate::player::GameMode;
use crate::player::Position;
use crate::protocol::codec;
use crate::protocol::versions::v1_20_1::packets::{
    AcknowledgeBlockChangePacket, AbilitiesPacket, AnimationPacket, BlockUpdatePacket,
    DecodedPacket, DisconnectPacket, EncryptionRequestPacket, EntityDestroyPacket,
    EntityHeadRotationPacket, EntityTeleportPacket, EntityMetadataEntry, EntityMetadataValue,
    GameProfile, HandshakePacket, JoinGamePacket, LoginSuccessPacket, MapChunkPacket,
    NamedEntitySpawnPacket, PlayerActionPacket, PlayerInfoEntry, PlayerInfoRemovePacket,
    PlayerInfoUpdatePacket, Property, SetEntityMetadataPacket, SystemChatPacket,
    UpdateLightPacket, WorldEventPacket,
};
use crate::EngineManager;
use bytes::{Buf, BytesMut};
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::collections::HashSet;
use std::io::Write;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tracing::{debug, error, info, warn};
use uuid::Uuid;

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
    sent_chunks: std::collections::HashSet<(i32, i32)>,
    known_players: HashSet<Uuid>,
    own_uuid: Option<Uuid>,
    own_username: Option<String>,
    own_entity_id: Option<i32>,
    join_position_log_count: u32,
    engine: Option<std::sync::Arc<crate::EngineManager>>,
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
            sent_chunks: Default::default(),
            known_players: HashSet::new(),
            own_uuid: None,
            own_username: None,
            own_entity_id: None,
            join_position_log_count: 0,
            engine: None,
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
    ctx.engine = Some(engine.clone());

    let mut keep_alive = tokio::time::interval(std::time::Duration::from_secs(10));
    let mut keep_alive_id: i64 = 0;

    // Event receiver (set after login)
    let mut event_rx: Option<tokio::sync::broadcast::Receiver<PlayerEvent>> = None;

    let loop_result: Result<()> = async {
        loop {
        tokio::select! {
            frame = try_read_frame(&mut pending, &mut socket, &mut read_buf, &mut ctx) => {
                let frame = match frame {
                    Ok(Some(f)) => f,
                    Ok(None) => break,
                    Err(EngineError::ConnectionClosed) => break,
                    Err(e) => {
                        warn!("Read error: {}", e);
                        break;
                    }
                };
                let (packet_id, mut data) = frame;

                // Für Handshake: next_state aus dem Paket peeken
                let resolved_state = if ctx.protocol_state == ConnectionState::Handshake
                    && packet_id == 0x00
                {
                    let mut d = data.clone();
                    let _pv = match codec::read_varint(&mut d) {
                        Ok(v) => v,
                        Err(_) => ctx.protocol_state as i32,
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
                    match HandshakePacket::decode(&mut data) {
                        Ok(hs) => DecodedPacket::Handshake(hs),
                        Err(_) => {
                            warn!("Failed to decode Handshake packet, data_len={}", data.len());
                            continue;
                        }
                    }
                } else {
                    match DecodedPacket::resolve(resolved_state, packet_id, &mut data) {
                        Some(p) => p,
                        None => {
                            debug!(
                                "Unknown packet: state={:?}, id={}, data_len={}",
                                resolved_state, packet_id, data.len()
                            );
                            continue;
                        }
                    }
                };
                ctx.protocol_state = resolved_state;

                handle_packet(&mut socket, &mut ctx, packet, &engine).await?;

                // Subscribe to events after login completes (state changes to Play and we have a UUID)
                if ctx.protocol_state == ConnectionState::Play
                    && event_rx.is_none()
                    && ctx.own_uuid.is_some()
                {
                    event_rx = Some(engine.event_tx().subscribe());
                    
                    // Send existing players to new player
                    send_existing_players(&mut socket, &mut ctx, &engine).await?;
                    
                    // Broadcast join to other players
                    let position = {
                        let player_mgr = engine.player_manager();
                        player_mgr
                            .get_player(&ctx.own_uuid.unwrap())
                            .map(|p| p.position)
                            .unwrap_or_default()
                    };
                    if let (Some(uuid), Some(username), Some(entity_id)) = (
                        ctx.own_uuid,
                        ctx.own_username.clone(),
                        ctx.own_entity_id,
                    ) {
                        // Skin-Properties des beitretenden Spielers fuer das Join-Event holen.
                        let join_properties = {
                            let pm = engine.player_manager();
                            pm.get_player(&uuid)
                                .map(|p| p.properties.clone())
                                .unwrap_or_default()
                        };
                        let _ = engine
                            .event_tx()
                            .send_join(uuid, username.clone(), entity_id, position, join_properties);
                        // Join-Meldung an alle Spieler (inkl. des beitretenden Spielers)
                        let _ = engine.event_tx().send_chat(uuid, username, "ist dem Spiel beigetreten.".to_string());
                    }
                }

                if ctx.protocol_state == ConnectionState::Closed {
                    break;
                }
            }
            _ = keep_alive.tick() => {
                if ctx.protocol_state == ConnectionState::Play {
                    keep_alive_id += 1;
                    send_payload(&mut socket, &mut ctx, 0x23, &keep_alive_id.to_be_bytes()).await?;
                }
            }
            event = async {
                if let Some(rx) = &mut event_rx {
                    rx.recv().await
                } else {
                    std::future::pending().await
                }
            } => {
                if let Ok(player_event) = event {
                    handle_player_event(&mut socket, &mut ctx, player_event).await?;
                }
            }
        };
        }
        Ok(())
    }.await;

    // Cleanup on disconnect - lauft IMMER, auch wenn handle_connection
    // wegen eines Fehlers mit "?" vorzeitig zuruckkehrt.
    cleanup_connection(&ctx, &engine);

    loop_result
}

/// System Chat erwartet eine JSON-Textkomponente, keinen reinen Text.
fn chat_json(username: &str, message: &str) -> String {
    serde_json::json!({ "text": format!("<{}> {}", username, message) }).to_string()
}

/// Räumt eine Verbindung auf: Spieler entfernen und Leave-Event senden.
/// Läuft am Ende jeder Verbindung, unabhängig davon, ob sie sauber oder
/// durch einen Fehler beendet wurde.
fn cleanup_connection(ctx: &ConnectionCtx, engine: &EngineManager) {
    if let Some(uuid) = ctx.own_uuid {
        let own_entity_id = ctx.own_entity_id.unwrap_or(0);
        // Nur entfernen wenn der gespeicherte Eintrag noch dieser Verbindung
        // gehoert (gleiche entity_id). Bei erneutem Joinn derselben UUID hat
        // die neue Verbindung einen anderen entity_id und darf nicht entfernt
        // werden, wenn die alte Verbindung aufraeumt.
        let should_remove = {
            let pm = engine.player_manager();
            pm.get_player(&uuid)
                .map(|p| p.entity_id == own_entity_id)
                .unwrap_or(false)
        };
        if should_remove {
            // Letzte Position speichern (auch bei Abbruch oder Fehlern).
            let last_pos = {
                let pm = engine.player_manager();
                pm.get_player(&uuid).map(|p| p.position)
            };
            if let Some(pos) = last_pos {
                let mut player_state = engine.player_state();
                player_state.set_position(&uuid, &pos);
                if let Err(e) = player_state.save() {
                    warn!(
                        "Spielerposition für {} konnte nicht gespeichert werden: {}",
                        uuid, e
                    );
                }
            }
            engine.player_manager().remove_player(&uuid);
        }
        let _ = engine.event_tx().send_leave(uuid, own_entity_id);
        if let Some(username) = ctx.own_username.clone() {
            let _ = engine.event_tx().send_chat(uuid, username, "hat das Spiel verlassen.".to_string());
        }
    }
}

/// Wandelt einen Winkel in Grad (0..360) in ein Minecraft-Byte (0..255) um.
fn angle_to_byte(deg: f32) -> u8 {
    (deg.rem_euclid(360.0) * 256.0 / 360.0) as u8
}

/// Deterministische Offline-Spieler-UUID (stabil pro Username), sodass ein
/// erneut joinnender Offline-Client seine gespeicherte Position wiederbekommt.
fn offline_player_uuid(username: &str) -> Uuid {
    use sha1::{Digest, Sha1};
    let digest = Sha1::digest(format!("OfflinePlayer:{username}").as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0F) | 0x50; // Version 5 (SHA-1 basiert)
    bytes[8] = (bytes[8] & 0x3F) | 0x80; // RFC 4122-Variante
    Uuid::from_bytes(bytes)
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
                        engine.config().protocol_version, hs.protocol_version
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
                    let pong = crate::protocol::versions::v1_20_1::registry::build_status_pong(ping.payload);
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

                    // Server-ID Hash bilden: SHA1(server_id || shared_secret || oeffentlicher Schlüssel DER),
                    // ausgegeben im Minecraft-Format (signierte Hex-Zahl, Zweierkomplement).
                    // server_id muss exakt der aus dem EncryptionRequest sein (hier: leere Zeichenkette).
                    let server_id = "";
                    let public_key_der = {
                        let auth_guard = engine.authenticator();
                        let auth = auth_guard.as_ref().unwrap();
                        auth.public_key_der()
                    };
                    let server_id_hash =
                        compute_server_id_hash(server_id, &shared_secret, &public_key_der);

                    // Mojang Session-Server IMMER zuerst abfragen (auch bei Loopback).
                    // Nur wenn die Prüfung fehlschlaegt UND die Verbindung von
                    // 127.0.0.1 kommt, darf offline gejoint werden (Testbot).
                    let username = ctx.username.take().unwrap_or_else(|| "Unknown".to_string());
                    let peer_ip = socket.peer_addr()?.ip();
                    let is_localhost = peer_ip.is_loopback();

                    let (mojang_uuid, mojang_name, player_properties, is_online) =
                        match fetch_mojang_profile(&username, &server_id_hash).await {
                            Ok(profile) => {
                                let uuid = Uuid::parse_str(&profile.id)
                                    .unwrap_or_else(|_| Uuid::new_v4());
                                let props: Vec<Property> = profile
                                    .properties
                                    .into_iter()
                                    .map(|p| Property {
                                        name: p.name,
                                        value: p.value,
                                        is_signed: p.signature.is_some(),
                                        signature: p.signature,
                                    })
                                .collect();
                                info!(
                                    "Spieler {} online (Mojang), uuid={}, {} properties",
                                    username, uuid, props.len()
                                );
                                (uuid, profile.name, props, true)
                            }
                            Err(e) if is_localhost => {
                                warn!(
                                    "Mojang-Prüfung fehlgeschlagen für {} (Loopback), erlaube offline-join: {}",
                                    username, e
                                );
                                (offline_player_uuid(&username), username.clone(), Vec::new(), false)
                            }
                            Err(e) => {
                                let reason = format!(
                                    "Authentifizierung fehlgeschlagen: {}",
                                    e
                                );
                                let mut payload = BytesMut::new();
                                let kick = DisconnectPacket { reason };
                                kick.encode(&mut payload)?;
                                let _ = send_payload(
                                    socket,
                                    ctx,
                                    DisconnectPacket::PACKET_ID_LOGIN,
                                    &payload,
                                )
                                .await;
                                return Err(e);
                            }
                        };

                    if !is_online {
                        info!(
                            "Spieler {} offline gejoint, uuid={}, 0 properties",
                            mojang_name, mojang_uuid
                        );
                    }

                    // Spieler-Session anlegen (Guard vor await freigeben).
                    // add_player_with_profile speichert einen Klon, bevor es den
                    // Spieler zurueckgibt; deshalb werden die Mutierungen unten auf
                    // den gespeicherten Eintrag ubertragen.
                    let player_uuid = {
                        let mut player_mgr = engine.player_manager();
                        let mut player = player_mgr
                            .add_player_with_profile(
                                mojang_name.clone(),
                                mojang_uuid,
                                player_properties.clone(),
                            )?;
                        player.set_authenticated();
                        player.set_encrypted();
                        player.set_gamemode(GameMode::Creative);
                        player.uuid
                    };
                    let player_entity_id = {
                        let pm = engine.player_manager();
                        pm.get_player(&player_uuid)
                            .map(|p| p.entity_id)
                            .expect("spieler appena eingefuegt")
                    };
                    {
                        let mut pm = engine.player_manager();
                        if let Some(p) = pm.get_player_mut(&player_uuid) {
                            p.set_authenticated();
                            p.set_encrypted();
                            p.set_gamemode(GameMode::Creative);
                        }
                    }
                    let player_username = mojang_name;
                    ctx.uuid = Some(player_uuid.to_string());
                    ctx.own_uuid = Some(player_uuid);
                    ctx.own_username = Some(player_username.clone());
                    ctx.own_entity_id = Some(player_entity_id);

                    info!(
                        "Player authenticated: {} (uuid={}, entity_id={})",
                        player_username, player_uuid, player_entity_id
                    );

                    // Login Success senden (S→C) mit Skin-Properties
                    let mut success_payload = BytesMut::new();
                    let success = LoginSuccessPacket {
                        uuid: player_uuid,
                        username: player_username.clone(),
                        properties: player_properties,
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

                    // Letzte gespeicherte Position laden, sonst Weltspawn.
                    // Sicheren Spawn berechnen (fester Block an Füßen/Kopf → nach oben).
                    let world_spawn = {
                        let world_mgr = engine.world_manager();
                        world_mgr.get_spawn_position()
                    };
                    let spawn_pos = resolve_spawn_position(engine, world_spawn);
                    let stored_pos = {
                        let player_state = engine.player_state();
                        player_state.position(&player_uuid)
                    };
                    let actual_pos = match stored_pos {
                        Some(stored) => resolve_spawn_position(engine, stored),
                        None => spawn_pos,
                    };

                    match &stored_pos {
                        Some(p) => info!(
                            "Spieler {} geladene Position: x={:.1} y={:.1} z={:.1} yaw={:.1} pitch={:.1}",
                            player_username, p.x, p.y, p.z, p.yaw, p.pitch
                        ),
                        None => info!(
                            "Spieler {} keine gespeicherte Position, verwende Weltspawn",
                            player_username
                        ),
                    }
                    info!(
                        "Spieler {} tatsaechliche Spawn-Position: x={:.1} y={:.1} z={:.1} yaw={:.1} pitch={:.1}",
                        player_username,
                        actual_pos.x,
                        actual_pos.y,
                        actual_pos.z,
                        actual_pos.yaw,
                        actual_pos.pitch
                    );

                    // Position im PlayerManager merken (wird beim Trennen gespeichert).
                    {
                        let mut player_mgr = engine.player_manager();
                        let _ = player_mgr.update_position(&player_uuid, actual_pos);
                    }
                    ctx.current_chunk = Some(ChunkCoord::from_block_pos(
                        actual_pos.x as i32,
                        actual_pos.z as i32,
                    ));

                    // Initiale Play-Pakete senden (JoinGame, SpawnPosition, PlayerPositionAndLook)
                    send_initial_play_packets(socket, ctx, &engine, spawn_pos, actual_pos).await?;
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
                }
                DecodedPacket::PlayerPosition(pos) => {
                    // Bewegung ignorieren, bis der Client den Teleport mit der
                    // passenden teleport_id bestätigt hat (sonst spawnnt er in
                    // noch nicht geladenen Chunks und bleibt stecken).
                    if ctx.pending_teleport_id.is_some() {
                        return Ok(());
                    }
                    // Erste 10 Client-Positionen nach dem Join loggen.
                    if ctx.join_position_log_count < 10 {
                        ctx.join_position_log_count += 1;
                        info!(
                            "Client-Position nach Join #{}: x={:.1} y={:.1} z={:.1}",
                            ctx.join_position_log_count, pos.x, pos.y, pos.z
                        );
                    }
                    let new_chunk = ChunkCoord::from_block_pos(pos.x.floor() as i32, pos.z.floor() as i32);
                    if ctx.current_chunk != Some(new_chunk) {
                        ctx.current_chunk = Some(new_chunk);
                        send_chunks_around(socket, ctx, &engine).await?;
                    }
                    // Update position and broadcast move (bewahre bestehende yaw/pitch auf)
                    if let Some(uuid) = ctx.own_uuid {
                        let position = {
                            let pm = engine.player_manager();
                            let p = pm.get_player(&uuid).unwrap();
                            Position {
                                x: pos.x,
                                y: pos.y,
                                z: pos.z,
                                yaw: p.position.yaw,
                                pitch: p.position.pitch,
                                on_ground: pos.on_ground,
                            }
                        };
                        engine.player_manager().update_position(&uuid, position);
                        let _ = engine.event_tx().send_move(uuid, ctx.own_entity_id.unwrap_or(0), position);
                    }
                }
                DecodedPacket::PlayerPositionAndRotation(pos) => {
                    // Bewegung ignorieren, bis der Client den Teleport mit der
                    // passenden teleport_id bestätigt hat.
                    if ctx.pending_teleport_id.is_some() {
                        return Ok(());
                    }
                    // Erste 10 Client-Positionen nach dem Join loggen.
                    if ctx.join_position_log_count < 10 {
                        ctx.join_position_log_count += 1;
                        info!(
                            "Client-Position nach Join #{}: x={:.1} y={:.1} z={:.1} yaw={:.1} pitch={:.1}",
                            ctx.join_position_log_count, pos.x, pos.y, pos.z, pos.yaw, pos.pitch
                        );
                    }
                    let new_chunk = ChunkCoord::from_block_pos(pos.x.floor() as i32, pos.z.floor() as i32);
                    if ctx.current_chunk != Some(new_chunk) {
                        ctx.current_chunk = Some(new_chunk);
                        send_chunks_around(socket, ctx, &engine).await?;
                    }
                    // Update position and broadcast move
                    if let Some(uuid) = ctx.own_uuid {
                        let position = Position {
                            x: pos.x,
                            y: pos.y,
                            z: pos.z,
                            yaw: pos.yaw,
                            pitch: pos.pitch,
                            on_ground: pos.on_ground,
                        };
                        engine.player_manager().update_position(&uuid, position);
                        let _ = engine.event_tx().send_move(uuid, ctx.own_entity_id.unwrap_or(0), position);
                    }
                }
                DecodedPacket::PlayerRotation(pos) => {
                    // Update rotation and broadcast move
                    if let Some(uuid) = ctx.own_uuid {
                        if let Some(player) = engine.player_manager().get_player_mut(&uuid) {
                            player.position.yaw = pos.yaw;
                            player.position.pitch = pos.pitch;
                            player.position.on_ground = pos.on_ground;
                            let position = player.position;
                            let _ = engine.event_tx().send_move(uuid, ctx.own_entity_id.unwrap_or(0), position);
                        }
                    }
                }
                DecodedPacket::ChatMessage(chat) => {
                    // Chat-Nachricht des Spielers an alle (inkl. ihm selbst) als System-Chat
                    if let (Some(uuid), Some(username)) = (ctx.own_uuid, ctx.own_username.clone()) {
                        let _ = engine.event_tx().send_chat(uuid, username, chat.message.clone());
                    }
                }
                DecodedPacket::UseItem(use_item) => {
                    // Arm-Auslenkung / Schwert-Schwing an alle anderen Spieler melden
                    if let (Some(uuid), Some(entity_id)) = (ctx.own_uuid, ctx.own_entity_id) {
                        let _ = engine.event_tx().send_swing_arm(uuid, entity_id, use_item.hand);
                    }
                }
                DecodedPacket::PlayerAction(action) => {
                    // Blockabbau im Kreativmodus: status 0 = abbauen beginnen.
                    if action.status != 0 {
                        return Ok(());
                    }
                    let is_creative = {
                        let pm = engine.player_manager();
                        pm.get_player(&ctx.own_uuid.unwrap_or_default())
                            .map(|p| p.gamemode == GameMode::Creative)
                            .unwrap_or(false)
                    };
                    if !is_creative {
                        return Ok(());
                    }
                    let (x, y, z) = unpack_position(action.position);
                    let pos = (x, y, z);

                    // Alten State ermitteln (RAM-Vorrat, dann Speicher, sonst Luft).
                    let old_state = {
                        let store = engine.block_changes();
                        store.get(pos).unwrap_or_else(|| block_state_at(engine, x, y, z))
                    };

                    // Änderung im RAM speichern (Luft = 0).
                    {
                        let mut store = engine.block_changes();
                        store.set(pos, 0);
                    }

                    // Dem abbauenden Spieler IMMER die Sequence bestaetigen.
                    let mut ack_payload = BytesMut::new();
                    AcknowledgeBlockChangePacket { sequence: action.sequence }
                        .encode(&mut ack_payload)?;
                    send_payload(
                        socket,
                        ctx,
                        AcknowledgeBlockChangePacket::PACKET_ID,
                        &ack_payload,
                    )
                    .await?;

                    // Änderung an alle (Block Update) und an die Anderen (World Event) via Event.
                    let digger_uuid = ctx.own_uuid.expect("own_uuid im Play-Zustand gesetzt");
                    let _ = engine
                        .event_tx()
                        .send_block_broken(digger_uuid, pos, old_state, 0);
                }
                DecodedPacket::EntityAction(entity_action) => {
                    // Schleichen / Stehen an alle anderen Spieler melden
                    if let (Some(uuid), Some(entity_id)) = (ctx.own_uuid, ctx.own_entity_id) {
                        let sneaking = entity_action.action_id == 0;
                        if let Some(player) = engine.player_manager().get_player_mut(&uuid) {
                            player.set_sneaking(sneaking);
                        }
                        let _ = engine.event_tx().send_entity_action(uuid, entity_id, entity_action.action_id);
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }

    Ok(())
}

/// Sendet die initialen Play-Pakete in der Reihenfolge:
/// JoinGame -> PlayerInfoUpdate (selbst mit Skin) -> Center Chunk ->
/// 3x3 Chunks -> Positionspaket -> SpawnPosition -> restliche Chunks (innen nach aussen).
async fn send_initial_play_packets(
    socket: &mut tokio::net::TcpStream,
    ctx: &mut ConnectionCtx,
    engine: &crate::EngineManager,
    spawn_pos: Position,
    player_pos: Position,
) -> Result<()> {
    use crate::protocol::versions::v1_20_1::packets::{
        JoinGamePacket, SpawnPositionPacket, PlayerPositionAndLookPacket,
        PlayerInfoUpdatePacket, PlayerInfoEntry, GameProfile,
    };
    use bytes::BytesMut;

    let player_entity_id = ctx.entity_id.unwrap_or(1);
    let max_players = engine.config().max_players;
    let view_distance = engine.config().view_distance;
    let uuid = ctx.own_uuid.expect("own_uuid gesetzt nach Login");
    let username = ctx.own_username.clone().unwrap_or_default();

    let gamemode = {
        let pm = engine.player_manager();
        pm.get_player(&uuid).map(|p| p.gamemode as i32).unwrap_or(0)
    };

    // 1. JoinGame
    let mut join_payload = BytesMut::new();
    let join = JoinGamePacket::new_overworld(player_entity_id, max_players, view_distance, gamemode as u8);
    join.encode(&mut join_payload)?;
    info!("Sending JoinGame packet ({} bytes)", join_payload.len());
    send_payload(socket, ctx, JoinGamePacket::PACKET_ID, &join_payload).await?;
    info!("JoinGame sent successfully");

    // 2. Player Info Update fuer mich selbst mit Skin-Properties
    let properties = {
        let pm = engine.player_manager();
        pm.get_player(&uuid).map(|p| p.properties.clone()).unwrap_or_default()
    };
    let mut info_payload = BytesMut::new();
    let info_packet = PlayerInfoUpdatePacket {
        action: 0x09,
        entries: vec![PlayerInfoEntry {
            uuid,
            profile: Some(GameProfile {
                name: username.clone(),
                properties,
            }),
            gamemode: Some(gamemode),
            listed: Some(true),
            latency: Some(0),
            display_name: None,
        }],
    };
    info_packet.encode(&mut info_payload)?;
    send_payload(socket, ctx, PlayerInfoUpdatePacket::PACKET_ID, &info_payload).await?;
    info!("Player Info Update fuer selbst gesendet");

    // 3. Player Abilities (Kreativmodus: fliegen, unverwundbar)
    let mut abilities_payload = BytesMut::new();
    let abilities = AbilitiesPacket {
        flags: 0x0D,
        flying_speed: 0.05,
        walking_speed: 0.1,
    };
    abilities.encode(&mut abilities_payload)?;
    send_payload(socket, ctx, AbilitiesPacket::PACKET_ID, &abilities_payload).await?;
    info!("Player Abilities gesendet");

    // 3. Center Chunk setzen
    let center = ChunkCoord::from_block_pos(player_pos.x as i32, player_pos.z as i32);
    ctx.current_chunk = Some(center);
    send_center_chunk(socket, ctx).await?;

    // 4. Nur die 3x3 Chunks um die Position senden
    send_chunks_in_radius(socket, ctx, engine, center, 1).await?;

    // 5. Positionspaket senden (Client bestaetigt mit TeleportConfirm)
    let teleport_id = 1;
    ctx.pending_teleport_id = Some(teleport_id);
    let mut position_payload = BytesMut::new();
    let position = PlayerPositionAndLookPacket {
        x: player_pos.x,
        y: player_pos.y,
        z: player_pos.z,
        yaw: player_pos.yaw,
        pitch: player_pos.pitch,
        flags: 0,
        teleport_id,
    };
    position.encode(&mut position_payload)?;
    send_payload(
        socket,
        ctx,
        PlayerPositionAndLookPacket::PACKET_ID,
        &position_payload,
    )
    .await?;

    // 6. SpawnPosition (schliesst in 1.20.1 den Ladebildschirm)
    info!("Spawn position: x={} y={} z={}", spawn_pos.x, spawn_pos.y, spawn_pos.z);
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

    // 7. Alle uebrigen Chunks im View Distance, innen nach aussen
    send_remaining_chunks(socket, ctx, engine).await?;

    Ok(())
}

/// Sendet das Center Chunk Paket (0x4E).
async fn send_center_chunk(
    socket: &mut tokio::net::TcpStream,
    ctx: &mut ConnectionCtx,
) -> Result<()> {
    let Some(center) = ctx.current_chunk else {
        return Ok(());
    };
    let mut payload = BytesMut::new();
    codec::write_varint(&mut payload, center.x);
    codec::write_varint(&mut payload, center.z);
    send_payload(socket, ctx, 0x4E, &payload).await?;
    Ok(())
}

/// Sendet Map-Chunks im Radius um den Center-Chunk und markiert sie als gesendet.
async fn send_chunks_in_radius(
    socket: &mut tokio::net::TcpStream,
    ctx: &mut ConnectionCtx,
    engine: &crate::EngineManager,
    center: ChunkCoord,
    radius: i32,
) -> Result<()> {
    let has_world = engine.storage().world_path().join("region").is_dir();
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            let (x, z) = (center.x + dx, center.z + dz);
            if ctx.sent_chunks.insert((x, z)) {
                send_map_chunk(socket, ctx, engine, x, z, has_world).await?;
            }
        }
    }
    Ok(())
}

/// Sendet alle restlichen Chunks im View Distance, innen nach aussen,
/// und markiert sie als gesendet.
async fn send_remaining_chunks(
    socket: &mut tokio::net::TcpStream,
    ctx: &mut ConnectionCtx,
    engine: &crate::EngineManager,
) -> Result<()> {
    let Some(center) = ctx.current_chunk else {
        return Ok(());
    };
    let vd = engine.config().view_distance;
    let has_world = engine.storage().world_path().join("region").is_dir();

    // Alle noch nicht gesendeten Chunks sammeln und nach Entfernung sortieren (innen nach aussen)
    let mut to_send: Vec<(i32, i32, i32)> = Vec::new();
    for x in center.x - vd..=center.x + vd {
        for z in center.z - vd..=center.z + vd {
            if !ctx.sent_chunks.contains(&(x, z)) {
                let dist = (x - center.x).abs().max((z - center.z).abs());
                to_send.push((x, z, dist));
            }
        }
    }
    to_send.sort_by_key(|&(_, _, dist)| dist);

    for (x, z, _) in to_send {
        if ctx.sent_chunks.insert((x, z)) {
            send_map_chunk(socket, ctx, engine, x, z, has_world).await?;
        }
    }
    Ok(())
}

/// Laedt und sendet einen einzelnen Map-Chunk.
async fn send_map_chunk(
    socket: &mut tokio::net::TcpStream,
    ctx: &mut ConnectionCtx,
    engine: &crate::EngineManager,
    x: i32,
    z: i32,
    has_world: bool,
) -> Result<()> {
    // Der Storage-Guard endet vor dem naechsten await
    let loaded = engine.storage().load_chunk(ChunkCoord::new(x, z));
    // Block-Änderungen (RAM) synchron anwenden; Guard vor dem await fallen lassen.
    let data = {
        let store = engine.block_changes();
        match loaded {
            Ok(Some(nbt)) => nbt_chunk::encode_world_chunk(x, z, &nbt, &store).unwrap_or_else(|e| {
                warn!("Chunk {},{} nicht lesbar: {}", x, z, e);
                nbt_chunk::encode_air_chunk(x, z, &store)
            }),
            Ok(None) if has_world => nbt_chunk::encode_air_chunk(x, z, &store),
            Ok(None) => nbt_chunk::encode_flat_chunk(x, z, &store),
            Err(e) => {
                warn!("Chunk {},{} Lesefehler: {}", x, z, e);
                nbt_chunk::encode_air_chunk(x, z, &store)
            }
        }
    };
    let mut payload = BytesMut::new();
    MapChunkPacket { data }.encode(&mut payload)?;
    send_payload(socket, ctx, MapChunkPacket::PACKET_ID, &payload).await?;
    Ok(())
}

/// Gibt die Blockstate-ID an einer Weltposition aus dem Speicher zurück (0 = Luft/unknown).
fn block_state_at(engine: &crate::EngineManager, x: i32, y: i32, z: i32) -> u32 {
    let coord = ChunkCoord::from_block_pos(x, z);
    let nbt = engine.storage().load_chunk(coord).ok().flatten();
    let Some(nbt) = nbt else { return 0 };
    nbt_chunk::block_state_at(&nbt, x, y, z).unwrap_or(0)
}

/// Berechnet die sichere Spawn-Position für eine übergebene Position.
/// Lädt Center-Chunk und alle 8 Nachbarn, prüft die volle Spieler-Hitbox
/// (x±0.3, z±0.3, Höhe 1.8) über Chunk-Grenzen hinweg.
fn resolve_spawn_position(engine: &crate::EngineManager, pos: Position) -> Position {
    let center = ChunkCoord::from_block_pos(pos.x.floor() as i32, pos.z.floor() as i32);

    // Center-Chunk plus alle 8 Nachbarn laden für Hitbox-Prüfung über Chunk-Grenzen
    let mut columns: Vec<(ChunkCoord, nbt_chunk::Column)> = Vec::new();
    let store = engine.block_changes();
    for dx in -1..=1 {
        for dz in -1..=1 {
            let coord = ChunkCoord::new(center.x + dx, center.z + dz);
            if let Some(nbt) = engine.storage().load_chunk(coord).ok().flatten() {
                if let Ok(mut column) = nbt_chunk::Column::from_nbt(&nbt) {
                    store.apply_to_column(&mut column, coord.x, coord.z);
                    columns.push((coord, column));
                }
            }
        }
    }

    let safe_y = nbt_chunk::safe_spawn_y_multi(
        &columns,
        pos.x.floor() as i32,
        pos.y.floor() as i32,
        pos.z.floor() as i32,
    );
    Position {
        x: pos.x,
        y: safe_y as f64,
        z: pos.z,
        yaw: pos.yaw,
        pitch: pos.pitch,
        on_ground: true,
    }
}

/// Sendet Center-Chunk und alle noch nicht gesendeten Chunks im Umkreis.
async fn send_chunks_around(
    socket: &mut tokio::net::TcpStream,
    ctx: &mut ConnectionCtx,
    engine: &crate::EngineManager,
) -> Result<()> {
    let Some(center) = ctx.current_chunk else {
        return Ok(());
    };

    // Set Center Chunk (0x4E): sonst verwirft der Client Chunks ausserhalb des Startbereichs
    let mut payload = BytesMut::new();
    codec::write_varint(&mut payload, center.x);
    codec::write_varint(&mut payload, center.z);
    send_payload(socket, ctx, 0x4E, &payload).await?;

    let vd = engine.config().view_distance;
    // Entfernte Chunks vergessen, der Client entlaedt sie selbst
    ctx.sent_chunks
        .retain(|&(x, z)| (x - center.x).abs() <= vd && (z - center.z).abs() <= vd);

    let has_world = engine.storage().world_path().join("region").is_dir();

    for x in center.x - vd..=center.x + vd {
        for z in center.z - vd..=center.z + vd {
            if ctx.sent_chunks.insert((x, z)) {
                send_map_chunk(socket, ctx, engine, x, z, has_world).await?;
            }
        }
    }
    Ok(())
}

/// Sendet alle existierenden Spieler an den neuen Spieler (PlayerInfoUpdate + NamedEntitySpawn).
/// Der eigene Spieler wird uebersprungen, da sein PlayerInfoUpdate bereits in den
/// initialen Paketen gesendet wurde (kein doppelter Eintrag).
async fn send_existing_players(
    socket: &mut tokio::net::TcpStream,
    ctx: &mut ConnectionCtx,
    engine: &crate::EngineManager,
) -> Result<()> {
    let players = {
        let player_mgr = engine.player_manager();
        player_mgr.get_all_players()
    };

    for player in players {
        // Eigener Spieler ueberspringen: PlayerInfoUpdate wurde bereits in den
        // initialen Paketen gesendet (kein doppelter Eintrag).
        if Some(player.uuid) == ctx.own_uuid {
            continue;
        }

        // PlayerInfoUpdate: add_player (action = 0x01)
        let mut info_payload = BytesMut::new();
        let info_packet = PlayerInfoUpdatePacket {
            action: 0x09,
            entries: vec![PlayerInfoEntry {
                uuid: player.uuid,
                profile: Some(GameProfile {
                    name: player.username.clone(),
                    properties: player.properties.clone(),
                }),
                gamemode: Some(player.gamemode as i32),
                listed: Some(true),
                latency: Some(0),
                display_name: None,
            }],
        };
        info_packet.encode(&mut info_payload)?;
        send_payload(socket, ctx, PlayerInfoUpdatePacket::PACKET_ID, &info_payload).await?;

        // NamedEntitySpawn
        let mut spawn_payload = BytesMut::new();
        let spawn_packet = NamedEntitySpawnPacket {
            entity_id: player.entity_id,
            player_uuid: player.uuid,
            x: player.position.x,
            y: player.position.y,
            z: player.position.z,
            yaw: angle_to_byte(player.position.yaw) as i8,
            pitch: angle_to_byte(player.position.pitch) as i8,
        };
        spawn_packet.encode(&mut spawn_payload)?;
        send_payload(socket, ctx, NamedEntitySpawnPacket::PACKET_ID, &spawn_payload).await?;

        // Entity Metadaten: Index 17 (zweite Skin-Schicht) + Index 0 (Schleichen-Flag) + Index 6 (Pose)
        let mut meta_payload = BytesMut::new();
        SetEntityMetadataPacket::with_byte(player.entity_id, 17, 0x7F)
            .encode(&mut meta_payload)?;
        send_payload(socket, ctx, SetEntityMetadataPacket::PACKET_ID, &meta_payload).await?;

        let mut meta_payload2 = BytesMut::new();
        let flags: u8 = if player.sneaking { 0x02 } else { 0x00 };
        let pose: i32 = if player.sneaking { 5 } else { 0 };
        let meta_packet = SetEntityMetadataPacket {
            entity_id: player.entity_id,
            metadata: vec![
                EntityMetadataEntry {
                    index: 0,
                    metadata_type: 0,
                    value: EntityMetadataValue::Byte(flags),
                },
                EntityMetadataEntry {
                    index: 6,
                    metadata_type: 20,
                    value: EntityMetadataValue::VarInt(pose),
                },
            ],
        };
        meta_packet.encode(&mut meta_payload2)?;
        send_payload(socket, ctx, SetEntityMetadataPacket::PACKET_ID, &meta_payload2).await?;

        ctx.known_players.insert(player.uuid);
    }

    Ok(())
}

/// Verarbeitet PlayerEvent und sendet entsprechende Pakete an den Client.
async fn handle_player_event(
    socket: &mut tokio::net::TcpStream,
    ctx: &mut ConnectionCtx,
    event: PlayerEvent,
) -> Result<()> {
    let engine = ctx.engine.as_ref().expect("engine muss gesetzt sein").clone();

    // Ignore events for self (außer Chat: der Absender soll seine eigene Nachricht lesen)
    if let Some(own_uuid) = ctx.own_uuid {
        match &event {
            PlayerEvent::Join { uuid, .. } | PlayerEvent::Move { uuid, .. } | PlayerEvent::Leave { uuid, .. }
            | PlayerEvent::SwingArm { uuid, .. } | PlayerEvent::EntityAction { uuid, .. } => {
                if *uuid == own_uuid {
                    return Ok(());
                }
            }
            _ => {}
        }
    }
    match event {
        PlayerEvent::Join { uuid, username, entity_id, position, .. } => {
            // PlayerInfoUpdate: add_player
            let mut info_payload = BytesMut::new();
            let info_packet = PlayerInfoUpdatePacket {
                action: 0x09,
                entries: vec![PlayerInfoEntry {
                    uuid,
                    profile: Some(GameProfile {
                        name: username,
                        properties: Vec::new(),
                    }),
                    gamemode: Some(0),
                    listed: Some(true),
                    latency: Some(0),
                    display_name: None,
                }],
            };
            info_packet.encode(&mut info_payload)?;
            send_payload(socket, ctx, PlayerInfoUpdatePacket::PACKET_ID, &info_payload).await?;

            // NamedEntitySpawn
            let mut spawn_payload = BytesMut::new();
            let spawn_packet = NamedEntitySpawnPacket {
                entity_id,
                player_uuid: uuid,
                x: position.x,
                y: position.y,
                z: position.z,
                yaw: angle_to_byte(position.yaw) as i8,
                pitch: angle_to_byte(position.pitch) as i8,
            };
            spawn_packet.encode(&mut spawn_payload)?;
            send_payload(socket, ctx, NamedEntitySpawnPacket::PACKET_ID, &spawn_payload).await?;

            // Entity Metadaten: Index 17 (zweite Skin-Schicht)
            let mut meta_payload = BytesMut::new();
            SetEntityMetadataPacket::with_byte(entity_id, 17, 0x7F)
                .encode(&mut meta_payload)?;
            send_payload(socket, ctx, SetEntityMetadataPacket::PACKET_ID, &meta_payload).await?;

            // Entity Metadaten: Index 0 (Schleichen-Flag) + Index 6 (Pose)
            let mut meta_payload2 = BytesMut::new();
            let flags: u8 = 0x00;
            let pose: i32 = 0;
            let meta_packet = SetEntityMetadataPacket {
                entity_id,
                metadata: vec![
                    EntityMetadataEntry {
                        index: 0,
                        metadata_type: 0,
                        value: EntityMetadataValue::Byte(flags),
                    },
                    EntityMetadataEntry {
                        index: 6,
                        metadata_type: 20,
                        value: EntityMetadataValue::VarInt(pose),
                    },
                ],
            };
            meta_packet.encode(&mut meta_payload2)?;
            send_payload(socket, ctx, SetEntityMetadataPacket::PACKET_ID, &meta_payload2).await?;

            ctx.known_players.insert(uuid);
        }
        PlayerEvent::Move { uuid, entity_id, position } => {
            if !ctx.known_players.contains(&uuid) {
                return Ok(());
            }

            let yaw_byte = angle_to_byte(position.yaw) as i8;
            let pitch_byte = angle_to_byte(position.pitch) as i8;

            // EntityTeleport
            let mut teleport_payload = BytesMut::new();
            let teleport_packet = EntityTeleportPacket {
                entity_id,
                x: position.x,
                y: position.y,
                z: position.z,
                yaw: yaw_byte,
                pitch: pitch_byte,
                on_ground: position.on_ground,
            };
            teleport_packet.encode(&mut teleport_payload)?;
            send_payload(socket, ctx, EntityTeleportPacket::PACKET_ID, &teleport_payload).await?;

            // EntityHeadRotation
            let mut head_payload = BytesMut::new();
            let head_packet = EntityHeadRotationPacket {
                entity_id,
                head_yaw: yaw_byte,
            };
            head_packet.encode(&mut head_payload)?;
            send_payload(socket, ctx, EntityHeadRotationPacket::PACKET_ID, &head_payload).await?;
        }
        PlayerEvent::Chat { uuid: _, username, message } => {
            // System-Chat an diese Verbindung. Das Broadcast-Event erreicht alle Verbindungen,
            // inklusive des Absenders, sodass jeder (auch er selbst) die Nachricht liest.
            let content = chat_json(&username, &message);
            let mut payload = BytesMut::new();
            let chat = SystemChatPacket { content, is_action_bar: false };
            chat.encode(&mut payload)?;
            send_payload(socket, ctx, SystemChatPacket::PACKET_ID, &payload).await?;
        }
        PlayerEvent::BlockBroken {
            digger_uuid,
            position,
            old_state,
            new_state,
        } => {
            // Block Update an alle Spieler (inkl. des abbauenden Spielers).
            let packed = pack_position(position.0, position.1, position.2);
            let mut bu_payload = BytesMut::new();
            BlockUpdatePacket {
                position: packed,
                block_id: new_state as i32,
            }
            .encode(&mut bu_payload)?;
            send_payload(socket, ctx, BlockUpdatePacket::PACKET_ID, &bu_payload).await?;

            // World Event (Partikel/Sound) nur an die ANDEREN Spieler.
            if let Some(own) = ctx.own_uuid {
                if own != digger_uuid {
                    let mut we_payload = BytesMut::new();
                    WorldEventPacket {
                        effect_id: 2001,
                        position: packed,
                        data: old_state as i32,
                        global: false,
                    }
                    .encode(&mut we_payload)?;
                    send_payload(socket, ctx, WorldEventPacket::PACKET_ID, &we_payload).await?;
                }
            }

            // Licht neu berechnen und Update Light (0x27) an alle Spieler senden.
            // Alle Mutex-Guards werden vor dem ersten .await Punkt wieder fallengelassen.
            let (x, y, z) = position;
            let chunk_coord = ChunkCoord::from_block_pos(x, z);

            // Geänderte Positionen für diesen Chunk sammeln (Guard scoped)
            let changed_in_chunk: Vec<(i32, i32, i32)> = {
                let store = engine.block_changes();
                store
                    .changed_positions()
                    .into_iter()
                    .filter(|(cx, _, cz)| {
                        let c = ChunkCoord::from_block_pos(*cx, *cz);
                        c == chunk_coord
                    })
                    .collect()
            };

            if !changed_in_chunk.is_empty() {
                // Betroffene Chunks laden (3x3 um den geänderten Block)
                let mut columns: Vec<(ChunkCoord, nbt_chunk::Column)> = Vec::new();
                {
                    let store = engine.block_changes();
                    for dx in -1..=1 {
                        for dz in -1..=1 {
                            let coord =
                                ChunkCoord::new(chunk_coord.x + dx, chunk_coord.z + dz);
                            if let Some(nbt) =
                                engine.storage().load_chunk(coord).ok().flatten()
                            {
                                if let Ok(mut column) =
                                    nbt_chunk::Column::from_nbt(&nbt)
                                {
                                    store.apply_to_column(&mut column, coord.x, coord.z);
                                    columns.push((coord, column));
                                }
                            }
                        }
                    }
                } // store Guard endet hier

                // Block-State-Reader über alle geladenen Chunks
                let get_block_state = |x: i32, y: i32, z: i32| -> u32 {
                    let coord = ChunkCoord::from_block_pos(x, z);
                    columns
                        .iter()
                        .find(|(c, _)| *c == coord)
                        .and_then(|(_, col)| col.block_state_id_at(x, y, z))
                        .unwrap_or(0)
                };

                // Für jeden betroffenen Chunk: Licht neu berechnen und Update Light senden
                for (coord, column) in &columns {
                    let changed_here: Vec<(i32, i32, i32)> = changed_in_chunk
                        .iter()
                        .filter(|(cx, _, cz)| {
                            let c = ChunkCoord::from_block_pos(*cx, *cz);
                            c == *coord
                        })
                        .copied()
                        .collect();

                    if changed_here.is_empty() {
                        continue;
                    }

                    let mut sky = column.sky.clone();
                    let mut block_light = column.block_light.clone();
                    nbt_chunk::recalc_light_impl(
                        &get_block_state,
                        &mut sky,
                        &mut block_light,
                        &changed_here,
                    );

                    // Masken und Arrays für Update Light Paket bauen.
                    // Sky über der höchsten gespeicherten Section = 15 (volles Array),
                    // gleiche Regel wie beim Chunk-Paket.
                    let above = sky.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
                    for light in sky.iter_mut().skip(above) {
                        *light = Some(vec![0xFF; 2048]);
                    }

                    let mut sky_mask: u64 = 0;
                    let mut block_mask: u64 = 0;
                    let mut sky_arrays: Vec<Vec<u8>> = Vec::new();
                    let mut block_arrays: Vec<Vec<u8>> = Vec::new();

                    // Nur Sections mit tatsächlichen Daten in die Maske.
                    // None (unbekannte/nie geladene Sections) in gar keine Maske,
                    // sonst würde der Client sie als schwarz rendern.
                    for (i, s) in sky.iter().enumerate() {
                        if let Some(data) = s {
                            sky_mask |= 1u64 << i;
                            sky_arrays.push(data.clone());
                        }
                    }
                    for (i, b) in block_light.iter().enumerate() {
                        if let Some(data) = b {
                            block_mask |= 1u64 << i;
                            block_arrays.push(data.clone());
                        }
                    }

                    let longs_from_mask = |m: u64| -> Vec<i64> {
                        if m == 0 {
                            Vec::new()
                        } else {
                            vec![m as i64]
                        }
                    };

                    let mut ul_payload = BytesMut::new();
                    UpdateLightPacket {
                        chunk_x: coord.x,
                        chunk_z: coord.z,
                        sky_light_mask: longs_from_mask(sky_mask),
                        block_light_mask: longs_from_mask(block_mask),
                        empty_sky_light_mask: Vec::new(),
                        empty_block_light_mask: Vec::new(),
                        sky_light_arrays: sky_arrays,
                        block_light_arrays: block_arrays,
                    }
                    .encode(&mut ul_payload)?;
                    send_payload(socket, ctx, UpdateLightPacket::PACKET_ID, &ul_payload)
                        .await?;
                }
            }
        }
        PlayerEvent::SwingArm { uuid: _, entity_id, hand: _ } => {
            // Entity Animation (0x04): 0 = Haupthand, 3 = Nebenhand
            let mut anim_payload = BytesMut::new();
            let anim_packet = AnimationPacket { entity_id, animation: 0 };
            anim_packet.encode(&mut anim_payload)?;
            send_payload(socket, ctx, AnimationPacket::PACKET_ID, &anim_payload).await?;
        }
        PlayerEvent::EntityAction { uuid: _, entity_id, action_id } => {
            // Set Entity Metadata (0x52): Index 0 = flags (0x02=schleichen), Index 6 = Pose (5=schleichen, 0=stehen)
            let sneaking = action_id == 0;
            let flags: u8 = if sneaking { 0x02 } else { 0x00 };
            let pose: i32 = if sneaking { 5 } else { 0 };

            let mut meta_payload = BytesMut::new();
            let meta_packet = SetEntityMetadataPacket {
                entity_id,
                metadata: vec![
                    EntityMetadataEntry {
                        index: 0,
                        metadata_type: 0,
                        value: EntityMetadataValue::Byte(flags),
                    },
                    EntityMetadataEntry {
                        index: 6,
                        metadata_type: 20,
                        value: EntityMetadataValue::VarInt(pose),
                    },
                ],
            };
            meta_packet.encode(&mut meta_payload)?;
            send_payload(socket, ctx, SetEntityMetadataPacket::PACKET_ID, &meta_payload).await?;
        }
        PlayerEvent::Leave { uuid, entity_id } => {
            if !ctx.known_players.contains(&uuid) {
                return Ok(());
            }

            // EntityDestroy
            let mut destroy_payload = BytesMut::new();
            let destroy_packet = EntityDestroyPacket {
                entity_ids: vec![entity_id],
            };
            destroy_packet.encode(&mut destroy_payload)?;
            send_payload(socket, ctx, EntityDestroyPacket::PACKET_ID, &destroy_payload).await?;

            // PlayerInfoRemove
            let mut remove_payload = BytesMut::new();
            let remove_packet = PlayerInfoRemovePacket {
                uuids: vec![uuid],
            };
            remove_packet.encode(&mut remove_payload)?;
            send_payload(socket, ctx, PlayerInfoRemovePacket::PACKET_ID, &remove_payload).await?;

            ctx.known_players.remove(&uuid);
        }
    }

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

    debug!("send packet_id=0x{:02x}, len={}", packet_id, payload.len());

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
                    let mut d = &frame_data[..];
                    let data_len = codec::read_varint(&mut d)? as usize;
                    if data_len == 0 {
                        frame_data
                    } else {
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
                debug!("recv packet_id=0x{:02x}, len={}", packet_id, payload.len());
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
    use crate::EngineConfig;

    #[test]
    fn test_chat_json_is_valid_component() {
        let json = chat_json("Alex", r#"sag "hi" \ ok"#);
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["text"], r#"<Alex> sag "hi" \ ok"#);
    }

    #[test]
    fn test_connection_ctx_new() {
        let ctx = ConnectionCtx::new();
        assert_eq!(ctx.protocol_state, ConnectionState::Handshake);
        assert!(ctx.encryption.is_none());
        assert!(!ctx.compression.enabled);
        assert_eq!(ctx.compression.threshold, COMPRESSION_THRESHOLD);
    }

    #[test]
    fn test_cleanup_removes_player_and_sends_leave() {
        let engine = EngineManager::new(EngineConfig::default());
        let mut rx = engine.event_tx().subscribe();

        let uuid = {
            let mut pm = engine.player_manager();
            let player = pm.add_player("CleanupTest".to_string()).unwrap();
            player.uuid
        };
        let own_entity_id = {
            let pm = engine.player_manager();
            pm.get_player(&uuid).unwrap().entity_id
        };
        assert!(engine.player_manager().get_player(&uuid).is_some());

        let mut ctx = ConnectionCtx::new();
        ctx.own_uuid = Some(uuid);
        ctx.own_entity_id = Some(own_entity_id);
        ctx.own_username = Some("CleanupTest".to_string());

        cleanup_connection(&ctx, &engine);

        assert!(engine.player_manager().get_player(&uuid).is_none());

        let event = rx.blocking_recv().unwrap();
        assert!(matches!(event, PlayerEvent::Leave { .. }));
    }
}