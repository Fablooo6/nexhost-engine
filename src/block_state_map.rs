//! Block-State-ID Mapping aus `data/pc/1.20/blocks.json` (minecraft-data / PrismarineJS).
//! Baut eine Lookup-Tabelle (Blockname + sortierte Properties) -> globale Blockstate-ID.

use serde::Deserialize;
use std::collections::{HashMap, BTreeMap};

use once_cell::sync::Lazy;

/// Rohdaten von blocks.json (embed at compile time).
const BLOCKS_JSON: &str = include_str!("../data/pc/1.20/blocks.json");

#[derive(Deserialize, Debug)]
struct BlockDef {
    name: String,
    #[serde(default)]
    states: Vec<StateDef>,
    #[serde(rename = "defaultState", default = "default_default_state")]
    default_state: i32,
    #[serde(rename = "minStateId", default)]
    min_state_id: Option<i32>,
    #[serde(rename = "maxStateId", default)]
    max_state_id: Option<i32>,
}

#[derive(Deserialize, Debug)]
struct StateDef {
    name: String,
    #[serde(default)]
    r#type: String,
    #[serde(default)]
    values: Vec<String>,
    num_values: u32,
}

fn default_default_state() -> i32 {
    0
}

/// Beides in einer Lazy: State-ID-Lookup + Default-State pro Blockname.
static BLOCK_MAPS: Lazy<BlockMaps> = Lazy::new(|| {
    let blocks: Vec<BlockDef> =
        serde_json::from_str(BLOCKS_JSON).expect("blocks.json muss parsebar sein");
    let mut state_map = HashMap::new();
    let mut default_map = HashMap::new();

    for block in &blocks {
        default_map.insert(block.name.clone(), block.default_state as u32);
        let Some(min_id) = block.min_state_id else {
            continue;
        };
        let Some(max_id) = block.max_state_id else {
            continue;
        };
        let count = (max_id - min_id + 1) as u32;
        if count == 0 {
            continue;
        }
        let mut offsets: Vec<u32> = vec![0; block.states.len()];
        let mut done = false;
        while !done {
            let offset = mixed_radix_offset(&block.states, &offsets);
            let state_id = min_id as u32 + offset;
            let key = (
                block.name.clone(),
                state_props_sorted(&block.states, &offsets),
            );
            state_map.insert(key, state_id);

            if block.states.is_empty() {
                done = true;
                continue;
            }
            // Naechste Mixed-Radix-Kombination (letzte Definition variiert am schnellsten).
            let mut i = block.states.len();
            loop {
                i -= 1;
                offsets[i] += 1;
                if offsets[i] < state_num_values(&block.states[i]) {
                    break; // noch Kombinationen uebrig
                }
                offsets[i] = 0;
                if i == 0 {
                    done = true; // umlauf abgeschlossen
                    break;
                }
            }
        }
    }

    BlockMaps {
        state_ids: state_map,
        default_ids: default_map,
    }
});

struct BlockMaps {
    state_ids: HashMap<(String, Vec<(String, String)>), u32>,
    default_ids: HashMap<String, u32>,
}

fn state_num_values(s: &StateDef) -> u32 {
    s.num_values
}

fn mixed_radix_offset(states: &[StateDef], offsets: &[u32]) -> u32 {
    let mut off = 0u32;
    let mut mult = 1u32;
    // Letzte Definition ist am wenigsten bedeutend (variiert am schnellsten).
    for i in (0..states.len()).rev() {
        off += offsets[i] * mult;
        mult *= state_num_values(&states[i]);
    }
    off
}

fn state_props_sorted(states: &[StateDef], offsets: &[u32]) -> Vec<(String, String)> {
    let mut props: Vec<(String, String)> = Vec::with_capacity(states.len());
    for (i, s) in states.iter().enumerate() {
        let val = state_value_str(s, offsets[i]);
        props.push((s.name.clone(), val));
    }
    props.sort_by(|a, b| a.0.cmp(&b.0));
    props
}

fn state_value_str(s: &StateDef, idx: u32) -> String {
    // Bool-Zustande haben keine values-Liste; 0=false, 1=true.
    if s.r#type == "bool" {
        return if idx == 0 { "false".to_string() } else { "true".to_string() };
    }
    if let Some(v) = s.values.get(idx as usize) {
        return v.clone();
    }
    // Fallback: numerischer Index als String (int ohne values-Liste)
    idx.to_string()
}

/// Sucht die globale Blockstate-ID fuer einen Blocknamen mit Properties.
/// Gibt None zurueck, wenn die Kombination unbekannt ist (z. B. Mod-Bloecke).
pub fn block_state_id(name: &str, properties: &BTreeMap<String, String>) -> Option<u32> {
    let mut props: Vec<(String, String)> = properties.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    props.sort_by(|a, b| a.0.cmp(&b.0));
    BLOCK_MAPS.state_ids.get(&(name.to_string(), props)).copied()
}

/// Gibt die Default-State-ID eines Blocks zurueck (ohne Properties).
pub fn block_default_state_id(name: &str) -> Option<u32> {
    BLOCK_MAPS.default_ids.get(name).copied()
}

/// Block-Name einer State-ID (zurueckwaerts, nur fuer Debug/Tests).
#[allow(dead_code)]
pub fn state_id_to_name(_state_id: u32) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_air_state_id() {
        assert_eq!(block_state_id("air", &BTreeMap::new()), Some(0));
    }

    #[test]
    fn test_stone_state_id() {
        assert_eq!(block_state_id("stone", &BTreeMap::new()), Some(1));
    }

    #[test]
    fn test_oak_log_axis_y() {
        let mut props = BTreeMap::new();
        props.insert("axis".to_string(), "y".to_string());
        assert_eq!(block_state_id("oak_log", &props), Some(131));
    }

    #[test]
    fn test_oak_log_axis_x() {
        let mut props = BTreeMap::new();
        props.insert("axis".to_string(), "x".to_string());
        assert_eq!(block_state_id("oak_log", &props), Some(130));
    }

    #[test]
    fn test_grass_block_snowy_false() {
        let mut props = BTreeMap::new();
        props.insert("snowy".to_string(), "false".to_string());
        // min_state_id=8, snowy=false -> offset 0 -> state 8
        assert_eq!(block_state_id("grass_block", &props), Some(8));
    }
}
