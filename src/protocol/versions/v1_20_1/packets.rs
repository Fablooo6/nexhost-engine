//! Packet definitions for protocol version 763 (Minecraft 1.20.1).
//!
//! C→S = Client to Server, S→C = Server to Client.

use crate::biome_map;
use crate::chunk::ChunkCoord;
use crate::error::{EngineError, ProtocolError, Result};
use crate::nbt_chunk::{ParsedChunk, ParsedSection};
use crate::protocol::ConnectionState;
use bytes::{Buf, BufMut, BytesMut};
use serde::Serialize;

/// Handshake packet (C→S, ID 0x00).
#[derive(Debug, Clone)]
pub struct HandshakePacket {
    pub protocol_version: i32,
    pub server_address: String,
    pub server_port: u16,
    pub next_state: i32, // 1 = status, 2 = login
}

impl HandshakePacket {
    pub const PACKET_ID: i32 = 0x00;
    pub const STATE: ConnectionState = ConnectionState::Handshake;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varint(buf, self.protocol_version);
        crate::protocol::codec::write_prefixed_string(buf, &self.server_address);
        buf.put_u16(self.server_port);
        crate::protocol::codec::write_varint(buf, self.next_state);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let protocol_version = crate::protocol::codec::read_varint(data)?;
        let server_address = crate::protocol::codec::read_prefixed_string(data)?;
        let server_port = data.get_u16();
        let next_state = crate::protocol::codec::read_varint(data)?;
        Ok(Self {
            protocol_version,
            server_address,
            server_port,
            next_state,
        })
    }
}

/// Status Request packet (C→S, ID 0x00).
#[derive(Debug, Clone)]
pub struct StatusRequestPacket;

impl StatusRequestPacket {
    pub const PACKET_ID: i32 = 0x00;
    pub const STATE: ConnectionState = ConnectionState::Status;

    pub fn encode(&self, _buf: &mut BytesMut) -> Result<()> {
        Ok(())
    }

    pub fn decode(_data: &mut BytesMut) -> Result<Self> {
        Ok(StatusRequestPacket)
    }
}

/// Status Response packet (S→C, ID 0x00).
#[derive(Debug, Clone, Serialize)]
pub struct StatusResponsePacket {
    pub json: String,
}

impl StatusResponsePacket {
    pub const PACKET_ID: i32 = 0x00;
    pub const STATE: ConnectionState = ConnectionState::Status;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_prefixed_string(buf, &self.json);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let json = crate::protocol::codec::read_prefixed_string(data)?;
        Ok(StatusResponsePacket { json })
    }
}

/// Status Ping packet (C→S, ID 0x01).
#[derive(Debug, Clone)]
pub struct StatusPingPacket {
    pub payload: i64,
}

impl StatusPingPacket {
    pub const PACKET_ID: i32 = 0x01;
    pub const STATE: ConnectionState = ConnectionState::Status;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varlong(buf, self.payload);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let payload = crate::protocol::codec::read_varlong(data)?;
        Ok(StatusPingPacket { payload })
    }
}

/// Status Pong packet (S→C, ID 0x01).
#[derive(Debug, Clone)]
pub struct StatusPongPacket {
    pub payload: i64,
}

impl StatusPongPacket {
    pub const PACKET_ID: i32 = 0x01;
    pub const STATE: ConnectionState = ConnectionState::Status;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varlong(buf, self.payload);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let payload = crate::protocol::codec::read_varlong(data)?;
        Ok(StatusPongPacket { payload })
    }
}

/// Login Start packet (C→S, ID 0x00, before encryption).
#[derive(Debug, Clone)]
pub struct LoginStartPacket {
    pub username: String,
}

impl LoginStartPacket {
    pub const PACKET_ID: i32 = 0x00;
    pub const STATE: ConnectionState = ConnectionState::Login;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_prefixed_string(buf, &self.username);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let username = crate::protocol::codec::read_prefixed_string(data)?;
        Ok(LoginStartPacket { username })
    }
}

/// Encryption Request packet (S→C, ID 0x01).
#[derive(Debug, Clone)]
pub struct EncryptionRequestPacket {
    pub server_id: String,
    pub public_key: Vec<u8>,
    pub verify_token: Vec<u8>,
}

impl EncryptionRequestPacket {
    pub const PACKET_ID: i32 = 0x01;
    pub const STATE: ConnectionState = ConnectionState::Login;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_prefixed_string(buf, &self.server_id);
        crate::protocol::codec::write_varint(buf, self.public_key.len() as i32);
        buf.extend_from_slice(&self.public_key);
        crate::protocol::codec::write_varint(buf, self.verify_token.len() as i32);
        buf.extend_from_slice(&self.verify_token);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let server_id = crate::protocol::codec::read_prefixed_string(data)?;
        let pk_len = crate::protocol::codec::read_varint(data)? as usize;
        if data.remaining() < pk_len {
            return Err(EngineError::from(ProtocolError::UnexpectedEof));
        }
        let public_key = data.copy_to_bytes(pk_len).to_vec();
        let vt_len = crate::protocol::codec::read_varint(data)? as usize;
        if data.remaining() < vt_len {
            return Err(EngineError::from(ProtocolError::UnexpectedEof));
        }
        let verify_token = data.copy_to_bytes(vt_len).to_vec();
        Ok(Self {
            server_id,
            public_key,
            verify_token,
        })
    }
}

/// Encryption Response packet (C→S, ID 0x02).
#[derive(Debug, Clone)]
pub struct EncryptionResponsePacket {
    pub shared_secret: Vec<u8>,
    pub verify_token: Vec<u8>,
}

impl EncryptionResponsePacket {
    pub const PACKET_ID: i32 = 0x02;
    pub const STATE: ConnectionState = ConnectionState::Login;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varint(buf, self.shared_secret.len() as i32);
        buf.extend_from_slice(&self.shared_secret);
        crate::protocol::codec::write_varint(buf, self.verify_token.len() as i32);
        buf.extend_from_slice(&self.verify_token);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let ss_len = crate::protocol::codec::read_varint(data)? as usize;
        if data.remaining() < ss_len {
            return Err(EngineError::from(ProtocolError::UnexpectedEof));
        }
        let shared_secret = data.copy_to_bytes(ss_len).to_vec();
        let vt_len = crate::protocol::codec::read_varint(data)? as usize;
        if data.remaining() < vt_len {
            return Err(EngineError::from(ProtocolError::UnexpectedEof));
        }
        let verify_token = data.copy_to_bytes(vt_len).to_vec();
        Ok(Self {
            shared_secret,
            verify_token,
        })
    }
}

/// Login Success packet (S→C, ID 0x02, after encryption).
/// Ab Protocol 763 (1.20.1) muss Properties enthalten sein (VarInt-Anzahl + Einträge).
#[derive(Debug, Clone, Serialize)]
pub struct LoginSuccessPacket {
    pub uuid: uuid::Uuid,
    pub username: String,
    pub properties: Vec<Property>,
}

/// Eine Eigenschaft des Spielers (z. B. Textures für die Skin).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Property {
    pub name: String,
    pub value: String,
    pub is_signed: bool,
    pub signature: Option<String>,
}

impl LoginSuccessPacket {
    pub const PACKET_ID: i32 = 0x02;
    pub const STATE: ConnectionState = ConnectionState::Login;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        buf.extend_from_slice(self.uuid.as_bytes());
        crate::protocol::codec::write_prefixed_string(buf, &self.username);

