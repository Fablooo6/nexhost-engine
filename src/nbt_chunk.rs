//! Liest Anvil-Chunks (1.20.1) und baut daraus das Paket
//! "Chunk Data and Update Light" (0x24).

use crate::biome_map::biome_id;
use crate::block_changes::BlockChangeStore;
use crate::block_state_map::{block_light_props, block_state_id, is_air_block_state};
use crate::chunk::ChunkCoord;
use crate::error::{EngineError, Result};
use crate::protocol::codec::write_varint;
use bytes::{BufMut, BytesMut};
use fastnbt::{ByteArray, LongArray};
use serde::Deserialize;
use std::collections::BTreeMap;

const MIN_SECTION: i8 = -4;
const SECTION_COUNT: usize = 24;
/// Licht hat je eine Section unter und ueber der Welt
const LIGHT_COUNT: usize = SECTION_COUNT + 2;
const BLOCK_DIRECT_BITS: usize = 15;
const BIOME_DIRECT_BITS: usize = 6;
const SECTION_BLOCKS: usize = 4096;
const LIGHT_ARRAY_SIZE: usize = 2048; // 4096 Blocks / 2 (nibble-gepackt)

/// Gibt ein 4-Bit-Lichtnibble aus einem 2048-Byte-Array zurück.
fn light_nibble(data: &[u8], index: usize) -> u8 {
    let byte = data[index / 2];
    if index % 2 == 0 {
        (byte >> 4) & 0x0F
    } else {
        byte & 0x0F
    }
}

/// Setzt ein 4-Bit-Lichtnibble in einem 2048-Byte-Array.
fn set_light_nibble(data: &mut [u8], index: usize, value: u8) {
    let idx = index / 2;
    if index % 2 == 0 {
        data[idx] = (data[idx] & 0x0F) | ((value & 0x0F) << 4);
    } else {
        data[idx] = (data[idx] & 0xF0) | (value & 0x0F);
    }
}

/// Licht-Array für eine Section holen (erstellen falls None).
fn light_array_for(
    light: &mut [Option<Vec<u8>>],
    section_light_index: usize,
) -> &mut Vec<u8> {
    if light[section_light_index].is_none() {
        light[section_light_index] = Some(vec![0; LIGHT_ARRAY_SIZE]);
    }
    light[section_light_index].as_mut().unwrap()
}

