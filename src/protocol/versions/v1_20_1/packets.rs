//! Packet definitions for protocol version 763 (Minecraft 1.20.1).
//!
//! C→S = Client to Server, S→C = Server to Client.

use crate::error::{EngineError, ProtocolError, Result};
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
#[derive(Debug, Clone, Serialize)]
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
    pub enforces_secure_chat: bool,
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
            enforces_secure_chat: false,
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
        buf.extend_from_slice(&build_dimension_nbt(&self.dimension_type));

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

        // Enforces Secure Chat als Boolean
        buf.put_u8(if self.enforces_secure_chat { 1 } else { 0 });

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
        skip_nbt_root(data)?; // Dimension Type NBT
        let dimension_type = "minecraft:overworld".to_string();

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

        // Enforces Secure Chat als Boolean
        let enforces_secure_chat = data.get_u8() != 0;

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
            enforces_secure_chat,
        })
    }
}

/// Baut die Dimension Codec NBT für alle Dimensionen (1.19+ Format, Protocol 763).
/// Korrekte NBT-Struktur laut wiki.vg für JoinGame Packet.
pub(crate) fn build_dimension_codec_nbt() -> Vec<u8> {
    // Minimal empty Dimension Codec NBT (client uses built-in defaults)
    // Root Compound: TAG_Compound (0x0A) + empty name (0x0000) + TAG_End (0x00)
    vec![0x0A, 0x00, 0x00, 0x00]
}

/// Schreibt einen Registry-Eintrag (Compound mit "type" und "value" List).
fn nbt_write_registry_entry<F>(buf: &mut BytesMut, name: &str, type_str: &str, write_value: F)
where
    F: FnOnce(&mut BytesMut),
{
    nbt_write_compound_start(buf, name);
    nbt_write_string_field(buf, "type", type_str);
    write_value(buf);
    nbt_write_compound_end(buf);
}

/// Schreibt eine Liste von Compounds (für "value" Felder).
fn nbt_write_list_compounds<F>(buf: &mut BytesMut, name: &str, count: i32, write_element: F)
where
    F: Fn(&mut BytesMut),
{
    buf.put_u8(0x09); // List Tag
    nbt_write_name(buf, name);
    buf.put_u8(0x0A); // Element-Typ = Compound
    buf.put_i32(count);
    
    for _ in 0..count {
        // Listenelement: Compound ohne eigenen Tag/Name, direkt Felder
        write_element(buf);
        nbt_write_compound_end(buf); // Ende des Listenelement-Compounds
    }
}

/// Schreibt ein Compound-Feld (Tag 0x0A + Name + Inhalt + 0x00).
fn nbt_write_compound_field<F>(buf: &mut BytesMut, name: &str, write_content: F)
where
    F: FnOnce(&mut BytesMut),
{
    buf.put_u8(0x0A); // Compound Tag
    nbt_write_name(buf, name);
    write_content(buf);
    nbt_write_compound_end(buf);
}

fn build_dimension_nbt(dimension: &str) -> Vec<u8> {
    // Minimal empty Dimension Type NBT (client uses built-in defaults)
    vec![0x0A, 0x00, 0x00, 0x00]
}

