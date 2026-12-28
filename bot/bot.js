const minecraft = require('minecraft-protocol');

const username = process.argv[2] || 'TestBot';

const client = minecraft.createClient({
  host: '127.0.0.1',
  port: 25565,
  username: username,
  version: '1.20.1',
  auth: 'offline'
});

let angle = 0;
let sneaking = false;
let myEntityId = null;
let spawnX = 0.5;
let spawnY = 64;
let spawnZ = 0.5;
let chunkDataMap = new Map(); // key: "x,z" -> Buffer
let packetOrder = []; // { name, mapChunkCountAtTime }
let mapChunkCount = 0;

client.on('connect', () => {
  console.log('Connected to server');
});

process.on('SIGINT', () => {
  console.log('Beende Bot...');
  client.end();
  process.exit(0);
});

// minecraft-protocol kennt kein 'spawn'-Ereignis: auf das Positionspaket reagieren
let timer;
client.on('position', (p) => {
  client.write('teleport_confirm', { teleportId: p.teleportId });
  console.log('Spawned, starte Kreislauf');
  console.log(`Spawn-Position: x=${p.x.toFixed(1)} y=${p.y.toFixed(1)} z=${p.z.toFixed(1)} yaw=${p.yaw.toFixed(1)} pitch=${p.pitch.toFixed(1)}`);
  spawnX = p.x;
  spawnY = p.y;
  spawnZ = p.z;

  // Paket-Reihenfolge bis zum Positionspaket ausgeben
  console.log('\n=== Paket-Reihenfolge bis zum Positionspaket ===');
  packetOrder.forEach((entry, i) => {
    const mc = entry.name === 'map_chunk' ? ` (map_chunk #${entry.mapChunkCount + 1})` : '';
    console.log(`  ${i + 1}. ${entry.name}${mc}`);
  });
  console.log(`Map-Chunks gesamt: ${mapChunkCount}`);
  console.log('=============================================\n');

  // Pruefen ob unter dem Spawn ein Block ist (aus den empfangenen Chunk-Daten)
  const cx = Math.floor(spawnX / 16);
  const cz = Math.floor(spawnZ / 16);
  const key = `${cx},${cz}`;
  const chunkData = chunkDataMap.get(key);
  if (chunkData) {
    const hasNonZero = chunkData.some(b => b !== 0);
    console.log('Chunk-Daten fuer Spawn-Chunk (%d,%d): empfangen, Laenge=%d, enthaelt-Nicht-Null=%s',
      cx, cz, chunkData.length, hasNonZero);
    if (hasNonZero) {
      console.log('INFO: Unter dem Spawn befindet sich ein Block (Chunk-Daten enthalten Nicht-Luft).');
    } else {
      console.log('WARNUNG: Spawn-Chunk scheint leer/luftig zu sein (alle Chunk-Daten Bytes sind 0).');
    }
  } else {
    console.log('WARNUNG: Keine Chunk-Daten fuer Spawn-Chunk (%d,%d) empfangen.', cx, cz);
  }

  clearInterval(timer);

  // Position+Look alle 50ms, mit Blick in Laufrichtung
  timer = setInterval(() => {
    angle += 0.05;
    const yaw = (angle * 180 / Math.PI);
    const x = 0.5 + 3 * Math.cos(angle);
    const y = 64;
    const z = 0.5 + 3 * Math.sin(angle);
    client.write('position_look', {
      x: x,
      y: y,
      z: z,
      yaw: yaw,
      pitch: 0,
      onGround: true
    });
    console.log(`Position: x=${x.toFixed(1)} y=${y.toFixed(1)} z=${z.toFixed(1)} yaw=${yaw.toFixed(1)}`);
  }, 50);

  // Alle 2s schlagen (arm_animation)
  setInterval(() => {
    client.write('arm_animation', { hand: 0 });
    console.log('Schwinge Arm');
  }, 2000);

  // Alle 4s zwischen Schleichen und Stehen wechseln (entity_action)
  setInterval(() => {
    sneaking = !sneaking;
    client.write('entity_action', {
      entity_id: myEntityId || 0,
      action_id: sneaking ? 0 : 1,
      jump_boost: 0
    });
    console.log(sneaking ? 'Schleichen an' : 'Schleichen aus');
  }, 4000);
});

client.on('join_game', (packet) => {
  myEntityId = packet.entityId;
  console.log('JoinGame, entityId:', packet.entityId);
});

client.on('disconnect', (packet) => {
  console.log('Disconnected:', packet.reason);
  process.exit(0);
});

client.on('error', (err) => {
  console.error('Error:', err);
});

client.on('kick_disconnect', (packet) => {
  console.log('Kicked:', packet.reason);
  process.exit(0);
});

// Handle incoming packets for debugging
client.on('packet', (data, meta) => {
  if (meta.name) {
    packetOrder.push({ name: meta.name, mapChunkCount });
    if (meta.name === 'map_chunk') {
      mapChunkCount++;
    }
  }
  const interesting = ['player_info', 'named_entity_spawn', 'entity_teleport',
    'entity_head_rotation', 'entity_destroy', 'player_remove', 'entity_metadata',
    'join_game', 'login', 'disconnect', 'kick_disconnect', 'animation', 'entity_metadata',
    'map_chunk', 'spawn_position', 'player_position_and_look'];
  if (interesting.includes(meta.name)) {
    if (meta.name === 'map_chunk') {
      console.log(`Received map_chunk x=${data.x} z=${data.z} (${mapChunkCount}. chunk)`);
      if (data.chunkData && data.chunkData.data) {
        const key = `${data.x},${data.z}`;
        const buf = Buffer.from(data.chunkData.data);
        chunkDataMap.set(key, buf);
      }
    } else {
      console.log(`Received ${meta.name}`);
    }
  } else if (meta.name) {
    console.warn(`Parser: unbekanntes Paket ${meta.name}`);
  }
});

console.log('Starting TestBot...');
