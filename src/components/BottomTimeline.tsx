/** BottomTimeline: part layout of the selected video with poster intro
 *  blocks, part boundaries and a time ruler — recomputed live from settings. */

import { useStore } from "../store";
import { computeParts } from "../types";
import { CollapseSection } from "./ui";
import { Film } from "lucide-react";

function fmt(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = Math.round(sec % 60);
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function BottomTimeline() {
  const { videos, selectedVideoId, settings, videoStates } = useStore();
  const selected = videos.find((v) => v.id === selectedVideoId) ?? videos[0];
  const parts = selected ? computeParts(selected, settings.split) : [];
  const posterDur = settings.poster.enabled ? settings.poster.durationSec : 0;
  const total = selected?.durationSec ?? 0;
  const st = selected ? videoStates.get(selected.id) : undefined;

  const ticks: number[] = [];
  if (total > 0) {
    const stepChoices = [5, 10, 15, 30, 60, 120, 300];
    const step = stepChoices.find((s) => total / s <= 10) ?? 600;
    for (let t = 0; t <= total + 0.01; t += step) ticks.push(t);
  }

  return (
    <footer className="shrink-0 border-t border-white/[0.06] bg-ink-950/80 p-3">
      <CollapseSection
        title={`Timeline Split — ${selected ? selected.title : "pilih video"}${parts.length ? ` · ${parts.length} part` : ""}`}
        icon={<Film size={14} />}
        right={
          selected ? (
            <span className="chip bg-white/[0.06] text-zinc-300">
              {fmt(total)} · {settings.split.mode === "fixedDuration" ? `${settings.split.partDurationSec}s/part` : `${settings.split.partCount} part`}
            </span>
          ) : null
        }
      >
        <div className="overflow-x-auto pb-1">
          <div className="min-w-[720px]">
            {/* ruler */}
            <div className="relative mb-1 h-4">
              {ticks.map((t) => (
                <span
                  key={t}
                  className="absolute -translate-x-1/2 font-mono text-[9px] text-zinc-500"
                  style={{ left: `${total ? (t / total) * 100 : 0}%` }}
                >
                  {fmt(t)}
                </span>
              ))}
            </div>
            {/* track */}
            <div className="relative h-16 w-full overflow-hidden rounded-lg border border-white/10 bg-ink-900">
              {parts.map((p) => {
                const width = total ? (p.durationSec / total) * 100 : 0;
                const left = total ? (p.startSec / total) * 100 : 0;
                const posterWidth = posterDur ? Math.min((posterDur / p.durationSec) * 100, 40) : 0;
                const partState = st?.parts.get(p.index)?.status;
                return (
                  <div
                    key={p.index}
                    className="absolute top-1 bottom-1 flex overflow-hidden rounded-md border border-white/10"
                    style={{ left: `${left}%`, width: `calc(${width}% - 2px)` }}
                    title={`Part ${String(p.index).padStart(2, "0")} · ${fmt(p.startSec)} → ${fmt(p.startSec + p.durationSec)}`}
                  >
                    {posterDur > 0 && (
                      <div
                        className="flex shrink-0 items-center justify-center overflow-hidden whitespace-nowrap bg-gradient-to-b from-indigo-500/80 to-indigo-600/80 text-[8px] font-bold text-white"
                        style={{ width: `${posterWidth}%` }}
                      >
                        Cover
                      </div>
                    )}
                    <div
                      className={`flex min-w-0 flex-1 items-center justify-center text-[10px] font-semibold ${
                        partState === "done"
                          ? "bg-emerald-600/60 text-white"
                          : partState === "rendering"
                            ? "bg-indigo-400/50 text-white animate-pulse"
                            : partState === "error"
                              ? "bg-red-600/50 text-white"
                              : "bg-ink-700/70 text-zinc-300"
                      }`}
                    >
                      Part {String(p.index).padStart(2, "0")}
                    </div>
                  </div>
                );
              })}
              {parts.length === 0 && (
                <div className="grid h-full place-items-center text-[11px] text-zinc-600">
                  Tambahkan video untuk melihat layout part
                </div>
              )}
            </div>
            {/* legend */}
            <div className="mt-2 flex flex-wrap gap-3 text-[10px] text-zinc-500">
              <span className="flex items-center gap-1.5">
                <span className="h-2.5 w-4 rounded bg-indigo-500/80" /> Poster intro {posterDur || 0}s (+ audio hening)
              </span>
              <span className="flex items-center gap-1.5">
                <span className="h-2.5 w-4 rounded bg-ink-700" /> Isi part
              </span>
              <span className="flex items-center gap-1.5">
                <span className="h-2.5 w-4 rounded bg-emerald-600/60" /> Selesai render
              </span>
              <span>
                Transisi <b className="text-zinc-300">{settings.poster.transition}</b> {settings.poster.transitionDurationSec}s · fade in/out {settings.fadeInOut ? `${settings.fadeDurationSec}s` : "off"}
              </span>
            </div>
          </div>
        </div>
      </CollapseSection>
    </footer>
  );
}
