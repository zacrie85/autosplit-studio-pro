/** Zustand store: playlist, render settings, queue state, UI state. */

import { create } from "zustand";
import { ipc, pickVideoFiles, pickOutputFolder, IS_TAURI } from "./ipc";
import type {
  EnvStatus,
  FontInfo,
  OutputDirStatus,
  QueueEvent,
  RenderSettings,
  VideoJob,
} from "./types";
import { DEFAULT_SETTINGS } from "./types";

export type VideoStatus = "queued" | "probing" | "rendering" | "done" | "partial" | "error";

export interface PartState {
  index: number;
  count: number;
  progress: number;
  status: "pending" | "rendering" | "done" | "error";
  /** Date.now() of part-start — drives the elapsed/ETA readout (bug #1b). */
  startedAt?: number;
  /** Last progress tick, for smooth elapsed time between events. */
  lastTick?: number;
  outputPath?: string;
  message?: string;
}

export interface VideoState {
  job: VideoJob;
  status: VideoStatus;
  parts: Map<number, PartState>;
  message?: string;
}

export type InspectorTab = "text" | "frame" | "transitions" | "export";

interface AppStore {
  // data
  settings: RenderSettings;
  videos: VideoJob[];
  fonts: FontInfo[];
  env: EnvStatus | null;
  dirStatus: OutputDirStatus | null;

  // queue runtime
  queueRunning: boolean;
  /** Date.now() when the queue started — overall ETA readout (bug #1b). */
  queueStartedAt: number | null;
  overall: number;
  videoStates: Map<string, VideoState>;
  lastEvent?: QueueEvent;

  // ui
  inspectorTab: InspectorTab;
  selectedVideoId: string | null;
  safeZone: "tiktok" | "reels" | "shorts";
  showSafeZone: boolean;
  toast: string | null;

  // actions
  setSettings(patch: Partial<RenderSettings>): void;
  setPoster(patch: Partial<RenderSettings["poster"]>): void;
  setSplit(patch: Partial<RenderSettings["split"]>): void;
  setInspectorTab(tab: InspectorTab): void;
  selectVideo(id: string | null): void;
  setSafeZone(z: AppStore["safeZone"]): void;
  toggleSafeZone(): void;
  showToast(msg: string): void;

  addVideos(): Promise<void>;
  probeAll(): Promise<void>;
  removeVideo(id: string): void;
  clearVideos(): void;
  moveVideo(from: number, to: number): void;

  chooseOutputFolder(): Promise<void>;
  refreshDirStatus(): Promise<void>;

  startQueue(): Promise<void>;
  cancelQueue(): Promise<void>;

  init(): Promise<void>;
}

function titleFromPath(path: string): string {
  const base = path.split(/[\\/]/).pop() ?? path;
  return base.replace(/\.[^.]+$/, "");
}

function uid(): string {
  return Math.random().toString(36).slice(2, 10) + Date.now().toString(36);
}

function handleQueueEvent(get: () => AppStore, set: (p: Partial<AppStore>) => void, e: QueueEvent) {
  const states = new Map(get().videoStates);
  switch (e.kind) {
    case "video-start":
    case "video-done": {
      const prev = states.get(e.videoId);
      states.set(e.videoId, {
        job: prev?.job ?? ({
          id: e.videoId,
          path: "",
          title: e.videoTitle,
          durationSec: 0,
          width: 0,
          height: 0,
          fps: 30,
          hasAudio: true,
        } as VideoJob),
        status:
          e.kind === "video-start"
            ? "rendering"
            : e.message.toLowerCase().includes("sebagian")
              ? "partial"
              : e.message.toLowerCase().includes("gagal")
                ? "error"
                : "done",
        parts: prev?.parts ?? new Map(),
        message: e.message,
      });
      set({ videoStates: states, overall: e.overall, lastEvent: e });
      break;
    }
    case "part-start":
    case "part-progress":
    case "part-done":
    case "part-error": {
      const prev = states.get(e.videoId);
      if (!prev) break;
      const parts = new Map(prev.parts);
      const p = parts.get(e.partIndex) ?? { index: e.partIndex, count: e.partCount, progress: 0, status: "pending" as const };
      parts.set(e.partIndex, {
        ...p,
        count: e.partCount,
        progress: e.kind === "part-done" ? 1 : e.progress,
        startedAt: e.kind === "part-start" ? Date.now() : p.startedAt,
        lastTick: e.kind === "part-progress" || e.kind === "part-done" ? Date.now() : p.lastTick,
        status:
          e.kind === "part-done" ? "done" : e.kind === "part-error" ? "error" : "rendering",
        outputPath: e.outputPath || p.outputPath,
        message: e.message || p.message,
      });
      states.set(e.videoId, { ...prev, parts });
      set({ videoStates: states, overall: e.overall, lastEvent: e });
      break;
    }
    case "queue-done":
    case "queue-cancelled":
    case "queue-error": {
      set({ queueRunning: false, queueStartedAt: null, overall: e.overall, lastEvent: e });
      get().showToast(e.message);
      break;
    }
    default:
      set({ lastEvent: e });
  }
}

