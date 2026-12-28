//! Storage module (M3 - Phase A: nur Lesen).
//! Anvil Region-Format (.mca) lesen, NBT via named-binary-tag.
//! Schreiben kommt in M6.

use crate::chunk::ChunkCoord;
use crate::error::Result;
use flate2::read::GzDecoder;
use serde::Deserialize;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Anvil-Region-Datei (.mca), deckt 32×32 Chunks ab.
struct AnvilRegionFile {
    path: PathBuf,
    #[allow(dead_code)]
    region_x: i32,
    #[allow(dead_code)]
    region_z: i32,
    offsets: [i32; 1024], // Sektor-Offset + Sektoren-Anzahl pro Chunk
    #[allow(dead_code)]
    timestamps: [i32; 1024],
}

impl AnvilRegionFile {
    /// Öffnet eine Region-Datei oder gibt None zurück, wenn sie nicht existiert.
    fn open<P: AsRef<Path>>(path: P, region_x: i32, region_z: i32) -> Option<Self> {
        let path = path.as_ref().to_path_buf();
        if !path.exists() {
            return None;
        }

        let mut file = File::open(&path).ok()?;

        // Header: 1024 Offsets (4 KB) + 1024 Timestamps (4 KB) = 8192 Byte
        let mut offset_data = [0u8; 4096];
        file.read_exact(&mut offset_data).ok()?;

        let mut timestamp_data = [0u8; 4096];
        file.read_exact(&mut timestamp_data).ok()?;

        let mut offsets = [0i32; 1024];
        for i in 0..1024 {
            offsets[i] = i32::from_be_bytes([
                offset_data[i * 4],
                offset_data[i * 4 + 1],
                offset_data[i * 4 + 2],
                offset_data[i * 4 + 3],
            ]);
        }

        let mut timestamps = [0i32; 1024];
        for i in 0..1024 {
            timestamps[i] = i32::from_be_bytes([
                timestamp_data[i * 4],
                timestamp_data[i * 4 + 1],
                timestamp_data[i * 4 + 2],
                timestamp_data[i * 4 + 3],
            ]);
        }

        Some(Self {
            path,
            region_x,
            region_z,
            offsets,
            timestamps,
        })
    }

    /// Lädt einen Chunk aus dieser Region-Datei (Region-interne Koordinaten).
    fn load_chunk(&self, chunk_x: i32, chunk_z: i32) -> Result<Option<Vec<u8>>> {
        let index = (chunk_z as usize) * 32 + (chunk_x as usize);
        let offset_entry = self.offsets[index];

        if offset_entry == 0 {
            return Ok(None); // Chunk existiert nicht in dieser Region
        }

        // Offset-Entry: 3 Byte Sektor-Offset (höchstes Bit ungenutzt), 1 Byte Sektoren-Anzahl
        let sector_offset = ((offset_entry >> 8) & 0x00FFFFFF) as u64;
        let sector_count = (offset_entry & 0xFF) as u64;

        if sector_offset == 0 || sector_count == 0 {
            return Ok(None);
        }

        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(sector_offset * 4096))?;

        // Chunk-Header: 4 Byte Daten-Länge (big-endian), 1 Byte Komprimierungs-Typ
        let mut len_buf = [0u8; 4];
        file.read_exact(&mut len_buf)?;
        let data_len = i32::from_be_bytes([len_buf[0], len_buf[1], len_buf[2], len_buf[3]]) as usize;

        let mut comp_type_buf = [0u8; 1];
        file.read_exact(&mut comp_type_buf)?;
        let comp_type = comp_type_buf[0];

        let compressed_len = data_len.saturating_sub(1);
        let mut compressed = vec![0u8; compressed_len];
        file.read_exact(&mut compressed)?;