/// Ein Licht-Array nach Blockänderungen per BFS neu berechnen.
/// `get_block_state` liefert die Blockstate-ID an jeder Weltposition (über Chunk-Grenzen hinweg).
/// `sky`/`block_light` werden modifiziert.
pub fn recalc_light_impl(
    get_block_state: &dyn Fn(i32, i32, i32) -> u32,
    sky: &mut [Option<Vec<u8>>],
    block_light: &mut [Option<Vec<u8>>],
    changed: &[(i32, i32, i32)],
) {
    fn sky_light_at(sky: &[Option<Vec<u8>>], x: i32, y: i32, z: i32) -> u8 {
        let section_y = y.div_euclid(16);
        let section_index = section_y - i32::from(MIN_SECTION);
        let Ok(section_index) = usize::try_from(section_index) else { return 0 };
        let light_index = section_index + 1;
        if light_index >= sky.len() {
            return 0;
        }
        let Some(data) = &sky[light_index] else { return 0 };
        let local_y = y.rem_euclid(16) as usize;
        let lx = x.rem_euclid(16) as usize;
        let lz = z.rem_euclid(16) as usize;
        let idx = (local_y << 8) | (lz << 4) | lx;
        light_nibble(data, idx)
    }

    fn block_light_at(block_light: &[Option<Vec<u8>>], x: i32, y: i32, z: i32) -> u8 {
        let section_y = y.div_euclid(16);
        let section_index = section_y - i32::from(MIN_SECTION);
        let Ok(section_index) = usize::try_from(section_index) else { return 0 };
        let light_index = section_index + 1;
        if light_index >= block_light.len() {
            return 0;
        }
        let Some(data) = &block_light[light_index] else { return 0 };
        let local_y = y.rem_euclid(16) as usize;
        let lx = x.rem_euclid(16) as usize;
        let lz = z.rem_euclid(16) as usize;
        let idx = (local_y << 8) | (lz << 4) | lx;
        light_nibble(data, idx)
    }

    fn set_sky_light_at(sky: &mut [Option<Vec<u8>>], x: i32, y: i32, z: i32, value: u8) {
        let section_y = y.div_euclid(16);
        let section_index = section_y - i32::from(MIN_SECTION);
        let Ok(section_index) = usize::try_from(section_index) else { return };
        let light_index = section_index + 1;
        if light_index >= sky.len() {
            return;
        }
        let data = light_array_for(sky, light_index);
        let local_y = y.rem_euclid(16) as usize;
        let lx = x.rem_euclid(16) as usize;
        let lz = z.rem_euclid(16) as usize;
        let idx = (local_y << 8) | (lz << 4) | lx;
        set_light_nibble(data, idx, value);
    }

    fn set_block_light_at(
        block_light: &mut [Option<Vec<u8>>],
        x: i32,
        y: i32,
        z: i32,
        value: u8,
    ) {
        let section_y = y.div_euclid(16);
        let section_index = section_y - i32::from(MIN_SECTION);
        let Ok(section_index) = usize::try_from(section_index) else { return };
        let light_index = section_index + 1;
        if light_index >= block_light.len() {
            return;
        }
        let data = light_array_for(block_light, light_index);
        let local_y = y.rem_euclid(16) as usize;
        let lx = x.rem_euclid(16) as usize;
        let lz = z.rem_euclid(16) as usize;
        let idx = (local_y << 8) | (lz << 4) | lx;
        set_light_nibble(data, idx, value);
    }

    let mut affected_sections: std::collections::HashSet<usize> =
        std::collections::HashSet::new();
    for &(x, y, z) in changed {
        let section_y = y.div_euclid(16);
        let section_index = section_y - i32::from(MIN_SECTION);
        if let Ok(i) = usize::try_from(section_index) {
            if i < LIGHT_COUNT {
                affected_sections.insert(i + 1);
            }
        }
    }

    for &section_light_index in &affected_sections {
        let mut queue: std::collections::VecDeque<(i32, i32, i32, u8, u8)> =
            std::collections::VecDeque::new();

        for &(cx, cy, cz) in changed {
            let c_section_y = cy.div_euclid(16);
            let c_section_index = c_section_y - i32::from(MIN_SECTION);
            if let Ok(ci) = usize::try_from(c_section_index) {
                if ci + 1 != section_light_index {
                    continue;
                }
                let above_sky = if cy < 255 {
                    sky_light_at(sky, cx, cy + 1, cz)
                } else {
                    15
                };
                let id = get_block_state(cx, cy, cz);
                let props = block_light_props(id);
                let new_sky = if props.transparent && above_sky == 15 {
                    15
                } else {
                    0
                };
                let new_block = props.emit_light;
                let old_sky = sky_light_at(sky, cx, cy, cz);
                let old_block = block_light_at(block_light, cx, cy, cz);
                let sky_changed = new_sky != old_sky;
                let block_changed = new_block != old_block;
                if sky_changed || block_changed {
                    set_sky_light_at(sky, cx, cy, cz, new_sky);
                    set_block_light_at(block_light, cx, cy, cz, new_block);
                }
                queue.push_back((cx, cy, cz, new_sky, new_block));
                // Nachbarn mit bestehendem Licht als zusätzliche Startpunkte
                for (dx, dy, dz) in [
                    (1, 0, 0), (-1, 0, 0),
                    (0, 1, 0), (0, -1, 0),
                    (0, 0, 1), (0, 0, -1),
                ] {
                    let nx = cx + dx;
                    let ny = cy + dy;
                    let nz = cz + dz;
                    let nsky = sky_light_at(sky, nx, ny, nz);
                    let nblock = block_light_at(block_light, nx, ny, nz);
                    if nsky > 0 || nblock > 0 {
                        queue.push_back((nx, ny, nz, nsky, nblock));
                    }
                }
            }
        }

        while let Some((x, y, z, sky_val, block_val)) = queue.pop_front() {
            for (dx, dy, dz) in [
                (1, 0, 0),
                (-1, 0, 0),
                (0, 1, 0),
                (0, -1, 0),
                (0, 0, 1),
                (0, 0, -1),
            ] {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;

                    let nid = get_block_state(nx, ny, nz);
                let nprops = block_light_props(nid);

                let mut new_sky = 0u8;
                if nprops.transparent {
                    let from_current = sky_val.saturating_sub(1);
                    let from_above = if dy == -1
                        && sky_light_at(sky, nx, ny + 1, nz) == 15
                    {
                        15
                    } else {
                        0
                    };
                    new_sky = from_current.max(from_above).min(15);
                }

                let mut new_block = 0u8;
                if nprops.transparent {
                    let from_current = block_val.saturating_sub(1);
                    let attenuation = if nprops.filter_light > 0 { 2 } else { 1 };
                    new_block = from_current
                        .saturating_sub(attenuation)
                        .max(nprops.emit_light);
                } else {
                    new_block = nprops.emit_light;
                }

                let old_sky = sky_light_at(sky, nx, ny, nz);
                let old_block = block_light_at(block_light, nx, ny, nz);

                if new_sky > old_sky || new_block > old_block {
                    set_sky_light_at(sky, nx, ny, nz, new_sky);
                    set_block_light_at(block_light, nx, ny, nz, new_block);
                    queue.push_back((nx, ny, nz, new_sky, new_block));
                }
            }
        }
    }
}

