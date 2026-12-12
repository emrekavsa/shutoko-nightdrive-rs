import { createServer } from 'node:http';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';

const run = promisify(execFile);
const host = '127.0.0.1';
const port = 8794;
const origins = new Set([
  'https://assettokavsa.vercel.app',
  'http://127.0.0.1:8780',
  'http://localhost:8780',
  'http://127.0.0.1:8781',
  'http://localhost:8781',
  'http://127.0.0.1:8783',
  'http://localhost:8783',
]);
const macScript = `
if application "Spotify" is not running then return ""
tell application "Spotify"
  if player state is stopped then return ""
  set t to current track
  return (name of t) & character id 31 & (artist of t) & character id 31 & (artwork url of t) & character id 31 & (duration of t) & character id 31 & (player position) & character id 31 & (player state as text)
end tell
`;

let artCache = {};
async function spotifyCover(rawURL) {
  if (!rawURL) return null;
  if (artCache.url === rawURL) return artCache.cover;
  try {
    const url = new URL(rawURL);
    if (url.protocol !== 'https:' || url.host !== 'i.scdn.co' || !/^\/image\/[\w-]+$/.test(url.pathname)) return null;
    const response = await fetch(url, { signal: AbortSignal.timeout(3000), redirect: 'error' });
    const type = response.headers.get('content-type');
    if (!response.ok || !['image/jpeg', 'image/png', 'image/webp'].includes(type)) return null;
    const chunks = [];
    let size = 0;
    for await (const chunk of response.body) {
      size += chunk.length;
      if (size > 524288) return null;
      chunks.push(chunk);
    }
    const cover = 'data:' + type + ';base64,' + Buffer.concat(chunks).toString('base64');
    artCache = { url: rawURL, cover };
    return cover;
  } catch { return null; }
}

async function currentTrack() {
  const options = { timeout: 7000, maxBuffer: 1024 * 1024, windowsHide: true };
  if (process.platform === 'darwin') {
    return currentMeta();
  }
  const path = fileURLToPath(new URL('./windows-media.ps1', import.meta.url));
  const args = ['-NoLogo', '-NoProfile', '-NonInteractive', '-File', path];
  if (previous?.track?.key) args.push('-PreviousTrackKey', previous.track.key);
  const { stdout } = await run('powershell.exe', args, options);
  const track = JSON.parse(stdout.trim() || 'null');
  if (track && !Object.hasOwn(track, 'cover')) track.cover = previous?.track?.cover ?? null;
  return track;
}

// macOS: yalnızca osascript meta verisi (hızlı); kapak ayrıca ve
// şarkı bilgisinden sonra gelir, şarkı değişimini bekletmez.
async function currentMeta() {
  const options = { timeout: 7000, maxBuffer: 1024 * 1024, windowsHide: true };
  const { stdout } = await run('/usr/bin/osascript', ['-e', macScript], options);
  const [title, artist, artwork, duration, position, state] = stdout.trim().split('\x1f');
  if (!title) return null;
  const sampledAt = Date.now();
  return {
    title, artist, artwork,
    duration: Number(duration) / 1000, position: Number(position?.replace(',', '.')),
    playing: state === 'playing', rate: 1, sampledAt,
  };
}

let coverToken = 0;
let coveredArtwork;
let latestTitle;
async function coverSoon(meta) {
  const token = ++coverToken;
  const cover = await spotifyCover(meta.artwork);
  if (token !== coverToken || meta.artwork !== latestArtwork || meta.title !== latestTitle) return;
  coveredArtwork = meta.artwork;
  const track = { ...meta, cover };
  delete track.artwork;
  publish({ track });
}

let latestArtwork;
function publish(media) {
  const published = { ...media, track: media.track ? { ...media.track } : null };
  if (published.track) {
    delete published.track.key;
    delete published.track.artwork;
    if (previous?.track?.cover === published.track.cover) delete published.track.cover;
  }
  for (const client of clients.keys()) write(client, published);
  previous = media;
}

const clients = new Map();
const commands = new Map([['previous', 'previous track'], ['toggle', 'playpause'], ['next', 'next track']]);
let pollTimer;
let previous;
let controlling = false;