        // Properties
        crate::protocol::codec::write_varint(buf, self.properties.len() as i32);
        for prop in &self.properties {
            crate::protocol::codec::write_prefixed_string(buf, &prop.name);
            crate::protocol::codec::write_prefixed_string(buf, &prop.value);
            buf.put_u8(if prop.is_signed { 1 } else { 0 });
            if prop.is_signed {
                if let Some(ref sig) = prop.signature {
                    crate::protocol::codec::write_prefixed_string(buf, sig);
                } else {
                    return Err(crate::error::EngineError::Internal(
                        "Signed property without signature".to_string(),
                    ));
                }
            }
        }

        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        if data.remaining() < 16 {
            return Err(EngineError::from(ProtocolError::UnexpectedEof));
        }
        let uuid_bytes = data.copy_to_bytes(16);
        let mut uuid = [0; 16];
        uuid.copy_from_slice(&uuid_bytes);
        let username = crate::protocol::codec::read_prefixed_string(data)?;

        let prop_count = crate::protocol::codec::read_varint(data)? as usize;
        let mut properties = Vec::new();
        for _ in 0..prop_count {
            let name = crate::protocol::codec::read_prefixed_string(data)?;
            let value = crate::protocol::codec::read_prefixed_string(data)?;
            let is_signed = data.get_u8() != 0;
            let signature = if is_signed {
                Some(crate::protocol::codec::read_prefixed_string(data)?)
            } else {
                None
            };
            properties.push(Property {
                name,
                value,
                is_signed,
                signature,
            });
        }

        Ok(LoginSuccessPacket {
            uuid: uuid::Uuid::from_bytes(uuid),
            username,
            properties,
        })
    }
}

/// Custom Payload packet (S→C, Configuration, ID 0x00).
/// Wird im Configuration-Zustand verwendet, um Registry-Daten (minecraft:registry_data) zu senden.
#[derive(Debug, Clone)]
pub struct CustomPayloadPacket {
    pub channel: String,
    pub data: Vec<u8>,
}

impl CustomPayloadPacket {
    pub const PACKET_ID: i32 = 0x00;
    pub const STATE: ConnectionState = ConnectionState::Configuration;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_prefixed_string(buf, &self.channel);
        crate::protocol::codec::write_varint(buf, self.data.len() as i32);
        buf.extend_from_slice(&self.data);
        Ok(())
    }
}

/// Finish Configuration packet (C→S, Configuration, ID 0x00).
/// Der Client bestätigt, dass die Konfiguration abgeschlossen ist.
#[derive(Debug, Clone)]
pub struct FinishConfigurationPacket;

impl FinishConfigurationPacket {
    pub const PACKET_ID: i32 = 0x00;
    pub const STATE: ConnectionState = ConnectionState::Configuration;

    pub fn encode(&self, _buf: &mut BytesMut) -> Result<()> {
        Ok(())
    }

    pub fn decode(_data: &mut BytesMut) -> Result<Self> {
        Ok(FinishConfigurationPacket)
    }
}

/// Spawn Position packet (0x50, S→C, Play).
/// Sendet die Welt-Spawn-Position an den Client.
#[derive(Debug, Clone)]
pub struct SpawnPositionPacket {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl SpawnPositionPacket {
    pub const PACKET_ID: i32 = 0x50;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        let packed = (((self.x as i64 & 0x3FF_FFFF) << 38)
            | ((self.z as i64 & 0x3FF_FFFF) << 12)
            | (self.y as i64 & 0xFFF)) as u64;
        buf.put_u64(packed);
        buf.put_f32(0.0);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        if data.remaining() < 12 {
            return Err(EngineError::from(ProtocolError::UnexpectedEof));
        }
        let packed = data.get_u64();
        let x = (packed >> 38) as i32;
        let y = (packed & 0xFFF) as i32;
        let z = ((packed >> 12) & 0x3FF_FFFF) as i32;
        let x = if x >= (1 << 25) { x - (1 << 26) } else { x };
        let z = if z >= (1 << 25) { z - (1 << 26) } else { z };
        let _angle = data.get_f32();
        Ok(Self { x, y, z })
    }
}

/// Join Game packet (0x28, S→C, Play).
/// Bestätigt den Join und sendet initiale Spieler-Daten für Minecraft 1.20.1 (Protocol 763).
/// Feld-Reihenfolge laut wiki.vg:
/// Entity ID (i32), Is Hardcore (u8), Gamemode (u8), Previous Gamemode (u8),
/// World Names (VarInt count + Array of Identifier),
/// Dimension Codec (NBT), Dimension Type (NBT),
/// Dimension Name (Identifier String),
/// Hashed Seed (i64),
/// Max Players, View Distance, Simulation Distance (VarInts),
/// Reduced Debug Info, Enable Respawn Screen, Is Debug, Is Flat (u8 booleans),
/// Death Location (bool present + optional Dimension Name String + Long packed BlockPos),
/// Portal Cooldown (VarInt)
#[derive(Debug, Clone)]
pub struct JoinGamePacket {
    pub entity_id: i32,
    pub is_hardcore: bool,
    pub gamemode: u8,
    pub previous_gamemode: u8,
    pub world_names: Vec<String>,
    pub dimension_type: String,
    pub world_name: String,
    pub hashed_seed: i64,
    pub max_players: i32,
    pub view_distance: i32,
    pub simulation_distance: i32,
    pub reduced_debug_info: bool,
    pub enable_respawn_screen: bool,
    pub is_debug: bool,
    pub is_flat: bool,
    pub death_location: Option<(String, i64)>,
    pub portal_cooldown: i32,
}

impl JoinGamePacket {
    pub const PACKET_ID: i32 = 0x28;
    pub const STATE: ConnectionState = ConnectionState::Play;

    /// Erstellt einen Standard-JoinGame-Paket für Overworld.
    pub fn new_overworld(entity_id: i32, max_players: i32, view_distance: i32) -> Self {
        Self {
            entity_id,
            is_hardcore: false,
            gamemode: 0, // Survival
            previous_gamemode: 255, // -1 als u8 (kein vorheriger Gamemode)
            world_names: vec!["minecraft:overworld".to_string()],
            dimension_type: "minecraft:overworld".to_string(),
            world_name: "minecraft:overworld".to_string(),
            hashed_seed: 0,
            max_players,
            view_distance,
            simulation_distance: view_distance,
            reduced_debug_info: false,
            enable_respawn_screen: true,
            is_debug: false,
            is_flat: false,
            death_location: None,
            portal_cooldown: 0,
        }
    }

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        // Entity ID als i32 (4 Bytes Big Endian, NICHT VarInt!)
        buf.put_i32(self.entity_id);
        // Is Hardcore als u8
        buf.put_u8(if self.is_hardcore { 1 } else { 0 });
        // Gamemode als u8 (Byte, nicht VarInt)
        buf.put_u8(self.gamemode);
        // Previous Gamemode als u8 (Byte, nicht VarInt; 0xFF für -1 ist hier korrekt)
        buf.put_u8(self.previous_gamemode);

        // World Names Array: VarInt count + Array of Identifier (Strings)
        crate::protocol::codec::write_varint(buf, self.world_names.len() as i32);
        for name in &self.world_names {
            crate::protocol::codec::write_prefixed_string(buf, name);
        }

        // Dimension Codec (NBT) — Full registry data for Protocol 763
        buf.extend_from_slice(&crate::protocol::versions::v1_20_1::packets::build_dimension_codec_nbt());
        // Dimension Type (NBT) — Active dimension
        crate::protocol::codec::write_prefixed_string(buf, &self.dimension_type);

        // Dimension Name (Identifier String)
        crate::protocol::codec::write_prefixed_string(buf, &self.world_name);

        // Hashed Seed (i64)
        buf.put_i64(self.hashed_seed);

        // Max Players, View Distance, Simulation Distance (VarInts)
        crate::protocol::codec::write_varint(buf, self.max_players);
        crate::protocol::codec::write_varint(buf, self.view_distance);
        crate::protocol::codec::write_varint(buf, self.simulation_distance);

