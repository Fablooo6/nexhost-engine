//! Entry point for the NexHost Engine server.
//! Startet den Tokio TCP-Server für Minecraft-Client-Verbindungen.

use nexhost_engine::network::server::TcpServer;
use nexhost_engine::EngineManager;
use nexhost_engine::EngineConfig;
use std::net::SocketAddr;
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
    let engine = EngineManager::new(config);
    let engine = std::sync::Arc::new(engine);

    // TCP-Server binden und starten
    let mut server = TcpServer::new(engine);
    server.bind(addr).await?;
    server.run().await?;

    Ok(())
}
