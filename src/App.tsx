/** App root — the 4 ergonomic zones:
 *  Left Dock (playlist) · Center Canvas (preview) · Right Inspector · Bottom Timeline. */

import { useEffect, useState } from "react";
import { useStore } from "./store";
import { TopBar } from "./components/TopBar";
import { LeftDock } from "./components/LeftDock";
import { CenterCanvas } from "./components/CenterCanvas";
import { RightInspector } from "./components/RightInspector";
import { BottomTimeline } from "./components/BottomTimeline";
import { X } from "lucide-react";

const WELCOME_KEY = "asp-welcome-seen";

export function App() {
  const { init, toast, videos } = useStore();

  // First-run welcome hint. MUST be dismissible (button / backdrop / Esc) and
  // must never block the UI again after dismissal — the playlist starts empty,
  // and an undismissable full-screen overlay would lock every control.
  const [welcome, setWelcome] = useState(() => {
    try {
      return localStorage.getItem(WELCOME_KEY) !== "1";
    } catch {
      return true;
    }
  });

  const dismissWelcome = () => {
    setWelcome(false);
    try {
      localStorage.setItem(WELCOME_KEY, "1");
    } catch {
      /* storage unavailable — hint just shows until dismissed this session */
    }
  };

  useEffect(() => {
    void init();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (!welcome) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") dismissWelcome();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [welcome]);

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

      {/* first-run welcome — dismissible via button, backdrop click, or Esc */}
      {welcome && videos.length === 0 && (
        <div
          className="fixed inset-0 z-40 grid cursor-pointer place-items-center bg-ink-950/70 p-4"
          onClick={dismissWelcome}
        >
          <div
            className="panel pointer-events-auto max-w-md p-6 text-center"
            onClick={(e) => e.stopPropagation()}
          >
            <h2 className="text-lg font-bold text-white">Selamat datang di AutoSplit Studio Pro</h2>
            <p className="mt-2 text-[13px] leading-relaxed text-zinc-400">
              Tambahkan hingga 100 video ke playlist, atur cover otomatis 2–3 detik,
              pilih preset render dengan pembatasan ukuran file, lalu pilih folder
              output — tombol render akan terbuka setelah folder tervalidasi.
            </p>
            <button
              type="button"
              onClick={dismissWelcome}
              className="mt-5 w-full rounded-xl bg-indigo-500 px-4 py-2.5 text-sm font-semibold text-white transition hover:bg-indigo-400"
            >
              Mengerti, Mulai
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