        // Die 4 Booleans (u8)
        buf.put_u8(if self.reduced_debug_info { 1 } else { 0 });
        buf.put_u8(if self.enable_respawn_screen { 1 } else { 0 });
        buf.put_u8(if self.is_debug { 1 } else { 0 });
        buf.put_u8(if self.is_flat { 1 } else { 0 });

        // Death Location: bool present + optional Dimension Name String + Long packed BlockPos
        if let Some((dimension_name, packed_pos)) = &self.death_location {
            buf.put_u8(1); // present
            crate::protocol::codec::write_prefixed_string(buf, dimension_name);
            buf.put_i64(*packed_pos);
        } else {
            buf.put_u8(0); // not present
        }

        // Portal Cooldown als VarInt am Ende
        crate::protocol::codec::write_varint(buf, self.portal_cooldown);

        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        // Entity ID als i32 (4 Bytes Big Endian)
        let entity_id = data.get_i32();
        // Is Hardcore als u8
        let is_hardcore = data.get_u8() != 0;
        // Gamemode als u8 (Byte)
        let gamemode = data.get_u8();
        // Previous Gamemode als u8 (Byte)
        let previous_gamemode = data.get_u8();

        // World Names Array: VarInt count + Array of Identifier
        let world_names_count = crate::protocol::codec::read_varint(data)? as usize;
        let mut world_names = Vec::new();
        for _ in 0..world_names_count {
            world_names.push(crate::protocol::codec::read_prefixed_string(data)?);
        }

        skip_nbt_root(data)?; // Dimension Codec NBT
        let dimension_type = crate::protocol::codec::read_prefixed_string(data)?;

        // Dimension Name (Identifier String)
        let world_name = crate::protocol::codec::read_prefixed_string(data)?;

        // Hashed Seed (i64)
        let hashed_seed = data.get_i64();

        // Max Players, View Distance, Simulation Distance (VarInts)
        let max_players = crate::protocol::codec::read_varint(data)?;
        let view_distance = crate::protocol::codec::read_varint(data)?;
        let simulation_distance = crate::protocol::codec::read_varint(data)?;

        // Die 4 Booleans (u8)
        let reduced_debug_info = data.get_u8() != 0;
        let enable_respawn_screen = data.get_u8() != 0;
        let is_debug = data.get_u8() != 0;
        let is_flat = data.get_u8() != 0;

        // Death Location: bool present + optional Dimension Name String + Long packed BlockPos
        let death_location_present = data.get_u8() != 0;
        let death_location = if death_location_present {
            let dimension_name = crate::protocol::codec::read_prefixed_string(data)?;
            let packed_pos = data.get_i64();
            Some((dimension_name, packed_pos))
        } else {
            None
        };

        // Portal Cooldown als VarInt am Ende
        let portal_cooldown = crate::protocol::codec::read_varint(data)?;

        Ok(Self {
            entity_id,
            is_hardcore,
            gamemode,
            previous_gamemode,
            world_names,
            dimension_type,
            world_name,
            hashed_seed,
            max_players,
            view_distance,
            simulation_distance,
            reduced_debug_info,
            enable_respawn_screen,
            is_debug,
            is_flat,
            death_location,
            portal_cooldown,
        })
    }
}

/// Vollstaendiger Registry Codec von Vanilla 1.20.1 (Quelle: PrismarineJS/minecraft-data).
pub(crate) fn build_dimension_codec_nbt() -> Vec<u8> {
    include_bytes!("registry_codec.nbt").to_vec()
}

fn skip_nbt_root(data: &mut BytesMut) -> Result<()> {
    if data.remaining() < 3 || data.get_u8() != 0x0A {
        return Err(EngineError::from(ProtocolError::UnexpectedEof));
    }
    skip_nbt_string(data)?;
    skip_nbt_payload(data, 0x0A)
}

fn skip_nbt_string(data: &mut BytesMut) -> Result<()> {
    if data.remaining() < 2 {
        return Err(EngineError::from(ProtocolError::UnexpectedEof));
    }
    let len = data.get_u16() as usize;
    skip_nbt_bytes(data, len)
}

fn skip_nbt_bytes(data: &mut BytesMut, len: usize) -> Result<()> {
    if data.remaining() < len {
        return Err(EngineError::from(ProtocolError::UnexpectedEof));
    }
    data.advance(len);
    Ok(())
}

fn skip_nbt_payload(data: &mut BytesMut, tag: u8) -> Result<()> {
    match tag {
        0 => Ok(()),
        1 => skip_nbt_bytes(data, 1),
        2 => skip_nbt_bytes(data, 2),
        3 | 5 => skip_nbt_bytes(data, 4),
        4 | 6 => skip_nbt_bytes(data, 8),
        7 | 11 | 12 => {
            if data.remaining() < 4 {
                return Err(EngineError::from(ProtocolError::UnexpectedEof));
            }
            let count = data.get_i32();
            if count < 0 {
                return Err(EngineError::Internal("negative NBT array length".to_string()));
            }
            let width = match tag {
                7 => 1,
                11 => 4,
                _ => 8,
            };
            let len = (count as usize)
                .checked_mul(width)
                .ok_or_else(|| EngineError::Internal("NBT array length overflow".to_string()))?;
            skip_nbt_bytes(data, len)
        }
        8 => skip_nbt_string(data),
        9 => {
            if data.remaining() < 5 {
                return Err(EngineError::from(ProtocolError::UnexpectedEof));
            }
            let element_tag = data.get_u8();
            let count = data.get_i32();
            if count < 0 || (element_tag == 0 && count != 0) {
                return Err(EngineError::Internal("invalid NBT list".to_string()));
            }
            for _ in 0..count {
                skip_nbt_payload(data, element_tag)?;
            }
            Ok(())
        }
        10 => loop {
            if !data.has_remaining() {
                return Err(EngineError::from(ProtocolError::UnexpectedEof));
            }
            let child_tag = data.get_u8();
            if child_tag == 0 {
                return Ok(());
            }
            skip_nbt_string(data)?;
            skip_nbt_payload(data, child_tag)?;
        },
        _ => Err(EngineError::Internal(format!("invalid NBT tag: {tag}"))),
    }
}

/// Chunk Data and Update Light (S->C, 0x24).
/// Format laut wiki.vg / minecraft-protocol (Protocol 763, 1.20.1):
/// i32 X, i32 Z, Heightmaps (NBT), VarInt chunkData-Laenge, dann IMMER 24 Sektionen
/// (keine Bitmaske), VarInt 0 (Block Entities), 4 Light-BitSets, Sky/Block-Light-Arrays.
#[derive(Debug, Clone)]
pub struct MapChunkPacket {
    pub chunk_x: i32,
    pub chunk_z: i32,
    /// Vor-encodierter chunkData-Buffer (immer 24 Sektionen, keine Bitmaske).
    pub chunk_data: Vec<u8>,
    /// Heightmaps als rohe NBT-Bytes (Compound, leer = 0A 00 00 00).
    pub heightmaps: Vec<u8>,
}

impl MapChunkPacket {
    pub const PACKET_ID: i32 = 0x24;
    pub const STATE: ConnectionState = ConnectionState::Play;

    /// Baut ein MapChunkPacket aus geparsten Chunk-Daten.
    /// Fehlende/unfertige Sektionen werden als Luft gesendet (Block-Anzahl 0, bits=0, State-ID 0).
    pub fn from_parsed_chunk(coord: ChunkCoord, parsed: &ParsedChunk) -> Self {
        let chunk_data = encode_chunk_data(parsed);

        Self {
            chunk_x: coord.x,
            chunk_z: coord.z,
            chunk_data,
            heightmaps: parsed.heightmaps.clone(),
        }
    }

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        use crate::protocol::codec::write_varint;

