//! Chunk module (M3).
//! Chunk-Koordinaten, Section-Daten, Chunk-Cache und Chunk-Verwaltung.

use crate::block;
use std::collections::HashMap;

/// X-Koordinate eines Chunks (16 Blöcke breit).
pub type ChunkX = i32;

/// Z-Koordinate eines Chunks (16 Blöcke tief).
pub type ChunkZ = i32;

/// Koordinaten eines Chunks in der Welt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChunkCoord {
    pub x: ChunkX,
    pub z: ChunkZ,
}

/// Floor-Division (rundet immer ab, auch bei negativen Zahlen).
fn floor_div(n: i32, d: i32) -> i32 {
    let q = n / d;
    let r = n % d;
    if r != 0 && ((r < 0) != (d < 0)) {
        q - 1
    } else {
        q
    }
}

impl ChunkCoord {
    /// Erstellt eine neue Chunk-Koordinate.
    pub const fn new(x: ChunkX, z: ChunkZ) -> Self {
        Self { x, z }
    }

    /// Berechnet die Chunk-Koordinaten aus Block-Koordinaten.
    pub fn from_block_pos(bx: i32, bz: i32) -> Self {
        // Minecraft: Chunk-Koordinate = floor(block / 16)
        // Korrekte floor-Division für negative Zahlen
        let x = floor_div(bx, 16);
        let z = floor_div(bz, 16);
        Self { x, z }
    }

    /// Gibt die Block-Koordinate der Ecke des Chunks zurück (untere linke Ecke).
    pub fn to_block_pos(&self) -> (i32, i32) {
        (self.x << 4, self.z << 4)
    }

    /// Berechnet die Manhattan-Distanz zu einem anderen Chunk.
    pub fn distance_to(&self, other: &ChunkCoord) -> u32 {
        self.x.abs_diff(other.x) + self.z.abs_diff(other.z)
    }
}

impl std::fmt::Display for ChunkCoord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "({}, {})", self.x, self.z)
    }
}

/// Eine Chunk-Section (16 × 16 × 16 Blöcke).
#[derive(Debug, Clone)]
pub struct ChunkSection {
    /// Block-IDs (Palette-Indizes), 16×16×16 = 4096 Einträge.
    pub blocks: [u16; 4096],
    /// Block-State Palette (Index -> BlockState).
    pub block_states: Vec<block::BlockState>,
    /// Sky-Light Daten (2048 Byte für 16×16×16 / 4 Bit pro Block).
    pub sky_light: [u8; 2048],
    /// Block-Light Daten.
    pub block_light: [u8; 2048],
}

impl ChunkSection {
    /// Erstellt eine leere Section (alle Luft).
    pub fn empty() -> Self {
        Self {
            blocks: [block::BLOCK_AIR; 4096],
            block_states: vec![block::BlockState::new(
                block::Block::new(block::BLOCK_AIR, "air", false, true),
            )],
            sky_light: [15; 2048],
            block_light: [0; 2048],
        }
    }

    /// Gibt die Block-ID an einer Position in der Section zurück.
    /// x, y, z sind lokale Koordinaten 0..16.
    pub fn get_block(&self, x: u8, y: u8, z: u8) -> u16 {
        let index = ((y as usize) << 8) | ((z as usize) << 4) | (x as usize);
        self.blocks[index]
    }

    /// Setzt die Block-ID an einer Position in der Section.
    pub fn set_block(&mut self, x: u8, y: u8, z: u8, block_id: u16) {
        let index = ((y as usize) << 8) | ((z as usize) << 4) | (x as usize);
        self.blocks[index] = block_id;
    }
}

/// Ein vollständiger Chunk (16 × 16 × 256 Blöcke, 16 Sektionen).
#[derive(Debug, Clone)]
pub struct Chunk {
    pub coord: ChunkCoord,
    /// Sektionen nach Y-Index (0 = unterste, 15 = oberste bei 256 Höhe).
    pub sections: Vec<Option<ChunkSection>>,
    /// Biome-Daten (ein Wert pro 4×4×4 Bereich oder ähnlich).
    pub biome_data: Vec<i32>,
    /// Ob der Chunk seit dem Laden geändert wurde.
    pub is_dirty: bool,
    /// Letzter Zugriffs-Zeitstempel (für Cache-Eviction).
    pub last_accessed: u64,
}

