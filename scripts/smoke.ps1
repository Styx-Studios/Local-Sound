# smoke-sound.ps1 - drives the real localsound.exe through its control channel: open the demo
# session, play, save the project, reopen it, take a screenshot, quit. ASCII-only.
#   powershell -File smoke-sound.ps1 -Exe <localsound.exe> -Out <dir>
param(
  [Parameter(Mandatory = $true)][string] $Exe,
  [Parameter(Mandatory = $true)][string] $Out,
  [int] $Port = 7897
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
# Keep everything the app writes inside the output folder: without a config directory of its own
# the app creates and uses the user's real one (settings, logs, autosave).
$env:LOCALSOUND_CONFIG_DIR = Join-Path $Out 'config'
$env:LOCALSOUND_NO_PREFS = '1'
Remove-Item Env:LOCALSOUND_CONTROL_PORT -ErrorAction SilentlyContinue
# A token of this run's own, for the app and this script only: chosen here, so the app writes no token
# file in the user's folder. Never printed.
$token = [guid]::NewGuid().ToString('N') + [guid]::NewGuid().ToString('N')
$env:LOCALSOUND_CONTROL_TOKEN = $token
$p = Start-Process -FilePath $Exe -ArgumentList @('--demo', '--no-audio', '--control', "$Port") -PassThru -RedirectStandardError (Join-Path $Out 'stderr.log') -RedirectStandardOutput (Join-Path $Out 'stdout.log')
Remove-Item Env:LOCALSOUND_CONTROL_TOKEN
$script:n = 0
function Call([string] $method, [hashtable] $params) {
  $script:n++
  $req = @{ id = $script:n; method = $method; params = $params } | ConvertTo-Json -Compress -Depth 8
  $bytes = [Text.Encoding]::UTF8.GetBytes($req + "`n")
  $script:stream.Write($bytes, 0, $bytes.Length)
  $script:stream.Flush()
  $buf = New-Object byte[] 1048576
  $sb = New-Object Text.StringBuilder
  do {
    $k = $script:stream.Read($buf, 0, $buf.Length)
    if ($k -le 0) { throw "connection closed while waiting for $method" }
    [void]$sb.Append([Text.Encoding]::UTF8.GetString($buf, 0, $k))
  } while (-not $sb.ToString().EndsWith("`n"))
  $line = $sb.ToString().Trim()
  if ($line.Length -gt 300) { $line = $line.Substring(0, 300) + '...' }
  Write-Output ("{0,-16} -> {1}" -f $method, $line)
  return $sb.ToString()
}
try {
  $deadline = (Get-Date).AddSeconds(60)
  while ($true) {
    try { $c = New-Object Net.Sockets.TcpClient('127.0.0.1', $Port); break } catch { if ((Get-Date) -gt $deadline) { throw "the app did not open port $Port" }; Start-Sleep -Milliseconds 400 }
  }
  $script:stream = $c.GetStream()
  # First line of the connection, within 10 s: nothing else is answered before it.
  Call 'auth' @{ token = $token }
  Write-Output ("app pid {0}, port {1}" -f $p.Id, $Port)
  Start-Sleep -Seconds 3
  Call 'ui.inspect' @{}
  Call 'engine.execute' @{ id = 'transport.play'; params = @{} }
  Start-Sleep -Seconds 2
  Call 'engine.execute' @{ id = 'transport.stop'; params = @{} }
  $sess = Join-Path $Out 'Smoke Song.localsound'
  Call 'engine.execute' @{ id = 'session.save_as'; params = @{ path = $sess } }
  Write-Output ("saved file exists: {0}  size: {1}" -f (Test-Path -LiteralPath $sess), $(if (Test-Path -LiteralPath $sess) { (Get-Item -LiteralPath $sess).Length } else { 0 }))
  Call 'engine.execute' @{ id = 'session.new'; params = @{ name = 'Empty' } }
  Call 'engine.execute' @{ id = 'session.open'; params = @{ path = $sess } }
  Call 'engine.execute' @{ id = 'transport.play'; params = @{} }
  Start-Sleep -Seconds 2
  Call 'engine.execute' @{ id = 'transport.stop'; params = @{} }
  $png = Join-Path $Out 'edit-window.png'
  Call 'ui.screenshot' @{ path = $png }
  Start-Sleep -Seconds 2
  Write-Output ("screenshot exists: {0}  size: {1}" -f (Test-Path -LiteralPath $png), $(if (Test-Path -LiteralPath $png) { (Get-Item -LiteralPath $png).Length } else { 0 }))
  Call 'engine.execute' @{ id = 'app.quit'; params = @{} }
} catch {
  Write-Output ("ERROR: " + $_.Exception.Message)
} finally {
  if ($p -and -not $p.HasExited) { Start-Sleep -Seconds 3 }
  if ($p -and -not $p.HasExited) { Write-Output 'app still running: killing'; Stop-Process -Id $p.Id -Force }
  if ($p) { Write-Output ("app exit code: {0}" -f $p.ExitCode) }
}
Write-Output '--- stderr (last 15 lines):'
if (Test-Path (Join-Path $Out 'stderr.log')) { Get-Content (Join-Path $Out 'stderr.log') -Tail 15 }
