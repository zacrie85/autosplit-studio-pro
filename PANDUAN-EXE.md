# 📦 PANDUAN: Cara Mendapat File Klik-2x (Installer .EXE)

Aplikasi ini adalah project **source code**. File yang bisa di-klik 2x dan
langsung jalan adalah **installer `.exe`** — dan installer itu dihasilkan
oleh proses *compile* (build), bukan file yang bisa dikirim begitu saja lewat chat.

Ada **2 jalur** untuk mendapatkan EXE-nya. **Jalur A adalah yang paling mudah**
— tidak perlu install apa pun di PC-mu.

---

## 🟢 Jalur A — Otomatis via GitHub Actions (GRATIS, tanpa install apa pun) ← PALING MUDAH

Setelah source code di-push ke repository GitHub-mu, server GitHub akan
**men-compile EXE-nya secara otomatis** (file `.github/workflows/build.yml`
sudah disiapkan).

### Langkah-langkah:

1. **Buka halaman Actions di repo-mu**
   `https://github.com/<username-mu>/autosplit-studio-pro/actions`

2. **Tunggu workflow "Build Windows EXE" selesai** (±15–25 menit untuk build
   pertama; badge berubah dari kuning 🟡 jadi hijau ✅).
   - Kalau belum berjalan: klik **"Build Windows EXE"** → tombol
     **"Run workflow"** → **"Run workflow"**.

3. **Unduh installer** di salah satu dari 2 tempat ini:
   - **Cara normal (disarankan):** buka tab **Releases**
     (`https://github.com/<username-mu>/autosplit-studio-pro/releases`) →
     di tag **v1.0.0** ada file
     `AutoSplit Studio Pro_1.0.0_x64-setup.exe` → klik untuk unduh.
     *(Releases terisi otomatis saat tag `v1.0.0` di-push.)*
   - **Alternatif:** di halaman workflow yang selesai → bagian **Artifacts**
     → unduh **AutoSplit-Studio-Pro-Windows-Installer** (butuh login GitHub;
     isinya ZIP berisi EXE).

4. **Klik 2x file `AutoSplit Studio Pro_1.0.0_x64-setup.exe`** →
   Next → Install → aplikasi otomatis muncul di **Start Menu & desktop**.
   FFmpeg **sudah dibawa di dalam installer** — tidak perlu install FFmpeg sendiri.

> 💡 **Windows SmartScreen**: saat pertama kali dijalankan mungkin muncul
> "Windows protected your PC" karena aplikasi tidak ditandatangani
> (code signing berbayar). Klik **More info → Run anyway**. Ini normal untuk
> aplikasi open-source.

---

## 🟡 Jalur B — Build di PC-mu sendiri (butuh Node.js + Rust)

Kalau mau men-compile sendiri di PC Windows:

1. Install **Node.js ≥ 18** — https://nodejs.org
2. Install **Rust** — https://rustup.rs
3. Install **Microsoft C++ Build Tools** — https://visualstudio.microsoft.com/visual-cpp-build-tools/
4. **Klik 2x `install-and-run.bat`** (di folder project) — script otomatis:
   install dependensi → unduh FFmpeg sidecar → compile → membuka folder
   berisi installer.
5. Installer muncul di `src-tauri\target\release\bundle\nsis\`.

---

## 🎬 Cara pakai aplikasinya (setelah EXE ter-install)

1. Buka **AutoSplit Studio Pro** dari Start Menu / desktop.
2. **Left Dock** — klik **+ Add Videos** → pilih hingga **100 video** sekaligus
   (urutan bisa diatur drag-and-drop; playlist dieksekusi **FIFO**).
3. **Right Inspector** — atur:
   - **Export & Output Guard** → pilih **Folder Output** (wajib — tombol START
     terkunci sampai folder valid ✔) + pilih **preset** (720p Max 50MB /
     270p / 1080p Max 70MB / 1080p Normal) + mode split (durasi per part
     atau jumlah part).
   - **Text & Font** → judul, 6 font bawaan (Cinzel, Montserrat, Bebas Neue,
     Poppins, Luckiest Guy, Oswald).
   - **Frame & Poster Cover** → 5 gaya frame judul dengan live preview +
     durasi intro 2s/2.5s/3s + Ken Burns.
   - **Transisi** → Fade / Dissolve / Wipe Left / Zoom In / Slide Up.
4. **START Batch Render** — maksimal **2 video paralel × 8 worker**;
   hasil bernama rapi: `[001]_[Judul]_Part_01.mp4`.
5. **Cancel** kapan saja — file setengah jadi dibersihkan otomatis.

---

## ❓ Troubleshooting

| Masalah | Solusi |
| --- | --- |
| SmartScreen menolak EXE | More info → Run anyway |
| Workflow Actions gagal | Buka log step merah; umumnya `npm install`/network — jalankan ulang "Run workflow" |
| "FFmpeg tidak ditemukan" di app | Installer CI sudah membawa FFmpeg; kalau build lokal, jalankan `scripts\setup-sidecars.ps1` |
| Render lambat | Preset Max memakai 2-pass CPU — normal; preset Normal otomatis pakai NVENC/AMF/QSV bila ada |
| Font judul tidak muncul di poster | Pastikan pilih font dari daftar (font bundle); file custom `.ttf` bisa ditaruh di `<install>\assets\fonts\` |
