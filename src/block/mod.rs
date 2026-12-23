//! Block module (M3).
//! Block-IDs, Blockstates und Block-Definitionen für die Welt.

use std::collections::HashMap;

/// Ein Block-Typ im Spiel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Block {
    pub id: u16,
    pub name: &'static str,
    pub is_full_block: bool,
    pub is_transparent: bool,
}

impl Block {
    pub const fn new(id: u16, name: &'static str, is_full_block: bool, is_transparent: bool) -> Self {
        Self {
            id,
            name,
            is_full_block,
            is_transparent,
        }
    }
}

/// Zustand eines Blocks (z. B. Rotation, Wachstumsstadium).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockState {
    pub block: Block,
    pub properties: HashMap<&'static str, &'static str>,
}

impl BlockState {
    pub fn new(block: Block) -> Self {
        Self {
            block,
            properties: HashMap::new(),
        }
    }

    pub fn with_property(mut self, key: &'static str, value: &'static str) -> Self {
        self.properties.insert(key, value);
        self
    }
}

// Block-ID Registrierung (Minecraft 1.20.1, wichtige Basis-Blöcke)

pub const BLOCK_AIR: u16 = 0;
pub const BLOCK_STONE: u16 = 1;
pub const BLOCK_GRASS: u16 = 2;
pub const BLOCK_DIRT: u16 = 3;
pub const BLOCK_COBBLESTONE: u16 = 4;
pub const BLOCK_OAK_PLANKS: u16 = 5;
pub const BLOCK_OAK_LOG: u16 = 6;
pub const BLOCK_OAK_LEAVES: u16 = 18; // Platzhalter, korrekte ID folgt bei Bedarf

/// Bekannte Blöcke als konstante Referenzen.
pub const KNOWN_BLOCKS: [Block; 7] = [
    Block::new(BLOCK_AIR, "air", false, true),
    Block::new(BLOCK_STONE, "stone", true, false),
    Block::new(BLOCK_GRASS, "grass_block", true, false),
    Block::new(BLOCK_DIRT, "dirt", true, false),
    Block::new(BLOCK_COBBLESTONE, "cobblestone", true, false),
    Block::new(BLOCK_OAK_PLANKS, "oak_planks", true, false),
    Block::new(BLOCK_OAK_LOG, "oak_log", true, false),
];

/// Sucht einen Block anhand der ID.
pub fn get_block_by_id(id: u16) -> Option<Block> {
    KNOWN_BLOCKS.iter().find(|b| b.id == id).copied()
}

/// Sucht einen Block anhand des Namens.
pub fn get_block_by_name(name: &str) -> Option<Block> {
    KNOWN_BLOCKS.iter().find(|b| b.name == name).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_block_creation() {
        let stone = Block::new(1, "stone", true, false);
        assert_eq!(stone.id, 1);
        assert_eq!(stone.name, "stone");
        assert!(stone.is_full_block);
        assert!(!stone.is_transparent);
    }

    #[test]
    fn test_air_is_transparent() {
        let air = Block::new(0, "air", false, true);
        assert!(!air.is_full_block);
        assert!(air.is_transparent);
    }

    #[test]
    fn test_get_block_by_id() {
        let stone = get_block_by_id(1);
        assert!(stone.is_some());
        assert_eq!(stone.unwrap().name, "stone");

        let unknown = get_block_by_id(9999);
        assert!(unknown.is_none());
    }

    #[test]
    fn test_get_block_by_name() {
        let grass = get_block_by_name("grass_block");
        assert!(grass.is_some());
        assert_eq!(grass.unwrap().id, 2);

        let unknown = get_block_by_name("nonexistent");
        assert!(unknown.is_none());
    }

    #[test]
    fn test_block_state_with_property() {
        let block = get_block_by_id(1).unwrap();
        let state = BlockState::new(block).with_property("facing", "north");
        assert_eq!(state.properties.get("facing"), Some(&"north"));
        assert!(state.properties.get("color").is_none());
    }
}
