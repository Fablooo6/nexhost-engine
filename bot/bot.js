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

client.on('connect', () => {
  console.log('Connected to server');
});

// minecraft-protocol kennt kein 'spawn'-Ereignis: auf das Positionspaket reagieren
let timer;
client.on('position', (p) => {
  client.write('teleport_confirm', { teleportId: p.teleportId });
  console.log('Spawned, starte Kreislauf');
  clearInterval(timer);

  // Position+Look alle 50ms, mit Blick in Laufrichtung
  timer = setInterval(() => {
    angle += 0.05;
    const yaw = (angle * 180 / Math.PI);
    client.write('position_look', {
      x: 0.5 + 3 * Math.cos(angle),
      y: 64,
      z: 0.5 + 3 * Math.sin(angle),
      yaw: yaw,
      pitch: 0,
      onGround: true
    });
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
const interesting = ['player_info', 'named_entity_spawn', 'entity_teleport',
  'entity_head_rotation', 'entity_destroy', 'player_remove', 'entity_metadata',
  'join_game', 'login', 'disconnect', 'kick_disconnect', 'animation', 'entity_metadata',
  'map_chunk', 'spawn_position', 'player_position_and_look'];
  if (interesting.includes(meta.name)) {
    console.log(`Received ${meta.name}:`, JSON.stringify(data, null, 2));
  } else if (meta.name) {
    console.warn(`Parser: unbekanntes Paket ${meta.name}`);
  }
});

console.log('Starting TestBot...');
