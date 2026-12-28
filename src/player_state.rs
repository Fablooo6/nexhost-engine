//! Spieler-Positionspersistenz.
//! Merkt die letzte Position (x, y, z, yaw, pitch) pro Spieler-UUID und
//! speichert sie beim Trennen in `nexhost_players.json` neben der Cargo.toml.
//! Beim Join wird die Position geladen. Der Ordner `world/` wird nicht verändert.

use crate::player::Position;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PlayerEntry {
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
}

impl From<&Position> for PlayerEntry {
    fn from(p: &Position) -> Self {
        Self {
            x: p.x,
            y: p.y,
            z: p.z,
            yaw: p.yaw,
            pitch: p.pitch,
        }
    }
}

impl From<&PlayerEntry> for Position {
    fn from(e: &PlayerEntry) -> Self {
        Position {
            x: e.x,
            y: e.y,
            z: e.z,
            yaw: e.yaw,
            pitch: e.pitch,
            on_ground: true,
        }
    }
}

/// Speichert / ladet Spieler-Positionen in einer JSON-Datei.
pub struct PlayerStateStore {
    path: PathBuf,
    players: HashMap<Uuid, PlayerEntry>,
}

impl PlayerStateStore {
    /// Lädt den Store aus der Datei. Fehlt die Datei, beginnt der Store leer.
    pub fn load(path: PathBuf) -> Self {
        let players = match fs::read_to_string(&path) {
            Ok(content) => serde_json::from_str::<HashMap<Uuid, PlayerEntry>>(&content)
                .unwrap_or_default(),
            Err(_) => HashMap::new(),
        };
        Self { path, players }
    }

    /// Gibt die gespeicherte Position eines Spielers zurück.
    pub fn position(&self, uuid: &Uuid) -> Option<Position> {
        self.players.get(uuid).map(Position::from)
    }

    /// Merkt die aktuelle Position eines Spielers vor (mit `save` persistieren).
    pub fn set_position(&mut self, uuid: &Uuid, position: &Position) {
        self.players.insert(*uuid, PlayerEntry::from(position));
    }

    /// Schreibt den Store in die JSON-Datei.
    pub fn save(&self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(&self.players)?;
        fs::write(&self.path, json)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn test_store_roundtrip() {
        let path = env::temp_dir().join(format!(
            "nexhost_players_test_{}.json",
            Uuid::new_v4()
        ));
        let mut store = PlayerStateStore::load(path.clone());
        let uuid = Uuid::new_v4();
        let pos = Position {
            x: 1.5,
            y: 65.0,
            z: -2.5,
            yaw: 90.0,
            pitch: -10.0,
            on_ground: true,
        };
        store.set_position(&uuid, &pos);
        store.save().unwrap();

        let loaded = PlayerStateStore::load(path.clone());
        let loaded_pos = loaded.position(&uuid).unwrap();
        assert_eq!(loaded_pos.x, 1.5);
        assert_eq!(loaded_pos.y, 65.0);
        assert_eq!(loaded_pos.z, -2.5);
        assert_eq!(loaded_pos.yaw, 90.0);
        assert_eq!(loaded_pos.pitch, -10.0);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn test_store_missing_file_is_empty() {
        let path = env::temp_dir().join(format!(
            "nexhost_players_missing_{}.json",
            Uuid::new_v4()
        ));
        let store = PlayerStateStore::load(path.clone());
        assert!(store.position(&Uuid::new_v4()).is_none());
        let _ = fs::remove_file(&path);
    }
}
