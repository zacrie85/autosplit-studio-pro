# Downloads FFmpeg + FFprobe (Windows x64) into src-tauri/sidecars/
# and copies them next to the built executables.
#
# Usage:  powershell -ExecutionPolicy Bypass -File scripts\setup-sidecars.ps1
#
# The app resolves ffmpeg at runtime from (in order):
#   AUTOSPLIT_FFMPEG_DIR env var -> <exe>\sidecars -> <exe> -> <cwd>\sidecars
#   -> <cwd> -> PATH -> C:\ffmpeg\bin etc.

$ErrorActionPreference = "Stop"

# Repo root: prefer `git rev-parse` (works in CI & locally), fallback to
# scripts/.. — never assume a 2-level parent (GitHub runners nest the repo
# inside <workspace>/<repo>, which broke the old Split-Path logic).
$Root = git rev-parse --show-toplevel 2>$null
if (-not $Root -or -not (Test-Path $Root)) {
  $Root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
}
$Sidecars = Join-Path $Root "src-tauri\sidecars"
New-Item -ItemType Directory -Force -Path $Sidecars | Out-Null

$Url = "https://github.com/BtbN/FFmpeg-Builds/releases/latest/download/ffmpeg-master-latest-win64-gpl.zip"
$Zip = Join-Path $env:TEMP "ffmpeg-win64.zip"
$Extract = Join-Path $env:TEMP "ffmpeg-win64-extract"

Write-Host ">> Repo root : $Root"
Write-Host ">> Sidecars  : $Sidecars"
Write-Host ">> Downloading FFmpeg (BtbN win64 gpl) ..."
Invoke-WebRequest -Uri $Url -OutFile $Zip -UseBasicParsing

if (Test-Path $Extract) { Remove-Item $Extract -Recurse -Force }
Write-Host ">> Extracting ..."
Expand-Archive -Path $Zip -DestinationPath $Extract -Force

$bin = Get-ChildItem $Extract -Recurse -Filter "ffmpeg.exe" | Select-Object -First 1
if (-not $bin) { throw "ffmpeg.exe not found inside the archive" }
$binDir = $bin.DirectoryName

Copy-Item (Join-Path $binDir "ffmpeg.exe")  (Join-Path $Sidecars "ffmpeg.exe")  -Force
Copy-Item (Join-Path $binDir "ffprobe.exe") (Join-Path $Sidecars "ffprobe.exe") -Force

# --- HARD ASSERTION: FFmpeg must be large (a wrong path yields a tiny file) ---
foreach ($f in @("ffmpeg.exe", "ffprobe.exe")) {
  $p = Join-Path $Sidecars $f
  if (-not (Test-Path $p)) { throw "MISSING: $p" }
  $mb = (Get-Item $p).Length / 1MB
  Write-Host ("    {0}  {1:N1} MB" -f $f, $mb)
  if ($mb -lt 10) { throw "SUSPICIOUS: $p only $mb MB (expected ~170 MB). Wrong sidecars dir?" }
}

# also drop copies next to the dev/debug binary so `tauri dev` finds them
foreach ($dbg in @(
  (Join-Path $Root "src-tauri\target\debug"),
  (Join-Path $Root "src-tauri\target\release")
)) {
  if (Test-Path $dbg) {
    Copy-Item (Join-Path $binDir "ffmpeg.exe")  (Join-Path $dbg "ffmpeg.exe")  -Force
    Copy-Item (Join-Path $binDir "ffprobe.exe") (Join-Path $dbg "ffprobe.exe") -Force
  }
}

Remove-Item $Zip -Force
Write-Host ""
Write-Host "OK — sidecars siap di $Sidecars :"
Get-ChildItem $Sidecars
