#!/usr/bin/env bash
# Push update AutoSplit Studio Pro ke GitHub.
# Token dibaca dari $GH_TOKEN atau diminta langsung — TIDAK pernah disimpan ke file.
# Pemakaian: bash scripts/push-to-github.sh "pesan commit"
set -euo pipefail

cd "$(dirname "$0")/.."

REMOTE_URL="https://github.com/zacrie85/autosplit-studio-pro.git"
MESSAGE="${1:-}"

if [ -z "$GH_TOKEN" ]; then
  echo -n "Token GitHub (ghp_...): "
  read -rs GH_TOKEN
  echo
fi
if [ -z "$GH_TOKEN" ]; then
  echo "ERROR: token kosong." >&2
  exit 1
fi

# Pastikan remote origin bersih (tanpa token) di .git/config
if git remote get-url origin >/dev/null 2>&1; then
  git remote set-url origin "$REMOTE_URL"
else
  git remote add origin "$REMOTE_URL"
fi

git add -A
if git diff --cached --quiet; then
  echo "Tidak ada perubahan baru untuk di-commit."
else
  git commit -m "${MESSAGE:-update AutoSplit Studio Pro}"
fi

# Push lewat URL sekali-pakai: token TIDAK masuk .git/config.
# credential.helper= mematikan penyimpanan kredensial.
git -c credential.helper= push "https://zacrie85:${GH_TOKEN}@github.com/zacrie85/autosplit-studio-pro.git" HEAD:main

echo "OK — ter-push ke $REMOTE_URL (branch main)."
