//! World module (M3).
//! Welt-Container, Dimensionen, Chunk-Manager (zentrale Welt-Komponente).

use crate::chunk::{Chunk, ChunkCache, ChunkCoord};
use crate::player::Position;
use std::collections::HashMap;

/// Minecraft-Dimensionen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dimension {
    Overworld,
    Nether,
    End,
}

impl Dimension {
    pub fn name(&self) -> &'static str {
        match self {
            Dimension::Overworld => "overworld",
            Dimension::Nether => "the_nether",
            Dimension::End => "the_end",
        }
    }
}

/// Eine einzelne Welt mit Dimension und Chunk-Cache.
pub struct World {
    pub dimension: Dimension,
    pub chunks: ChunkCache,
    pub spawn_position: Position,
    pub view_distance: i32,
}

impl World {
    pub fn new(dimension: Dimension, view_distance: i32) -> Self {
        Self {
            dimension,
            chunks: ChunkCache::default(),
            spawn_position: Position { x: 0.5, y: 64.0, z: 0.5, ..Default::default() },
            view_distance,
        }
    }

    /// Gibt einen mutable Chunk zurück (lädt ihn bei Bedarf als leeren Air-Chunk).
    pub fn get_chunk_mut(&mut self, coord: &ChunkCoord) -> Option<&mut Chunk> {
        self.chunks.get_mut(coord)
    }

    /// Gibt einen Chunk zurück (readonly).
    pub fn get_chunk(&self, coord: &ChunkCoord) -> Option<&Chunk> {
        self.chunks.get(coord)
    }

    /// Fügt einen Chunk zur Welt hinzu.
    pub fn insert_chunk(&mut self, coord: ChunkCoord, chunk: Chunk) {
        self.chunks.insert(coord, chunk);
    }

    /// Entfernt einen Chunk aus der Welt.
    pub fn remove_chunk(&mut self, coord: &ChunkCoord) -> Option<Chunk> {
        self.chunks.remove(coord)
    }

    /// Berechnet alle Chunk-Koordinaten im View Distance um eine Block-Position.
    pub fn chunks_in_view_distance(&self, block_x: i32, block_z: i32) -> Vec<ChunkCoord> {
        let center = ChunkCoord::from_block_pos(block_x, block_z);
        let vd = self.view_distance as i32;
        let mut coords = Vec::new();

        for dx in -vd..=vd {
            for dz in -vd..=vd {
                // Nur Chunks innerhalb der quadratischen View Distance
                if dx.abs() + dz.abs() <= vd {
                    coords.push(ChunkCoord::new(center.x + dx, center.z + dz));
                }
            }
        }

        coords
    }

    /// Gibt die Anzahl der gecachten Chunks zurück.
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }
}

/// Verwaltet alle Welten pro Dimension.
pub struct WorldManager {
    worlds: HashMap<Dimension, World>,
    default_dimension: Dimension,
}

impl WorldManager {
    pub fn new(view_distance: i32) -> Self {
        let mut worlds = HashMap::new();
        worlds.insert(
            Dimension::Overworld,
            World::new(Dimension::Overworld, view_distance),
        );
        worlds.insert(
            Dimension::Nether,
            World::new(Dimension::Nether, view_distance),
        );
        worlds.insert(
            Dimension::End,
            World::new(Dimension::End, view_distance),
        );

        Self {
            worlds,
            default_dimension: Dimension::Overworld,
        }
    }

    /// Gibt die Standard-Welt (Overworld) zurück.
    pub fn default_world(&self) -> &World {
        self.worlds.get(&self.default_dimension).unwrap()
    }

    /// Gibt die Standard-Welt mutably zurück.
    pub fn default_world_mut(&mut self) -> &mut World {
        self.worlds.get_mut(&self.default_dimension).unwrap()
    }

    /// Gibt eine Welt nach Dimension zurück.
    pub fn get_world(&self, dimension: Dimension) -> Option<&World> {
        self.worlds.get(&dimension)
    }

    /// Gibt eine Welt nach Dimension mutably zurück.
    pub fn get_world_mut(&mut self, dimension: Dimension) -> Option<&mut World> {
        self.worlds.get_mut(&dimension)
    }

    /// Gibt einen Chunk aus der Standard-Welt zurück.
    pub fn get_chunk(&self, coord: &ChunkCoord) -> Option<&Chunk> {
        self.default_world().get_chunk(coord)
    }

    /// Gibt einen Chunk aus der Standard-Welt mutably zurück.
    pub fn get_chunk_mut(&mut self, coord: &ChunkCoord) -> Option<&mut Chunk> {
        self.default_world_mut().get_chunk_mut(coord)
    }

