# Panduan Rilis & Update — AutoSplit Studio Pro

Repo: **https://github.com/zacrie85/autosplit-studio-pro**
Rilis pertama sudah dipush oleh agent (commit `main`). Dokumen ini berisi cara
push update berikutnya, cara membuat *GitHub Release* resmi, dan aturan keamanan token.

---

## 0. Kebijakan rilis otomatis (perjanjian dengan user)

**Setiap selesai upgrade kode, agent LANGSUNG merilis ke GitHub** pada sesi yang
sama — tidak pernah menumpuk perubahan tanpa rilis. Prosedur wajib tiap upgrade:

1. **Test dulu** — unit test + E2E ffmpeg asli (`cargo test`, skenario render penuh).
2. **Bump versi di 5 tempat sekaligus** (minor naik tiap rilis, tidak pernah
   menimpa tag lama):
   - `package.json` → `"version"`
   - `src-tauri/tauri.conf.json` → `"version"`
   - `src-tauri/Cargo.toml` → `version`
   - `src-tauri/Cargo.lock` → entri `autosplit-studio-pro`
   - `src/types.ts` → `APP_VERSION` (chip versi di TopBar = bukti build di app)
3. **Commit + push `main`**, lalu **tag baru `vX.Y.Z`** dan push tag-nya.
4. **CI Windows otomatis** build installer NSIS dan publish GitHub Release
   (workflow "Publish GitHub Release (hanya untuk tag v*)").
5. **Verifikasi rilis** — cek asset `AutoSplit.Studio.Pro_X.Y.Z_x64-setup.exe`
   ada di release dan bisa diunduh (HTTP 200), baru laporkan link ke user.
6. Perubahan **dokumentasi saja** (file `.md`) cukup push ke `main` tanpa
   membuat rilis baru — tidak membakar nomor versi.

---

## 1. Push update berikutnya (3 langkah)

Setiap kali kamu mengubah kode di folder proyek ini:

```bash
# 1. Simpan token ke environment (JANGAN ditulis ke file mana pun)
export GH_TOKEN=ghp_token_baru_kamu          # Linux/macOS
# $env:GH_TOKEN="ghp_token_baru_kamu"        # Windows PowerShell

# 2. Jalankan skrip push
bash scripts/push-to-github.sh "pesan commit"          # Linux/macOS
.\scripts\push-to-github.ps1 -Message "pesan commit"   # Windows

# 3. Selesai — skrip otomatis add, commit, dan push ke main
```

Skrip hanya menerima token dari **environment variable `GH_TOKEN`** atau meminta
input langsung (tersembunyi). Token **tidak pernah** ditulis ke file, ke
`.git/config`, atau ikut ter-commit — URL remote di repo tetap bersih
(`https://github.com/zacrie85/autosplit-studio-pro.git`).

Cara manual tanpa skrip:

```bash
git add -A
git commit -m "deskripsi perubahan"
git push origin main          # akan minta username + password (isi password dengan token)
```

## 2. Membuat GitHub Release resmi (v1.4.0)

Agar user bisa download installer langsung dari halaman Releases:

1. **Build installer dulu** di Windows 10/11 (lihat bagian *Build* di README):
   ```powershell
   npm install
   npm run tauri build
   ```
   Hasilnya ada di `src-tauri/target/release/bundle/`:
   `nsis/AutoSplit Studio Pro_1.4.0_x64-setup.exe` dan `msi/..._x64_en-US.msi`.
2. Buat tag dan push:
   ```bash
   git tag -a v1.4.0 -m "AutoSplit Studio Pro v1.4.0 — rilis pertama"
   git push origin v1.4.0
   ```
3. Buka `https://github.com/zacrie85/autosplit-studio-pro/releases/new`,
   pilih tag `v1.4.0`, judul `v1.4.0 — Rilis Pertama`, lampirkan installer
   `.exe` / `.msi` + `RELEASE.md`, lalu klik **Publish release**.

## 3. Keamanan token (WAJIB DIBACA)

- **Token lama yang pernah kamu tempel di chat: cabut sekarang** di
  `github.com/settings/tokens` → hapus/revoke. Meskipun sudah dipakai push,
  token itu tetap valid sampai dicabut — siapa pun yang melihatnya bisa push
  ke repo kamu.
- Untuk update berikutnya, buat token baru dengan prinsip hak akses minimal:
  - **Fine-grained token** (disarankan): *Repository access* → hanya
    `autosplit-studio-pro`, *Permissions* → `Contents: Read and write`.
    Beri masa berlaku pendek (mis. 30–90 hari).
  - Atau classic token dengan scope `repo` saja.
- Jangan pernah menaruh token di file dalam repo, di `.git/config`, di README,
  atau di screenshot. Kalau tidak sengaja ter-commit, revoke token itu dan
  ganti baru.
- Aktifkan **2FA** di akun GitHub bila belum.

## 4. Struktur rilis di repo

```
autosplit-studio-pro/
├── README.md                 # Fitur, arsitektur, cara build, rumus bitrate
├── RELEASE.md                # Dokumen ini (panduan push & release)
├── src/                      # Frontend React 18 + TypeScript + Tailwind
├── src-tauri/                # Backend Rust (Tauri v2) + FFmpeg/FFprobe sidecar
├── scripts/
│   ├── download-fonts.ps1    # Unduh 6 font sinematik (Windows)
│   ├── download-fonts.sh     # Unduh 6 font sinematik (Linux/macOS)
│   ├── setup-sidecars.ps1    # Setup ffmpeg/ffprobe sidecar (Windows)
│   ├── push-to-github.sh     # Push update (Linux/macOS)
│   └── push-to-github.ps1    # Push update (Windows)
└── .gitignore                # node_modules, target, sidecar .exe, dsb.
```

Folder `node_modules/`, `dist/`, `src-tauri/target/`, `src-tauri/gen/`, dan
binary sidecar sengaja **tidak** ikut ke repo (lihat `.gitignore`) — user yang
clone harus menjalankan `npm install` + `scripts/setup-sidecars.*` dulu.
