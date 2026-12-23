# NexHost Engine

A Minecraft Java Edition server implementation in Rust, targeting Protocol 763 (Minecraft 1.20.1).

## Status

**Early Development (M3 Phase)** - Minimal play state implementation.
- ✅ Handshake, Status, Login states
- ✅ RSA/AES encryption handshake
- ✅ Player authentication & JoinGame
- ⚠️ Chunk sending (stub implementation)
- ❌ Block updates, entities, inventory, etc.

## Features

- **Protocol 763** (Minecraft 1.20.1)
- **Async/await** with Tokio
- **Encryption**: RSA-1024 key exchange → AES-CFB8
- **Compression**: zlib framing (threshold configurable)
- **Storage**: Anvil region file reading (read-only)
- **World**: Chunk cache with LRU eviction

## Quick Start

```bash
# Build
cargo build --release

# Run server (listens on 0.0.0.0:25565)
cargo run --release
# or
./start_server.bat
```

Connect with Minecraft 1.20.1 client to `localhost:25565`.

## Configuration

Edit `EngineConfig` in `src/lib.rs` or pass via environment:

| Setting | Default |
|---------|---------|
| `listen_addr` | `0.0.0.0:25565` |
| `protocol_version` | `763` |
| `motd` | `"NexHost Engine"` |
| `max_players` | `20` |
| `view_distance` | `6` |
| `compression_threshold` | `256` |
| `world_path` | `./world` |

## Architecture

```
src/
├── authentication/    # RSA/AES encryption, login flow
├── block/             # Block IDs, BlockStates
├── chunk/             # ChunkCoord, ChunkSection, ChunkCache (LRU)
├── error/             # EngineError, ProtocolError, ConnectionState
├── network/server.rs  # TCP server, connection state machine
├── player/            # Player, PlayerManager, GameMode
├── protocol/
│   ├── codec.rs       # VarInt/VarLong, packet framing
│   └── versions/v1_20_1/
│       ├── packets.rs # Packet structs (encode/decode)
│       └── registry.rs# Packet dispatch table
├── storage/           # Anvil .mca region file reading
└── world/             # Dimension, World, WorldManager
```

## Protocol Flow

```
Handshake (0x00) → Status (0x00/0x01) or Login (0x00→EncryptionRequest→EncryptionResponse→LoginSuccess) → Play
```

### Play State Packets (Server→Client)
- `JoinGame` (0x28) - dimension codec, dimension type, gamemode
- `SpawnPosition` (0x50) - spawn coordinates
- `PlayerPositionAndLook` (0x3E) - initial position

### Play State Packets (Client→Server)
- `TeleportConfirm` (0x00)
- `PlayerPosition` (0x14)
- `PlayerPositionAndRotation` (0x15) → triggers chunk loading

## Development

```bash
# Run tests
cargo test

# Lint
cargo clippy

# Auto-fix clippy
cargo clippy --fix --lib -p nexhost_engine
```

## Known Issues

See [Bug Fix Plan](.kilo/plans/1797978398562-bug-fix-plan.md) for tracked issues:
- Compression frame length calculation
- Missing SetCompression handler
- JoinGame dimension NBT incomplete
- MapChunk packet stub

## License

MIT License - see [LICENSE](LICENSE) for details.

## Contributing

This is a personal learning project. Issues and PRs welcome but response time may vary.