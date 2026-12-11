/** App root — the 4 ergonomic zones:
 *  Left Dock (playlist) · Center Canvas (preview) · Right Inspector · Bottom Timeline. */

import { useEffect } from "react";
import { useStore } from "./store";
import { TopBar } from "./components/TopBar";
import { LeftDock } from "./components/LeftDock";
import { CenterCanvas } from "./components/CenterCanvas";
import { RightInspector } from "./components/RightInspector";
import { BottomTimeline } from "./components/BottomTimeline";
import { X } from "lucide-react";

export function App() {
  const { init, toast, videos } = useStore();

  useEffect(() => {
    void init();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-ink-950">
      <TopBar />
      <div className="flex min-h-0 flex-1">
        <LeftDock />
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="min-h-0 flex-1 overflow-y-auto">
            <CenterCanvas />
          </div>
          <BottomTimeline />
        </div>
        <RightInspector />
      </div>

      {/* toast */}
      {toast && (
        <div className="pointer-events-auto fixed bottom-5 left-1/2 z-50 flex max-w-[90vw] -translate-x-1/2 items-center gap-2 rounded-xl border border-white/10 bg-ink-800 px-4 py-2.5 shadow-panel">
          <span className="text-[12.5px] text-zinc-200">{toast}</span>
          <button
            type="button"
            className="text-zinc-500 hover:text-zinc-300"
            onClick={() => useStore.setState({ toast: null })}
          >
            <X size={14} />
          </button>
        </div>
      )}

      {/* first-run hint */}
      {videos.length === 0 && (
        <div className="fixed inset-0 grid place-items-center bg-ink-950/70">
          <div className="panel max-w-md p-6 text-center">
            <h2 className="text-lg font-bold text-white">Selamat datang di AutoSplit Studio Pro</h2>
            <p className="mt-2 text-[13px] leading-relaxed text-zinc-400">
              Tambahkan hingga 100 video ke playlist, atur cover otomatis 2–3 detik,
              pilih preset render dengan pembatasan ukuran file, lalu pilih folder
              output — tombol render akan terbuka setelah folder tervalidasi.
            </p>
          </div>
        </div>
      )}
    </div>
  );
}
