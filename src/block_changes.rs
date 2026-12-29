//! In-Memory Block-Änderungen (RAM).
//! world/ wird nicht verändert; Änderungen leben nur im RAM und werden
//! beim Chunk-Encoding angewendet, sodass neue und nachladende Spieler
//! sie sehen.

use crate::chunk::ChunkCoord;
use crate::nbt_chunk::Column;
use std::collections::HashMap;

/// Block-Position (x, y, z) in Weltkoordinaten.
pub type BlockPos = (i32, i32, i32);

/// Speichert geänderte Blockstate-IDs im RAM (BlockPos -> State-ID).
#[derive(Default, Clone)]
pub struct BlockChangeStore {
    changes: HashMap<BlockPos, u32>,
}

impl BlockChangeStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Setzt den State-ID für eine Position (0 = Luft).
    pub fn set(&mut self, pos: BlockPos, state_id: u32) {
        self.changes.insert(pos, state_id);
    }

    /// Gibt die gespeicherte State-ID zurück, falls die Position geändert wurde.
    pub fn get(&self, pos: BlockPos) -> Option<u32> {
        self.changes.get(&pos).copied()
    }

/// Wendet alle Änderungen an, die in den Chunk (chunk_x, chunk_z) fallen,
/// auf die übergebene Column an.
pub fn apply_to_column(&self, column: &mut Column, chunk_x: i32, chunk_z: i32) {
    for ((x, y, z), state_id) in &self.changes {
        let coord = ChunkCoord::from_block_pos(*x, *z);
        if coord.x == chunk_x && coord.z == chunk_z {
            column.apply_block_change(*x, *y, *z, *state_id);
        }
    }
}

/// Gibt alle geänderten Positionen zurück.
pub fn changed_positions(&self) -> Vec<BlockPos> {
    self.changes.keys().copied().collect()
}
}

/// Packt Block-Koordinaten in das Minecraft-Format (x: 26 Bit, z: 26 Bit, y: 12 Bit).
pub fn pack_position(x: i32, y: i32, z: i32) -> i64 {
    ((x as i64 & 0x3FFFFFF) << 38) | ((z as i64 & 0x3FFFFFF) << 12) | (y as i64 & 0xFFF)
}

/// Entpackt eine signierte Minecraft-Blockposition.
pub fn unpack_position(packed: i64) -> BlockPos {
    let x = sign_extend(((packed >> 38) & 0x3FFFFFF) as i32, 26);
    let z = sign_extend(((packed >> 12) & 0x3FFFFFF) as i32, 26);
    let y = sign_extend((packed & 0xFFF) as i32, 12);
    (x, y, z)
}

fn sign_extend(value: i32, bits: u32) -> i32 {
    if value & (1 << (bits - 1)) != 0 {
        value - (1 << bits)
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pack_unpack_position_roundtrip() {
        let cases = [
            (0, 64, 0),
            (15, 255, 15),
            (-1, 64, -1),
            (-16, 0, -16),
            (-17, -64, 32),
            (1000, 127, -1000),
            (i32::MAX / 1000, 2047, i32::MIN / 1000),
            (i32::MIN / 1000, -2048, i32::MAX / 1000),
        ];
        for (x, y, z) in cases {
            let packed = pack_position(x, y, z);
            let (dx, dy, dz) = unpack_position(packed);
            assert_eq!((dx, dy, dz), (x, y, z), "roundtrip failed for ({x},{y},{z})");
        }
    }

    #[test]
    fn test_pack_position_negative_bits() {
        // x = -1 -> alle 26 Bits gesetzt
        let packed = pack_position(-1, 0, 0);
        let x = ((packed >> 38) & 0x3FFFFFF) as u32;
        assert_eq!(x, 0x3FFFFFF);
        // z = -1
        let packed = pack_position(0, 0, -1);
        let z = ((packed >> 12) & 0x3FFFFFF) as u32;
        assert_eq!(z, 0x3FFFFFF);
        // y = -1 -> alle 12 Bits gesetzt
        let packed = pack_position(0, -1, 0);
        let y = (packed & 0xFFF) as u32;
        assert_eq!(y, 0xFFF);
    }
}