/// Schreibt Dimension-Element als NBT Compound (name="").
fn write_dimension_element_compound(buf: &mut BytesMut, dimension: &str) {
    // TAG_Compound (0x0A) + name="" (0x00 0x00)
    buf.put_u8(0x0A);
    buf.put_u16(0);
    
    let (coordinate_scale, has_ceiling, ultrawarm, natural, has_skylight, has_raids,
        respawn_anchor_works, bed_works, logical_height, min_y, height, infiniburn, effects,
        fixed_time) = match dimension {
        "minecraft:the_nether" => (
            8.0, true, true, false, false, false, true, false, 128, 0, 256,
            "#minecraft:infiniburn_nether", "minecraft:the_nether", None,
        ),
        "minecraft:the_end" => (
            1.0, false, false, false, false, false, false, false, 256, 0, 256,
            "#minecraft:infiniburn_overworld", "minecraft:the_end", Some(6000),
        ),
        _ => (
            1.0, false, false, true, true, true, false, true, 384, -64, 384,
            "#minecraft:infiniburn_overworld", "minecraft:overworld", None,
        ),
    };

    nbt_write_byte_field(buf, "piglin_safe", if dimension == "minecraft:the_nether" { 1 } else { 0 });
    nbt_write_byte_field(buf, "has_ceiling", if has_ceiling { 1 } else { 0 });
    nbt_write_byte_field(buf, "ultrawarm", if ultrawarm { 1 } else { 0 });
    nbt_write_byte_field(buf, "natural", if natural { 1 } else { 0 });
    nbt_write_float_field(buf, "ambient_light", 0.0);
    if let Some(time) = fixed_time {
        nbt_write_long_field(buf, "fixed_time", time);
    }
    nbt_write_string_field(buf, "infiniburn", infiniburn);
    nbt_write_byte_field(buf, "respawn_anchor_works", if respawn_anchor_works { 1 } else { 0 });
    nbt_write_byte_field(buf, "has_skylight", if has_skylight { 1 } else { 0 });
    nbt_write_byte_field(buf, "bed_works", if bed_works { 1 } else { 0 });
    nbt_write_string_field(buf, "effects", effects);
    nbt_write_byte_field(buf, "has_raids", if has_raids { 1 } else { 0 });
    nbt_write_double_field(buf, "coordinate_scale", coordinate_scale);
    nbt_write_int_field(buf, "logical_height", logical_height);
    nbt_write_int_field(buf, "min_y", min_y);
    nbt_write_int_field(buf, "height", height);
    nbt_write_int_field(buf, "monster_spawn_block_light_limit", 0);
    // monster_spawn_light_level compound
    nbt_write_compound_start(buf, "monster_spawn_light_level");
    nbt_write_string_field(buf, "type", "minecraft:uniform");
    nbt_write_compound_start(buf, "value");
    nbt_write_int_field(buf, "max_inclusive", 7);
    nbt_write_int_field(buf, "min_inclusive", 0);
    nbt_write_compound_end(buf);
    nbt_write_compound_end(buf);
    
    // End of compound
    nbt_write_compound_end(buf);
}

/// Schreibt Biome-Element als NBT Compound (name="").
fn write_biome_element_compound(buf: &mut BytesMut) {
    buf.put_u8(0x0A);
    buf.put_u16(0);
    
    nbt_write_byte_field(buf, "has_precipitation", 1);
    nbt_write_float_field(buf, "temperature", 0.8);
    nbt_write_float_field(buf, "downfall", 0.4);

    // effects-Compound
    nbt_write_compound_start(buf, "effects");
    nbt_write_int_field(buf, "sky_color", 8364543);
    nbt_write_int_field(buf, "water_fog_color", 4341314);
    nbt_write_int_field(buf, "fog_color", 12638463);
    nbt_write_int_field(buf, "water_color", 4159204);
    nbt_write_compound_start(buf, "mood_sound");
    nbt_write_int_field(buf, "tick_delay", 6000);
    nbt_write_double_field(buf, "offset", 2.0);
    nbt_write_string_field(buf, "sound", "minecraft:ambient.cave");
    nbt_write_int_field(buf, "block_search_extent", 8);
    nbt_write_compound_end(buf);
    nbt_write_compound_end(buf);
    
    nbt_write_compound_end(buf);
}

/// Schreibt Chat-Type-Element als NBT Compound (name="").
fn write_chat_type_element_compound(buf: &mut BytesMut) {
    buf.put_u8(0x0A);
    buf.put_u16(0);
    
    nbt_write_compound_start(buf, "chat");
    nbt_write_string_field(buf, "translation_key", "chat.type.text");
    nbt_write_list_start(buf, "parameters", 0x08, 2);
    nbt_write_nbt_string_value(buf, "sender");
    nbt_write_nbt_string_value(buf, "content");
    nbt_write_compound_end(buf);

    nbt_write_compound_start(buf, "narration");
    nbt_write_string_field(buf, "translation_key", "chat.type.text.narration");
    nbt_write_list_start(buf, "parameters", 0x08, 2);
    nbt_write_nbt_string_value(buf, "sender");
    nbt_write_nbt_string_value(buf, "content");
    nbt_write_compound_end(buf);
    
    nbt_write_compound_end(buf);
}

