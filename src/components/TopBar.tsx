/** TopBar: logo, environment status, global progress, cancel. */

import { useStore } from "../store";
import { IS_TAURI } from "../ipc";
import { Scissors, HardDriveDownload, Zap, XCircle } from "lucide-react";
import { ProgressBar } from "./ui";

export function TopBar() {
  const { overall, queueRunning, env, cancelQueue, videos } = useStore();
  const ffOk = env?.ffmpegFound && env?.ffprobeFound;

  return (
    <header className="flex h-14 shrink-0 items-center gap-4 border-b border-white/[0.06] bg-ink-900/80 px-4">
      <div className="flex items-center gap-2.5">
        <div className="grid h-9 w-9 place-items-center rounded-xl bg-gradient-to-br from-indigo-500 to-emerald-400 shadow-glow">
          <Scissors size={18} className="text-white" />
        </div>
        <div className="leading-tight">
          <div className="text-[14px] font-bold tracking-wide text-white">
            AutoSplit <span className="text-indigo-300">Studio Pro</span>
          </div>
          <div className="text-[10px] text-zinc-500">
            Tauri v2 · Rust · FFmpeg {IS_TAURI ? "· desktop" : "· preview browser (mock)"}
          </div>
        </div>
      </div>

      <div
        className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-ink-800 px-2.5 py-1.5"
        title={env ? `${env.ffmpegPath}\n${env.ffmpegVersion}` : "memeriksa…"}
      >
        <span className={`h-2 w-2 rounded-full ${ffOk ? "bg-emerald-400" : "bg-red-400"}`} />
        <HardDriveDownload size={13} className="text-zinc-400" />
        <span className="text-[11px] text-zinc-400">
          {ffOk ? `FFmpeg siap${env?.hwEncoder ? ` · ${env.hwEncoder}` : ""}` : "FFmpeg tidak ditemukan"}
        </span>
      </div>

      <div className="flex items-center gap-1.5 rounded-lg border border-white/10 bg-ink-800 px-2.5 py-1.5">
        <Zap size={13} className="text-emerald-300" />
        <span className="text-[11px] text-zinc-400">
          {videos.length}/100 video
        </span>
      </div>

      <div className="flex-1" />

      {queueRunning && (
        <div className="flex w-72 items-center gap-3">
          <ProgressBar value={overall} />
          <span className="w-10 text-right text-[11px] font-semibold text-indigo-200">
            {Math.round(overall * 100)}%
          </span>
          <button
            type="button"
            onClick={() => void cancelQueue()}
            className="btn-danger px-2 py-1 text-[12px]"
            title="Hentikan semua worker FFmpeg & bersihkan file setengah jadi"
          >
            <XCircle size={13} /> Cancel
          </button>
        </div>
      )}
    </header>
  );
}
