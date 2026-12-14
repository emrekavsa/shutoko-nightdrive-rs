import { createServer } from 'node:http';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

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

const WINDOWS_PS1 = String.raw`param([string]$PreviousTrackKey = '', [ValidateSet('', 'previous', 'toggle', 'next')][string]$Action = '')
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$managerType = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType=WindowsRuntime]
$mediaType = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties, Windows.Media.Control, ContentType=WindowsRuntime]
$streamType = [Windows.Storage.Streams.IRandomAccessStreamWithContentType, Windows.Storage.Streams, ContentType=WindowsRuntime]
$asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 -and
    $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation' + [char]96 + '1'
} | Select-Object -First 1
function Await-Operation($operation, [Type]$type) {
    $task = $asTask.MakeGenericMethod($type).Invoke($null, @($operation))
    if (!$task.Wait(3000)) { throw 'Windows media operation timed out.' }
    return $task.Result
}
$manager = Await-Operation ($managerType::RequestAsync()) $managerType
$sessions = @($manager.GetSessions() | Where-Object { $_.SourceAppUserModelId -match 'Spotify' })
$session = $sessions | Where-Object { $_.GetPlaybackInfo().PlaybackStatus.ToString() -eq 'Playing' } | Select-Object -First 1
if (!$session) { $session = $sessions | Select-Object -First 1 }
if (!$session) { 'null'; exit }
$playback = $session.GetPlaybackInfo()
if ($playback.PlaybackStatus.ToString() -notin @('Playing', 'Paused')) { 'null'; exit }
$media = Await-Operation ($session.TryGetMediaPropertiesAsync()) $mediaType
if (!$media -or !$media.Title) { 'null'; exit }
$timeline = $session.GetTimelineProperties()
$sampledAt = [DateTimeOffset]::UtcNow
$rate = 1
if ($null -ne $playback.PlaybackRate) { $rate = [double]$playback.PlaybackRate }
$playing = $playback.PlaybackStatus.ToString() -eq 'Playing'
$position = ($timeline.Position - $timeline.StartTime).TotalSeconds
$duration = ($timeline.EndTime - $timeline.StartTime).TotalSeconds
if ($playing -and $duration -gt 0 -and $timeline.LastUpdatedTime.Year -gt 2000) {
    $position += [Math]::Max(0, ($sampledAt - $timeline.LastUpdatedTime).TotalSeconds) * $rate
}
$trackKey = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes(
    ($session.SourceAppUserModelId, $media.Title, $media.Artist, $media.AlbumTitle, $media.TrackNumber -join [char]31)
))
if ($Action) {
    if ($trackKey -ne $PreviousTrackKey) { 'false'; exit }
    $operation = switch ($Action) {
        'previous' { $session.TrySkipPreviousAsync() }
        'toggle' { $session.TryTogglePlayPauseAsync() }
        'next' { $session.TrySkipNextAsync() }
    }
    (Await-Operation $operation ([bool])).ToString().ToLowerInvariant()
    exit
}
$result = @{
    title = $media.Title; artist = $media.Artist; key = $trackKey
    playing = $playing; rate = $rate; sampledAt = $sampledAt.ToUnixTimeMilliseconds()
    duration = $null; position = $null
}
if ($duration -gt 0) {
    $result.duration = $duration
    $result.position = [Math]::Max(0, [Math]::Min($position, $duration))
}
if ($trackKey -eq $PreviousTrackKey) { $result | ConvertTo-Json -Compress; exit }
$cover = $null
if ($media.Thumbnail) {
    try {
        $image = Await-Operation ($media.Thumbnail.OpenReadAsync()) $streamType
        try {
            if ($image.Size -le 524288 -and $image.ContentType -in @('image/jpeg','image/png','image/webp')) {
                $inputStream = $image.GetInputStreamAt(0)
                $stream = [System.IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($inputStream)
                $memory = New-Object System.IO.MemoryStream
                try {
                    $stream.CopyTo($memory)
                    $cover = 'data:' + $image.ContentType + ';base64,' + [Convert]::ToBase64String($memory.ToArray())
                } finally { $memory.Dispose(); $stream.Dispose() }
            }
        } finally { $image.Dispose() }
    } catch { $cover = $null }
}
$result.cover = $cover
$result | ConvertTo-Json -Compress
`;

let winScriptPath;
function ensureWindowsScript() {
  if (!winScriptPath) {
    winScriptPath = join(tmpdir(), 'assettokavsa-windows-media.ps1');
    writeFileSync(winScriptPath, WINDOWS_PS1, 'utf8');
  }
  return winScriptPath;
}

async function currentTrack() {
  const options = { timeout: 7000, maxBuffer: 1024 * 1024, windowsHide: true };
  if (process.platform === 'darwin') {
    return currentMeta();
  }
  if (process.platform === 'linux') {
    return currentLinuxMeta();
  }
  const args = ['-ExecutionPolicy', 'Bypass', '-NoLogo', '-NoProfile', '-NonInteractive', '-File', ensureWindowsScript()];
  if (previous?.track?.key) args.push('-PreviousTrackKey', previous.track.key);
  const { stdout } = await run('powershell.exe', args, options);
  const track = JSON.parse(stdout.trim() || 'null');
  if (track && !Object.hasOwn(track, 'cover')) track.cover = previous?.track?.cover ?? null;
  return track;
}

