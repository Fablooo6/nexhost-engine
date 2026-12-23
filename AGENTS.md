# AGENTS.md — NexHost Engine

Rust Minecraft Java Edition server (single crate, edition 2024). Protocol 763 = Minecraft 1.20.1.

## Developer commands

| Command | Purpose |
|---|---|
| `cargo build` | Build the server binary |
| `cargo test` | Run all unit tests (every module has an inline `#[cfg(test)] mod tests`) |
| `cargo run` / `start_server.bat` | Start the server on `0.0.0.0:25565` |
| `cargo clippy` | Check for style/lint warnings |
| `cargo clippy --fix --lib -p nexhost_engine` | Auto-fix clippy suggestions |

No monorepo, no workspaces, no codegen, no migrations.

## Architecture & entry points

- **Entry**: `src/main.rs` → `#[tokio::main]` → `TcpServer::new(engine)` → `bind(addr)` → `run()`. Each accepted connection is spawned as its own Tokio task (`handle_connection`).
- **Core state**: `EngineManager` (`src/lib.rs`) holds `EngineConfig`, `WorldManager`, `StorageManager`, `PlayerManager`, and an `Authenticator`. Access via `engine.world_manager()`, `engine.storage()`, `engine.player_manager()`, `engine.authenticator()`.
- **Config defaults** (`EngineConfig::default`): listen `0.0.0.0:25565`, protocol 763, motd "NexHost Engine", max_players 20, view_distance 6, compression_threshold 256, world_path `./world`.

## Module boundaries

| Module | Responsibility |
|---|---|
| `authentication` | RSA 1024-bit key exchange → AES-CFB8; login flow |
| `block` | Block IDs/BlockStates; constants `BLOCK_AIR=0`, `BLOCK_STONE=1`, etc. |
| `chunk` | `ChunkCoord`, `ChunkSection`, `Chunk`, `ChunkCache` (LRU, default max 500) |
| `error` | `EngineError`, `ProtocolError`, `CryptoError`, `ConnectionState` enum |
| `network/server` | Tokio TCP server, per-connection state machine, packet dispatch |
| `player` | `Player`, `PlayerManager`, `GameMode`, `Position` |
| `protocol/codec` | VarInt/VarLong, packet framing (`read/write_packet_frame`), `MAX_PACKET_SIZE=16MB` |
| `protocol/versions/v1_20_1/packets` | Packet structs; each has `PACKET_ID` and `STATE` consts, `encode`/`decode` |
| `protocol/versions/v1_20_1/registry` | `resolve(state, id, data) -> Option<DecodedPacket>` — the packet dispatch table |
| `storage` | Anvil `.mca` region-file reading (read-only in M3); `StorageManager::load_chunk(coord)` |
| `world` | `Dimension` (Overworld/Nether/End), `World`, `WorldManager` (central world component) |

Add new modules to `src/lib.rs` `pub mod` list.

## Protocol flow (state machine)

`Handshake` → (`Status` or `Login`) → `Play` → `Closed`.

- **Handshake** (id 0x00): peek next_state (1=Status, 2=Login). Version mismatch only warns, does not disconnect.
- **Status**: `StatusRequest` (0x00) → JSON `StatusResponse`; `StatusPing` (0x01) → `StatusPong`.
- **Login**: `LoginStart` (0x00) → `EncryptionRequest` → `EncryptionResponse` (RSA decrypt shared secret + verify token) → AES-CFB8 enabled → `LoginSuccess` → state `Play`.
- **Play** (server→client on login): `JoinGame` (0x28), `SpawnPosition` (0x50), `PlayerPositionAndLook` (0x3E). Client→server: `TeleportConfirm` (0x00), `PlayerPosition` (0x14), `PlayerPositionAndRotation` (0x15) → triggers `send_chunks_around`.

Connection state is tracked in `ConnectionCtx.protocol_state`; the registry dispatches by `(state, packet_id)`.

## Key conventions & gotchas

- **Chunk coordinates**: use floor division for negative block positions (`ChunkCoord::from_block_pos` uses `floor_div`, not Rust truncating `/`). Chunk = 16×16 blocks; section = 16×16×16.
- **View distance**: default 6, Manhattan distance filter (`dx.abs() + dz.abs() <= vd`), ~169 chunks max, cache limit 500.
- **Anvil regions**: file `r.{region_x}.{region_z}.mca` covers 32×32 chunks; `div_euclid(32)` / `rem_euclid(32)` for region/chunk-in-region math. Region files live under `{world_path}/region/`.
- **Compression**: disabled by default (`ctx.compression.enabled = false`); only applies when enabled and payload > 256-byte threshold.
- **Frames**: `[length: VarInt][id: VarInt][data]`. Compressed frames add an uncompressed-length VarInt.
- **Locking**: `WorldManager` and `StorageManager` use `parking_lot::Mutex`; `PlayerManager` and `Authenticator` use `std::sync::Mutex`. Guards are held across sync work only — drop before `.await` points (see `server.rs` login block which scopes guards in blocks).
- **Tests**: every module has inline unit tests; `cargo test` runs them all (52 pass). There is no separate integration-test suite; the documented integration test is a real Minecraft 1.20.1 client on `localhost:25565`.

## Known build warnings (do not treat as new errors)

Clippy shows minor style warnings in `src/network/server.rs` (`let_and_return`, `single_match`, `needless_borrow`), `src/world/mod.rs` (`unnecessary_cast`), and `src/main.rs` (`single_component_path_imports`). These are pre-existing and non-blocking.

## Windows gotcha

A running `nexhost_engine.exe` locks `target/debug/nexhost_engine.exe`, so `cargo build` / `cargo test` fail with `Zugriff verweigert (os error 5)`. Stop the server process first (`Stop-Process -Id <pid> -Force` or close the server window) before rebuilding.

## When in doubt

Read `src/lib.rs` (module list + `EngineManager`), `src/network/server.rs` (connection state machine), and `src/protocol/versions/v1_20_1/registry.rs` (packet dispatch) before changing protocol or network code.
