@echo off
setlocal
title AutoSplit Studio Pro - Builder Lokal
cd /d "%~dp0"

echo ============================================================
echo   AutoSplit Studio Pro - BANGUN INSTALLER .EXE DI PC LOKAL
echo ============================================================
echo.
echo Jalur ini butuh: Node.js 18+  DAN  Rust (rustup) ter-install.
echo TIDAK punya keduanya? Gunakan jalur GitHub Actions (lihat
echo PANDUAN-EXE.md) - EXE dibangun otomatis tanpa install apapun.
echo.

where node >nul 2>nul
if errorlevel 1 goto no_node
where rustc >nul 2>nul
if errorlevel 1 goto no_rust

echo [1/4] Install dependensi frontend (npm)...
call npm install
if errorlevel 1 goto fail

echo.
echo [2/4] Unduh FFmpeg + FFprobe (sidecar, sekali saja ~80MB)...
powershell -NoProfile -ExecutionPolicy Bypass -File "scripts\setup-sidecars.ps1"
if errorlevel 1 goto fail

echo.
echo [3/4] Compile aplikasi (Rust + React). Pertama kali butuh 5-15 menit...
call npm run tauri build
if errorlevel 1 goto fail

echo.
echo [4/4] SELESAI!
echo Installer klik-2x ada di:
echo   src-tauri\target\release\bundle\nsis\AutoSplit Studio Pro_1.0.0_x64-setup.exe
echo.
start "" explorer "src-tauri\target\release\bundle\nsis"
pause
exit /b 0

:no_node
echo [GAGAL] Node.js tidak ditemukan.
echo   1. Buka https://nodejs.org  ^> download LTS  ^> install
echo   2. Buka ulang file ini.
pause
exit /b 1

:no_rust
echo [GAGAL] Rust tidak ditemukan.
echo   1. Buka https://rustup.rs  ^> install rustup-init.exe  ^> run
echo   2. Buka ulang file ini.
echo.
echo   Alternatif TANPA install Rust: pakai jalur GitHub Actions
echo   (PANDUAN-EXE.md) - gratis, EXE di-build server GitHub.
pause
exit /b 1

:fail
echo.
echo [GAGAL] Lihat pesan error di atas. Kirim pesan error itu kalau
echo butuh bantuan.
pause
exit /b 1
