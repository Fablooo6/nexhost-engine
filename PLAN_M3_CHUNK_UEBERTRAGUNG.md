# M3: Welt laden und Chunk-Übertragung — Implementierungsplan

**Ziel:** Minecraft 1.20.1-Client joinst, spawnt, sieht Terrain. Chunks im View Distance werden geladen und übertragen.

**DoD:** `cargo build` / `cargo test` grün; echter Client sieht Chunks beim Spawn und beim Bewegen.

---

## Entscheidungen (festgelegt)

| # | Entscheidung | Konsequenz |
|---|-------------|------------|
| 1 | World zentral im `EngineManager` | `WorldManager` kapselt Dimensionen + Chunk-Cache |
| 2 | View Distance = 6 | `EngineConfig.view_distance` Default = 6 |
| 3 | NBT: `named-binary-tag` | Performance + alte Versionen |
| 4 | Chunk-Paket: `MapChunk` (0x14) | Performance + Kompatibilität mit älteren Clients |

---

## Modulstruktur

```
src/
├── block/              # NEU — Block-IDs, Blockstates
├── chunk/              # ERWEITERN — ChunkCoord, ChunkSection, Chunk, ChunkCache
├── world/              # ERWEITERN — Dimension, World, WorldManager (zentral)
├── storage/            # ERWEITERN — AnvilRegionFile, StorageManager (nur Lesen Phase A)
├── protocol/
│   └── versions/
│       └── v1_20_1/
│           └── packets.rs   # ERWEITERN — Play-Pakete (MapChunk 0x14, JoinGame, etc.)
├── network/
│   └── server.rs       # ERWEITERN — Play-State, Chunk-Senden bei Spielerbewegung
├── player/             # bereits da
└── lib.rs              # ERWEITERN — EngineManager um WorldManager + StorageManager
```

---

## Phasen

### 3.1 `block` Modul (neu)
- `Block` Struct: id, name, is_full_block, is_transparent
- `BlockState` mit Properties-Map
- Konstanten: BLOCK_AIR=0, BLOCK_STONE, BLOCK_GRASS, BLOCK_DIRT
- `lib.rs`: `pub mod block;`

### 3.2 `chunk` Modul (erweitern)
- `ChunkCoord { x, z }` mit Umrechnung Block↔Chunk
- `ChunkSection { blocks: [u16;4096], block_states, sky_light, block_light }`
- `Chunk { coord, sections, biome_data, is_dirty }`
- `ChunkCache` mit HashMap + Größen-Limit (~500 Chunks für View Distance 6)

### 3.3 `world` Modul (erweitern) — ZENTRAL
- `Dimension` Enum: Overworld, Nether, End
- `World { dimension, chunks: ChunkCache, spawn_position, view_distance }`
- `WorldManager { worlds: HashMap<Dimension,World>, default_dimension }`
- Methoden: get_chunk_mut, load_chunk, unload_chunk, get_spawn_position

### 3.4 `storage` Modul (erweitern) — nur Lesen Phase A
- `named-binary-tag` zu Cargo.toml
- `AnvilRegionFile`: Header (Offset-Tabelle 4096B, Timestamp-Tabelle 4096B) parsen
- Chunk-Daten aus `.mca` extrahieren, gzip entkomprimieren
- NBT → Chunk-Datenstruktur (Blocks, Data, Biomes, Heightmap)
- `StorageManager { world_path, region_cache }`
- `load_chunk(coord)` mit Fallback auf leeren Air-Chunk

### 3.5 `protocol` — Play-Pakete (erweitern)
- `JoinGamePacket` (0x0C, S→C): Entity-ID, Gamemode, Dimension, Schwierigkeit, Max-Spieler
- `SpawnPositionPacket` (S→C): Block-Position des Spawns
- `MapChunkPacket` (0x14, S→C): Chunk-Koordinaten, Bitmask, komprimierte Daten
- `PlayerPositionAndLookPacket` (S→C): Teleport zum Spawn
- C→S: TeleportConfirm, PlayerPosition, PlayerPositionAndRotation
- `DecodedPacket` Enum um Play-Varianten
- `registry.rs`: resolve() für ConnectionState::Play

### 3.6 `network` — Play-State (erweitern)
- `ConnectionCtx` um entity_id, aktuelle ChunkCoord
- Nach Login: JoinGame + SpawnPosition + PlayerPositionAndLook senden
- Bei PlayerPosition: Chunks im View Distance (6) berechnen und senden
- `send_chunk_data()` baut MapChunkPacket, sendet über send_payload
- Chunk-Cache prüfen, sonst aus storage laden
- Manhattan-Distanz für View-Distance-Filter

### 3.7 `lib.rs` / `EngineManager` (erweitern)
- `EngineConfig` um `world_path: PathBuf` (Default `./world`), `view_distance: i32` (Default 6)
- `EngineManager` um `world_manager`, `storage`
- Startup: Welt-Ordner prüfen/anlegen, Overworld initialisieren

### 3.8 Integrationstest
- Echter Minecraft 1.20.1 Client auf localhost:25565
- Spawn sehen, bewegen, neue Chunks laden

---

## Implementierungsreihenfolge

| Woche | Aufgabe |
|-------|---------|
| 1 | block + chunk Koordinaten/Sektionen/Cache |
| 2 | world Dimensionen + WorldManager |
| 3 | storage Anvil-Region-Lesen mit named-binary-tag |
| 4 | Play-Pakete (MapChunk 0x14, JoinGame) + Registry |
| 5 | network Play-State: Chunk-Senden bei Bewegung |
| 6 | lib.rs Integration + Test mit echtem Client |
| 7 | Bugfixing, Tests, Dokumentation |

---

## Risiken

| Risiko | Gegenmaßnahme |
|--------|---------------|
| NBT-Crate API weicht ab | Wrapper-Funktionen um named-binary-tag |
| MapChunk zu komplex | Schrittweise: erst Luft-Chunk, dann echte Daten |
| Beschädigte Region-Datei | Try/Catch, Fehler loggen, Air-Chunk Fallback |
| Zu viele Chunks im Speicher | View Distance 6, Chunk-Cache mit Eviction |
