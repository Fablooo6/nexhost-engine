const minecraft = require('minecraft-protocol');

const username = process.argv[2] || 'TestBot';

const client = minecraft.createClient({
  host: '127.0.0.1',
  port: 25565,
  username: username,
  version: '1.20.1',
  auth: 'offline'
});

let teleportConfirmed = false;
let angle = 0;

client.on('connect', () => {
  console.log('Connected to server');
});

client.on('spawn', () => {
  console.log('Spawned in world');
  // Send teleport_confirm for the initial teleport
  client.write('teleport_confirm', { teleportId: 0 });
  teleportConfirmed = true;
  console.log('Sent teleport_confirm');
  
  // Start circle movement
  setInterval(() => {
    if (!teleportConfirmed) return;
    
    const radius = 3;
    const centerX = 0.5;
    const centerZ = 0.5;
    const y = 64;
    
    angle += 0.2; // ~50ms interval, so this gives smooth movement
    const x = centerX + radius * Math.cos(angle);
    const z = centerZ + radius * Math.sin(angle);
    
    // Send position packet (0x14 - Player Position)
    client.write('position', {
      x: x,
      y: y,
      z: z,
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
      meta.name === 'entity_teleport' || meta.name === 'entity_head_look' ||
      meta.name === 'entity_destroy' || meta.name === 'player_remove') {
    console.log(`Received ${meta.name}:`, JSON.stringify(data, null, 2));
  }
});

console.log('Starting TestBot...');