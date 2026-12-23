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

client.on('connect', () => {
  console.log('Connected to server');
});

// minecraft-protocol kennt kein 'spawn'-Ereignis: auf das Positionspaket reagieren
let timer;
client.on('position', (p) => {
  client.write('teleport_confirm', { teleportId: p.teleportId });
  console.log('Spawned, starte Kreislauf');
  clearInterval(timer);
  timer = setInterval(() => {
    angle += 0.05;
    client.write('position', {
      x: 0.5 + 3 * Math.cos(angle),
      y: 64,
      z: 0.5 + 3 * Math.sin(angle),
      onGround: true
    });
  }, 50);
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
  if (meta.name === 'player_info' || meta.name === 'named_entity_spawn' || 
      meta.name === 'entity_teleport' || meta.name === 'entity_head_rotation' ||
      meta.name === 'entity_destroy' || meta.name === 'player_remove') {
    console.log(`Received ${meta.name}:`, JSON.stringify(data, null, 2));
  }
});

console.log('Starting TestBot...');