        buf.put_i32(self.chunk_x);
        buf.put_i32(self.chunk_z);

        // Heightmaps (NBT Compound, leer = 0A 00 00 00)
        buf.extend_from_slice(&self.heightmaps);

        // chunkData: VarInt-Laenge + Rohdaten
        write_varint(buf, self.chunk_data.len() as i32);
        buf.extend_from_slice(&self.chunk_data);

        // Block Entities
        write_varint(buf, 0);

        // 4 Light-BitSets (sky, block, empty sky, empty block): je VarInt 0 (keine Longs)
        write_varint(buf, 0);
        write_varint(buf, 0);
        write_varint(buf, 0);
        write_varint(buf, 0);

        // SkyLight-Arrays: VarInt 0 (keine Sektionen mit Licht)
        write_varint(buf, 0);
        // BlockLight-Arrays: VarInt 0 (keine Sektionen mit Licht)
        write_varint(buf, 0);

        Ok(())
    }
}

/// Enkodiert den chunkData-Buffer (immer 24 Sektionen, keine Bitmaske).
fn encode_chunk_data(parsed: &ParsedChunk) -> Vec<u8> {
    let mut sections_data = Vec::new();

    for section in parsed.sections.iter() {
        match section {
            Some(sec) => {
                // i16 Anzahl Nicht-Luft-Bloecke
                let block_count: i16 = sec
                    .block_states
                    .iter()
                    .filter(|&&s| s != 0)
                    .count() as i16;
                sections_data.extend_from_slice(&block_count.to_be_bytes());

                // Block States
                write_section_blocks(&mut sections_data, sec);

                // Biome (64 Werte)
                write_section_biomes(&mut sections_data, &sec.biomes);
            }
            None => {
                // Leere Sektion (Luft): i16 0, bits=0, State-ID 0, 0 Longs, Biome bits=0, ID 0, 0 Longs
                sections_data.extend_from_slice(&0i16.to_be_bytes());
                sections_data.push(0); // block bits = 0
                write_varint_vec(&mut sections_data, 0); // State-ID 0 (air)
                write_varint_vec(&mut sections_data, 0); // 0 Longs
                sections_data.push(0); // biome bits = 0
                write_varint_vec(&mut sections_data, 0); // Biome-ID 0
                write_varint_vec(&mut sections_data, 0); // 0 Longs
            }
        }
    }

    sections_data
}

/// Schreibt die Block-States einer Sektion.
/// Format: u8 bits, [Palette: VarInt count + entries wenn bits > 0], VarInt Longs-Anzahl, [Longs].
fn write_section_blocks(buf: &mut Vec<u8>, sec: &ParsedSection) {
    // Einzigartige globale State-IDs sammeln
    let mut unique_ids: Vec<u32> = sec
        .palette
        .iter()
        .map(|(_, _, id)| *id)
        .collect();
    unique_ids.sort();
    unique_ids.dedup();

    let n = unique_ids.len();
    let bits = if n <= 1 {
        0
    } else if n > 256 {
        15
    } else {
        let needed = (n as f64).log2().ceil() as usize;
        needed.max(4)
    };

    buf.push(bits as u8);

    if bits == 0 {
        // Ein einziger Wert: VarInt State-ID, 0 Longs
        let id = unique_ids.first().copied().unwrap_or(0);
        write_varint_vec(buf, id as i32);
        write_varint_vec(buf, 0);
    } else if bits == 15 {
        // Mehr als 256 einzigartige States: keine Palette, globale IDs direkt (15 bits pro Eintrag)
        write_section_blocks_direct(buf, sec);
    } else {
        // Indirekt: Palette + gepackte Indizes
        write_varint_vec(buf, unique_ids.len() as i32);
        for &id in &unique_ids {
            write_varint_vec(buf, id as i32);
        }
        write_section_blocks_indirect(buf, sec, &unique_ids, bits);
    }
}

/// Schreibt Block-Daten indirekt (Palette-Indizes, gepackt mit `bits` Bits pro Eintrag).
fn write_section_blocks_indirect(
    buf: &mut Vec<u8>,
    sec: &ParsedSection,
    unique_ids: &[u32],
    bits: usize,
) {
    // Mappe jeden alten Palette-Index auf einen neuen Index in unique_ids
    let mut index_map: Vec<u16> = vec![0; sec.palette.len()];
    for (i, (_, _, old_id)) in sec.palette.iter().enumerate() {
        if let Some(pos) = unique_ids.iter().position(|&id| id == *old_id) {
            index_map[i] = pos as u16;
        }
    }

    // Baue Daten-Array mit neuen Indizes
    let mut data = vec![0u16; 16 * 16 * 16];
    for (i, &old_idx) in sec.block_states.iter().enumerate() {
        data[i] = index_map[old_idx as usize];
    }

    let packed = pack_bits(&data, bits);
    write_varint_vec(buf, packed.len() as i32 / 8); // Longs-Anzahl
    buf.extend_from_slice(&packed);
}

/// Schreibt Block-Daten direkt (globale State-IDs, 15 Bits pro Eintrag, keine Palette).
fn write_section_blocks_direct(buf: &mut Vec<u8>, sec: &ParsedSection) {
    // Jeder block_states-Eintrag ist ein Index in palette; die globale ID ist palette[idx].2
    let mut data = vec![0u16; 16 * 16 * 16];
    for (i, &idx) in sec.block_states.iter().enumerate() {
        data[i] = sec.palette[idx as usize].2 as u16;
    }

    let packed = pack_bits(&data, 15);
    write_varint_vec(buf, (packed.len() / 8) as i32);
    buf.extend_from_slice(&packed);
}

/// Schreibt die Biome einer Sektion (64 Werte).
/// Format: u8 bits, [Palette: VarInt count + entries wenn bits > 0], VarInt Longs-Anzahl, [Longs].
fn write_section_biomes(buf: &mut Vec<u8>, biomes: &crate::nbt_chunk::ParsedSectionBiomes) {
    // Einzigartige Biome-IDs sammeln
    let mut unique_ids: Vec<u32> = biomes
        .palette
        .iter()
        .filter_map(|name| biome_map::biome_id(name))
        .collect();
    unique_ids.sort();
    unique_ids.dedup();

    let n = unique_ids.len();
    let bits = if n <= 1 {
        0
    } else if n > 8 {
        6
    } else {
        (n as f64).log2().ceil() as usize
    };

    buf.push(bits as u8);

    if bits == 0 {
        let id = unique_ids.first().copied().unwrap_or(0);
        write_varint_vec(buf, id as i32);
        write_varint_vec(buf, 0);
    } else if bits == 6 {
        // Mehr als 8 einzigartige Biome: keine Palette, globale IDs direkt (6 bits pro Eintrag)
        // Daten: 64 Werte, jeder ist entweder ein Palette-Index oder globale ID
        // Da wir keine Palette haben, mappen wir Biome-Namen auf globale IDs
        let mut data = vec![0u16; 64];
        for (i, name) in biomes.palette.iter().enumerate() {
            if i < 64 {
                if let Some(id) = biome_map::biome_id(name) {
                    data[i] = id as u16;
                }
            }
        }
        // Alle restlichen Werte auf 0 (erste Biome-ID oder 0)
        let default_id = unique_ids.first().copied().unwrap_or(0) as u16;
        for v in data.iter_mut().skip(biomes.palette.len().min(64)) {
            *v = default_id;
        }
        let packed = pack_bits(&data, bits);
        write_varint_vec(buf, packed.len() as i32 / 8);
        buf.extend_from_slice(&packed);
    } else {
        // Indirekt: Palette + gepackte Indizes
        write_varint_vec(buf, unique_ids.len() as i32);
        for &id in &unique_ids {
            write_varint_vec(buf, id as i32);
        }
        // Daten: 64 Werte, jeder ist ein Index in unique_ids (oder 0 wenn keine Biome-Daten)
        let mut data = vec![0u16; 64];
        for (i, name) in biomes.palette.iter().enumerate() {
            if i < 64 {
                if let Some(pos) = unique_ids.iter().position(|&id| {
                    id == biome_map::biome_id(name).unwrap_or(0)
                }) {
                    data[i] = pos as u16;
                }
            }
        }
        let packed = pack_bits(&data, bits);
        write_varint_vec(buf, packed.len() as i32 / 8);
        buf.extend_from_slice(&packed);
    }
}

