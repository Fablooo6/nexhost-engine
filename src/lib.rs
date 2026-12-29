//! NexHost Engine - Minecraft Java Server Implementation in Rust.
//!
//! A standalone Minecraft Java Edition server.
//! Phase A targets protocol version 763 (Minecraft 1.20.1).

pub mod authentication;
pub mod block;
pub mod block_changes;
pub mod block_state_map;
pub mod biome_map;
pub mod chunk;
pub mod error;
pub mod network;
pub mod nbt_chunk;
pub mod player;
pub mod player_state;
pub mod protocol;
pub mod storage;
pub mod world;

use crate::authentication::Authenticator;
use crate::block_changes::BlockChangeStore;
use crate::network::events::{create_event_channel, EventSender};
use crate::player::PlayerManager;
use crate::player_state::PlayerStateStore;
use crate::storage::StorageManager;
use crate::world::WorldManager;
use std::sync::Arc;
use tracing::info;

/// Engine configuration.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub listen_address: std::net::SocketAddr,
    pub protocol_version: i32,
    pub motd: String,
    pub max_players: i32,
    pub view_distance: i32,
    pub compression_threshold: i32,
    pub world_path: std::path::PathBuf,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            listen_address: "0.0.0.0:25565".parse().expect("valid default address"),
            protocol_version: 763,
            motd: "NexHost Engine".to_string(),
            max_players: 20,
            view_distance: 6,
            compression_threshold: 256,
            world_path: std::path::PathBuf::from("./world"),
        }
    }
}

/// Engine status information.
#[derive(Debug, Clone)]
pub struct EngineStatus {
    pub running: bool,
    pub protocol_version: i32,
    pub online_players: usize,
    pub max_players: i32,
    pub motd: String,
}

/// Main engine manager.
pub struct EngineManager {
    config: EngineConfig,
    status: parking_lot::Mutex<EngineStatus>,
    authenticator: std::sync::Mutex<Option<Authenticator>>,
    player_manager: std::sync::Mutex<PlayerManager>,
    player_state: std::sync::Mutex<PlayerStateStore>,
    world_manager: parking_lot::Mutex<WorldManager>,
    storage: parking_lot::Mutex<StorageManager>,
    block_changes: parking_lot::Mutex<BlockChangeStore>,
    event_tx: Arc<EventSender>,
}

unsafe impl Send for EngineManager {}
unsafe impl Sync for EngineManager {}

impl EngineManager {
    pub fn new(config: EngineConfig) -> Self {
        info!("Initializing NexHost Engine (protocol {})", config.protocol_version);
        let world_manager = WorldManager::new(config.view_distance);
        let storage = StorageManager::new(&config.world_path);
        let player_state_path = std::env::current_dir()
            .unwrap_or_default()
            .join("nexhost_players.json");
        let (event_tx, _) = create_event_channel();
        Self {
            status: parking_lot::Mutex::new(EngineStatus {
                running: false,
                protocol_version: config.protocol_version,
                online_players: 0,
                max_players: config.max_players,
                motd: config.motd.clone(),
            }),
            config,
            authenticator: std::sync::Mutex::new(None),
            player_manager: std::sync::Mutex::new(PlayerManager::new()),
            player_state: std::sync::Mutex::new(PlayerStateStore::load(player_state_path)),
            world_manager: parking_lot::Mutex::new(world_manager),
            storage: parking_lot::Mutex::new(storage),
            block_changes: parking_lot::Mutex::new(BlockChangeStore::new()),
            event_tx: Arc::new(event_tx),
        }
    }

    pub fn config(&self) -> &EngineConfig {
        &self.config
    }

    pub fn status(&self) -> EngineStatus {
        self.status.lock().clone()
    }

    pub fn set_running(&self, running: bool) {
        self.status.lock().running = running;
    }

    pub fn authenticator(&self) -> std::sync::MutexGuard<'_, Option<Authenticator>> {
        self.authenticator.lock().unwrap()
    }

    pub fn set_authenticator(&self, auth: Authenticator) {
        *self.authenticator.lock().unwrap() = Some(auth);
    }

    pub fn player_manager(&self) -> std::sync::MutexGuard<'_, PlayerManager> {
        self.player_manager.lock().unwrap()
    }

    pub fn player_state(&self) -> std::sync::MutexGuard<'_, PlayerStateStore> {
        self.player_state.lock().unwrap()
    }

    pub fn world_manager(&self) -> parking_lot::MutexGuard<'_, WorldManager> {
        self.world_manager.lock()
    }

    pub fn storage(&self) -> parking_lot::MutexGuard<'_, StorageManager> {
        self.storage.lock()
    }

    pub fn block_changes(&self) -> parking_lot::MutexGuard<'_, BlockChangeStore> {
        self.block_changes.lock()
    }

    pub fn event_tx(&self) -> Arc<EventSender> {
        self.event_tx.clone()
    }
}

impl Default for EngineManager {
    fn default() -> Self {
        Self::new(EngineConfig::default())
    }
}