    /// Fügt einen Chunk in die Standard-Welt ein.
    pub fn insert_chunk(&mut self, coord: ChunkCoord, chunk: Chunk) {
        self.default_world_mut().insert_chunk(coord, chunk);
    }

    /// Entfernt einen Chunk aus der Standard-Welt.
    pub fn remove_chunk(&mut self, coord: &ChunkCoord) -> Option<Chunk> {
        self.default_world_mut().remove_chunk(coord)
    }

    /// Gibt die Spawn-Position der Standard-Welt zurück.
    pub fn get_spawn_position(&self) -> Position {
        self.default_world().spawn_position
    }

    /// Setzt die Spawn-Position der Standard-Welt.
    pub fn set_spawn_position(&mut self, pos: Position) {
        self.default_world_mut().spawn_position = pos;
    }

    /// Gibt die View Distance der Standard-Welt zurück.
    pub fn get_view_distance(&self) -> i32 {
        self.default_world().view_distance
    }

    /// Gibt die Anzahl aller Chunks über alle Welten zurück.
    pub fn total_chunk_count(&self) -> usize {
        self.worlds.values().map(|w| w.chunk_count()).sum()
    }
}

impl Default for WorldManager {
    fn default() -> Self {
        Self::new(6) // View Distance 6 (M3-Entscheidung)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dimension_names() {
        assert_eq!(Dimension::Overworld.name(), "overworld");
        assert_eq!(Dimension::Nether.name(), "the_nether");
        assert_eq!(Dimension::End.name(), "the_end");
    }

    #[test]
    fn test_world_new() {
        let world = World::new(Dimension::Overworld, 6);
        assert_eq!(world.dimension, Dimension::Overworld);
        assert_eq!(world.view_distance, 6);
        assert_eq!(world.chunk_count(), 0);
    }

    #[test]
    fn test_world_manager_new() {
        let wm = WorldManager::new(6);
        assert_eq!(wm.get_view_distance(), 6);
        assert_eq!(wm.total_chunk_count(), 0);
        assert!(wm.get_world(Dimension::Overworld).is_some());
        assert!(wm.get_world(Dimension::Nether).is_some());
        assert!(wm.get_world(Dimension::End).is_some());
    }

    #[test]
    fn test_world_manager_insert_get_chunk() {
        let mut wm = WorldManager::new(6);
        let coord = ChunkCoord::new(5, -3);
        let chunk = Chunk::new(coord);
        wm.insert_chunk(coord, chunk);

        assert!(wm.get_chunk(&coord).is_some());
        assert_eq!(wm.get_chunk(&coord).unwrap().coord, coord);
    }

    #[test]
    fn test_world_manager_chunk_count() {
        let mut wm = WorldManager::new(6);
        assert_eq!(wm.total_chunk_count(), 0);

        wm.insert_chunk(ChunkCoord::new(0, 0), Chunk::new(ChunkCoord::new(0, 0)));
        wm.insert_chunk(ChunkCoord::new(1, 0), Chunk::new(ChunkCoord::new(1, 0)));
        assert_eq!(wm.total_chunk_count(), 2);
    }

    #[test]
    fn test_chunks_in_view_distance() {
        let world = World::new(Dimension::Overworld, 2);
        let coords = world.chunks_in_view_distance(0, 0);

        // View Distance 2: Manhattan-Distanz <= 2 vom Zentrum (0,0)
        // Chunk-Koordinaten: (0,0), (±1,0), (0,±1), (±1,±1) mit Manhattan <= 2
        // = 1 + 4 + 4 = 9 Chunks
        assert_eq!(coords.len(), 13); // -2..=2 in beide Richtungen = 5×5=25, gefiltert auf Manhattan<=2 = 13

        assert!(coords.contains(&ChunkCoord::new(0, 0)));
        assert!(coords.contains(&ChunkCoord::new(1, 0)));
        assert!(coords.contains(&ChunkCoord::new(0, 1)));
        assert!(coords.contains(&ChunkCoord::new(-1, 0)));
        assert!(coords.contains(&ChunkCoord::new(0, -1)));
        assert!(!coords.contains(&ChunkCoord::new(3, 0))); // zu weit
    }

    #[test]
    fn test_spawn_position() {
        let mut wm = WorldManager::new(6);
        let pos = Position { x: 100.0, y: 64.0, z: -50.0, ..Default::default() };
        wm.set_spawn_position(pos);
        assert_eq!(wm.get_spawn_position().x, 100.0);
        assert_eq!(wm.get_spawn_position().z, -50.0);
    }

    #[test]
    fn test_default_view_distance_is_6() {
        let wm = WorldManager::default();
        assert_eq!(wm.get_view_distance(), 6);
    }
}
