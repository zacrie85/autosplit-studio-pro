# Folder sidecar FFmpeg

Folder ini berisi `ffmpeg.exe` dan `ffprobe.exe` yang dibundel ke dalam
installer Windows AutoSplit Studio Pro (`bundle.resources` di
`tauri.conf.json`).

- File `*.exe` di folder ini **tidak di-commit** ke git (lihat `.gitignore`).
- Sebelum build, jalankan sekali:
  `powershell -ExecutionPolicy Bypass -File scripts\setup-sidecars.ps1`
- GitHub Actions (`build.yml`) menjalankan script yang sama secara otomatis,
  jadi EXE hasil CI selalu membawa FFmpeg di dalamnya.
- Aplikasi mencari FFmpeg pada urutan:
  env `AUTOSPLIT_FFMPEG_DIR` → `<exe>\sidecars` → `<exe>` → `<cwd>\sidecars`
  → `<cwd>` → `PATH` → `C:\ffmpeg\bin`, dst.
