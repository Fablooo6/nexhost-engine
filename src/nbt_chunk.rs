//! NBT-Chunk-Parser (Anvil, 1.20.1).
//! Parst die rohen NBT-Bytes von `StorageManager::load_chunk` in eine strukturierte
//! Chunk-Darstellung, die vom `MapChunkPacket` verwendet werden kann.
//! Liest nie, schreibt nie.

use serde::Deserialize;
use std::collections::BTreeMap;

use crate::block_state_map;
use crate::chunk::ChunkCoord;
use crate::error::Result;

/// Ein geparster Chunk, bereit fuer den MapChunkPacket-Bau.
#[derive(Debug, Clone)]
pub struct ParsedChunk {
    pub coord: ChunkCoord,
    /// Status des Chunks (z. B. "minecraft:full"). Wenn nicht "minecraft:full",
    /// soll der Chunk als Luft gesendet werden.
    pub status: Option<String>,
    /// 24 Sektionen (Y -4 ..= 19). `None` = fehlende Sektion (Luft).
    pub sections: [Option<ParsedSection>; 24],
    /// Biome-Palette (Namen) und entpackte Daten.
    pub biomes: ParsedBiomes,
    /// SkyLight pro Licht-Sektion (26 Werte, Some = vorhanden).
    pub sky_light: [Option<Vec<u8>>; 26],
    /// BlockLight pro Licht-Sektion (26 Werte).
    pub block_light: [Option<Vec<u8>>; 26],
    /// Heightmaps: rohe NBT-Bytes des Heightmaps-Compounds zum Weiterleiten.
    pub heightmaps: Option<Vec<u8>>,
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
}

/// Geparste Biome-Daten.
#[derive(Debug, Clone)]
pub struct ParsedBiomes {
    pub palette: Vec<String>,
    pub data: Vec<u32>,
}

const SECTION_COUNT: usize = 24; // Y -4 bis 19
const LIGHT_SECTION_COUNT: usize = 26;
const BLOCKS_PER_SECTION: usize = 16 * 16 * 16;
const SECTION_Y_MIN: i8 = -4;