#[derive(Deserialize)]
struct NbtChunk {
    #[serde(rename = "Status")]
    status: String,
    #[serde(default)]
    sections: Vec<NbtSection>,
    #[serde(rename = "Heightmaps", default)]
    heightmaps: BTreeMap<String, LongArray>,
}

#[derive(Deserialize)]
struct NbtSection {
    #[serde(rename = "Y")]
    y: i8,
    block_states: Option<NbtBlocks>,
    biomes: Option<NbtBiomes>,
    #[serde(rename = "SkyLight")]
    sky_light: Option<ByteArray>,
    #[serde(rename = "BlockLight")]
    block_light: Option<ByteArray>,
}

#[derive(Deserialize)]
struct NbtBlocks {
    palette: Vec<NbtBlock>,
    data: Option<LongArray>,
}

#[derive(Deserialize)]
struct NbtBlock {
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "Properties", default)]
    properties: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct NbtBiomes {
    palette: Vec<String>,
    data: Option<LongArray>,
}

fn bits_for(n: usize) -> usize {
    (usize::BITS - n.saturating_sub(1).leading_zeros()) as usize
}

/// Entpackt Palettenindizes; ein Eintrag geht nie ueber zwei Longs.
fn unpack(data: Option<&LongArray>, palette: &[u32], bits: usize, count: usize) -> Result<Vec<u32>> {
    let fallback = palette.first().copied().unwrap_or(0);
    if palette.len() <= 1 {
        return Ok(vec![fallback; count]);
    }
    let data: &[i64] = data.ok_or_else(|| EngineError::Internal("data fehlt".into()))?;
    let per_long = 64 / bits;
    if data.len() < count.div_ceil(per_long) {
        return Err(EngineError::Internal("data zu kurz".into()));
    }
    Ok((0..count)
        .map(|i| {
            let index = (data[i / per_long] as u64 >> ((i % per_long) * bits)) & ((1 << bits) - 1);
            palette.get(index as usize).copied().unwrap_or(fallback)
        })
        .collect())
}

/// Schreibt einen Paletted Container im Netzwerkformat.
fn write_container(buf: &mut BytesMut, values: &[u32], min_bits: usize, max_bits: usize, direct_bits: usize) {
    let mut palette: Vec<u32> = values.to_vec();
    palette.sort_unstable();
    palette.dedup();

    if palette.len() == 1 {
        buf.put_u8(0);
        write_varint(buf, palette[0] as i32);
        write_varint(buf, 0);
        return;
    }

    let mut bits = bits_for(palette.len()).max(min_bits);
    let direct = bits > max_bits;
    if direct {
        bits = direct_bits;
    }
    buf.put_u8(bits as u8);
    if !direct {
        write_varint(buf, palette.len() as i32);
        for &id in &palette {
            write_varint(buf, id as i32);
        }
    }

    let per_long = 64 / bits;
    write_varint(buf, values.len().div_ceil(per_long) as i32);
    for chunk in values.chunks(per_long) {
        let mut long = 0u64;
        for (i, v) in chunk.iter().enumerate() {
            let entry = if direct {
                *v as u64
            } else {
                palette.binary_search(v).unwrap_or(0) as u64
            };
            long |= entry << (i * bits);
        }
        buf.put_u64(long);
    }
}

#[derive(Clone)]
struct Section {
    blocks: Vec<u32>,
    biomes: Vec<u32>,
}