impl Chunk {
    /// Erstellt einen neuen leeren Chunk (alle Luft).
    pub fn new(coord: ChunkCoord) -> Self {
        Self {
            coord,
            sections: vec![None; 16],
            biome_data: vec![0; 1024], // 16×16×4 vereinfacht
            is_dirty: false,
            last_accessed: 0,
        }
    }

    /// Gibt eine Section zurück (erstellt sie bei Bedarf als leere Air-Section).
    pub fn get_section_mut(&mut self, y_index: usize) -> &mut ChunkSection {
        if self.sections[y_index].is_none() {
            self.sections[y_index] = Some(ChunkSection::empty());
        }
        self.sections[y_index].as_mut().unwrap()
    }

    /// Gibt eine Section zurück (readonly).
    pub fn get_section(&self, y_index: usize) -> Option<&ChunkSection> {
        self.sections[y_index].as_ref()
    }
}

/// Ein einfacher Chunk-Cache mit Größen-Limit.
pub struct ChunkCache {
    chunks: HashMap<ChunkCoord, Chunk>,
    max_cached: usize,
    access_counter: u64,
}

impl ChunkCache {
    /// Erstellt einen neuen Chunk-Cache.
    pub fn new(max_cached: usize) -> Self {
        Self {
            chunks: HashMap::new(),
            max_cached,
            access_counter: 0,
        }
    }

    /// Fügt einen Chunk hinzu oder aktualisiert ihn.
    pub fn insert(&mut self, coord: ChunkCoord, chunk: Chunk) -> Option<Chunk> {
        self.access_counter += 1;
        let mut chunk = chunk;
        chunk.last_accessed = self.access_counter;
        self.chunks.insert(coord, chunk)
    }

    /// Gibt einen Chunk zurück und aktualisiert den Zugriffs-Zeitstempel.
    pub fn get_mut(&mut self, coord: &ChunkCoord) -> Option<&mut Chunk> {
        self.access_counter += 1;
        if let Some(chunk) = self.chunks.get_mut(coord) {
            chunk.last_accessed = self.access_counter;
            Some(chunk)
        } else {
            None
        }
    }

    /// Gibt einen Chunk zurück (readonly).
    pub fn get(&self, coord: &ChunkCoord) -> Option<&Chunk> {
        self.chunks.get(coord)
    }

    /// Entfernt einen Chunk aus dem Cache.
    pub fn remove(&mut self, coord: &ChunkCoord) -> Option<Chunk> {
        self.chunks.remove(coord)
    }

    /// Gibt die Anzahl der gecachten Chunks zurück.
    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    /// Gibt zurück, ob der Cache leer ist.
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Evicted den am wenigsten kürzlich verwendeten Chunk, wenn das Limit überschritten ist.
    pub fn evict_lru(&mut self) {
        if self.chunks.len() <= self.max_cached {
            return;
        }

        let oldest_coord: Option<ChunkCoord> = self
            .chunks
            .iter()
            .min_by_key(|(_, c)| c.last_accessed)
            .map(|(c, _)| *c);

        if let Some(coord) = oldest_coord {
            self.chunks.remove(&coord);
        }
    }

    /// Gibt eine Referenz auf alle Chunk-Koordinaten zurück (für Iteration).
    pub fn coords(&self) -> std::collections::hash_map::Keys<'_, ChunkCoord, Chunk> {
        self.chunks.keys()
    }
}