/// Schreibt Damage-Type-Element als NBT Compound (name="").
fn write_damage_type_element_compound(buf: &mut BytesMut) {
    buf.put_u8(0x0A);
    buf.put_u16(0);
    
    nbt_write_string_field(buf, "message_id", "generic");
    nbt_write_string_field(buf, "scaling", "never");
    nbt_write_float_field(buf, "exhaustion", 0.0);
    
    nbt_write_compound_end(buf);
}

/// Beginnt einen Compound-Eintrag (Tag 0x0A + Name).
fn nbt_write_compound_start(buf: &mut BytesMut, name: &str) {
    buf.put_u8(0x0A);
    nbt_write_name(buf, name);
}

/// Beendet einen Compound mit TAG_End (0x00).
fn nbt_write_compound_end(buf: &mut BytesMut) {
    buf.put_u8(0x00);
}

/// Beginnt eine Liste (Tag 0x09 + Name + Element-Type + Count).
fn nbt_write_list_start(buf: &mut BytesMut, name: &str, element_type: u8, count: i32) {
    buf.put_u8(0x09);
    nbt_write_name(buf, name);
    buf.put_u8(element_type);
    buf.put_i32(count);
}

/// Schreibt ein String-Feld in einen Compound (0x08 + Name + Länge + Wert).
fn nbt_write_string_field(buf: &mut BytesMut, name: &str, value: &str) {
    buf.put_u8(0x08);
    nbt_write_name(buf, name);
    let bytes = value.as_bytes();
    buf.put_u16(bytes.len() as u16);
    buf.extend_from_slice(bytes);
}

/// Schreibt ein Int-Feld in einen Compound (0x03 + Name + Wert).
fn nbt_write_int_field(buf: &mut BytesMut, name: &str, value: i32) {
    buf.put_u8(0x03);
    nbt_write_name(buf, name);
    buf.put_i32(value);
}

/// Schreibt ein Byte-Feld in einen Compound (0x01 + Name + Wert).
fn nbt_write_byte_field(buf: &mut BytesMut, name: &str, value: u8) {
    buf.put_u8(0x01);
    nbt_write_name(buf, name);
    buf.put_u8(value);
}

/// Schreibt ein Float-Feld in einen Compound (0x05 + Name + Wert).
fn nbt_write_float_field(buf: &mut BytesMut, name: &str, value: f32) {
    buf.put_u8(0x05);
    nbt_write_name(buf, name);
    buf.put_f32(value);
}

/// Schreibt ein Double-Feld in einen Compound (0x06 + Name + Wert).
fn nbt_write_double_field(buf: &mut BytesMut, name: &str, value: f64) {
    buf.put_u8(0x06);
    nbt_write_name(buf, name);
    buf.put_f64(value);
}

/// Schreibt ein Long-Feld in einen Compound (0x04 + Name + Wert).
fn nbt_write_long_field(buf: &mut BytesMut, name: &str, value: i64) {
    buf.put_u8(0x04);
    nbt_write_name(buf, name);
    buf.put_i64(value);
}

/// Schreibt einen NBT-Eintragsnamen (2 Bytes Länge + UTF-8)
fn nbt_write_name(buf: &mut BytesMut, name: &str) {
    let bytes = name.as_bytes();
    buf.put_u16(bytes.len() as u16);
    buf.extend_from_slice(bytes);
}