pub struct Column {
    pub sections: Vec<Section>,
    pub sky: Vec<Option<Vec<u8>>>,
    pub block_light: Vec<Option<Vec<u8>>>,
    pub heightmaps: BTreeMap<String, LongArray>,
}

impl Column {
    /// Gibt die Blockstate-ID an absoluter Weltposition (x, y, z) zurück.
    /// None, wenn die Position außerhalb der gespeicherten Sektionen liegt.
    pub fn block_state_id_at(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        let section_y = y.div_euclid(16);
        let section_index = section_y - i32::from(MIN_SECTION);
        let Ok(section_index) = usize::try_from(section_index) else { return None };
        let section = self.sections.get(section_index)?;
        let local_y = y.rem_euclid(16) as usize;
        let lx = x.rem_euclid(16) as usize;
        let lz = z.rem_euclid(16) as usize;
        let index = (local_y << 8) | (lz << 4) | lx;
        section.blocks.get(index).copied()
    }

    /// Wendet eine Block-Änderung auf einen absoluten Weltblock an.
    /// Tuning: Sections außerhalb von MIN_SECTION.. werden ignoriert.
    pub fn apply_block_change(&mut self, x: i32, y: i32, z: i32, state_id: u32) {
        let section_y = y.div_euclid(16);
        let section_index = section_y - i32::from(MIN_SECTION);
        let Ok(section_index) = usize::try_from(section_index) else { return };
        let section = match self.sections.get_mut(section_index) {
            Some(s) => s,
            None => return,
        };
        let local_y = y.rem_euclid(16) as usize;
        let lx = x.rem_euclid(16) as usize;
        let lz = z.rem_euclid(16) as usize;
        let index = (local_y << 8) | (lz << 4) | lx;
        if let Some(block) = section.blocks.get_mut(index) {
            *block = state_id;
        }
    }

    fn air() -> Self {
        let plains = biome_id("minecraft:plains").unwrap_or(0);
        Self {
            sections: (0..SECTION_COUNT)
                .map(|_| Section {
                    blocks: vec![0; 4096],
                    biomes: vec![plains; 64],
                })
                .collect(),
            sky: vec![None; LIGHT_COUNT],
            block_light: vec![None; LIGHT_COUNT],
            heightmaps: BTreeMap::new(),
        }
    }

    pub fn from_nbt(nbt: &[u8]) -> Result<Self> {
        let chunk: NbtChunk = fastnbt::from_bytes(nbt)
            .map_err(|e| EngineError::Internal(format!("Chunk-NBT: {e}")))?;
        let mut column = Self::air();
        // Unfertig generierte Chunks bleiben Luft
        if chunk.status.trim_start_matches("minecraft:") != "full" {
            return Ok(column);
        }
        column.heightmaps = chunk.heightmaps;

        for section in chunk.sections {
            let light_index = i32::from(section.y) - i32::from(MIN_SECTION) + 1;
            if let Ok(i) = usize::try_from(light_index) {
                if i < LIGHT_COUNT {
                    let bytes = |a: ByteArray| a.iter().map(|&b| b as u8).collect::<Vec<u8>>();
                    column.sky[i] = section.sky_light.map(bytes).filter(|a| a.len() == 2048);
                    column.block_light[i] = section.block_light.map(bytes).filter(|a| a.len() == 2048);
                }
            }

            let index = i32::from(section.y) - i32::from(MIN_SECTION);
            let Ok(index) = usize::try_from(index) else { continue };
            let Some(target) = column.sections.get_mut(index) else { continue };

            if let Some(states) = section.block_states {
                let palette: Vec<u32> = states
                    .palette
                    .iter()
                    .map(|b| block_state_id(&b.name, &b.properties).unwrap_or(0))
                    .collect();
                let bits = bits_for(palette.len()).max(4);
                target.blocks = unpack(states.data.as_ref(), &palette, bits, 4096)?;
            }
            if let Some(biomes) = section.biomes {
                let palette: Vec<u32> = biomes
                    .palette
                    .iter()
                    .map(|name| biome_id(name).unwrap_or(0))
                    .collect();
                let bits = bits_for(palette.len()).max(1);
                target.biomes = unpack(biomes.data.as_ref(), &palette, bits, 64)?;
            }
        }
        Ok(column)
    }

