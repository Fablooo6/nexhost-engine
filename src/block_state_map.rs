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
    max_state_id: u32,
    default_state: u32,
    #[serde(default)]
    states: Vec<StateDef>,
    #[serde(default)]
    emit_light: u8,
    #[serde(default)]
    filter_light: u8,
    #[serde(default)]
    transparent: bool,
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

/// Licht-Eigenschaften eines Blockstate (aus blocks.json).
#[derive(Debug, Clone, Copy)]
pub struct BlockLightProps {
    pub filter_light: u8,
    pub emit_light: u8,
    pub transparent: bool,
}

impl Default for BlockLightProps {
    fn default() -> Self {
        Self {
            filter_light: 15,
            emit_light: 0,
            transparent: false,
        }
    }
}

static BLOCKS: Lazy<HashMap<String, BlockDef>> = Lazy::new(|| {
    let list: Vec<BlockDef> =
        serde_json::from_str(BLOCKS_JSON).expect("blocks.json muss parsebar sein");
    list.into_iter().map(|b| (b.name.clone(), b)).collect()
});

/// Sortierte (min_state_id, max_state_id, Props)-Einträge für Binärsuche nach State-ID.
static LIGHT_PROPS_RANGES: Lazy<Vec<(u32, u32, BlockLightProps)>> = Lazy::new(|| {
    let mut ranges: Vec<(u32, u32, BlockLightProps)> = BLOCKS
        .values()
        .map(|b| {
            (
                b.min_state_id,
                b.max_state_id,
                BlockLightProps {
                    filter_light: b.filter_light,
                    emit_light: b.emit_light,
                    transparent: b.transparent,
                },
            )
        })
        .collect();
    ranges.sort_by_key(|r| r.0);
    ranges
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

/// Liefert die Licht-Eigenschaften für eine gegebene globale Blockstate-ID.
/// Binärsuche über die min_state_id/max_state_id-Bereiche aus blocks.json.
/// Unbekannte IDs liefern Default (undurchlässig, kein Licht).
pub fn block_light_props(state_id: u32) -> BlockLightProps {
    match LIGHT_PROPS_RANGES.binary_search_by(|(min, max, _)| {
        if state_id < *min {
            std::cmp::Ordering::Greater
        } else if state_id > *max {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Equal
        }
    }) {
        Ok(i) => LIGHT_PROPS_RANGES[i].2,
        Err(_) => BlockLightProps::default(),
    }
}

/// Gibt true zurück, wenn die Blockstate-ID Luft repräsentiert
/// (air / void_air / cave_air).
pub fn is_air_block_state(id: u32) -> bool {
    id == 0
        || block_state_id("void_air", &BTreeMap::new()) == Some(id)
        || block_state_id("cave_air", &BTreeMap::new()) == Some(id)
}