/// Packt u16-Indizes bitweise in Bytes (Minecraft Packing mit Padding pro 64-Bit-Wort).
fn pack_bits(indices: &[u16], bits_per_item: usize) -> Vec<u8> {
    if bits_per_item == 0 {
        return Vec::new();
    }
    let values_per_word = 64 / bits_per_item;
    let mut out = Vec::new();
    let mut word: u64 = 0;
    let mut word_pos = 0usize;
    for &idx in indices {
        word |= (idx as u64) << (word_pos * bits_per_item);
        word_pos += 1;
        if word_pos == values_per_word {
            out.extend_from_slice(&word.to_be_bytes());
            word = 0;
            word_pos = 0;
        }
    }
    if word_pos > 0 {
        out.extend_from_slice(&word.to_be_bytes());
    }
    out
}

/// Schreibt einen VarInt in einen Vec<u8>.
fn write_varint_vec(buf: &mut Vec<u8>, mut value: i32) {
    loop {
        if (value & !0x7F) == 0 {
            buf.push(value as u8);
            return;
        }
        buf.push((value & 0x7F | 0x80) as u8);
        value >>= 7;
    }
}

/// Player Position And Look packet (0x3E, S→C, Play).
/// Teleportiert den Client zu einer Position (z. B. Spawn).
/// Feld-Reihenfolge laut wiki.vg für Protocol 763 (1.20.1):
/// X, Y, Z, Yaw, Pitch, Flags, Teleport ID, Dismount Vehicle.
#[derive(Debug, Clone)]
pub struct PlayerPositionAndLookPacket {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub flags: u8,
    pub teleport_id: i32,
}

impl PlayerPositionAndLookPacket {
    pub const PACKET_ID: i32 = 0x3C;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        buf.put_f64(self.x);
        buf.put_f64(self.y);
        buf.put_f64(self.z);
        buf.put_f32(self.yaw);
        buf.put_f32(self.pitch);
        buf.put_u8(self.flags);
        crate::protocol::codec::write_varint(buf, self.teleport_id);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let x = data.get_f64();
        let y = data.get_f64();
        let z = data.get_f64();
        let yaw = data.get_f32();
        let pitch = data.get_f32();
        let flags = data.get_u8();
        let teleport_id = crate::protocol::codec::read_varint(data)?;
        Ok(Self {
            x,
            y,
            z,
            yaw,
            pitch,
            flags,
            teleport_id,
        })
    }
}

/// Teleport Confirm packet (0x00, C→S, Play).
/// Bestätigt einen Teleport vom Server.
#[derive(Debug, Clone)]
pub struct TeleportConfirmPacket {
    pub teleport_id: i32,
}

impl TeleportConfirmPacket {
    pub const PACKET_ID: i32 = 0x00;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varint(buf, self.teleport_id);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let teleport_id = crate::protocol::codec::read_varint(data)?;
        Ok(Self { teleport_id })
    }
}

/// Player Position packet (0x0C, C→S, Play).
/// Sendet die aktuelle Spieler-Position (für Chunk-Laden beim Bewegen).
#[derive(Debug, Clone)]
pub struct PlayerPositionPacket {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub on_ground: bool,
}

impl PlayerPositionPacket {
    pub const PACKET_ID: i32 = 0x14;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        buf.put_f64(self.x);
        buf.put_f64(self.y);
        buf.put_f64(self.z);
        buf.put_u8(if self.on_ground { 1 } else { 0 });
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let x = data.get_f64();
        let y = data.get_f64();
        let z = data.get_f64();
        let on_ground = data.get_u8() != 0;
        Ok(Self { x, y, z, on_ground })
    }
}

/// Player Position And Rotation packet (0x0D, C→S, Play).
/// Sendet Position und Rotation (für Chunk-Laden beim Bewegen).
#[derive(Debug, Clone)]
pub struct PlayerPositionAndRotationPacket {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
}

impl PlayerPositionAndRotationPacket {
    pub const PACKET_ID: i32 = 0x15;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        buf.put_f64(self.x);
        buf.put_f64(self.y);
        buf.put_f64(self.z);
        buf.put_f32(self.yaw);
        buf.put_f32(self.pitch);
        buf.put_u8(if self.on_ground { 1 } else { 0 });
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let x = data.get_f64();
        let y = data.get_f64();
        let z = data.get_f64();
        let yaw = data.get_f32();
        let pitch = data.get_f32();
        let on_ground = data.get_u8() != 0;
        Ok(Self { x, y, z, yaw, pitch, on_ground })
    }
}

/// Player Info Update packet (0x3A, S→C, Play).
/// Adds/updates player in tab list. Must be sent before Spawn Player.
#[derive(Debug, Clone)]
pub struct PlayerInfoUpdatePacket {
    pub action: u8,
    pub entries: Vec<PlayerInfoEntry>,
}

#[derive(Debug, Clone)]
pub struct PlayerInfoEntry {
    pub uuid: uuid::Uuid,
    pub profile: Option<GameProfile>,
    pub gamemode: Option<i32>,
    pub listed: Option<bool>,
    pub latency: Option<i32>,
    pub display_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct GameProfile {
    pub name: String,
    pub properties: Vec<Property>,
}

impl PlayerInfoUpdatePacket {
    pub const PACKET_ID: i32 = 0x3A;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        buf.put_u8(self.action);
        crate::protocol::codec::write_varint(buf, self.entries.len() as i32);
        for entry in &self.entries {
            buf.extend_from_slice(entry.uuid.as_bytes());
            if self.action & 0x01 != 0 {
                // add_player: include profile
                if let Some(profile) = &entry.profile {
                    crate::protocol::codec::write_prefixed_string(buf, &profile.name);
                    crate::protocol::codec::write_varint(buf, profile.properties.len() as i32);
                    for prop in &profile.properties {
                        crate::protocol::codec::write_prefixed_string(buf, &prop.name);
                        crate::protocol::codec::write_prefixed_string(buf, &prop.value);
                        buf.put_u8(if prop.is_signed { 1 } else { 0 });
                        if prop.is_signed {
                            if let Some(sig) = &prop.signature {
                                crate::protocol::codec::write_prefixed_string(buf, sig);
                            }
                        }
                    }
                } else {
                    crate::protocol::codec::write_prefixed_string(buf, "");
                    crate::protocol::codec::write_varint(buf, 0);
                }
            }
            if self.action & 0x04 != 0 {
                // update_gamemode
                if let Some(gm) = entry.gamemode {
                    crate::protocol::codec::write_varint(buf, gm);
                }
            }
            if self.action & 0x08 != 0 {
                // update_listed
                if let Some(listed) = entry.listed {
                    buf.put_u8(if listed { 1 } else { 0 });
                }
            }
            if self.action & 0x10 != 0 {
                // update_latency
                if let Some(latency) = entry.latency {
                    crate::protocol::codec::write_varint(buf, latency);
                }
            }
            if self.action & 0x20 != 0 {
                // update_display_name
                if let Some(name) = &entry.display_name {
                    buf.put_u8(1);
                    crate::protocol::codec::write_prefixed_string(buf, name);
                } else {
                    buf.put_u8(0);
                }
            }
        }
        Ok(())
    }

