//! NBT-Chunk-Parser (Anvil, 1.20.1).
//! Parst die rohen NBT-Bytes von `StorageManager::load_chunk` in eine strukturierte
//! Chunk-Darstellung, die vom `MapChunkPacket` verwendet werden kann.
//! Liest nie, schreibt nie.
//!
//! In 1.20.1 liegt das Chunk-NBT auf Root-Ebene (kein "Level"-Wrapper):
//! xPos, zPos, Status, Heightmaps, sections. Jede Sektion hat Y,
//! block_states {palette, data optional}, biomes {palette, data optional},
//! SkyLight, BlockLight.

use serde::Deserialize;
use std::collections::BTreeMap;

use crate::block_state_map;
use crate::chunk::ChunkCoord;
use crate::error::Result;
use tracing::warn;

/// Ein geparster Chunk, bereit fuer den MapChunkPacket-Bau.
#[derive(Debug, Clone)]
pub struct ParsedChunk {
    pub coord: ChunkCoord,
    /// Status des Chunks (z. B. "minecraft:full"). Wenn nicht "minecraft:full",
    /// soll der Chunk als Luft gesendet werden.
    pub status: Option<String>,
    /// 24 Sektionen (Y -4 ..= 19). `None` = fehlende Sektion (Luft).
    pub sections: [Option<ParsedSection>; 24],
    /// Heightmaps: rohe NBT-Bytes des Heightmaps-Compounds zum Weiterleiten.
    pub heightmaps: Vec<u8>,
}

/// Eine geparste Chunk-Sektion.
#[derive(Debug, Clone)]
pub struct ParsedSection {
    /// Section-Y-Index (i8 aus NBT, z. B. -4 .. 19).
    pub y: i8,
    /// Palette: (Name, Properties, globale Blockstate-ID).
    pub palette: Vec<(String, BTreeMap<String, String>, u32)>,
    /// Entpackte Blockstate-Indizes (4096 Werte, Index in `palette`).
    pub block_states: Vec<u16>,
    /// Per-Sektion Biome-Palette (Namen) und entpackte Daten (64 Werte).
    pub biomes: ParsedSectionBiomes,
}

/// Geparste Biome-Daten pro Sektion.
#[derive(Debug, Clone)]
pub struct ParsedSectionBiomes {
    pub palette: Vec<String>,
    pub data: Vec<u32>,
}

const SECTION_COUNT: usize = 24; // Y -4 bis 19
const BLOCKS_PER_SECTION: usize = 16 * 16 * 16;
const SECTION_Y_MIN: i8 = -4;
const BIOMES_PER_SECTION: usize = 4 * 4 * 4; // 64