async function controlPlayback(action) {
  const options = { timeout: 7000, windowsHide: true };
  if (process.platform === 'darwin') {
    const script = `if application "Spotify" is not running then return "false"
tell application "Spotify" to ${commands.get(action)}
return "true"`;
    return (await run('/usr/bin/osascript', ['-e', script], options)).stdout.trim() === 'true';
  }
  const path = fileURLToPath(new URL('./windows-media.ps1', import.meta.url));
  const { stdout } = await run('powershell.exe', [
    '-NoLogo', '-NoProfile', '-NonInteractive', '-File', path,
    '-Action', action, '-PreviousTrackKey', previous.track.key,
  ], options);
  return stdout.trim() === 'true';
}

function write(client, media) {
  // A closed or stalled client must not accumulate a queue of media updates.
  if (!client.write(JSON.stringify(media) + '\n')) {
    if (client.writableLength > 1024 * 1024) client.destroy();
  }
}

async function poll() {
  let next;
  try {
    const meta = await currentTrack();
    if (process.platform === 'darwin' && meta) {
      // Şarkı bilgisini kapak indirmeden hemen yayınla; kapak ayrıca gelir.
      latestArtwork = meta.artwork;
      latestTitle = meta.title;
      next = { track: { ...meta } };
      delete next.track.artwork;
      if (meta.artwork !== coveredArtwork) delete next.track.cover;
      else if (previous?.track?.cover) next.track.cover = previous.track.cover;
    } else {
      next = { track: meta };
    }
  } catch {
    next = { track: null, error: process.platform === 'darwin'
      ? 'Spotify açıksa macOS Otomasyon iznini kontrol et.'
      : 'Windows medya oturumu okunamadı.' };
  }
  publish(next);
  if (process.platform === 'darwin' && next.track && next.track.cover === undefined && latestArtwork && latestArtwork !== coveredArtwork) {
    coverSoon({ ...next.track, artwork: latestArtwork }).catch(() => {});
  }
  if (clients.size) pollTimer = setTimeout(poll, 1000);
  else { pollTimer = undefined; previous = undefined; coveredArtwork = undefined; latestArtwork = undefined; latestTitle = undefined; coverToken++; }
}

if (!['darwin', 'win32'].includes(process.platform)) {
  console.error('Bu yardımcı macOS ve Windows için hazırlanmıştır.');
  process.exit(1);
}

const server = createServer(async (request, response) => {
  response.setHeader('Cache-Control', 'no-store');
  response.setHeader('X-Content-Type-Options', 'nosniff');
  const origin = request.headers.origin;
  if (request.headers.host !== host + ':' + port || !origins.has(origin)) {
    response.writeHead(403).end();
    return;
  }
  response.setHeader('Access-Control-Allow-Origin', origin);
  response.setHeader('Vary', 'Origin');
  const action = request.url.startsWith('/control/') ? request.url.slice(9) : '';
  if (request.method === 'POST' && commands.has(action)) {
    if (controlling || !previous?.track || ![...clients.values()].includes(origin)) {
      response.writeHead(409).end();
      return;
    }
    controlling = true;
    try {
      response.writeHead(await controlPlayback(action) ? 204 : 409).end();
    } catch {
      response.writeHead(502).end();
    } finally {
      controlling = false;
    }
    return;
  }
  if (request.method !== 'GET' || request.url !== '/media') {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, {
    'Content-Type': 'application/x-ndjson; charset=utf-8',
  });
  response.flushHeaders();
  if (previous) {
    const track = previous.track ? { ...previous.track } : null;
    if (track) delete track.key;
    write(response, { ...previous, track });
  }
  clients.set(response, origin);
  response.on('close', () => clients.delete(response));
  if (!pollTimer) {
    // Mark the initial read as active so simultaneous connections share it.
    pollTimer = setTimeout(poll, 0);
  }
});
server.on('error', error => { console.error(error.message); process.exitCode = 1; });
server.listen(port, host, () => console.log('Nightdrive medya yardımcısı hazır. Oyunda Ayarlar → Cihaz müziğini bağla.'));
