# Push update AutoSplit Studio Pro ke GitHub (Windows PowerShell).
# Token dibaca dari $env:GH_TOKEN atau diminta langsung — TIDAK pernah disimpan ke file.
# Pemakaian: .\scripts\push-to-github.ps1 -Message "pesan commit"
param([string]$Message = "")

$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

$RemoteUrl = "https://github.com/zacrie85/autosplit-studio-pro.git"

$Token = $env:GH_TOKEN
if (-not $Token) {
  $Secure = Read-Host -Prompt "Token GitHub (ghp_...)" -AsSecureString
  $Token = [System.Runtime.InteropServices.Marshal]::PtrToStringBSTR(
    [System.Runtime.InteropServices.Marshal]::SecureStringToBSTR($Secure))
}
if (-not $Token) { Write-Error "Token kosong."; exit 1 }

# Pastikan remote origin bersih (tanpa token) di .git/config
git remote get-url origin 2>$null | Out-Null
if ($LASTEXITCODE -eq 0) { git remote set-url origin $RemoteUrl }
else { git remote add origin $RemoteUrl }

git add -A
$Staged = git diff --cached --quiet; if ($LASTEXITCODE -ne 0) {
  git commit -m $(if ($Message) { $Message } else { "update AutoSplit Studio Pro" })
} else {
  Write-Host "Tidak ada perubahan baru untuk di-commit."
}

# Push lewat URL sekali-pakai: token TIDAK masuk .git/config.
git -c credential.helper= push "https://zacrie85:$Token@github.com/zacrie85/autosplit-studio-pro.git" HEAD:main

Write-Host "OK — ter-push ke $RemoteUrl (branch main)."
