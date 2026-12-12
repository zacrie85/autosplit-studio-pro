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

# Resilient download (CI runners drop big TLS connections): curl with
# retries + a mirror, verify the archive is really the ~170 MB build.
Write-Host ">> Repo root : $Root"
Write-Host ">> Sidecars  : $Sidecars"
$Urls = @(
  # STABLE release branch ONLY. The "master" builds carry in-development
  # regressions that broke the app badly (ffmpeg master wrote the x264
  # 2-pass stats to <prefix>-0.log while pass 2 reads <prefix>-1.log, so
  # EVERY two-pass render failed with exit code 5 — the "semua render
  # gagal" report). Release builds do not have this bug.
  "https://github.com/BtbN/FFmpeg-Builds/releases/latest/download/ffmpeg-release-latest-win64-gpl.zip",
  "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip"
)
$Zip = Join-Path $env:TEMP "ffmpeg-win64.zip"
$Extract = Join-Path $env:TEMP "ffmpeg-win64-extract"
$ok = $false
foreach ($u in $Urls) {
  for ($i = 1; $i -le 3; $i++) {
    Write-Host ">> Attempt $i/3 : $u"
    if (Test-Path $Zip) { Remove-Item $Zip -Force }
    & curl.exe -sSL --retry 2 --retry-delay 5 --connect-timeout 30 --max-time 480 -o $Zip $u
    if ((Test-Path $Zip) -and ((Get-Item $Zip).Length -gt 50MB)) { $ok = $true; break }
    Write-Host "    download gagal/terlalu kecil — tunggu 10s lalu coba lagi..."
    Start-Sleep -Seconds 10
  }
  if ($ok) { break }
}
if (-not $ok) { throw "Semua percobaan download FFmpeg gagal (2 mirror x 3 attempts)" }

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