async function currentLinuxMeta() {
  const options = { timeout: 5000, maxBuffer: 1024 * 1024 };
  const fmt = '{{title}}\x1f{{artist}}\x1f{{mpris:artUrl}}\x1f{{mpris:length}}\x1f{{position}}\x1f{{status}}';
  try {
    const { stdout } = await run('playerctl', ['--player=spotify', 'metadata', '--format', fmt], options);
    const [title, artist, artwork, lengthUs, posUs, status] = stdout.trim().split('\x1f');
    if (!title || status === 'Stopped') return null;
    return {
      title,
      artist: artist || '',
      artwork: artwork || '',
      duration: Number(lengthUs) > 0 ? Number(lengthUs) / 1e6 : null,
      position: Number.isFinite(Number(posUs)) ? Number(posUs) / 1e6 : null,
      playing: status === 'Playing',
      rate: 1,
      sampledAt: Date.now(),
    };
  } catch (err) {
    if (err?.code !== 'ENOENT') return null;
  }
  // Fallback: standard Linux D-Bus MPRIS (preinstalled on Ubuntu/Fedora/Arch/Mint, no playerctl needed).
  let out;
  try {
    ({ stdout: out } = await run('dbus-send', [
      '--print-reply', '--dest=org.mpris.MediaPlayer2.spotify',
      '/org/mpris/MediaPlayer2', 'org.freedesktop.DBus.Properties.GetAll',
      'string:org.mpris.MediaPlayer2.Player',
    ], options));
  } catch {
    return null;
  }
  const strField = (key) => out.match(new RegExp(`string "${key}"[\\s\\S]*?string "([^"]*)"`))?.[1] ?? '';
  const status = out.match(/string "PlaybackStatus"[\s\S]*?string "([^"]*)"/)?.[1] ?? '';
  const title = strField('xesam:title');
  if (!title || status === 'Stopped') return null;
  const lengthUs = Number(out.match(/string "mpris:length"[\s\S]*?(?:int64|uint64)\s+(\d+)/)?.[1] ?? 0);
  const posUs = Number(out.match(/string "Position"[\s\S]*?int64\s+(-?\d+)/)?.[1] ?? NaN);
  return {
    title,
    artist: strField('xesam:artist'),
    artwork: strField('mpris:artUrl'),
    duration: lengthUs > 0 ? lengthUs / 1e6 : null,
    position: Number.isFinite(posUs) && posUs >= 0 ? posUs / 1e6 : null,
    playing: status === 'Playing',
    rate: 1,
    sampledAt: Date.now(),
  };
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
const linuxCommands = new Map([['previous', 'previous'], ['toggle', 'play-pause'], ['next', 'next']]);
const dbusMethods = new Map([['previous', 'Previous'], ['toggle', 'PlayPause'], ['next', 'Next']]);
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
  if (process.platform === 'linux') {
    try {
      await run('playerctl', ['--player=spotify', linuxCommands.get(action)], options);
      return true;
    } catch (err) {
      if (err?.code !== 'ENOENT') return false;
      await run('dbus-send', [
        '--print-reply', '--dest=org.mpris.MediaPlayer2.spotify',
        '/org/mpris/MediaPlayer2', 'org.mpris.MediaPlayer2.Player.' + dbusMethods.get(action),
      ], options);
      return true;
    }
  }
  const { stdout } = await run('powershell.exe', [
    '-ExecutionPolicy', 'Bypass', '-NoLogo', '-NoProfile', '-NonInteractive', '-File', ensureWindowsScript(),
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
    if ((process.platform === 'darwin' || process.platform === 'linux') && meta) {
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
      : process.platform === 'linux'
        ? 'Linux için playerctl paketini kur (ör. sudo apt install playerctl).'
        : 'Windows medya oturumu okunamadı.' };
  }
  publish(next);
  if ((process.platform === 'darwin' || process.platform === 'linux') && next.track && next.track.cover === undefined && latestArtwork && latestArtwork !== coveredArtwork) {
    coverSoon({ ...next.track, artwork: latestArtwork }).catch(() => {});
  }
  if (clients.size) pollTimer = setTimeout(poll, 1000);
  else { pollTimer = undefined; previous = undefined; coveredArtwork = undefined; latestArtwork = undefined; latestTitle = undefined; coverToken++; }
}

if (!['darwin', 'win32', 'linux'].includes(process.platform)) {
  console.error('Bu yardımcı macOS, Windows ve Linux için hazırlanmıştır.');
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
  if (request.headers['access-control-request-private-network'] === 'true') {
    response.setHeader('Access-Control-Allow-Private-Network', 'true');
  }
  if (request.method === 'OPTIONS') {
    response.setHeader('Access-Control-Allow-Methods', 'GET, POST, OPTIONS');
    response.writeHead(204).end();
    return;
  }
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
server.on('error', error => {
  if (error?.code === 'EADDRINUSE') {
    console.log('Spotify yardımcısı zaten çalışıyor. Oyunda Ayarlar → Spotify → Spotify’ı bağla diyebilirsin.');
    return;
  }
  console.error(error.message);
  process.exitCode = 1;
});
server.listen(port, host, () => console.log('assettokavsa Spotify yardımcısı hazır. Bu pencereyi açık bırakıp oyunda Ayarlar → Spotify → Spotify’ı bağla düğmesine bas.'));
