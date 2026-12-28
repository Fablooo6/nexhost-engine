//! Biom-Name -> Registry-ID Mapping aus `registry_codec.nbt`.
//! Nutzt den `fastnbt::stream::Parser`, um die verschachtelte Registry-Struktur
//! zuverlässig zu durchlaufen.

use fastnbt::stream::{self, Value};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::fs::File;

/// Pfad zur Registry-Codec-Datei (embedded im Quellbaum).
const REGISTRY_CODEC_PATH: &str = "src/protocol/versions/v1_20_1/registry_codec.nbt";

static BIOME_IDS: OnceLock<BTreeMap<String, u32>> = OnceLock::new();

/// Baut (oder liefert) die Biome-Lookup-Tabelle.
pub fn biome_ids() -> &'static BTreeMap<String, u32> {
    BIOME_IDS.get_or_init(load_biome_ids)
}

/// Sucht die Registry-ID fuer einen Biomennamen (z. B. "minecraft:plains").
pub fn biome_id(name: &str) -> Option<u32> {
    biome_ids().get(name).copied()
}

fn load_biome_ids() -> BTreeMap<String, u32> {
    let mut map = BTreeMap::new();
    let file = match File::open(REGISTRY_CODEC_PATH) {
        Ok(f) => f,
        Err(_) => return map,
    };
    let mut parser = stream::Parser::new(file);

    // Pfad der offenstehenden Some-Compounds (Feldnamen).
    let mut path: Vec<String> = Vec::new();
    // Stack: true = Eintrags-Compound (None), false = benanntes Compound (Some).
    let mut entry_stack: Vec<bool> = Vec::new();
    // True, sobald wir in der Biome-Entry-Liste sind.
    let mut in_biome_list = false;
    // True, solange der aktuelle Eintrag gelesen wird.
    let mut in_entry = false;

    let mut cur_name = String::new();
    let mut cur_id: i32 = 0;

    while let Ok(val) = parser.next() {
        match val {
            Value::Compound(Some(name)) => {
                path.push(name.clone());
                entry_stack.push(false);
            }
            Value::Compound(None) => {
                entry_stack.push(true);
                if in_biome_list
                    && path.last().map(|s| s.as_str()) == Some("minecraft:worldgen/biome")
                    && !in_entry
                {
                    in_entry = true;
                    cur_name.clear();
                    cur_id = 0;
                }
            }
            Value::CompoundEnd => {
                let is_entry = entry_stack.pop().unwrap_or(false);
                if !is_entry {
                    if !path.is_empty() {
                        path.pop();
                    }
                }
                if is_entry {
                    if in_entry && !cur_name.is_empty() {
                        map.insert(cur_name.clone(), cur_id as u32);
                    }
                    in_entry = false;
                    cur_name.clear();
                    cur_id = 0;
                }
            }
            Value::List(Some(name), _, _) if !in_biome_list && name == "value" => {
                if path.last().map(|s| s.as_str()) == Some("minecraft:worldgen/biome") {
                    in_biome_list = true;
                }
            }
            Value::ListEnd if in_biome_list => {
                in_biome_list = false;
            }
            Value::String(Some(name), s) if in_entry && name == "name" => {
                cur_name = s;
            }
            Value::Int(Some(name), i) if in_entry && name == "id" => {
                cur_id = i;
            }
            _ => {}
        }
    }

    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plains_biome_id() {
        assert_eq!(biome_id("minecraft:plains"), Some(39));
    }

    #[test]
    fn test_forest_biome_id() {
        assert_eq!(biome_id("minecraft:forest"), Some(21));
    }

    #[test]
    fn test_desert_biome_id() {
        assert_eq!(biome_id("minecraft:desert"), Some(14));
    }

    #[test]
    fn test_unknown_biome() {
        assert_eq!(biome_id("minecraft:nonexistent"), None);
    }

    #[test]
    fn test_biome_count() {
        assert!(biome_ids().len() >= 60);
    }
}