    pub fn decode(_data: &mut BytesMut) -> Result<Self> {
        Err(EngineError::Internal("PlayerInfoUpdate decode not implemented".to_string()))
    }
}

/// Set Entity Metadata packet (0x52, S->C, Play).
/// Aktualisiert die Metadaten-Eintraege einer Entitaet (z. B. Spieler-Flags).
#[derive(Debug, Clone)]
pub struct SetEntityMetadataPacket {
    pub entity_id: i32,
    pub metadata: Vec<EntityMetadataEntry>,
}

/// Ein einzelner Metadaten-Eintrag (Index, Typ, Wert).
#[derive(Debug, Clone)]
pub struct EntityMetadataEntry {
    pub index: i32,
    pub metadata_type: i32, // 0 = Byte, 1 = VarInt, ...
    pub value: EntityMetadataValue,
}

#[derive(Debug, Clone)]
pub enum EntityMetadataValue {
    Byte(u8),
    VarInt(i32),
}

impl SetEntityMetadataPacket {
    pub const PACKET_ID: i32 = 0x52;
    pub const STATE: ConnectionState = ConnectionState::Play;

    /// Erzeugt ein Paket mit einem einzigen Byte-Eintrag.
    pub fn with_byte(entity_id: i32, index: i32, value: u8) -> Self {
        Self {
            entity_id,
            metadata: vec![EntityMetadataEntry {
                index,
                metadata_type: 0,
                value: EntityMetadataValue::Byte(value),
            }],
        }
    }

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varint(buf, self.entity_id);
        for entry in &self.metadata {
            crate::protocol::codec::write_varint(buf, entry.index);
            crate::protocol::codec::write_varint(buf, entry.metadata_type);
            match &entry.value {
                EntityMetadataValue::Byte(v) => buf.put_u8(*v),
                EntityMetadataValue::VarInt(v) => crate::protocol::codec::write_varint(buf, *v),
            }
        }
        // Terminator: einzelnes Byte 0xFF (kein VarInt!).
        buf.put_u8(0xFF);
        Ok(())
    }

    pub fn decode(_data: &mut BytesMut) -> Result<Self> {
        Err(EngineError::Internal("SetEntityMetadata decode not implemented".to_string()))
    }
}

/// Disconnect / Kick packet (Login S->C 0x00, Play S->C 0x1a).
#[derive(Debug, Clone)]
pub struct DisconnectPacket {
    pub reason: String,
}

impl DisconnectPacket {
    pub const PACKET_ID_LOGIN: i32 = 0x00;
    pub const PACKET_ID_PLAY: i32 = 0x1a;
    pub const STATE_LOGIN: ConnectionState = ConnectionState::Login;
    pub const STATE_PLAY: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_prefixed_string(buf, &self.reason);
        Ok(())
    }
}

/// Named Entity Spawn packet (0x03, S→C, Play).
/// Spawns a player entity in the world.
#[derive(Debug, Clone)]
pub struct NamedEntitySpawnPacket {
    pub entity_id: i32,
    pub player_uuid: uuid::Uuid,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: i8,
    pub pitch: i8,
}

impl NamedEntitySpawnPacket {
    pub const PACKET_ID: i32 = 0x03;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varint(buf, self.entity_id);
        buf.extend_from_slice(self.player_uuid.as_bytes());
        buf.put_f64(self.x);
        buf.put_f64(self.y);
        buf.put_f64(self.z);
        buf.put_i8(self.yaw);
        buf.put_i8(self.pitch);
        Ok(())
    }

    pub fn decode(_data: &mut BytesMut) -> Result<Self> {
        Err(EngineError::Internal("NamedEntitySpawn decode not implemented".to_string()))
    }
}

/// Entity Teleport packet (0x68, S→C, Play).
/// Updates entity position and rotation.
#[derive(Debug, Clone)]
pub struct EntityTeleportPacket {
    pub entity_id: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: i8,
    pub pitch: i8,
    pub on_ground: bool,
}

impl EntityTeleportPacket {
    pub const PACKET_ID: i32 = 0x68;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varint(buf, self.entity_id);
        buf.put_f64(self.x);
        buf.put_f64(self.y);
        buf.put_f64(self.z);
        buf.put_i8(self.yaw);
        buf.put_i8(self.pitch);
        buf.put_u8(if self.on_ground { 1 } else { 0 });
        Ok(())
    }

    pub fn decode(_data: &mut BytesMut) -> Result<Self> {
        Err(EngineError::Internal("EntityTeleport decode not implemented".to_string()))
    }
}

/// Entity Head Rotation packet (0x42, S→C, Play).
/// Updates entity head yaw.
#[derive(Debug, Clone)]
pub struct EntityHeadRotationPacket {
    pub entity_id: i32,
    pub head_yaw: i8,
}

impl EntityHeadRotationPacket {
    pub const PACKET_ID: i32 = 0x42;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varint(buf, self.entity_id);
        buf.put_i8(self.head_yaw);
        Ok(())
    }

    pub fn decode(_data: &mut BytesMut) -> Result<Self> {
        Err(EngineError::Internal("EntityHeadRotation decode not implemented".to_string()))
    }
}

/// Entity Destroy packet (0x3E, S→C, Play).
/// Removes entities from client view.
#[derive(Debug, Clone)]
pub struct EntityDestroyPacket {
    pub entity_ids: Vec<i32>,
}

impl EntityDestroyPacket {
    pub const PACKET_ID: i32 = 0x3E;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varint(buf, self.entity_ids.len() as i32);
        for id in &self.entity_ids {
            crate::protocol::codec::write_varint(buf, *id);
        }
        Ok(())
    }

    pub fn decode(_data: &mut BytesMut) -> Result<Self> {
        Err(EngineError::Internal("EntityDestroy decode not implemented".to_string()))
    }
}

/// Player Info Remove packet (0x39, S→C, Play).
/// Removes players from tab list.
#[derive(Debug, Clone)]
pub struct PlayerInfoRemovePacket {
    pub uuids: Vec<uuid::Uuid>,
}

impl PlayerInfoRemovePacket {
    pub const PACKET_ID: i32 = 0x39;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varint(buf, self.uuids.len() as i32);
        for uuid in &self.uuids {
            buf.extend_from_slice(uuid.as_bytes());
        }
        Ok(())
    }

    pub fn decode(_data: &mut BytesMut) -> Result<Self> {
        Err(EngineError::Internal("PlayerInfoRemove decode not implemented".to_string()))
    }
}

/// Player Rotation packet (0x16, C→S, Play).
/// Client sends rotation only.
#[derive(Debug, Clone)]
pub struct PlayerRotationPacket {
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
}

impl PlayerRotationPacket {
    pub const PACKET_ID: i32 = 0x16;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        buf.put_f32(self.yaw);
        buf.put_f32(self.pitch);
        buf.put_u8(if self.on_ground { 1 } else { 0 });
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let yaw = data.get_f32();
        let pitch = data.get_f32();
        let on_ground = data.get_u8() != 0;
        Ok(Self { yaw, pitch, on_ground })
    }
}

/// Use Item packet (0x2F, C→S, Play).
/// Client swings an arm / uses an item. hand: 0 = main hand, 1 = off hand.
#[derive(Debug, Clone)]
pub struct UseItemPacket {
    pub hand: i32,
}

impl UseItemPacket {
    pub const PACKET_ID: i32 = 0x2F;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varint(buf, self.hand);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let hand = crate::protocol::codec::read_varint(data)?;
        Ok(Self { hand })
    }
}

