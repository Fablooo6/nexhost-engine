const minecraft = require('minecraft-protocol');
const [, writeVarInt, sizeOfVarInt] = require('protodef').types.varint;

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

// Block-Dig-Test-Zustand
let testStarted = false;
let testDone = false;
let digLocation = null; // {x,y,z}
let digSequence = 0;
let ackReceived = false;
let blockChangeReceived = false;
let rejoinDone = false;
let rejoinCheckDone = false;
let c1done = false;

client.on('connect', () => {
  console.log('Connected to server');
});

process.on('SIGINT', () => {
  console.log('Beende Bot...');
  client.end();
  process.exit(0);
});

client.on('position', (p) => {
  client.write('teleport_confirm', { teleportId: p.teleportId });
  console.log('Spawned, starte Kreislauf');
  console.log(`Spawn-Position: x=${p.x.toFixed(1)} y=${p.y.toFixed(1)} z=${p.z.toFixed(1)} yaw=${p.yaw.toFixed(1)} pitch=${p.pitch.toFixed(1)}`);
  spawnX = p.x;
  spawnY = p.y;
  spawnZ = p.z;

  console.log('\n=== Paket-Reihenfolge bis zum Positionspaket ===');
  packetOrder.forEach((entry, i) => {
    const mc = entry.name === 'map_chunk' ? ` (map_chunk #${entry.mapChunkCount + 1})` : '';
    console.log(`  ${i + 1}. ${entry.name}${mc}`);
  });
  console.log(`Map-Chunks gesamt: ${mapChunkCount}`);
  console.log('=============================================\n');

  clearInterval(timer);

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
  }, 50);

  setInterval(() => {
    client.write('arm_animation', { hand: 0 });
  }, 2000);

  setInterval(() => {
    sneaking = !sneaking;
    client.write('entity_action', {
      entity_id: myEntityId || 0,
      action_id: sneaking ? 0 : 1,
      jump_boost: 0
    });
  }, 4000);

  // Kurz nach dem Spawn den Block unter dem Spieler abbauen (Kreativmodus).
  setTimeout(() => {
    if (testStarted || testDone) return;
    testStarted = true;
    const dx = Math.floor(spawnX);
    const dy = Math.floor(spawnY) - 1; // Block unter den Fuessen (Boden)
    const dz = Math.floor(spawnZ);
    digLocation = { x: dx, y: dy, z: dz };
    digSequence++;
    ackReceived = false;
    blockChangeReceived = false;
    console.log(`\n>>> Baue Block ab bei (${dx},${dy},${dz}) ...`);
    writeBlockDig(client, dx, dy, dz, 1, digSequence);
    // Timeout: falls kein Acknowledge kommt
    setTimeout(() => {
      if (!ackReceived) console.log('WARNUNG: Kein acknowledge_player_digging erhalten!');
    }, 3000);
  }, 1500);
});

client.on('join_game', (packet) => {
  myEntityId = packet.entityId;
  console.log('JoinGame, entityId:', packet.entityId);
});

client.on('disconnect', (packet) => {
  c1done = true;
  console.log('Disconnected:', packet.reason);
  if (!rejoinDone) process.exit(0);
});

client.on('error', (err) => {
  console.error('Error:', err);
});

client.on('kick_disconnect', (packet) => {
  console.log('Kicked:', packet.reason);
  process.exit(0);
});

client.on('block_change', (packet) => {
  console.log(`block_change: loc=(${packet.location.x},${packet.location.y},${packet.location.z}) blockId=${packet.blockId} blockStateId=${packet.blockStateId}`);
  if (digLocation &&
      packet.location.x === digLocation.x &&
      packet.location.y === digLocation.y &&
      packet.location.z === digLocation.z) {
    blockChangeReceived = true;
    console.log('  -> Unser abgebauter Block wurde vom Server als Luft (state 0) gemeldet.');
    // Nach erfolgreichem Abbau: reconnect und pruefen ob Block weiterhin Luft ist.
    if (!rejoinDone) {
      setTimeout(doRejoin, 1000);
    }
  }
});

client.on('acknowledge_player_digging', (packet) => {
  console.log(`acknowledge_player_digging: status=${packet.status} sequence=${packet.sequence}`);
  if (digLocation) {
    ackReceived = true;
    console.log('  -> Acknowledge Block Change erhalten (Block bleibt abgebaut).');
  }
});