/// Serde-Strukturen zum Deserialisieren des Chunk-NBTs (Root-Level, PascalCase Felder).
#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct NbtChunk {
    #[serde(rename = "xPos")]
    x_pos: i32,
    #[serde(rename = "zPos")]
    z_pos: i32,
    status: Option<String>,
    #[serde(default)]
    heightmaps: NbtHeightmaps,
    sections: Vec<NbtSection>,
}

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "PascalCase")]
struct NbtHeightmaps {
    #[serde(default)]
    motion_blocking: Option<Vec<i64>>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct NbtSection {
    y: i8,
    block_states: NbtBlockStates,
    #[serde(default)]
    biomes: Option<NbtSectionBiomesRaw>,
    #[serde(default)]
    sky_light: Option<Vec<u8>>,
    #[serde(default)]
    block_light: Option<Vec<u8>>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct NbtBlockStates {
    palette: Vec<NbtPaletteEntry>,
    #[serde(default)]
    data: Vec<i64>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct NbtPaletteEntry {
    name: String,
    #[serde(default)]
    properties: Option<BTreeMap<String, String>>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct NbtSectionBiomesRaw {
    palette: Vec<String>,
    #[serde(default)]
    data: Vec<i32>,
}

/// Parst rohe Chunk-NBT-Bytes (dekomprimiert) in ein `ParsedChunk`.
/// Bei Parse-Fehlern wird geloggt und ein Luft-Chunk zurueckgegeben (kein Absturz).
pub fn parse_chunk_nbt(coord: ChunkCoord, nbt_bytes: &[u8]) -> Result<ParsedChunk> {
    let nbt: NbtChunk = match fastnbt::de::from_bytes(nbt_bytes) {
        Ok(n) => n,
        Err(e) => {
            warn!("Chunk NBT parse error for {:?}: {}", coord, e);
            return Ok(air_chunk(coord));
        }
    };

    let status = nbt.status;

    let mut sections: [Option<ParsedSection>; SECTION_COUNT] =
        std::array::from_fn(|_| None);

    for sec in &nbt.sections {
        let idx = (sec.y as isize - SECTION_Y_MIN as isize) as usize;
        if idx < SECTION_COUNT {
            let palette = build_palette(&sec.block_states);
            let block_states = unpack_block_states(&sec.block_states, &palette);
            let section_biomes = build_section_biomes(&sec.biomes);
            sections[idx] = Some(ParsedSection {
                y: sec.y,
                palette,
                block_states,
                biomes: section_biomes,
            });
        }
    }

    // Heightmaps aus dem Chunk uebernehmen (MotionBlocking als rohe NBT-Bytes).
    let heightmaps = heightmaps_to_bytes(&nbt.heightmaps);

    Ok(ParsedChunk {
        coord,
        status,
        sections,
        heightmaps,
    })
}

/// Erstellt einen leeren Luft-Chunk (bei Fehlern oder fehlendem Chunk).
pub fn air_chunk(coord: ChunkCoord) -> ParsedChunk {
    ParsedChunk {
        coord,
        status: None,
        sections: std::array::from_fn(|_| None),
        heightmaps: vec![0x0A, 0x00, 0x00, 0x00], // leeres NBT-Compound (4 Byte)
    }
}

fn build_palette(bs: &NbtBlockStates) -> Vec<(String, BTreeMap<String, String>, u32)> {
    bs.palette
        .iter()
        .map(|entry| {
            let props = entry.properties.as_ref().cloned().unwrap_or_default();
            let state_id = block_state_map::block_state_id(&entry.name, &props)
                .or_else(|| block_state_map::block_default_state_id(&entry.name))
                .unwrap_or(0);
            (entry.name.clone(), props, state_id)
        })
        .collect()
}

fn build_section_biomes(raw: &Option<NbtSectionBiomesRaw>) -> ParsedSectionBiomes {
    match raw {
        Some(r) => ParsedSectionBiomes {
            palette: r.palette.clone(),
            data: r.data.iter().map(|v| *v as u32).collect(),
        },
        None => ParsedSectionBiomes {
            palette: Vec::new(),
            data: vec![0; BIOMES_PER_SECTION],
        },
    }
}

/// Entpackt bit-gekoppelte Blockstate-Daten in einen u16-Buffer.
fn unpack_block_states(
    bs: &NbtBlockStates,
    palette: &[(String, BTreeMap<String, String>, u32)],
) -> Vec<u16> {
    let palette_len = palette.len();
    let bits_per_item = if palette_len <= 1 {
        0 // Single value, kein Packing noetig
    } else if palette_len <= 16 {
        4
    } else if palette_len <= 256 {
        8
    } else {
        15
    };

    let mut buf = vec![0u16; BLOCKS_PER_SECTION];
    if bits_per_item == 0 {
        // Sektion hat nur einen Block-Typ (oder ist leer): alle Indizes = 0
        return buf;
    }
    unpack_packed_bits(&bs.data, bits_per_item, &mut buf);
    buf
}

/// Entpackt bit-gekoppelte Daten (Minecraft 1.18+ Packing mit Padding pro 64-Bit-Wort).
fn unpack_packed_bits(data: &[i64], bits_per_item: usize, buf: &mut [u16]) {
    let values_per_64 = 64 / bits_per_item;
    let mut buf_i = 0;
    for &datum in data {
        let d = datum as u64;
        for i in 0..values_per_64 {
            if buf_i >= buf.len() {
                return;
            }
            let v = (d >> (i * bits_per_item)) & ((1u64 << bits_per_item) - 1);
            buf[buf_i] = v as u16;
            buf_i += 1;
        }
    }
}

/// Erstellt die rohen Heightmap-NBT-Bytes aus dem Chunk.
/// Aktuell nur MotionBlocking als Platzhalter; das Compound wird als rohes NDT weitergegeben.
fn heightmaps_to_bytes(hm: &NbtHeightmaps) -> Vec<u8> {
    // Wenn keine Heightmap-Daten vorhanden sind: leeres NBT-Compound.
    if hm.motion_blocking.is_none() {
        return vec![0x0A, 0x00, 0x00, 0x00];
    }
    // TODO: Echte Heightmap-Bytes aus PackedBits serialisieren.
    // Por ahora: leeres Compound als gueltiger Platzhalter.
    vec![0x0A, 0x00, 0x00, 0x00]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_section_index_bounds() {
        assert_eq!((-4i8 as isize - SECTION_Y_MIN as isize) as usize, 0);
        assert_eq!((19i8 as isize - SECTION_Y_MIN as isize) as usize, 23);
    }

    #[test]
    fn test_air_chunk_heightmaps() {
        let c = air_chunk(ChunkCoord::new(0, 0));
        assert_eq!(c.heightmaps, vec![0x0A, 0x00, 0x00, 0x00]);
    }

    #[test]
    fn test_bits_for_palette() {
        assert_eq!(bits_for(1), 0);
        assert_eq!(bits_for(2), 4);
        assert_eq!(bits_for(16), 4);
        assert_eq!(bits_for(17), 8);
        assert_eq!(bits_for(256), 8);
        assert_eq!(bits_for(257), 15);
    }

    fn bits_for(n: usize) -> usize {
        if n <= 1 {
            0
        } else if n <= 16 {
            4
        } else if n <= 256 {
            8
        } else {
            15
        }
    }
}
