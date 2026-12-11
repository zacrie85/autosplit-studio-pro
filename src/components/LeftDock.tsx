/** LeftDock: bulk playlist (up to 100 videos) with drag-and-drop ordering
 *  and a lightweight custom virtualized list. */

import { useRef, useState, type DragEvent } from "react";
import { useStore } from "../store";
import { ListVideo, Plus, Trash2, GripVertical, Film } from "lucide-react";
import { CollapseSection, StatusChip, ProgressBar } from "./ui";

const ROW_H = 64;
const VIEWPORT_H = 520;

function fmtDur(sec: number): string {
  if (!sec) return "--:--";
  const m = Math.floor(sec / 60);
  const s = Math.round(sec % 60);
  return `${m}:${String(s).padStart(2, "0")}`;
}

/** Elapsed / ETA readout for a rendering part (bug #1b). */
function partEta(p: { startedAt?: number; lastTick?: number; progress: number }): { elapsed: string; eta: string | null } | null {
  if (!p.startedAt) return null;
  const elapsedSec = Math.max(0, ((p.lastTick ?? Date.now()) - p.startedAt) / 1000);
  const etaSec = p.progress > 0.04 && p.progress < 1 ? elapsedSec * (1 / p.progress - 1) : null;
  return { elapsed: fmtDur(elapsedSec), eta: etaSec !== null ? fmtDur(etaSec) : null };
}

export function LeftDock() {
  const { videos, videoStates, addVideos, removeVideo, clearVideos, moveVideo, selectVideo, selectedVideoId } =
    useStore();
  const [scrollTop, setScrollTop] = useState(0);
  const dragIndex = useRef<number | null>(null);
  const [overIndex, setOverIndex] = useState<number | null>(null);

  // windowing
  const total = videos.length;
  const first = Math.max(0, Math.floor(scrollTop / ROW_H) - 4);
  const visibleCount = Math.ceil(VIEWPORT_H / ROW_H) + 8;
  const last = Math.min(total, first + visibleCount);
  const slice = videos.slice(first, last);

  function onDrop(e: DragEvent) {
    e.preventDefault();
    if (dragIndex.current !== null && overIndex !== null) {
      moveVideo(dragIndex.current, overIndex);
    }
    dragIndex.current = null;
    setOverIndex(null);
  }

  return (
    <aside className="flex w-[300px] shrink-0 flex-col gap-3 overflow-y-auto border-r border-white/[0.06] bg-ink-950/60 p-3">
      <CollapseSection
        title={`Bulk Playlist — ${total}/100 video`}
        icon={<ListVideo size={14} />}
        right={
          <span className="chip bg-indigo-500/20 text-indigo-300">FIFO · 2 worker</span>
        }
      >
        <div className="space-y-2">
          <div className="flex gap-2">
            <button type="button" className="btn-primary flex-1" onClick={() => void addVideos()}>
              <Plus size={14} /> Tambah Video
            </button>
            <button
              type="button"
              className="btn-ghost"
              onClick={clearVideos}
              disabled={!videos.length}
              title="Kosongkan playlist"
            >
              <Trash2 size={14} />
            </button>
          </div>
          <p className="text-[10.5px] leading-relaxed text-zinc-500">
            Eksekusi ketat urutan ke-1 → ke-100. Seret baris untuk mengubah urutan.
          </p>
        </div>
      </CollapseSection>

      <div
        className="panel flex-1 overflow-hidden"
        onDragOver={(e) => e.preventDefault()}
        onDrop={onDrop}
      >
        {videos.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 text-zinc-600">
            <Film size={28} />
            <p className="text-[12px]">Playlist masih kosong</p>
          </div>
        ) : (
          <div
            className="h-[520px] overflow-y-auto"
            onScroll={(e) => setScrollTop((e.target as HTMLDivElement).scrollTop)}
          >
            <div style={{ height: first * ROW_H }} />
            {slice.map((v, i) => {
              const index = first + i;
              const st = videoStates.get(v.id);
              const parts = Array.from(st?.parts.values() ?? []);
              const doneParts = parts.filter((p) => p.status === "done").length;
              const activePart = parts.find((p) => p.status === "rendering");
              const errorPart = [...parts].reverse().find((p) => p.status === "error" && p.message);
              const eta = activePart ? partEta(activePart) : null;
              return (
                <div
                  key={v.id}
                  draggable
                  onDragStart={() => (dragIndex.current = index)}
                  onDragEnter={() => setOverIndex(index)}
                  onDragEnd={() => {
                    dragIndex.current = null;
                    setOverIndex(null);
                  }}
                  onClick={() => selectVideo(v.id)}
                  className={`group relative flex cursor-pointer items-center gap-2 border-b border-white/[0.04] px-2.5 ${
                    overIndex === index ? "drag-over-bottom" : ""
                  } ${selectedVideoId === v.id ? "bg-indigo-500/10" : "hover:bg-white/[0.03]"}`}
                  style={{ height: ROW_H }}
                >
                  <span className="text-zinc-600 opacity-0 transition group-hover:opacity-100">
                    <GripVertical size={13} />
                  </span>
                  <span className="grid h-8 w-11 shrink-0 place-items-center rounded-md bg-ink-800 font-mono text-[11px] font-bold text-indigo-300">
                    {String(index + 1).padStart(3, "0")}
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[12.5px] font-semibold text-zinc-200">{v.title}</div>
                    <div className="mt-0.5 flex items-center gap-2 text-[10px] text-zinc-500">
                      <span>{fmtDur(v.durationSec)}</span>
                      <span>
                        {v.width}×{v.height}
                      </span>
                      {v.hasAudio ? <span>🔊</span> : <span className="text-amber-400">muted</span>}
                      <span>
                        {doneParts}/{st?.job && parts.length ? parts.length : ""}
                      </span>
                    </div>
                    {activePart && (
                      <div className="mt-1">
                        <ProgressBar value={activePart.progress} tone="indigo" />
                        {eta && (
                          <div className="mt-0.5 text-[9.5px] font-medium text-indigo-300/80">
                            berjalan {eta.elapsed}
                            {eta.eta && ` · sisa ≈ ${eta.eta}`}
                          </div>
                        )}
                      </div>
                    )}
                    {errorPart && (
                      <div className="mt-0.5 max-w-[210px] truncate text-[9.5px] text-red-300" title={errorPart.message}>
                        ⚠ {errorPart.message}
                      </div>
                    )}
                  </div>
                  <div className="flex shrink-0 flex-col items-end gap-1">
                    <StatusChip status={st?.status ?? "queued"} />
                    <button
                      type="button"
                      className="text-zinc-600 opacity-0 transition hover:text-red-400 group-hover:opacity-100"
                      onClick={(e) => {
                        e.stopPropagation();
                        removeVideo(v.id);
                      }}
                      title="Hapus dari playlist"
                    >
                      <Trash2 size={12} />
                    </button>
                  </div>
                </div>
              );
            })}
            <div style={{ height: Math.max(0, (total - last) * ROW_H) }} />
          </div>
        )}
      </div>
    </aside>
  );
}