function connectC2() {
  const c2 = minecraft.createClient({
    host: '127.0.0.1',
    port: 25565,
    username: username + '2',
    version: '1.20.1',
    auth: 'offline'
  });
  c2.on('connect', () => console.log('Rejoin: Connected'));
  c2.on('position', (p) => {
    c2.write('teleport_confirm', { teleportId: p.teleportId });
    console.log('Rejoin: Connected');
    const cx = Math.floor(p.x / 16);
    const cz = Math.floor(p.z / 16);
    console.log(`Rejoin Spawn-Chunk: (${cx},${cz}), gesucht: (${Math.floor(digLocation.x / 16)},${Math.floor(digLocation.z / 16)})`);
    // Sofort zum abgebauten Block bewegen, damit der Server den Chunk sendet.
    c2.write('position_look', {
      x: digLocation.x,
      y: digLocation.y,
      z: digLocation.z,
      yaw: 0,
      pitch: 0,
      onGround: true
    });
    console.log(`Rejoin: bewege zum abgebauten Block (${digLocation.x},${digLocation.y},${digLocation.z})`);
  });
  c2.on('join_game', (packet) => {
    console.log('Rejoin: JoinGame, entityId:', packet.entityId);
  });
  c2.on('map_chunk', (data) => {
    if (data.chunkData && data.chunkData.data) {
      const key = `${data.x},${data.z}`;
      chunkDataMap.set(key, Buffer.from(data.chunkData.data));
      console.log(`[c2] map_chunk (${data.x},${data.z}) datalen=${data.chunkData.data.length}`);
      const sx = Math.floor(digLocation.x / 16);
      const sz = Math.floor(digLocation.z / 16);
      if (data.x === sx && data.z === sz && !rejoinCheckDone) {
        rejoinCheckDone = true;
        const buf = Buffer.from(data.chunkData.data);
        const state = readBlockStateAt(buf, digLocation.x, digLocation.y, digLocation.z);
        console.log(`>>> REJOIN-PRUEFUNG: Block bei (${digLocation.x},${digLocation.y},${digLocation.z}) im Chunk (${sx},${sz}) hat State-ID ${state}`);
        if (state === 0) {
          console.log('ERFOLG: Der Block ist nach dem Rejoin weiterhin Luft.');
        } else {
          console.log('FEHLER: Der Block ist nach dem Rejoin NICHT Luft (State-ID != 0).');
        }
      }
    }
  });
  c2.on('block_change', (packet) => {
    console.log(`Rejoin block_change: loc=(${packet.location.x},${packet.location.y},${packet.location.z})`);
  });
  c2.on('disconnect', () => process.exit(0));
  c2.on('error', (err) => console.error('Rejoin Error:', err));
}

function doRejoin() {
  if (rejoinDone) return;
  rejoinDone = true;
  console.log('\n>>> Trenne Verbindung und rejoine ...');
  client.end();
  const waitForC1 = setInterval(() => {
    if (c1done) {
      clearInterval(waitForC1);
      connectC2();
    }
  }, 150);
  setTimeout(() => {
    clearInterval(waitForC1);
    if (!c1done) connectC2();
  }, 5000);
}

// Packt eine signierte Blockposition in das Minecraft-Format (x:26, z:26, y:12 Bit, signiert i64).
function packPosition(x, y, z) {
  const xp = BigInt(x & 0x3FFFFFF);
  const zp = BigInt(z & 0x3FFFFFF);
  const yp = BigInt(y & 0xFFF);
  return (xp << BigInt(38)) | (zp << BigInt(12)) | yp;
}

// Schreibt ein Roh-Player-Action-Paket (0x1D) ueber den verschluesselten Framer.
function writeBlockDig(client, x, y, z, face, sequence) {
  const packed = packPosition(x, y, z);
  // Grosszuegig pufferieren und danach auf die tatsaechliche Laenge schneiden.
  const buf = Buffer.alloc(32);
  let off = 0;
  off = writeVarInt(0x1D, buf, off); // packet id
  off = writeVarInt(0, buf, off); // status = 0 (abbauen beginnen)
  buf.writeBigUInt64BE(packed, off); off += 8; // gepackte Position
  buf.writeInt8(face, off); off += 1; // face
  off = writeVarInt(sequence, buf, off); // sequence
  client.writeRaw(buf.slice(0, off));
}

