//! Entry point for the NexHost Engine server.
//! Startet den Tokio TCP-Server für Minecraft-Client-Verbindungen.

use nexhost_engine::network::server::TcpServer;
use nexhost_engine::EngineManager;
use nexhost_engine::EngineConfig;
use nexhost_engine::player::Position;
use nexhost_engine::storage;
use std::net::SocketAddr;
use std::path::Path;
use tracing::info;
use tracing_subscriber;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Logging initialisieren
    tracing_subscriber::fmt::init();

    info!("Starting NexHost Engine...");

    // Engine-Konfiguration
    let config = EngineConfig::default();
    let addr: SocketAddr = config.listen_address;

    info!("Listening on {}", addr);

    // Engine-Manager erstellen
    let world_path = config.world_path.clone();
    let engine = EngineManager::new(config);
    let engine = std::sync::Arc::new(engine);

    // Spawnpunkt aus level.dat lesen (falls vorhanden) und setzen
    let world_path: &Path = &Path::new(&world_path);
    if let Some((sx, sy, sz)) = storage::read_spawn_point(world_path) {
        let mut wm = engine.world_manager();
        wm.set_spawn_position(Position {
            x: sx as f64 + 0.5,
            y: sy as f64,
            z: sz as f64 + 0.5,
            ..Default::default()
        });
        info!("Spawnpunkt aus level.dat: {} {} {}", sx, sy, sz);
    }

    // TCP-Server binden und starten
    let mut server = TcpServer::new(engine);
    server.bind(addr).await?;
    server.run().await?;

    Ok(())
}