/// Serde-Strukturen zum Deserialisieren des Chunk-NBTs (PascalCase Felder).
#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct NbtChunk {
    #[serde(rename = "DataVersion")]
    _data_version: i32,
    level: NbtLevel,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct NbtLevel {
    #[serde(rename = "xPos")]
    _x_pos: i32,
    #[serde(rename = "zPos")]
    _z_pos: i32,
    status: Option<String>,
    #[serde(default)]
    biomes: Option<NbtBiomes>,
    heightmaps: NbtHeightmaps,
    sections: Vec<NbtSection>,
    #[serde(default)]
    sky_light: Option<Vec<u8>>,
    #[serde(default)]
    block_light: Option<Vec<u8>>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct NbtBiomes {
    palette: Vec<String>,
    data: Vec<i32>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
struct NbtHeightmaps {
    motion_blocking: Option<Vec<i64>>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct NbtSection {
    y: i8,
    block_states: NbtBlockStates,
    #[serde(default)]
    sky_light: Option<Vec<u8>>,
    #[serde(default)]
    block_light: Option<Vec<u8>>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct NbtBlockStates {
    palette: Vec<NbtPaletteEntry>,
    data: Vec<i64>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct NbtPaletteEntry {
    name: String,
    #[serde(default)]
    properties: Option<BTreeMap<String, String>>,
}

/// Parst rohe Chunk-NBT-Bytes (dekomprimiert) in ein `ParsedChunk`.
/// Bei Parse-Fehlern wird ein Luft-Chunk zurueckgegeben (kein Absturz).
pub fn parse_chunk_nbt(coord: ChunkCoord, nbt_bytes: &[u8]) -> Result<ParsedChunk> {
    let nbt: NbtChunk = match fastnbt::de::from_bytes(nbt_bytes) {
        Ok(n) => n,
        Err(_) => return Ok(empty_chunk(coord)),
    };

    let status = nbt.level.status;

    let mut sections: [Option<ParsedSection>; SECTION_COUNT] =
        std::array::from_fn(|_| None);

    // Ersten Durchgang: Sektionen parsen.
    for sec in &nbt.level.sections {
        let idx = (sec.y as isize - SECTION_Y_MIN as isize) as usize;
        if idx < SECTION_COUNT {
            let palette = build_palette(&sec.block_states);
            let block_states = unpack_block_states(&sec.block_states, &palette);
            sections[idx] = Some(ParsedSection {
                y: sec.y,
                palette,
                block_states,
            });
        }
    }

    // Biome
    let biomes = match nbt.level.biomes {
        Some(b) => ParsedBiomes {
            palette: b.palette,
            data: b.data.iter().map(|v| *v as u32).collect(),
        },
        None => ParsedBiomes {
            palette: Vec::new(),
            data: vec![0; 1024],
        },
    };

    // Licht: globale Arrays + pro-Sektion ueberschreiben.
    let mut sky_light: [Option<Vec<u8>>; LIGHT_SECTION_COUNT] =
        std::array::from_fn(|_| None);
    let mut block_light: [Option<Vec<u8>>; LIGHT_SECTION_COUNT] =
        std::array::from_fn(|_| None);

    if let Some(sl) = &nbt.level.sky_light {
        for i in 0..LIGHT_SECTION_COUNT {
            sky_light[i] = Some(sl.clone());
        }
    }
    if let Some(bl) = &nbt.level.block_light {
        for i in 0..LIGHT_SECTION_COUNT {
            block_light[i] = Some(bl.clone());
        }
    }
    for sec in &nbt.level.sections {
        let idx = (sec.y as isize - SECTION_Y_MIN as isize) as usize;
        if idx < LIGHT_SECTION_COUNT {
            if let Some(sl) = &sec.sky_light {
                sky_light[idx] = Some(sl.clone());
            }
            if let Some(bl) = &sec.block_light {
                block_light[idx] = Some(bl.clone());
            }
        }
    }

    // Heightmaps: Platzhalter (leeres Compound).
    let heightmaps = Some(vec![0x0A, 0x00, 0x00]);

    Ok(ParsedChunk {
        coord,
        status,
        sections,
        biomes,
        sky_light,
        block_light,
        heightmaps,
    })
}

/// Erstellt einen leeren Luft-Chunk (bei Fehlern oder fehlendem Chunk).
pub fn air_chunk(coord: ChunkCoord) -> ParsedChunk {
    ParsedChunk {
        coord,
        status: None,
        sections: std::array::from_fn(|_| None),
        biomes: ParsedBiomes {
            palette: Vec::new(),
            data: vec![0; 1024],
        },
        sky_light: std::array::from_fn(|_| None),
        block_light: std::array::from_fn(|_| None),
        heightmaps: Some(vec![0x0A, 0x00, 0x00]), // leeres NBT-Compound
    }
}

/// Erstellt einen leeren Luft-Chunk (bei Fehlern oder fehlendem Chunk).
fn empty_chunk(coord: ChunkCoord) -> ParsedChunk {
    air_chunk(coord)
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

fn unpack_block_states(
    bs: &NbtBlockStates,
    palette: &[(String, BTreeMap<String, String>, u32)],
) -> Vec<u16> {
    let palette_len = palette.len();
    let bits_per_item = if palette_len <= 1 {
        1
    } else if palette_len <= 16 {
        4
    } else if palette_len <= 256 {
        8
    } else {
        15
    };
    let mut buf = vec![0u16; BLOCKS_PER_SECTION];
    // Vec<i64> kann nicht direkt unpack_into; wir nutzen die Logik manuell.
    unpack_packed_bits(&bs.data, bits_per_item, &mut buf);
    buf
}

/// Entpackt bit-gekoppelte Daten (1.16-Format mit Padding) in ein u16-Buffer.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_section_index_bounds() {
        assert_eq!((-4i8 as isize - SECTION_Y_MIN as isize) as usize, 0);
        assert_eq!((19i8 as isize - SECTION_Y_MIN as isize) as usize, 23);
    }

    #[test]
    fn test_bits_for() {
        assert_eq!(bits_for(1), 1);
        assert_eq!(bits_for(2), 4);
        assert_eq!(bits_for(16), 4);
        assert_eq!(bits_for(17), 8);
        assert_eq!(bits_for(256), 8);
        assert_eq!(bits_for(257), 15);
    }

    fn bits_for(n: usize) -> usize {
        if n <= 1 {
            1
        } else if n <= 16 {
            4
        } else if n <= 256 {
            8
        } else {
            15
        }
    }
}