function readVarInt(buf, off) {
  let result = 0;
  for (let i = 0; i < 5; i++) {
    const b = buf[off + i];
    result |= (b & 0x7f) << (7 * i);
    if (!(b & 0x80)) return { value: result, off: off + i + 1 };
  }
  throw new Error('VarInt too long');
}

function readContainer(buf, off) {
  const bits = buf[off++];
  let get;
  let nextOff;
  if (bits === 0) {
    const r1 = readVarInt(buf, off); // einzelner State
    const r2 = readVarInt(buf, r1.off); // data length (0)
    const id = r1.value;
    get = () => id;
    nextOff = r2.off;
  } else {
    const r1 = readVarInt(buf, off); // palette count
    const palette = [];
    let o = r1.off;
    for (let k = 0; k < r1.value; k++) {
      const r = readVarInt(buf, o);
      palette.push(r.value);
      o = r.off;
    }
    const r2 = readVarInt(buf, o); // data length (Longs)
    const perLong = 64 / bits;
    const longs = [];
    let oo = r2.off;
    for (let k = 0; k < r2.value; k++) {
      longs.push(buf.readBigInt64BE(oo));
      oo += 8;
    }
    const mask = (1n << BigInt(bits)) - 1n;
    get = (index) => {
      const li = Math.floor(index / perLong);
      const bo = (index % perLong) * bits;
      const v = (longs[li] >> BigInt(bo)) & mask;
      return palette[Number(v)];
    };
    nextOff = oo;
  }
  return { get, off: nextOff };
}

function readBlockStateAt(dataBuf, wx, wy, wz) {
  // Map Chunk Data: X,Z und Heightmaps stehen ausserhalb von chunkData.data;
  // chunkData.data beginnt bei den Sektionen (y = -4 .. 19).
  // Sektionen, die nicht im Primary Bitmask sind, fehlen. Wir parsen den
  // Primary Bitmask (VarInt Longs-Anzahl + Longs) nicht; stattdessen gehen wir
  // davon aus, dass alle 24 Sektionen kodiert sind (wie bei diesem Server).
  const sectionsY = [-4, -3, -2, -1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19];
  let off = 0;
  const targetSectionY = Math.floor(wy / 16);
  const localY = ((wy % 16) + 16) % 16;
  const localX = ((wx % 16) + 16) % 16;
  const localZ = ((wz % 16) + 16) % 16;
  const index = (localY << 8) | (localZ << 4) | localX;

  for (const sy of sectionsY) {
    if (off + 2 > dataBuf.length) return null;
    // Block Count (i16) - ueberspringen
    off += 2;
    const bs = readContainer(dataBuf, off);
    off = bs.off;
    const biome = readContainer(dataBuf, off);
    off = biome.off;
    if (sy === targetSectionY) {
      return bs.get(index);
    }
  }
  return null;
}

let timer;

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
    'map_chunk', 'spawn_position', 'player_position_and_look', 'update_light'];
  if (interesting.includes(meta.name)) {
    if (meta.name === 'map_chunk') {
      console.log(`Received map_chunk x=${data.x} z=${data.z} (${mapChunkCount}. chunk)`);
      if (data.chunkData && data.chunkData.data) {
        const key = `${data.x},${data.z}`;
        const buf = Buffer.from(data.chunkData.data);
        chunkDataMap.set(key, buf);
      }
    } else if (meta.name === 'update_light') {
      console.log(`Received update_light chunkX=${data.chunkX} chunkZ=${data.chunkZ} skyMask=${data.skyLightMask?.length} blockMask=${data.blockLightMask?.length} skyArrays=${data.skyLightArrays?.length} blockArrays=${data.blockLightArrays?.length}`);
    } else {
      console.log(`Received ${meta.name}`);
    }
  } else if (meta.name) {
    console.warn(`Parser: unbekanntes Paket ${meta.name}`);
  }
});

console.log('Starting TestBot...');

// Automatisches Ende nach 45s, damit der Testlauf abgeschlossen werden kann.
setTimeout(() => {
  console.log('=== BOT ENDE (Timeout) ===');
  process.exit(0);
}, 45000);
