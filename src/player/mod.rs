//! Player module (M2-M5).
//! Spieler-Session, Auth-Status, Spielmodus, Position.

use crate::error::Result;
use crate::protocol::versions::v1_20_1::packets::Property;
use std::collections::HashMap;
use uuid::Uuid;

/// Spielmodi (Minecraft-Standard).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GameMode {
    #[default]
    Survival = 0,
    Creative = 1,
    Adventure = 2,
    Spectator = 3,
}

/// Spieler-Position.
#[derive(Debug, Clone, Copy)]
pub struct Position {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
}

impl Default for Position {
    fn default() -> Self {
        Position {
            x: 0.0,
            y: 64.0,
            z: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            on_ground: true,
        }
    }
}

/// Spieler-Session.
#[derive(Debug, Clone)]
pub struct Player {
    pub uuid: Uuid,
    pub username: String,
    pub entity_id: i32,
    pub gamemode: GameMode,
    pub position: Position,
    pub authenticated: bool,
    pub encrypted: bool,
    pub properties: Vec<Property>,
    pub sneaking: bool,
}

impl Player {
    pub fn new(username: String, entity_id: i32) -> Self {
        Self {
            uuid: Uuid::new_v4(),
            username,
            entity_id,
            gamemode: GameMode::default(),
            position: Position::default(),
            authenticated: false,
            encrypted: false,
            properties: Vec::new(),
            sneaking: false,
        }
    }

    pub fn set_authenticated(&mut self) {
        self.authenticated = true;
    }

    pub fn set_encrypted(&mut self) {
        self.encrypted = true;
    }

    pub fn set_uuid(&mut self, uuid: Uuid) {
        self.uuid = uuid;
    }

    pub fn set_properties(&mut self, properties: Vec<Property>) {
        self.properties = properties;
    }

    pub fn set_sneaking(&mut self, sneaking: bool) {
        self.sneaking = sneaking;
    }

    pub fn set_gamemode(&mut self, gamemode: GameMode) {
        self.gamemode = gamemode;
    }
}

/// Verwaltet alle Spieler-Sessions.
#[derive(Debug, Default)]
pub struct PlayerManager {
    players: HashMap<Uuid, Player>,
    next_entity_id: i32,
}

impl PlayerManager {
    pub fn new() -> Self {
        Self {
            players: HashMap::new(),
            next_entity_id: 1,
        }
    }

    pub fn add_player(&mut self, username: String) -> Result<Player> {
        let entity_id = self.next_entity_id;
        self.next_entity_id += 1;
        let player = Player::new(username.clone(), entity_id);
        let uuid = player.uuid;
        self.players.insert(uuid, player.clone());
        Ok(player)
    }

    /// Legt einen Spieler mit vorgegebener UUID und Properties an.
    /// Der HashMap-Schluessel und player.uuid stimmen dann ueberein.
    pub fn add_player_with_profile(
        &mut self,
        username: String,
        uuid: Uuid,
        properties: Vec<Property>,
    ) -> Result<Player> {
        let entity_id = self.next_entity_id;
        self.next_entity_id += 1;
        let mut player = Player::new(username.clone(), entity_id);
        player.set_uuid(uuid);
        player.set_properties(properties);
        self.players.insert(uuid, player.clone());
        Ok(player)
    }

    pub fn get_player(&self, uuid: &Uuid) -> Option<&Player> {
        self.players.get(uuid)
    }

    pub fn get_player_mut(&mut self, uuid: &Uuid) -> Option<&mut Player> {
        self.players.get_mut(uuid)
    }

    pub fn remove_player(&mut self, uuid: &Uuid) -> Option<Player> {
        self.players.remove(uuid)
    }

    pub fn player_count(&self) -> usize {
        self.players.len()
    }