        // Dekomprimieren
        let decompressed: Vec<u8> = match comp_type {
            1 => {
                // GZIP
                let mut decoder = GzDecoder::new(&compressed[..]);
                let mut out = Vec::new();
                decoder.read_to_end(&mut out)?;
                out
            }
            2 => {
                // ZLIB
                use flate2::read::ZlibDecoder;
                let mut decoder = ZlibDecoder::new(&compressed[..]);
                let mut out = Vec::new();
                decoder.read_to_end(&mut out)?;
                out
            }
            _ => {
                return Err(crate::error::EngineError::Internal(format!(
                    "Unbekannter Komprimierungstyp in Anvil-Chunk: {}",
                    comp_type
                )));
            }
        };

        Ok(Some(decompressed))
    }
}

/// Verwaltet den Zugriff auf Anvil-Region-Dateien.
pub struct StorageManager {
    world_path: PathBuf,
    #[allow(dead_code)]
    region_cache: Vec<Option<AnvilRegionFile>>, // Einfacher Cache, indexiert nach Region
}

impl StorageManager {
    pub fn new<P: AsRef<Path>>(world_path: P) -> Self {
        Self {
            world_path: world_path.as_ref().to_path_buf(),
            region_cache: Vec::new(),
        }
    }

    /// Gibt den Pfad zur Region-Datei für einen Chunk zurück.
    fn region_path(&self, chunk_x: i32, chunk_z: i32) -> PathBuf {
        let region_x = chunk_x.div_euclid(32);
        let region_z = chunk_z.div_euclid(32);
        self.world_path
            .join("region")
            .join(format!("r.{}.{}.mca", region_x, region_z))
    }

    /// Lädt einen Chunk aus der Anvil-Region-Datei.
    /// Gibt None zurück, wenn keine Datei existiert (leerer Chunk wird vom Aufrufer erstellt).
    pub fn load_chunk(&mut self, coord: ChunkCoord) -> Result<Option<Vec<u8>>> {
        let region_x = coord.x.div_euclid(32);
        let region_z = coord.z.div_euclid(32);

        let path = self.region_path(coord.x, coord.z);

        // Einfacher Cache: Region-Datei öffnen (kein persistierender Cache für M3)
        if let Some(region) = AnvilRegionFile::open(&path, region_x, region_z) {
            let chunk_x = coord.x.rem_euclid(32);
            let chunk_z = coord.z.rem_euclid(32);
            region.load_chunk(chunk_x, chunk_z)
        } else {
            Ok(None)
        }
    }

    /// Gibt den Welt-Pfad zurück.
    pub fn world_path(&self) -> &Path {
        &self.world_path
    }
}

/// Liest den Spawnpunkt aus `level.dat` (gzip-komprimiertes NBT: `Data.SpawnX/Y/Z`).
/// Gibt None zurueck, wenn die Datei fehlt oder nicht parsebar ist.
pub fn read_spawn_point(world_path: &Path) -> Option<(i32, i32, i32)> {
    let path = world_path.join("level.dat");
    let file = File::open(&path).ok()?;
    let mut decoder = GzDecoder::new(file);
    let mut decompressed = Vec::new();
    decoder.read_to_end(&mut decompressed).ok()?;

    #[derive(Deserialize, Debug)]
    #[serde(rename_all = "PascalCase")]
    struct LevelDat {
        data: LevelData,
    }

    #[derive(Deserialize, Debug)]
    #[serde(rename_all = "PascalCase")]
    struct LevelData {
        spawn_x: i32,
        spawn_y: i32,
        spawn_z: i32,
    }

    let level: LevelDat = fastnbt::de::from_bytes(&decompressed).ok()?;
    Some((level.data.spawn_x, level.data.spawn_y, level.data.spawn_z))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_region_path() {
        let storage = StorageManager::new("./world");
        let path = storage.region_path(0, 0);
        assert_eq!(path.file_name().unwrap(), "r.0.0.mca");

        let path = storage.region_path(100, 200);
        assert_eq!(path.file_name().unwrap(), "r.3.6.mca"); // 100/32=3, 200/32=6

        let path = storage.region_path(-1, -1);
        assert_eq!(path.file_name().unwrap(), "r.-1.-1.mca");
    }

    #[test]
    fn test_storage_new() {
        let storage = StorageManager::new("./world");
        assert!(storage.world_path().ends_with("world"));
    }
}