/// Baut ein Dimension-Element Compound (alle Pflicht-Properties laut wiki.vg).
fn nbt_write_dimension_element(buf: &mut BytesMut, dimension: &str) {
    let (coordinate_scale, has_ceiling, ultrawarm, natural, has_skylight, has_raids,
        respawn_anchor_works, bed_works, logical_height, min_y, height, infiniburn, effects,
        fixed_time) = match dimension {
        "minecraft:the_nether" => (
            8.0, true, true, false, false, false, true, false, 128, 0, 256,
            "#minecraft:infiniburn_nether", "minecraft:the_nether", None,
        ),
        "minecraft:the_end" => (
            1.0, false, false, false, false, false, false, false, 256, 0, 256,
            "#minecraft:infiniburn_overworld", "minecraft:the_end", Some(6000),
        ),
        _ => (
            1.0, false, false, true, true, true, false, true, 384, -64, 384,
            "#minecraft:infiniburn_overworld", "minecraft:overworld", None,
        ),
    };

    nbt_write_byte_field(buf, "piglin_safe", if dimension == "minecraft:the_nether" { 1 } else { 0 });
    nbt_write_byte_field(buf, "has_ceiling", if has_ceiling { 1 } else { 0 });
    nbt_write_byte_field(buf, "ultrawarm", if ultrawarm { 1 } else { 0 });
    nbt_write_byte_field(buf, "natural", if natural { 1 } else { 0 });
    nbt_write_float_field(buf, "ambient_light", 0.0);
    if let Some(time) = fixed_time {
        nbt_write_long_field(buf, "fixed_time", time);
    }
    nbt_write_string_field(buf, "infiniburn", infiniburn);
    nbt_write_byte_field(buf, "respawn_anchor_works", if respawn_anchor_works { 1 } else { 0 });
    nbt_write_byte_field(buf, "has_skylight", if has_skylight { 1 } else { 0 });
    nbt_write_byte_field(buf, "bed_works", if bed_works { 1 } else { 0 });
    nbt_write_string_field(buf, "effects", effects);
    nbt_write_byte_field(buf, "has_raids", if has_raids { 1 } else { 0 });
    nbt_write_double_field(buf, "coordinate_scale", coordinate_scale);
    nbt_write_int_field(buf, "logical_height", logical_height);
    nbt_write_int_field(buf, "min_y", min_y);
    nbt_write_int_field(buf, "height", height);
    nbt_write_int_field(buf, "monster_spawn_block_light_limit", 0);
    nbt_write_compound_start(buf, "monster_spawn_light_level");
    nbt_write_string_field(buf, "type", "minecraft:uniform");
    nbt_write_compound_start(buf, "value");
    nbt_write_int_field(buf, "max_inclusive", 7);
    nbt_write_int_field(buf, "min_inclusive", 0);
    nbt_write_compound_end(buf);
    nbt_write_compound_end(buf);
}

/// Baut ein Biome-Element Compound (für minecraft:worldgen/biome).
fn nbt_write_biome_element(buf: &mut BytesMut) {
    nbt_write_byte_field(buf, "has_precipitation", 1);
    nbt_write_float_field(buf, "temperature", 0.8);
    nbt_write_float_field(buf, "downfall", 0.4);

    // effects-Compound (wird vom Client erwartet)
    nbt_write_compound_start(buf, "effects");
    nbt_write_int_field(buf, "sky_color", 8364543);
    nbt_write_int_field(buf, "water_fog_color", 4341314);
    nbt_write_int_field(buf, "fog_color", 12638463);
    nbt_write_int_field(buf, "water_color", 4159204);
    nbt_write_compound_start(buf, "mood_sound");
    nbt_write_int_field(buf, "tick_delay", 6000);
    nbt_write_double_field(buf, "offset", 2.0);
    nbt_write_string_field(buf, "sound", "minecraft:ambient.cave");
    nbt_write_int_field(buf, "block_search_extent", 8);
    nbt_write_compound_end(buf);
    nbt_write_compound_end(buf);
}