impl Default for ChunkCache {
    fn default() -> Self {
        Self::new(500) // Ca. View Distance 6 = ~ (2*6+1)^2 = 169 Chunks, Puffer 500
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chunk_coord_from_block_pos_positive() {
        let coord = ChunkCoord::from_block_pos(0, 0);
        assert_eq!(coord, ChunkCoord { x: 0, z: 0 });

        let coord = ChunkCoord::from_block_pos(15, 15);
        assert_eq!(coord, ChunkCoord { x: 0, z: 0 });

        let coord = ChunkCoord::from_block_pos(16, 0);
        assert_eq!(coord, ChunkCoord { x: 1, z: 0 });
    }

    #[test]
    fn test_chunk_coord_from_block_pos_negative() {
        let coord = ChunkCoord::from_block_pos(-1, 0);
        assert_eq!(coord, ChunkCoord { x: -1, z: 0 });

        let coord = ChunkCoord::from_block_pos(-16, 0);
        assert_eq!(coord, ChunkCoord { x: -1, z: 0 });

        let coord = ChunkCoord::from_block_pos(-17, 0);
        assert_eq!(coord, ChunkCoord { x: -2, z: 0 });
    }

    #[test]
    fn test_chunk_coord_to_block_pos() {
        let coord = ChunkCoord::new(1, 2);
        let (bx, bz) = coord.to_block_pos();
        assert_eq!(bx, 16);
        assert_eq!(bz, 32);
    }

    #[test]
    fn test_chunk_coord_distance() {
        let a = ChunkCoord::new(0, 0);
        let b = ChunkCoord::new(3, 4);
        assert_eq!(a.distance_to(&b), 7);
    }

    #[test]
    fn test_chunk_section_get_set_block() {
        let mut section = ChunkSection::empty();
        assert_eq!(section.get_block(0, 0, 0), block::BLOCK_AIR);

        section.set_block(5, 10, 3, block::BLOCK_STONE);
        assert_eq!(section.get_block(5, 10, 3), block::BLOCK_STONE);
    }

    #[test]
    fn test_chunk_section_empty_is_air() {
        let section = ChunkSection::empty();
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    assert_eq!(section.get_block(x, y, z), block::BLOCK_AIR);
                }
            }
        }
    }

    #[test]
    fn test_chunk_new() {
        let coord = ChunkCoord::new(5, -3);
        let chunk = Chunk::new(coord);
        assert_eq!(chunk.coord, coord);
        assert_eq!(chunk.sections.len(), 16);
        assert!(chunk.sections.iter().all(|s| s.is_none()));
        assert!(!chunk.is_dirty);
    }

    #[test]
    fn test_chunk_get_section_creates_empty() {
        let mut chunk = Chunk::new(ChunkCoord::new(0, 0));
        let section = chunk.get_section_mut(0);
        assert_eq!(section.get_block(0, 0, 0), block::BLOCK_AIR);
        assert!(chunk.get_section(0).is_some());
    }

    #[test]
    fn test_chunk_cache_insert_get() {
        let mut cache = ChunkCache::new(10);
        let coord = ChunkCoord::new(1, 2);
        let chunk = Chunk::new(coord);
        cache.insert(coord, chunk);

        let cached = cache.get(&coord).unwrap();
        assert_eq!(cached.coord, coord);
    }

    #[test]
    fn test_chunk_cache_len() {
        let mut cache = ChunkCache::new(10);
        assert_eq!(cache.len(), 0);

        for i in 0..5 {
            cache.insert(ChunkCoord::new(i, 0), Chunk::new(ChunkCoord::new(i, 0)));
        }
        assert_eq!(cache.len(), 5);
    }

    #[test]
    fn test_chunk_cache_evict_lru() {
        let mut cache = ChunkCache::new(2);
        cache.insert(ChunkCoord::new(0, 0), Chunk::new(ChunkCoord::new(0, 0)));
        cache.insert(ChunkCoord::new(1, 0), Chunk::new(ChunkCoord::new(1, 0)));
        assert_eq!(cache.len(), 2);

        // Zugriff auf (0,0) um es "frischer" zu machen (get_mut aktualisiert last_accessed)
        let _ = cache.get_mut(&ChunkCoord::new(0, 0));

        // (3,0) einfügen
        cache.insert(ChunkCoord::new(3, 0), Chunk::new(ChunkCoord::new(3, 0)));
        assert_eq!(cache.len(), 3); // noch nicht automatisch evicted
        // Manuell evicten bis auf max_cached
        while cache.len() > cache.max_cached {
            cache.evict_lru();
        }
        assert_eq!(cache.len(), 2);
        assert!(cache.get(&ChunkCoord::new(1, 0)).is_none());
        assert!(cache.get(&ChunkCoord::new(0, 0)).is_some());
        assert!(cache.get(&ChunkCoord::new(3, 0)).is_some());
    }

    #[test]
    fn test_chunk_cache_default_max() {
        let cache = ChunkCache::default();
        assert_eq!(cache.max_cached, 500);
    }
}