/// Entity Action packet (0x1E, C→S, Play).
/// Client sends entity actions such as start/stop sneaking.
#[derive(Debug, Clone)]
pub struct EntityActionPacket {
    pub entity_id: i32,
    pub action_id: i32,
    pub jump_boost: i32,
}

impl EntityActionPacket {
    pub const PACKET_ID: i32 = 0x1E;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varint(buf, self.entity_id);
        crate::protocol::codec::write_varint(buf, self.action_id);
        crate::protocol::codec::write_varint(buf, self.jump_boost);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let entity_id = crate::protocol::codec::read_varint(data)?;
        let action_id = crate::protocol::codec::read_varint(data)?;
        let jump_boost = crate::protocol::codec::read_varint(data)?;
        Ok(Self { entity_id, action_id, jump_boost })
    }
}

/// Animation packet (0x04, S→C, Play).
/// Tells clients to play an animation for an entity.
#[derive(Debug, Clone)]
pub struct AnimationPacket {
    pub entity_id: i32,
    pub animation: u8,
}

impl AnimationPacket {
    pub const PACKET_ID: i32 = 0x04;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varint(buf, self.entity_id);
        buf.put_u8(self.animation);
        Ok(())
    }

    pub fn decode(_data: &mut BytesMut) -> Result<Self> {
        Err(EngineError::Internal("Animation decode not implemented".to_string()))
    }
}

/// System Chat packet (S→C, ID 0x64, Play).
/// protocol.json play.toClient packet_system_chat: content (string), isActionBar (bool).
#[derive(Debug, Clone)]
pub struct SystemChatPacket {
    pub content: String,
    pub is_action_bar: bool,
}

impl SystemChatPacket {
    pub const PACKET_ID: i32 = 0x64;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_prefixed_string(buf, &self.content);
        buf.put_u8(if self.is_action_bar { 1 } else { 0 });
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let content = crate::protocol::codec::read_prefixed_string(data)?;
        let is_action_bar = data.get_u8() != 0;
        Ok(SystemChatPacket { content, is_action_bar })
    }
}

/// Chat Message packet (C→S, ID 0x05, Play).
/// protocol.json play.toServer packet_chat_message: message, timestamp, salt, signature, offset, acknowledged.
#[derive(Debug, Clone)]
pub struct ChatMessagePacket {
    pub message: String,
    pub timestamp: i64,
    pub salt: i64,
    pub signature: Option<Vec<u8>>,
    pub offset: i32,
    pub acknowledged: [u8; 3],
}

impl ChatMessagePacket {
    pub const PACKET_ID: i32 = 0x05;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_prefixed_string(buf, &self.message);
        buf.put_i64(self.timestamp);
        buf.put_i64(self.salt);
        match &self.signature {
            Some(sig) => {
                crate::protocol::codec::write_varint(buf, 1);
                buf.extend_from_slice(sig);
            }
            None => {
                crate::protocol::codec::write_varint(buf, 0);
            }
        }
        crate::protocol::codec::write_varint(buf, self.offset);
        buf.extend_from_slice(&self.acknowledged);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let message = crate::protocol::codec::read_prefixed_string(data)?;
        let timestamp = data.get_i64();
        let salt = data.get_i64();
        let has_signature = crate::protocol::codec::read_varint(data)? != 0;
        let signature = if has_signature {
            if data.remaining() < 256 {
                return Err(crate::error::EngineError::from(
                    crate::error::ProtocolError::UnexpectedEof,
                ));
            }
            Some(data.copy_to_bytes(256).to_vec())
        } else {
            None
        };
        let offset = crate::protocol::codec::read_varint(data)?;
        if data.remaining() < 3 {
            return Err(crate::error::EngineError::from(
                crate::error::ProtocolError::UnexpectedEof,
            ));
        }
        let mut acknowledged = [0u8; 3];
        acknowledged.copy_from_slice(&data.copy_to_bytes(3));
        Ok(ChatMessagePacket {
            message,
            timestamp,
            salt,
            signature,
            offset,
            acknowledged,
        })
    }
}

/// Decoded packet wrapper for the protocol state machine.
#[derive(Debug, Clone)]
pub enum DecodedPacket {
    Handshake(HandshakePacket),
    StatusRequest(StatusRequestPacket),
    StatusResponse(StatusResponsePacket),
    StatusPing(StatusPingPacket),
    StatusPong(StatusPongPacket),
    LoginStart(LoginStartPacket),
    EncryptionRequest(EncryptionRequestPacket),
    EncryptionResponse(EncryptionResponsePacket),
    LoginSuccess(LoginSuccessPacket),
    // Configuration packets (S→C)
    CustomPayload(CustomPayloadPacket),
    // Play packets (S→C)
    SpawnPosition(SpawnPositionPacket),
    JoinGame(JoinGamePacket),
    MapChunk(MapChunkPacket),
    PlayerPositionAndLook(PlayerPositionAndLookPacket),
    SystemChat(SystemChatPacket),
    PlayerInfoUpdate(PlayerInfoUpdatePacket),
    NamedEntitySpawn(NamedEntitySpawnPacket),
    EntityTeleport(EntityTeleportPacket),
    EntityHeadRotation(EntityHeadRotationPacket),
    EntityDestroy(EntityDestroyPacket),
    PlayerInfoRemove(PlayerInfoRemovePacket),
    // Play packets (C→S)
    TeleportConfirm(TeleportConfirmPacket),
    PlayerPosition(PlayerPositionPacket),
    PlayerPositionAndRotation(PlayerPositionAndRotationPacket),
    ChatMessage(ChatMessagePacket),
    PlayerRotation(PlayerRotationPacket),
    UseItem(UseItemPacket),
    EntityAction(EntityActionPacket),
    // Configuration packets (C→S)
    FinishConfiguration(FinishConfigurationPacket),
}

impl DecodedPacket {
    /// Resolve and decode a packet for the given state and ID.
    pub fn resolve(
        state: ConnectionState,
        id: i32,
        data: &mut bytes::BytesMut,
    ) -> Option<Self> {
        crate::protocol::versions::v1_20_1::registry::resolve(state, id, data)
    }

