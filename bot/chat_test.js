const minecraft = require('minecraft-protocol');

const HOST = '127.0.0.1';
const PORT = 25565;
const TIMEOUT_MS = 8000;

let failures = 0;
function expect(cond, msg) {
  if (cond) {
    console.log('PASS:', msg);
  } else {
    failures++;
    console.error('FAIL:', msg);
  }
}

function createBot(username) {
  const client = minecraft.createClient({
    host: HOST,
    port: PORT,
    username: username,
    version: '1.20.1',
    auth: 'offline'
  });
  const received = [];
  client.on('system_chat', (packet) => {
    received.push(packet.content);
    console.log(`[${username}] system_chat:`, JSON.stringify(packet.content));
  });
  client.on('connect', () => console.log(`[${username}] connected`));
  client.on('disconnect', (packet) => {
    console.log(`[${username}] disconnected:`, packet.reason);
  });
  client.on('error', (err) => {
    console.error(`[${username}] error:`, err.message);
  });
  return { client, received };
}

function wait(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

(async () => {
  const b1 = createBot('ChatBot1');
  const b2 = createBot('ChatBot2');

  // Warten bis beide beigetreten sind und Join-Meldungen empfangen haben
  await wait(1500);
  console.log('DEBUG b1.received:', JSON.stringify(b1.received));
  console.log('DEBUG b2.received:', JSON.stringify(b2.received));

  expect(b1.received.some((m) => m.includes('<ChatBot1> ist dem Spiel beigetreten')), 'Bot1 erhält eigene Join-Meldung');
  expect(b1.received.some((m) => m.includes('<ChatBot2> ist dem Spiel beigetreten')), 'Bot1 erhält Join-Meldung von Bot2');
  expect(b2.received.some((m) => m.includes('<ChatBot2> ist dem Spiel beigetreten')), 'Bot2 erhält eigene Join-Meldung');

  // Bot1 sendet Chat-Nachricht (auch an sich selbst)
  const text = 'Hallo NexHost';
  b1.client.chat(text);
  await wait(800);

  expect(b1.received.some((m) => m.includes(`<ChatBot1> ${text}`)), 'Bot1 empfängt eigene Chat-Nachricht "<Name> Text"');
  expect(b2.received.some((m) => m.includes(`<ChatBot1> ${text}`)), 'Bot2 empfängt Chat-Nachricht von Bot1 "<Name> Text"');

  // Bot2 verlässt -> Leave-Meldung an Bot1
  b2.client.end();
  await wait(800);

  expect(b1.received.some((m) => m.includes('<ChatBot2> hat das Spiel verlassen')), 'Bot1 erhält Leave-Meldung von Bot2');

  b1.client.end();
  await wait(400);

  console.log(failures === 0 ? '\nAlle Chat-/Cleanup-Tests erfolgreich.' : `\n${failures} Test(e) fehlgeschlagen.`);
  process.exit(failures === 0 ? 0 : 1);
})().catch((err) => {
  console.error('Testabbruch:', err);
  process.exit(1);
});

setTimeout(() => {
  console.error('Timeout: Test lief laenger als erwartet');
  process.exit(2);
}, TIMEOUT_MS);