/// Baut ein Chat-Type-Element Compound (für minecraft:chat_type).
fn nbt_write_chat_type_element(buf: &mut BytesMut) {
    nbt_write_compound_start(buf, "chat");
    nbt_write_string_field(buf, "translation_key", "chat.type.text");
    nbt_write_list_start(buf, "parameters", 0x08, 2);
    nbt_write_nbt_string_value(buf, "sender");
    nbt_write_nbt_string_value(buf, "content");
    nbt_write_compound_end(buf);

    nbt_write_compound_start(buf, "narration");
    nbt_write_string_field(buf, "translation_key", "chat.type.text.narration");
    nbt_write_list_start(buf, "parameters", 0x08, 2);
    nbt_write_nbt_string_value(buf, "sender");
    nbt_write_nbt_string_value(buf, "content");
    nbt_write_compound_end(buf);
}

fn nbt_write_nbt_string_value(buf: &mut BytesMut, value: &str) {
    let bytes = value.as_bytes();
    buf.put_u16(bytes.len() as u16);
    buf.extend_from_slice(bytes);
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

/// Map Chunk packet (0x14, S→C, Play).
/// Überträgt Chunk-Daten an den Client.
#[derive(Debug, Clone)]
pub struct MapChunkPacket {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub full_chunk: bool,
    pub primary_bit_mask: i32, // Bitmask für enthaltene Sektionen
    pub compressed_data: Vec<u8>, // NBT-komprimierte Chunk-Daten
}

impl MapChunkPacket {
    pub const PACKET_ID: i32 = 0x24;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        crate::protocol::codec::write_varint(buf, self.chunk_x);
        crate::protocol::codec::write_varint(buf, self.chunk_z);
        buf.put_u8(if self.full_chunk { 1 } else { 0 });
        crate::protocol::codec::write_varint(buf, self.primary_bit_mask);
        crate::protocol::codec::write_varint(buf, self.compressed_data.len() as i32);
        buf.extend_from_slice(&self.compressed_data);
        Ok(())
    }

    pub fn decode(data: &mut BytesMut) -> Result<Self> {
        let chunk_x = crate::protocol::codec::read_varint(data)?;
        let chunk_z = crate::protocol::codec::read_varint(data)?;
        let full_chunk = data.get_u8() != 0;
        let primary_bit_mask = crate::protocol::codec::read_varint(data)?;
        let data_len = crate::protocol::codec::read_varint(data)? as usize;
        if data.remaining() < data_len {
            return Err(crate::error::EngineError::from(
                crate::error::ProtocolError::UnexpectedEof,
            ));
        }
        let compressed_data = data.copy_to_bytes(data_len).to_vec();
        Ok(Self {
            chunk_x,
            chunk_z,
            full_chunk,
            primary_bit_mask,
            compressed_data,
        })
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
    pub dismount_vehicle: bool,
}

impl PlayerPositionAndLookPacket {
    pub const PACKET_ID: i32 = 0x3E;
    pub const STATE: ConnectionState = ConnectionState::Play;

    pub fn encode(&self, buf: &mut BytesMut) -> Result<()> {
        buf.put_f64(self.x);
        buf.put_f64(self.y);
        buf.put_f64(self.z);
        buf.put_f32(self.yaw);
        buf.put_f32(self.pitch);
        buf.put_u8(self.flags);
        crate::protocol::codec::write_varint(buf, self.teleport_id);
        buf.put_u8(if self.dismount_vehicle { 1 } else { 0 });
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
        let dismount_vehicle = data.get_u8() != 0;
        Ok(Self {
            x,
            y,
            z,
            yaw,
            pitch,
            flags,
            teleport_id,
            dismount_vehicle,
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
    // Play packets (C→S)
    TeleportConfirm(TeleportConfirmPacket),
    PlayerPosition(PlayerPositionPacket),
    PlayerPositionAndRotation(PlayerPositionAndRotationPacket),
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
            DecodedPacket::TeleportConfirm(_) => TeleportConfirmPacket::PACKET_ID,
            DecodedPacket::PlayerPosition(_) => PlayerPositionPacket::PACKET_ID,
            DecodedPacket::PlayerPositionAndRotation(_) => PlayerPositionAndRotationPacket::PACKET_ID,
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
}