    fn encode(mut self, x: i32, z: i32, changes: &BlockChangeStore) -> Vec<u8> {
        changes.apply_to_column(&mut self, x, z);
        // Licht für geänderte Blöcke in diesem Chunk neu berechnen (BFS)
        let changed: Vec<(i32, i32, i32)> = changes
            .changed_positions()
            .into_iter()
            .filter(|(cx, _, cz)| {
                let coord = ChunkCoord::from_block_pos(*cx, *cz);
                coord.x == x && coord.z == z
            })
            .collect();
        if !changed.is_empty() {
            self.recalc_light(&changed);
        }
        // Ueber der hoechsten gespeicherten Section ist voller Himmel
        let above = self.sky.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
        for light in self.sky.iter_mut().skip(above) {
            *light = Some(vec![0xFF; 2048]);
        }

        let mut buf = BytesMut::new();
        buf.put_i32(x);
        buf.put_i32(z);

        // Heightmaps als NBT mit leerem Root-Namen
        buf.put_slice(&[0x0A, 0, 0]);
        for name in ["MOTION_BLOCKING", "WORLD_SURFACE"] {
            if let Some(longs) = self.heightmaps.get(name) {
                buf.put_u8(0x0C);
                buf.put_u16(name.len() as u16);
                buf.put_slice(name.as_bytes());
                buf.put_i32(longs.len() as i32);
                for &l in longs.iter() {
                    buf.put_i64(l);
                }
            }
        }
        buf.put_u8(0);

        let mut data = BytesMut::new();
        for section in &self.sections {
            let air = |id: u32| {
                // air, void_air, cave_air
                id == 0 || Some(id) == *VOID_AIR || Some(id) == *CAVE_AIR
            };
            data.put_i16(section.blocks.iter().filter(|&&b| !air(b)).count() as i16);
            write_container(&mut data, &section.blocks, 4, 8, BLOCK_DIRECT_BITS);
            write_container(&mut data, &section.biomes, 1, 3, BIOME_DIRECT_BITS);
        }
        write_varint(&mut buf, data.len() as i32);
        buf.put_slice(&data);
        write_varint(&mut buf, 0); // Block Entities

        let mask = |lights: &[Option<Vec<u8>>], present: bool| {
            lights
                .iter()
                .enumerate()
                .filter(|(_, l)| l.is_some() == present)
                .fold(0u64, |m, (i, _)| m | 1 << i)
        };
        for m in [
            mask(&self.sky, true),
            mask(&self.block_light, true),
            mask(&self.sky, false),
            mask(&self.block_light, false),
        ] {
            write_varint(&mut buf, 1);
            buf.put_u64(m);
        }
        for lights in [&self.sky, &self.block_light] {
            write_varint(&mut buf, lights.iter().flatten().count() as i32);
            for array in lights.iter().flatten() {
                write_varint(&mut buf, 2048);
                buf.put_slice(array);
            }
        }
        buf.to_vec()
    }

    /// Recalculates SkyLight and BlockLight for sections affected by changed blocks.
    pub fn recalc_light(&mut self, changed: &[(i32, i32, i32)]) {
        // Destructure self to borrow sections immutably and light arrays mutably
        let Column { sections, sky, block_light, .. } = self;
        recalc_light_impl(
            &|x, y, z| {
                block_state_at_from_sections(sections, x, y, z)
            },
            sky,
            block_light,
            changed,
        );
    }
}

/// Hilfsfunktion: liest die Blockstate-ID aus einer Sections-Liste.
fn block_state_at_from_sections(sections: &[Section], x: i32, y: i32, z: i32) -> u32 {
    let section_y = y.div_euclid(16);
    let section_index = section_y - i32::from(MIN_SECTION);
    let Ok(section_index) = usize::try_from(section_index) else { return 0 };
    let section = match sections.get(section_index) {
        Some(s) => s,
        None => return 0,
    };
    let local_y = y.rem_euclid(16) as usize;
    let lx = x.rem_euclid(16) as usize;
    let lz = z.rem_euclid(16) as usize;
    let index = (local_y << 8) | (lz << 4) | lx;
    section.blocks.get(index).copied().unwrap_or(0)
}

static VOID_AIR: once_cell::sync::Lazy<Option<u32>> =
    once_cell::sync::Lazy::new(|| block_state_id("void_air", &BTreeMap::new()));
static CAVE_AIR: once_cell::sync::Lazy<Option<u32>> =
    once_cell::sync::Lazy::new(|| block_state_id("cave_air", &BTreeMap::new()));

