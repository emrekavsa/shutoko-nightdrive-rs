param([string]$PreviousTrackKey = '', [ValidateSet('', 'previous', 'toggle', 'next')][string]$Action = '')

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$managerType = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType=WindowsRuntime]
$mediaType = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties, Windows.Media.Control, ContentType=WindowsRuntime]
$streamType = [Windows.Storage.Streams.IRandomAccessStreamWithContentType, Windows.Storage.Streams, ContentType=WindowsRuntime]
$asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 -and
    $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
} | Select-Object -First 1

function Await-Operation($operation, [Type]$type) {
    $task = $asTask.MakeGenericMethod($type).Invoke($null, @($operation))
    if (!$task.Wait(3000)) { throw 'Windows media operation timed out.' }
    return $task.Result
}

$manager = Await-Operation ($managerType::RequestAsync()) $managerType
# Yalnız Spotify oturumu (2026-12-10, Emre): YouTube/tarayıcı vb. diğer medya oturumları yok sayılır.
$sessions = @($manager.GetSessions() | Where-Object { $_.SourceAppUserModelId -match 'Spotify' })
$session = $sessions | Where-Object {
    $_.GetPlaybackInfo().PlaybackStatus.ToString() -eq 'Playing'
} | Select-Object -First 1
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