    pub fn packet_id(&self) -> i32 {
        match self {
            DecodedPacket::Handshake(_) => HandshakePacket::PACKET_ID,
            DecodedPacket::StatusRequest(_) => StatusRequestPacket::PACKET_ID,
            DecodedPacket::StatusResponse(_) => StatusResponsePacket::PACKET_ID,
            DecodedPacket::StatusPing(_) => StatusPingPacket::PACKET_ID,
            DecodedPacket::StatusPong(_) => StatusPongPacket::PACKET_ID,
            DecodedPacket::LoginStart(_) => LoginStartPacket::PACKET_ID,
            DecodedPacket::EncryptionRequest(_) => EncryptionRequestPacket::PACKET_ID,
            DecodedPacket::EncryptionResponse(_) => EncryptionResponsePacket::PACKET_ID,
            DecodedPacket::LoginSuccess(_) => LoginSuccessPacket::PACKET_ID,
            DecodedPacket::CustomPayload(_) => CustomPayloadPacket::PACKET_ID,
            DecodedPacket::SpawnPosition(_) => SpawnPositionPacket::PACKET_ID,
            DecodedPacket::JoinGame(_) => JoinGamePacket::PACKET_ID,
            DecodedPacket::MapChunk(_) => MapChunkPacket::PACKET_ID,
            DecodedPacket::PlayerPositionAndLook(_) => PlayerPositionAndLookPacket::PACKET_ID,
            DecodedPacket::SystemChat(_) => SystemChatPacket::PACKET_ID,
            DecodedPacket::PlayerInfoUpdate(_) => PlayerInfoUpdatePacket::PACKET_ID,
            DecodedPacket::NamedEntitySpawn(_) => NamedEntitySpawnPacket::PACKET_ID,
            DecodedPacket::EntityTeleport(_) => EntityTeleportPacket::PACKET_ID,
            DecodedPacket::EntityHeadRotation(_) => EntityHeadRotationPacket::PACKET_ID,
            DecodedPacket::EntityDestroy(_) => EntityDestroyPacket::PACKET_ID,
            DecodedPacket::PlayerInfoRemove(_) => PlayerInfoRemovePacket::PACKET_ID,
            // Play packets (C→S)
            DecodedPacket::TeleportConfirm(_) => TeleportConfirmPacket::PACKET_ID,
            DecodedPacket::PlayerPosition(_) => PlayerPositionPacket::PACKET_ID,
            DecodedPacket::PlayerPositionAndRotation(_) => PlayerPositionAndRotationPacket::PACKET_ID,
            DecodedPacket::ChatMessage(_) => ChatMessagePacket::PACKET_ID,
            DecodedPacket::PlayerRotation(_) => PlayerRotationPacket::PACKET_ID,
            DecodedPacket::UseItem(_) => UseItemPacket::PACKET_ID,
            DecodedPacket::EntityAction(_) => EntityActionPacket::PACKET_ID,
            DecodedPacket::FinishConfiguration(_) => FinishConfigurationPacket::PACKET_ID,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::BytesMut;

    #[test]
    fn test_handshake_roundtrip() {
        let original = HandshakePacket {
            protocol_version: 763,
            server_address: "localhost".to_string(),
            server_port: 25565,
            next_state: 1,
        };
        let mut buf = BytesMut::new();
        original.encode(&mut buf).unwrap();
        let mut data = buf.clone();
        let decoded = HandshakePacket::decode(&mut data).unwrap();
        assert_eq!(original.protocol_version, decoded.protocol_version);
        assert_eq!(original.server_address, decoded.server_address);
        assert_eq!(original.server_port, decoded.server_port);
        assert_eq!(original.next_state, decoded.next_state);
    }

    #[test]
    fn test_status_response_roundtrip() {
        let json = r#"{"version":{"name":"1.20.1","protocol":763},"players":{"max":20,"online":0},"description":{"text":"NexHost Engine"}}"#;
        let original = StatusResponsePacket {
            json: json.to_string(),
        };
        let mut buf = BytesMut::new();
        original.encode(&mut buf).unwrap();
        let mut data = buf.clone();
        let decoded = StatusResponsePacket::decode(&mut data).unwrap();
        assert_eq!(original.json, decoded.json);
    }

    #[test]
    fn test_status_ping_pong_roundtrip() {
        let payload: i64 = 1234567890;
        let original = StatusPingPacket { payload };
        let mut buf = BytesMut::new();
        original.encode(&mut buf).unwrap();
        let mut data = buf.clone();
        let decoded = StatusPingPacket::decode(&mut data).unwrap();
        assert_eq!(original.payload, decoded.payload);

        let pong = StatusPongPacket { payload };
        let mut buf2 = BytesMut::new();
        pong.encode(&mut buf2).unwrap();
        let mut data2 = buf2.clone();
        let decoded_pong = StatusPongPacket::decode(&mut data2).unwrap();
        assert_eq!(pong.payload, decoded_pong.payload);
    }

    #[test]
    fn test_login_start_roundtrip() {
        let original = LoginStartPacket {
            username: "TestPlayer".to_string(),
        };
        let mut buf = BytesMut::new();
        original.encode(&mut buf).unwrap();
        let mut data = buf.clone();
        let decoded = LoginStartPacket::decode(&mut data).unwrap();
        assert_eq!(original.username, decoded.username);
    }

    #[test]
    fn test_login_success_roundtrip() {
        let original = LoginSuccessPacket {
            uuid: uuid::Uuid::parse_str("123e4567-e89b-12d3-a456-426614174000").unwrap(),
            username: "TestPlayer".to_string(),
            properties: Vec::new(),
        };
        let mut buf = BytesMut::new();
        original.encode(&mut buf).unwrap();
        let mut data = buf.clone();
        let decoded = LoginSuccessPacket::decode(&mut data).unwrap();
        assert_eq!(original.uuid, decoded.uuid);
        assert_eq!(original.username, decoded.username);
        assert_eq!(original.properties.len(), decoded.properties.len());
        assert_eq!(buf.len(), 16 + 1 + "TestPlayer".len() + 1);
    }

    #[test]
    fn test_spawn_position_roundtrip() {
        let original = SpawnPositionPacket {
            x: -123456,
            y: 200,
            z: 654321,
        };
        let mut buf = BytesMut::new();
        original.encode(&mut buf).unwrap();
        let decoded = SpawnPositionPacket::decode(&mut buf).unwrap();
        assert_eq!(decoded.x, original.x);
        assert_eq!(decoded.y, original.y);
        assert_eq!(decoded.z, original.z);
    }

    #[test]
    fn test_join_game_nbt_roundtrip() {
        let original = JoinGamePacket::new_overworld(17, 20, 6);
        let mut buf = BytesMut::new();
        original.encode(&mut buf).unwrap();
        let decoded = JoinGamePacket::decode(&mut buf).unwrap();
        assert_eq!(decoded.entity_id, original.entity_id);
        assert_eq!(decoded.world_names, original.world_names);
        assert_eq!(decoded.dimension_type, original.dimension_type);
        assert_eq!(decoded.world_name, original.world_name);
        assert_eq!(decoded.view_distance, original.view_distance);
        assert_eq!(decoded.portal_cooldown, original.portal_cooldown);
    }

    #[test]
    fn test_player_info_update_action_0x09_bytes() {
        // action 0x09 = add_player (0x01) + update_listed (0x08)
        let uuid = uuid::Uuid::parse_str("123e4567-e89b-12d3-a456-426614174000").unwrap();
        let packet = PlayerInfoUpdatePacket {
            action: 0x09,
            entries: vec![PlayerInfoEntry {
                uuid,
                profile: Some(GameProfile {
                    name: "TestPlayer".to_string(),
                    properties: Vec::new(),
                }),
                gamemode: None,
                listed: Some(true),
                latency: None,
                display_name: None,
            }],
        };
        let mut buf = BytesMut::new();
        packet.encode(&mut buf).unwrap();

        // Aktion + Eintragszahl
        assert_eq!(buf[0], 0x09);
        assert_eq!(buf[1], 0x01);
        // UUID (16 Bytes)
        assert_eq!(&buf[2..18], uuid.as_bytes());
        // add_player: profilname "TestPlayer" (VarInt-Länge 0x0a + 10 Bytes)
        assert_eq!(buf[18], 0x0a);
        assert_eq!(&buf[19..29], b"TestPlayer");
        // Properties-Count VarInt 0
        assert_eq!(buf[29], 0x00);
        // update_listed: letztes Byte des Eintrags muss 1 sein (listed = true)
        assert_eq!(buf.last(), Some(&1));
        assert_eq!(buf.len(), 31);
    }

    #[test]
    fn test_set_entity_metadata_bytes() {
        // entity_id 1, Index 17, Typ 0 (Byte), Wert 0x7F, Terminator 0xFF
        // => 01 11 00 7F FF
        let packet = SetEntityMetadataPacket::with_byte(1, 17, 0x7F);
        let mut buf = BytesMut::new();
        packet.encode(&mut buf).unwrap();
        assert_eq!(&buf[..], &[0x01, 0x11, 0x00, 0x7F, 0xFF]);
        assert_eq!(buf.len(), 5);
    }
}