export const useStore = create<AppStore>((set, get) => ({
  settings: DEFAULT_SETTINGS,
  videos: [],
  fonts: [],
  env: null,
  dirStatus: null,

  queueRunning: false,
  queueStartedAt: null,
  overall: 0,
  videoStates: new Map(),

  inspectorTab: "export",
  selectedVideoId: null,
  safeZone: "tiktok",
  showSafeZone: true,
  toast: null,

  setSettings(patch) {
    set({ settings: { ...get().settings, ...patch } });
    if (patch.outputFolder !== undefined) void get().refreshDirStatus();
  },
  setPoster(patch) {
    set({ settings: { ...get().settings, poster: { ...get().settings.poster, ...patch } } });
  },
  setSplit(patch) {
    set({ settings: { ...get().settings, split: { ...get().settings.split, ...patch } } });
  },
  setInspectorTab(tab) {
    set({ inspectorTab: tab });
  },
  selectVideo(id) {
    set({ selectedVideoId: id });
  },
  setSafeZone(z) {
    set({ safeZone: z });
  },
  toggleSafeZone() {
    set({ showSafeZone: !get().showSafeZone });
  },
  showToast(msg) {
    set({ toast: msg });
    window.setTimeout(() => {
      if (get().toast === msg) set({ toast: null });
    }, 5000);
  },

  async addVideos() {
    const paths = await pickVideoFiles();
    if (!paths.length) return;
    const existing = new Set(get().videos.map((v) => v.path));
    const fresh: VideoJob[] = [];
    for (const p of paths) {
      if (existing.has(p)) continue;
      fresh.push({
        id: uid(),
        path: p,
        title: titleFromPath(p),
        durationSec: 0,
        width: 0,
        height: 0,
        fps: 30,
        hasAudio: true,
      });
    }
    const videos = [...get().videos, ...fresh].slice(0, 100);
    set({ videos });
    void get().probeAll();
  },

  async probeAll() {
    const videos = get().videos;
    for (const v of videos) {
      if (v.durationSec > 0) continue;
      try {
        const meta = await ipc.probeVideo(v.path);
        set({
          videos: get().videos.map((x) =>
            x.id === v.id
              ? { ...x, durationSec: meta.durationSec, width: meta.width, height: meta.height, fps: meta.fps, hasAudio: meta.hasAudio }
              : x,
          ),
        });
      } catch (err) {
        get().showToast(`Probe gagal: ${v.title} — ${String(err)}`);
      }
    }
  },

  removeVideo(id) {
    set({ videos: get().videos.filter((v) => v.id !== id) });
  },
  clearVideos() {
    set({ videos: [], selectedVideoId: null });
  },
  moveVideo(from, to) {
    if (from === to) return;
    const videos = [...get().videos];
    const [moved] = videos.splice(from, 1);
    videos.splice(to, 0, moved);
    set({ videos });
  },

  async chooseOutputFolder() {
    const folder = await pickOutputFolder();
    get().setSettings({ outputFolder: folder });
  },

  async refreshDirStatus() {
    const folder = get().settings.outputFolder;
    try {
      const status = await ipc.validateOutputDir(folder, true);
      set({ dirStatus: status });
    } catch (err) {
      set({
        dirStatus: { valid: false, exists: false, writable: false, created: false, message: String(err) },
      });
    }
  },

  async startQueue() {
    const { settings, videos, dirStatus } = get();
    if (!dirStatus?.valid) {
      get().showToast("Output Guard: folder output belum valid.");
      return;
    }
    if (!videos.length) {
      get().showToast("Playlist kosong.");
      return;
    }
    set({ queueRunning: true, queueStartedAt: Date.now(), overall: 0, videoStates: new Map(videos.map((v) => [v.id, { job: v, status: "queued", parts: new Map() }])) });
    try {
      await ipc.startQueue(settings, videos);
    } catch (err) {
      set({ queueRunning: false });
      get().showToast(String(err));
    }
  },

  async cancelQueue() {
    try {
      await ipc.cancelQueue();
    } catch (err) {
      get().showToast(String(err));
    }
  },

  async init() {
    await ipc.listenQueueEvents((e) => handleQueueEvent(get, set, e));
    const [fonts, env] = await Promise.all([ipc.listFonts(), ipc.checkEnvironment()]);
    set({ fonts, env });
    await get().refreshDirStatus();
    // browser preview: seed a small demo playlist so the UI is alive
    if (!IS_TAURI && get().videos.length === 0) {
      const demo = ["Resep Rendang Spesial Lebaran", "Tutorial Ombre Hair Mudah", "Review Kopi Viral 2026", "Tips Editing CapCut Cepat", "Vlog Jalan-jalan Bandung"];
      const seeded = demo.map((t, i) => ({
        id: uid(),
        path: `D:/Footage/${t.replace(/\s+/g, "_")}.mp4`,
        title: t,
        durationSec: 140 + i * 37,
        width: 1920,
        height: 1080,
        fps: 30,
        hasAudio: true,
      }));
      set({ videos: seeded, selectedVideoId: seeded[0]?.id ?? null });
    }
  },
}));
