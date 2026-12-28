//! Blockname + Properties -> globale Blockstate-ID (Daten: minecraft-data 1.20).

use once_cell::sync::Lazy;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

const BLOCKS_JSON: &str = include_str!("../data/pc/1.20/blocks.json");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BlockDef {
    name: String,
    min_state_id: u32,
    default_state: u32,
    #[serde(default)]
    states: Vec<StateDef>,
}

#[derive(Deserialize)]
struct StateDef {
    name: String,
    r#type: String,
    num_values: u32,
    #[serde(default)]
    values: Vec<String>,
}

impl StateDef {
    fn index_of(&self, value: &str) -> Option<u32> {
        // Minecraft-Reihenfolge bei Bool: true = 0, false = 1
        if self.r#type == "bool" {
            return match value {
                "true" => Some(0),
                "false" => Some(1),
                _ => None,
            };
        }
        if self.values.is_empty() {
            return value.parse().ok().filter(|v| *v < self.num_values);
        }
        self.values.iter().position(|v| v == value).map(|i| i as u32)
    }
}

static BLOCKS: Lazy<HashMap<String, BlockDef>> = Lazy::new(|| {
    let list: Vec<BlockDef> =
        serde_json::from_str(BLOCKS_JSON).expect("blocks.json muss parsebar sein");
    list.into_iter().map(|b| (b.name.clone(), b)).collect()
});

/// Liefert die State-ID; fehlende Properties kommen aus dem Default-State.
/// None bei unbekanntem Block.
pub fn block_state_id(name: &str, properties: &BTreeMap<String, String>) -> Option<u32> {
    let block = BLOCKS.get(name.strip_prefix("minecraft:").unwrap_or(name))?;
    let default_offset = block.default_state - block.min_state_id;
    let mut multiplier = 1;
    let mut offset = 0;
    // Die letzte Property variiert am schnellsten
    for state in block.states.iter().rev() {
        let default_index = (default_offset / multiplier) % state.num_values;
        let index = properties
            .get(&state.name)
            .and_then(|v| state.index_of(v))
            .unwrap_or(default_index);
        offset += index * multiplier;
        multiplier *= state.num_values;
    }
    Some(block.min_state_id + offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(p: &[(&str, &str)]) -> BTreeMap<String, String> {
        p.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn test_known_ids() {
        assert_eq!(block_state_id("minecraft:air", &props(&[])), Some(0));
        assert_eq!(block_state_id("minecraft:stone", &props(&[])), Some(1));
        assert_eq!(block_state_id("minecraft:grass_block", &props(&[("snowy", "true")])), Some(8));
        assert_eq!(block_state_id("minecraft:grass_block", &props(&[("snowy", "false")])), Some(9));
        assert_eq!(block_state_id("minecraft:oak_log", &props(&[("axis", "x")])), Some(130));
        assert_eq!(block_state_id("mod:unbekannt", &props(&[])), None);
    }
}