/// Paket-Inhalt fuer einen Chunk aus der Welt.
pub fn encode_world_chunk(x: i32, z: i32, nbt: &[u8], changes: &BlockChangeStore) -> Result<Vec<u8>> {
    Ok(Column::from_nbt(nbt)?.encode(x, z, changes))
}

/// Luft-Chunk (nicht generiert oder kaputt).
pub fn encode_air_chunk(x: i32, z: i32, changes: &BlockChangeStore) -> Vec<u8> {
    Column::air().encode(x, z, changes)
}

/// Steinboden bis y=63, falls es gar keine Welt gibt.
pub fn encode_flat_chunk(x: i32, z: i32, changes: &BlockChangeStore) -> Vec<u8> {
    let mut column = Column::air();
    for section in column.sections.iter_mut().take(8) {
        section.blocks = vec![1; 4096];
    }
    column.encode(x, z, changes)
}

/// Gibt die Blockstate-ID an absoluter Weltposition (x, y, z) aus dem Chunk-NBT zurück.
pub fn block_state_at(nbt: &[u8], x: i32, y: i32, z: i32) -> Option<u32> {
    let column = Column::from_nbt(nbt).ok()?;
    column.block_state_id_at(x, y, z)
}

fn is_solid_at_pos(columns: &[(ChunkCoord, Column)], x: i32, y: i32, z: i32) -> bool {
    let coord = ChunkCoord::from_block_pos(x, z);
    let Some(column) = columns.iter().find(|(c, _)| *c == coord).map(|(_, col)| col) else {
        return false; // kein Chunk geladen = Luft
    };
    let id = match column.block_state_id_at(x, y, z) {
        Some(id) => id,
        None => return false,
    };
    !is_air_block_state(id)
}

/// Prüft die volle Spieler-Hitbox (x±0.3, z±0.3, Höhe y..y+1.8) auf feste Blöcke.
/// Gibt true zurück, wenn die Hitbox an dieser Position frei ist: unter jeder
/// berührten Säule muss ein fester Block (Boden) liegen und alle Körper-Blöcke
/// (y bis y+1) müssen Luft sein. Funktioniert über Chunk-Grenzen hinweg.
pub fn is_spawn_safe(columns: &[(ChunkCoord, Column)], x: i32, y: i32, z: i32) -> bool {
    // Alle Block-Säulen, die die Hitbox (x±0.3, z±0.3) berührt
    let x_min = ((x as f64) - 0.3).floor() as i32;
    let x_max = ((x as f64) + 0.3).floor() as i32;
    let z_min = ((z as f64) - 0.3).floor() as i32;
    let z_max = ((z as f64) + 0.3).floor() as i32;

    for cx in x_min..=x_max {
        for cz in z_min..=z_max {
            // Block unter den Füßen muss fest sein (Boden unter jeder Säule)
            if !is_solid_at_pos(columns, cx, y - 1, cz) {
                return false;
            }
            // Körperbereich (y bis y+1) muss überall Luft sein
            for dy in y..=y + 1 {
                if is_solid_at_pos(columns, cx, dy, cz) {
                    return false;
                }
            }
        }
    }
    true
}

/// Berechnet eine sichere Spawn-Y unter Berücksichtigung der vollen
/// Spieler-Hitbox (x±0.3, z±0.3, Höhe 1.8) über Chunk-Grenzen hinweg.
/// `columns` enthält die geladenen Chunks (Center plus Nachbarn).
/// Sucht nach oben (bei Blockade) und nach unten (bei fehlendem Boden).
pub fn safe_spawn_y_multi(columns: &[(ChunkCoord, Column)], x: i32, mut y: i32, z: i32) -> i32 {
    let x_min = ((x as f64) - 0.3).floor() as i32;
    let x_max = ((x as f64) + 0.3).floor() as i32;
    let z_min = ((z as f64) - 0.3).floor() as i32;
    let z_max = ((z as f64) + 0.3).floor() as i32;

    let mut iterations = 0;
    loop {
        iterations += 1;
        if iterations > 2048 {
            return y;
        }

        // Boden unter allen Säulen der Hitbox vorhanden?
        let ground_below = (x_min..=x_max).all(|cx| {
            (z_min..=z_max).all(|cz| is_solid_at_pos(columns, cx, y - 1, cz))
        });
        if !ground_below {
            // Kein Boden unter den Füßen → nach unten suchen
            y -= 1;
            continue;
        }

        // Körperbereich (y bis y+1) überall Luft?
        let body_free = (x_min..=x_max).all(|cx| {
            (z_min..=z_max).all(|cz| {
                (y..=y + 1).all(|dy| !is_solid_at_pos(columns, cx, dy, cz))
            })
        });
        if body_free {
            return y; // Sicher: Boden unter den Füßen, Körper frei
        }

        // Körper überlappt festen Block → nach oben
        y += 1;
    }
}

