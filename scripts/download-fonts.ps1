# Downloads the bundled cinematic / entertainment fonts via the Google Fonts CSS API.
# No API key needed: requesting css2 without a browser UA returns TTF urls.
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)   # project root (scripts/ -> project)
if (-not (Test-Path $Root)) { $Root = (Get-Location).Path }

$Targets = @(
  @{ Url = "https://fonts.googleapis.com/css2?family=Cinzel:wght@700";        Out = "Cinzel-Bold.ttf" },
  @{ Url = "https://fonts.googleapis.com/css2?family=Montserrat:wght@700";    Out = "Montserrat-Bold.ttf" },
  @{ Url = "https://fonts.googleapis.com/css2?family=Bebas+Neue";             Out = "BebasNeue-Regular.ttf" },
  @{ Url = "https://fonts.googleapis.com/css2?family=Poppins:wght@800";       Out = "Poppins-ExtraBold.ttf" },
  @{ Url = "https://fonts.googleapis.com/css2?family=Luckiest+Guy";           Out = "LuckiestGuy-Regular.ttf" },
  @{ Url = "https://fonts.googleapis.com/css2?family=Oswald:wght@600";        Out = "Oswald-SemiBold.ttf" }
)

$Dirs = @(
  (Join-Path $Root "src-tauri\assets\fonts"),
  (Join-Path $Root "public\fonts")
)
foreach ($d in $Dirs) { New-Item -ItemType Directory -Force -Path $d | Out-Null }

foreach ($t in $Targets) {
  Write-Host ">> Fetching $($t.Out) ..."
  $css = Invoke-WebRequest -Uri $t.Url -UseBasicParsing
  # grab the first ttf url inside the css
  $match = [regex]::Match($css.Content, "url\((https://fonts\.gstatic\.com/[^)]+\.ttf)\)")
  if (-not $match.Success) { throw "No TTF url found for $($t.Out)" }
  $tmp = Join-Path $env:TEMP $t.Out
  Invoke-WebRequest -Uri $match.Groups[1].Value -OutFile $tmp -UseBasicParsing
  foreach ($d in $Dirs) { Copy-Item $tmp (Join-Path $d $t.Out) -Force }
  Write-Host "   ok -> $($t.Out)"
}
Write-Host "All fonts installed into src-tauri/assets/fonts and public/fonts"