    pub fn iter(&self) -> std::collections::hash_map::Iter<'_, Uuid, Player> {
        self.players.iter()
    }

    pub fn update_position(&mut self, uuid: &Uuid, position: Position) -> bool {
        if let Some(player) = self.players.get_mut(uuid) {
            player.position = position;
            true
        } else {
            false
        }
    }

    pub fn get_all_players(&self) -> Vec<Player> {
        self.players.values().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_add_player() {
        let mut manager = PlayerManager::new();
        let player = manager.add_player("TestPlayer".to_string()).unwrap();
        assert_eq!(player.username, "TestPlayer");
        assert_eq!(player.entity_id, 1);
        assert!(!player.authenticated);
        assert!(!player.encrypted);

        let player2 = manager.add_player("Player2".to_string()).unwrap();
        assert_eq!(player2.entity_id, 2);
        assert_eq!(manager.player_count(), 2);
    }

    #[test]
    fn test_authenticate() {
        let mut manager = PlayerManager::new();
        let player = manager.add_player("Test".to_string()).unwrap();
        let uuid = player.uuid;

        let p = manager.get_player_mut(&uuid).unwrap();
        p.set_authenticated();
        p.set_encrypted();

        let p = manager.get_player(&uuid).unwrap();
        assert!(p.authenticated);
        assert!(p.encrypted);
    }

    #[test]
    fn test_remove_player() {
        let mut manager = PlayerManager::new();
        let player = manager.add_player("Test".to_string()).unwrap();
        let uuid = player.uuid;

        let removed = manager.remove_player(&uuid);
        assert!(removed.is_some());
        assert_eq!(manager.player_count(), 0);
        assert!(manager.get_player(&uuid).is_none());
    }

    #[test]
    fn test_update_position() {
        let mut manager = PlayerManager::new();
        let player = manager.add_player("Test".to_string()).unwrap();
        let uuid = player.uuid;

        let new_pos = Position {
            x: 100.0,
            y: 70.0,
            z: 200.0,
            yaw: 90.0,
            pitch: 0.0,
            on_ground: true,
        };
        assert!(manager.update_position(&uuid, new_pos));
        let p = manager.get_player(&uuid).unwrap();
        assert_eq!(p.position.x, 100.0);
        assert_eq!(p.position.yaw, 90.0);
    }

    #[test]
    fn test_get_all_players() {
        let mut manager = PlayerManager::new();
        manager.add_player("Player1".to_string()).unwrap();
        manager.add_player("Player2".to_string()).unwrap();
        let players = manager.get_all_players();
        assert_eq!(players.len(), 2);
    }

    #[test]
    fn test_add_player_with_profile() {
        use crate::protocol::versions::v1_20_1::packets::Property;
        let uuid = uuid::Uuid::parse_str("123e4567-e89b-12d3-a456-426614174000").unwrap();
        let properties = vec![Property {
            name: "textures".to_string(),
            value: "eyJ0ZXh0dXJlcyI6eyJTSUlOIjp7InVybCI6Imh0dHA6Ly9leGFtcGxlLmNvbS9za2luLnBuZyJ9fX0=".to_string(),
            is_signed: true,
            signature: Some("sig".to_string()),
        }];

        let mut manager = PlayerManager::new();
        let player = manager
            .add_player_with_profile("MojangPlayer".to_string(), uuid, properties.clone())
            .unwrap();

        // HashMap-Schluessel und player.uuid sind dieselbe Mojang-UUID
        assert_eq!(player.uuid, uuid);

        // get_player findet den Spieler mit der Mojang-UUID und Properties
        let p = manager.get_player(&uuid).unwrap();
        assert_eq!(p.uuid, uuid);
        assert_eq!(p.username, "MojangPlayer");
        assert_eq!(p.properties, properties);

        // get_all_players enthaelt ihn genau einmal
        let all = manager.get_all_players();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].uuid, uuid);

        // remove_player leert die Liste
        let removed = manager.remove_player(&uuid);
        assert!(removed.is_some());
        assert_eq!(manager.player_count(), 0);
        assert!(manager.get_player(&uuid).is_none());
    }
}