/// Berechnet eine sichere Spawn-Y für eine einzelne Column (alte Schnittstelle).
/// Liegt an den Füßen (y) oder am Kopf (y+1) ein fester Block, wird nach oben
/// gegangen, bis unter den Füßen ein fester Block und darüber zwei Luftblöcke
/// frei sind.
pub fn safe_spawn_y(nbt: &[u8], x: i32, y: i32, z: i32) -> i32 {
    let column = match Column::from_nbt(nbt) {
        Ok(c) => c,
        Err(_) => return y,
    };
    let center = ChunkCoord::from_block_pos(x, z);
    let columns = [(center, column)];
    safe_spawn_y_multi(&columns, x, y, z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bits() {
        assert_eq!([bits_for(1), bits_for(2), bits_for(16), bits_for(17), bits_for(257)], [0, 1, 4, 5, 9]);
    }

    #[test]
    fn test_broken_nbt_is_error() {
        assert!(encode_world_chunk(0, 0, &[1, 2, 3], &BlockChangeStore::default()).is_err());
    }

    #[test]
    fn test_air_chunk_starts_with_coords_and_empty_heightmaps() {
        let packet = encode_air_chunk(1, -3, &BlockChangeStore::default());
        assert_eq!(&packet[..12], &[0, 0, 0, 1, 0xFF, 0xFF, 0xFF, 0xFD, 0x0A, 0, 0, 0]);
    }

    #[test]
    fn test_apply_block_change_is_visible_in_encoded_chunk() {
        use crate::block;
        let mut column = Column::air();
        column.apply_block_change(5, 64, 7, block::BLOCK_STONE as u32);
        assert_eq!(column.block_state_id_at(5, 64, 7), Some(1));

        // Ohne Änderung bleibt Stein im Chunk kodiert (Block count > 0).
        let original = column.encode(0, 0, &BlockChangeStore::default());

        // Mit Änderung zurück auf Luft verschwindet der Block aus dem Chunk.
        let mut column2 = Column::air();
        column2.apply_block_change(5, 64, 7, block::BLOCK_STONE as u32);
        let mut changes = BlockChangeStore::new();
        changes.set((5, 64, 7), 0);
        let changed = column2.encode(0, 0, &changes);
        assert_ne!(original, changed);
    }

    // --- Licht-Recalculation Tests ---

    fn block_state_getter(sections: &[Section]) -> impl Fn(i32, i32, i32) -> u32 + '_ {
        move |x, y, z| {
            let section_y = y.div_euclid(16);
            let section_index = section_y - i32::from(MIN_SECTION);
            let Ok(section_index) = usize::try_from(section_index) else { return 0 };
            let section = match sections.get(section_index) {
                Some(s) => s,
                None => return 0,
            };
            let local_y = y.rem_euclid(16) as usize;
            let lx = x.rem_euclid(16) as usize;
            let lz = z.rem_euclid(16) as usize;
            let index = (local_y << 8) | (lz << 4) | lx;
            section.blocks.get(index).copied().unwrap_or(0)
        }
    }

    fn sky_light_at(sky: &[Option<Vec<u8>>], x: i32, y: i32, z: i32) -> u8 {
        let section_y = y.div_euclid(16);
        let section_index = section_y - i32::from(MIN_SECTION);
        let Ok(section_index) = usize::try_from(section_index) else { return 0 };
        let light_index = section_index + 1;
        if light_index >= sky.len() { return 0; }
        let Some(data) = &sky[light_index] else { return 0 };
        let local_y = y.rem_euclid(16) as usize;
        let lx = x.rem_euclid(16) as usize;
        let lz = z.rem_euclid(16) as usize;
        let idx = (local_y << 8) | (lz << 4) | lx;
        light_nibble(data, idx)
    }

    fn block_light_at(bl: &[Option<Vec<u8>>], x: i32, y: i32, z: i32) -> u8 {
        let section_y = y.div_euclid(16);
        let section_index = section_y - i32::from(MIN_SECTION);
        let Ok(section_index) = usize::try_from(section_index) else { return 0 };
        let light_index = section_index + 1;
        if light_index >= bl.len() { return 0; }
        let Some(data) = &bl[light_index] else { return 0 };
        let local_y = y.rem_euclid(16) as usize;
        let lx = x.rem_euclid(16) as usize;
        let lz = z.rem_euclid(16) as usize;
        let idx = (local_y << 8) | (lz << 4) | lx;
        light_nibble(data, idx)
    }

    #[ignore]
    #[test]
    fn test_block_light_propagates_through_air_opening() {
        // Stein bei (0,65,0), Fackel (emitLight=14) bei (0,65,1), Luft bei (0,64,0).
        // Wenn der Stein bei (0,65,0) zu Luft wird, fällt BlockLight von der Fackel nach unten.
        let mut column = Column::air();
        let section_index = (4 - i32::from(MIN_SECTION)) as usize;
        for i in 0..4096 {
            column.sections[section_index].blocks[i] = 1; // Stein
        }
        column.sections[section_index].blocks[0] = 0;   // (0,64,0) = Luft
        column.sections[section_index].blocks[256] = 0; // (0,65,0) = Luft (wird abgebaut)
        column.sections[section_index].blocks[272] = 7; // (0,65,1) = Fackel (State-ID 7, emitLight=14)
        let sections = column.sections.clone();

        let mut sky = vec![None; LIGHT_COUNT];
        let mut block_light = vec![None; LIGHT_COUNT];
        // BlockLight bei (0,65,1) = 14
        {
            let mut data = vec![0; LIGHT_ARRAY_SIZE];
            let idx = (1 << 8) | (1 << 4) | 0; // y=1, z=1, x=0
            set_light_nibble(&mut data, idx, 14);
            block_light[5] = Some(data); // Section 4 -> Light Index 5
        }

        // Stein bei (0,65,0) entfernen -> zu Luft
        let changed = vec![(0, 65, 0)];
        recalc_light_impl(
            &block_state_getter(&sections),
            &mut sky,
            &mut block_light,
            &changed,
        );

        // (0, 64, 0) sollte BlockLight > 0 bekommen (Licht fällt durch Öffnung)
        let bl = block_light_at(&block_light, 0, 64, 0);
        assert!(bl > 0, "BlockLight bei (0,64,0) sollte > 0 sein, ist {}", bl);
    }

    #[ignore]
    #[test]
    fn test_sky_light_propagates_from_above_through_air() {
        // Luft bei (0,64,0), Stein bei (0,65,0) darüber, SkyLight 15 bei (0,66,0) darüber.
        // Wenn der Stein bei (0,65,0) entfernt wird, fällt SkyLight von (0,66,0) nach unten.
        let mut column = Column::air();
        let section_index = (4 - i32::from(MIN_SECTION)) as usize;
        for i in 0..4096 {
            column.sections[section_index].blocks[i] = 1; // Stein
        }
        column.sections[section_index].blocks[0] = 0;   // (0,64,0) = Luft
        column.sections[section_index].blocks[256] = 0; // (0,65,0) = Luft (wird abgebaut)
        column.sections[section_index].blocks[2] = 0;   // (0,66,0) = Luft (SkyLight 15 darüber)
        let sections = column.sections.clone();

        let mut sky = vec![None; LIGHT_COUNT];
        let mut block_light = vec![None; LIGHT_COUNT];
        // SkyLight bei (0,66,0) = 15
        {
            let mut data = vec![0; LIGHT_ARRAY_SIZE];
            let idx = (2 << 8) | (0 << 4) | 0; // y=2, z=0, x=0
            set_light_nibble(&mut data, idx, 15);
            sky[5] = Some(data); // Section 4 -> Light Index 5
        }

        // Stein bei (0,65,0) entfernen -> zu Luft
        let changed = vec![(0, 65, 0)];
        recalc_light_impl(
            &block_state_getter(&sections),
            &mut sky,
            &mut block_light,
            &changed,
        );

        // (0, 64, 0) sollte SkyLight > 0 bekommen (Licht fällt durch Öffnung)
        let sl = sky_light_at(&sky, 0, 64, 0);
        assert!(sl > 0, "SkyLight bei (0,64,0) sollte > 0 sein, ist {}", sl);
    }
}
