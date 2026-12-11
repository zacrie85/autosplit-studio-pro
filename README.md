# AutoSplit Studio Pro

Aplikasi desktop **edit video otomatis untuk produksi massal** — split hingga **100 video** secara paralel, buat **cover/poster intro 2–3 detik** untuk setiap part, efek transisi, frame judul sinematik, dan render dengan **pembatasan ukuran file yang presisi**.

> Stack: **Tauri v2 (Rust backend) + React 18 + TypeScript + Tailwind CSS + FFmpeg/FFprobe sidecar**
> Target: Windows 10/11 (installer NSIS — file klik-2x)

![UI](https://img.shields.io/badge/UI-Dark%20Mode%20%7C%20indigo%2Femerald-6366f1) ![engine](https://img.shields.io/badge/engine-Tokio%20Semaphore%20parallel-10b981)

## 📦 Mau file yang bisa di-klik 2x langsung jalan?

Baca **[PANDUAN-EXE.md](PANDUAN-EXE.md)**. Ringkasannya:

- **Jalur A (paling mudah, gratis):** push repo ini ke GitHub-mu → workflow
  **Build Windows EXE** otomatis men-compile installer → unduh dari tab
  **Releases** (tag `v1.0.0`) atau **Actions → Artifacts** → klik 2x → jalan.
  FFmpeg **sudah dibundel di dalam installer**.
- **Jalur B (PC lokal):** install Node.js + Rust lalu klik 2x
  **`install-and-run.bat`** — installer dihasilkan di
  `src-tauri\target\release\bundle\nsis\`.

---

## ✨ Fitur (sesuai spesifikasi)

| Area | Detail |
| --- | --- |
| **Bulk Playlist 100 video** | Virtualized list (ringan), drag-and-drop reorder, probe otomatis via ffprobe |
| **Eksekusi FIFO ketat** | Antrean diproses urutan ke-1 → ke-100; maksimal **2 video** render bersamaan (`Semaphore` video) |
| **Parallel multi-worker** | Part dirender paralel oleh **maks 8 worker global** (`Semaphore` part) — anti overload RAM/CPU |
| **Auto-Cover/Poster Intro** | Frame otomatis per segmen (atau timestamp tetap) + judul + label PART, durasi **2s / 2.5s / 3s**, efek **Ken Burns** (`zoompan`) |
| **Audio hening dummy** | Poster selalu menyuntik `anullsrc=channel_layout=stereo:sample_rate=44100` sehingga merge & transisi mulus tanpa error stream |
| **Frame judul 5 gaya** | Modern Glass Box · Neon Border · Cinematic Ribbon · Solid Pill Badge · Clean Shadow (live preview di canvas) |
| **Font bawaan** | Sinematik: Cinzel Bold, Montserrat Bold, Bebas Neue · Hiburan: Poppins ExtraBold, Luckiest Guy, Oswald SemiBold |
| **Anti-bug Windows** | `sanitize.rs`: teks judul & path font di-escape (`\` → `/`, `:` → `\:`) agar `drawtext` tidak pernah error |
| **Transisi** | `xfade` (Fade, Dissolve, Wipe Left, Zoom In, Slide Up) + `acrossfade`; kedua stream dinormalisasi `fps` · `yuv420p` · `setsar=1` · `settb=AVTB` → bebas *timebase mismatch* |
| **Smart Aspect Ratio** | 16:9 Original atau **9:16 Vertical Auto-Blur** (latar blur dari video itu sendiri, ruang ideal untuk frame judul) |
| **Output Guard** | Folder output **wajib dipilih** — tombol Start terkunci (UI) + validasi ulang izin tulis di backend sebelum antrean berjalan |
| **4 Preset Export** | 720p Max 50 MB · 270p Normal · 1080p Max 70 MB · 1080p Normal (lihat rumus di bawah) |
| **2-Pass presisi** | Preset Max = `libx264` 2-pass (`-pass 1/-pass 2`) atau NVENC `-rc vbr -2pass 1`; `-passlogfile` unik per worker di folder temp, dihapus otomatis |
| **HW accel** | Preset Normal: `h264_nvenc → h264_amf → h264_qsv → h264_videotoolbox` dengan fallback `libx264` |
| **Penamaan terkunci** | `[001]_[Judul_Video]_Part_01.mp4` — indeks dari posisi playlist, tak terpengaruh urutan selesai worker |
| **Graceful Cancel** | Semua child FFmpeg di-kill, MP4 setengah jadi + frame PNG + passlog dihapus bersih |
| **UI modern** | Dark mode ala CapCut/DaVinci, aksen indigo/emerald, `rounded-xl`, ikon `lucide-react`, **semua menu/section punya tombol panah (chevron) untuksembunyikan** |

### Rumus bitrate (preset Max)

```
Total Bitrate (kbps) = MaxMB × 8192 × 0.92 / T_total
T_total = durasi cover (2–3 s) + durasi part − overlap transisi
```
Terverifikasi unit-test: 50 MB / 60 s → **6280.53 kbps**; 70 MB / 60 s → **8792.75 kbps**.

---

## 🚀 Menjalankan di Windows

### 0) Prasyarat
1. **Rust** (stable) — <https://rustup.rs>
2. **Node.js ≥ 18** — <https://nodejs.org>
3. **Microsoft C++ Build Tools** (link.exe) — <https://visualstudio.microsoft.com/visual-cpp-build-tools/>
4. **WebView2** (sudah bawaan Windows 11; Windows 10 umumnya terinstal otomatis)

### 1) Install dependency frontend
```powershell
cd autosplit-studio-pro
npm install
```

### 2) (Disarankan) Unduh FFmpeg sidecar
```powershell
powershell -ExecutionPolicy Bypass -File scripts\setup-sidecars.ps1
```
Script mengunduh build win64 (BtbN) ke `src-tauri\sidecars\`.

> Alternatif: install FFmpeg global ke PATH, atau taruh `ffmpeg.exe`/`ffprobe.exe` di `C:\ffmpeg\bin`. Urutan pencarian: `AUTOSPLIT_FFMPEG_DIR` → folder `sidecars` di sebelah exe → exe dir → cwd → PATH → `C:\ffmpeg\bin`. Statusnya selalu tampil di TopBar.

### 3) Mode development
```powershell
npm run tauri dev
```

### 4) Build installer (NSIS)
```powershell
npm run tauri build
```
Hasil: `src-tauri\target\release\bundle\nsis\*.exe`.

> 💡 Semua langkah 1–4 di atas dibungkus dalam satu file klik-2x:
> **`install-and-run.bat`**. Dan bila source ini ada di GitHub, workflow
> `.github/workflows/build.yml` menjalankan langkah yang sama secara otomatis
> di server GitHub (gratis) — lihat `PANDUAN-EXE.md`.
> `bundle.resources` menyertakan `sidecars/*`, jadi **FFmpeg ikut ter-install**
> bersama aplikasi.

### Font bawaan
6 font sudah ter-bundle di `src-tauri/assets/fonts/` (dan `public/fonts/` untuk preview browser).
Jika ingin mengunduh ulang: `powershell -File scripts\download-fonts.ps1` (Google Fonts API).

---

## 🖥️ Zona UI

```
┌──────────────────────────── TopBar (status FFmpeg · progres global · Cancel) ─────────────────────┐
│ Left Dock        │  Center Canvas (Live Preview poster + safe-zone TikTok/Reels/Shorts) │ Right   │
│ Bulk Playlist    │──────────────────────────────────────────────────────────────────────│ Inspector│
│ 100 video        │  Bottom Timeline (layout part + blok cover + status per part)        │ 4 tab    │
└──────────────────┴──────────────────────────────────────────────────────────────────────┴─────────┘
```
Right Inspector: **Text & Font · Frame & Poster Cover · Transisi · Export & Output Guard**.
Setiap section dapat di-collapse dengan tombol panah (chevron) — pola *"tombol panah hiden"*.

**Preview browser (tanpa Rust):** `npm run dev` → buka `http://localhost:1420` — UI jalan penuh dengan data mock (termasuk simulasi antrean) sehingga desain bisa dievaluasi tanpa build Rust.

---

## 🏗️ Arsitektur

```
autosplit-studio-pro/
├─ src/                      # Frontend React (TS + Tailwind)
│  ├─ App.tsx                # 4 zona
│  ├─ store.ts               # Zustand + handler event queue
│  ├─ ipc.ts                 # Jembatan Tauri ↔ mock browser
│  ├─ types.ts               # Mirror kontrak Rust + rumus bitrate
│  └─ components/            # TopBar, LeftDock, CenterCanvas, RightInspector, BottomTimeline, ui.tsx
├─ src-tauri/
│  ├─ src/
│  │  ├─ main.rs / lib.rs    # Entry + registrasi 6 command
│  │  ├─ types.rs            # Kontrak serde (camelCase) shared
│  │  ├─ sanitize.rs         # Escape drawtext & path font (anti-bug Windows)
│  │  ├─ presets.rs          # 4 preset + rumus bitrate
│  │  ├─ poster_generator.rs # Komposisi poster (zoompan + 5 gaya) + pemecahan part
│  │  ├─ ffmpeg_builder.rs   # Perakit argumen FFmpeg (graph, xfade, 2-pass, HW)
│  │  ├─ queue_manager.rs    # Engine Tokio: FIFO, Semaphore 2×8, cancel & cleanup
│  │  └─ sidecar.rs          # Resolusi ffmpeg/ffprobe + parse ffprobe JSON
│  ├─ assets/fonts/          # 6 font bundle (resource Tauri)
│  ├─ sidecars/              # ffmpeg.exe & ffprobe.exe (diisi setup-sidecars.ps1)
│  ├─ icons/                 # icon.ico + PNG (dihasilkan)
│  ├─ capabilities/default.json
│  └─ tauri.conf.json
└─ scripts/                  # download-fonts.ps1/.sh · setup-sidecars.ps1
```

### Alur render satu part
```
frame PNG ← ffmpeg extract
           ┌ 0: part segmen (-ss/-t)   1: frame.png   2: anullsrc (hening)
filter_complex:
  poster  → zoompan + drawtext (gaya frame) → [pv]
  video   → scale/blur 9:16 + normalisasi   → [mv]
  audio   → hening + audio 44.1k → acrossfade
  [pv][mv] xfade → fade in/out → [vout]
encode: 2-pass (preset Max) atau CRF/HW (Normal) → .tmp → rename [001]_Judul_Part_01.mp4
```

### Verifikasi kualitas (sudah dijalankan)
- **29/29 test Rust lulus** — unit test (`sanitize`, `presets`, `poster_generator`, `ffmpeg_builder`, `sidecar`) **plus 6 E2E** yang benar-benar mengeksekusi FFmpeg: semua 4 preset (termasuk 2-pass & cek batas ukuran), kelima gaya frame, canvas vertikal 720×1280, video tanpa audio mendapat trek hening, durasi output sesuai rencana.
- **tsc strict + vite build sukses**; UI diverifikasi visual (playlist, preview poster, safe-zone 9:16, Output Guard terkunci→terbuka, progres antrean FIFO).

---

## 🔒 Catatan keamanan & batasan
- Aplikasi hanya menjalankan `ffmpeg`/`ffprobe` yang ditemukan di lokasi resmi di atas.
- Cancel menghentikan proses dan **menghapus** hasil setengah jadi — output final selalu utuh.
- Encoders NVENC/AMF/QSV hanya dipakai bila terdeteksi ada; selalu ada fallback CPU.
