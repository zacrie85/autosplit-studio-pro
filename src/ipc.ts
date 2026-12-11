/** IPC layer: real Tauri commands when running inside the desktop shell,
 *  a faithful mock when the UI is opened in a plain browser (npm run dev)
 *  so the whole app is previewable without a Rust toolchain. */

import type {
  EnvStatus,
  FontInfo,
  OutputDirStatus,
  QueueEvent,
  RenderSettings,
  VideoJob,
  VideoMeta,
} from "./types";
import { DEFAULT_SETTINGS } from "./types";

export const IS_TAURI: boolean =
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** convertFileSrc (asset protocol) resolved lazily once Tauri's core module loads. */
let convertFileSrcFn: ((path: string) => string) | null = null;
if (IS_TAURI) {
  void import("@tauri-apps/api/core").then((m) => {
    convertFileSrcFn = m.convertFileSrc;
  });
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Cmd = (cmd: string, args?: Record<string, any>) => Promise<any>;

async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const core = await import("@tauri-apps/api/core");
  return core.invoke<T>(cmd, args);
}

// ---------------------------------------------------------------------------
// Mock backend (browser preview mode)
// ---------------------------------------------------------------------------

const MOCK_FONTS: FontInfo[] = [
  { name: "Cinzel Bold", fileName: "Cinzel-Bold.ttf", absolutePath: "", category: "cinematic" },
  { name: "Montserrat Bold", fileName: "Montserrat-Bold.ttf", absolutePath: "", category: "cinematic" },
  { name: "Bebas Neue", fileName: "BebasNeue-Regular.ttf", absolutePath: "", category: "cinematic" },
  { name: "Poppins ExtraBold", fileName: "Poppins-ExtraBold.ttf", absolutePath: "", category: "entertainment" },
  { name: "Luckiest Guy", fileName: "LuckiestGuy-Regular.ttf", absolutePath: "", category: "entertainment" },
  { name: "Oswald SemiBold", fileName: "Oswald-SemiBold.ttf", absolutePath: "", category: "entertainment" },
];

const MOCK_ENV: EnvStatus = {
  ffmpegFound: true,
  ffprobeFound: true,
  ffmpegPath: "C:\\ffmpeg\\bin\\ffmpeg.exe (mock)",
  ffprobePath: "C:\\ffmpeg\\bin\\ffprobe.exe (mock)",
  ffmpegVersion: "ffmpeg version 7.1 (mock browser preview)",
  encoders: ["libx264", "h264_nvenc"],
  hwEncoder: "h264_nvenc",
};

let mockQueueTimers: ReturnType<typeof setInterval>[] = [];

function clearMockQueue() {
  mockQueueTimers.forEach(clearInterval);
  mockQueueTimers = [];
}

function mockStartQueue(
  settings: RenderSettings,
  videos: VideoJob[],
  onEvent: (e: QueueEvent) => void,
): void {
  clearMockQueue();
  const events: QueueEvent[] = [];
  const totalParts = videos.reduce((acc, v) => acc + Math.max(1, Math.ceil(v.durationSec / settings.split.partDurationSec)), 0);
  let done = 0;

  videos.forEach((v, vi) => {
    const parts = Math.max(1, Math.ceil(v.durationSec / settings.split.partDurationSec));
    events.push({ kind: "video-start", videoId: v.id, videoIndex: vi + 1, videoTitle: v.title, partIndex: 0, partCount: parts, progress: 0, overall: done / Math.max(1, totalParts), message: `Mulai render ${v.title}`, outputPath: "" });
    for (let p = 1; p <= parts; p++) {
      events.push({ kind: "part-start", videoId: v.id, videoIndex: vi + 1, videoTitle: v.title, partIndex: p, partCount: parts, progress: 0, overall: done / Math.max(1, totalParts), message: "", outputPath: "" });
      for (let step = 1; step <= 5; step++) {
        events.push({ kind: "part-progress", videoId: v.id, videoIndex: vi + 1, videoTitle: v.title, partIndex: p, partCount: parts, progress: step / 5, overall: done / Math.max(1, totalParts), message: "", outputPath: "" });
      }
      events.push({ kind: "part-done", videoId: v.id, videoIndex: vi + 1, videoTitle: v.title, partIndex: p, partCount: parts, progress: 1, overall: (done + 1) / Math.max(1, totalParts), message: "OK", outputPath: `[${String(vi + 1).padStart(3, "0")}]_${v.title.replace(/[^\w]+/g, "_")}_Part_${String(p).padStart(2, "0")}.mp4` });
      done += 1;
    }
    events.push({ kind: "video-done", videoId: v.id, videoIndex: vi + 1, videoTitle: v.title, partIndex: 0, partCount: parts, progress: 1, overall: done / Math.max(1, totalParts), message: "Selesai", outputPath: "" });
  });

  // replay the scripted queue with realistic pacing
  let i = 0;
  const timer = setInterval(() => {
    if (i >= events.length) {
      clearMockQueue();
      onEvent({ kind: "queue-done", videoId: "", videoIndex: 0, videoTitle: "", partIndex: 0, partCount: 0, progress: 1, overall: 1, message: `Antrean selesai: ${totalParts}/${totalParts} part berhasil`, outputPath: "" });
      return;
    }
    onEvent(events[i]);
    i += 1;
  }, 240);
  mockQueueTimers.push(timer);
}

export interface Ipc {
  probeVideo(path: string): Promise<VideoMeta>;
  validateOutputDir(path: string, create?: boolean): Promise<OutputDirStatus>;
  listFonts(): Promise<FontInfo[]>;
  checkEnvironment(): Promise<EnvStatus>;
  startQueue(settings: RenderSettings, videos: VideoJob[]): Promise<void>;
  cancelQueue(): Promise<void>;
  listenQueueEvents(handler: (e: QueueEvent) => void): Promise<void>;
  fontPreviewUrl(font: FontInfo): string;
  /** asset-protocol URL for the source video player ("" in mock mode). */
  videoPreviewUrl(path: string): string;
}

function makeMockIpc(): Ipc {
  let handler: ((e: QueueEvent) => void) | null = null;
  return {
    async probeVideo(path) {
      const name = path.split(/[\\/]/).pop() ?? "video.mp4";
      let seed = 0;
      for (const c of name) seed = (seed * 31 + c.charCodeAt(0)) >>> 0;
      const dur = 90 + (seed % 600);
      const width = seed % 2 === 0 ? 1920 : 1280;
      return {
        durationSec: dur,
        width,
        height: width * 9 / 16,
        fps: 30,
        hasAudio: true,
      };
    },
    async validateOutputDir(path, create = true) {
      if (!path.trim()) {
        return { valid: false, exists: false, writable: false, created: false, message: "Folder output belum dipilih" };
      }
      return { valid: true, exists: true, writable: true, created: create, message: "Folder output valid & bisa ditulis" };
    },
    async listFonts() {
      return MOCK_FONTS;
    },
    async checkEnvironment() {
      return MOCK_ENV;
    },
    async startQueue(settings, videos) {
      if (!handler) return;
      mockStartQueue(settings, videos, (e) => handler?.(e));
    },
    async cancelQueue() {
      clearMockQueue();
      handler?.({ kind: "queue-cancelled", videoId: "", videoIndex: 0, videoTitle: "", partIndex: 0, partCount: 0, progress: 0, overall: 0, message: "Antrean dibatalkan (mock)", outputPath: "" });
    },
    async listenQueueEvents(h) {
      handler = h;
    },
    fontPreviewUrl(font) {
      return `/fonts/${font.fileName}`;
    },
    videoPreviewUrl() {
      return "";
    },
  };
}

function makeTauriIpc(): Ipc {
  return {
    async probeVideo(path) {
      return tauriInvoke<VideoMeta>("probe_video", { path });
    },
    async validateOutputDir(path, create = true) {
      return tauriInvoke<OutputDirStatus>("validate_output_dir", { path, create });
    },
    async listFonts() {
      return tauriInvoke<FontInfo[]>("list_fonts");
    },
    async checkEnvironment() {
      return tauriInvoke<EnvStatus>("check_environment");
    },
    async startQueue(settings, videos) {
      await tauriInvoke("start_queue", { settings, videos });
    },
    async cancelQueue() {
      await tauriInvoke("cancel_queue");
    },
    async listenQueueEvents(handler) {
      const mod = await import("@tauri-apps/api/event");
      await mod.listen<QueueEvent>("queue-event", (ev) => handler(ev.payload));
    },
    fontPreviewUrl(font) {
      // in Tauri: asset protocol URL for the bundled resource file;
      // in browser mock: the /fonts folder copied into public/
      if (IS_TAURI && convertFileSrcFn) {
        return font.absolutePath ? convertFileSrcFn(font.absolutePath) : `/fonts/${font.fileName}`;
      }
      return `/fonts/${font.fileName}`;
    },
    videoPreviewUrl(path) {
      // Tauri asset protocol → <video> can play the source file directly
      if (IS_TAURI && convertFileSrcFn && path) {
        return convertFileSrcFn(path);
      }
      return "";
    },
  };
}

export const ipc: Ipc = IS_TAURI ? makeTauriIpc() : makeMockIpc();

export { DEFAULT_SETTINGS };

/** Pick video files via the native dialog; falls back to <input> in browser. */
export async function pickVideoFiles(): Promise<string[]> {
  if (IS_TAURI) {
    const dialog = await import("@tauri-apps/plugin-dialog");
    const picked = await dialog.open({
      multiple: true,
      title: "Pilih video untuk playlist",
      filters: [
        { name: "Video", extensions: ["mp4", "mkv", "mov", "avi", "webm", "m4v", "ts", "flv"] },
      ],
    });
    if (Array.isArray(picked)) return picked;
    if (typeof picked === "string") return [picked];
    return [];
  }
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = "video/*";
    input.multiple = true;
    input.onchange = () => resolve(Array.from(input.files ?? []).map((f) => `${(f as File).name}`));
    input.click();
  });
}

/** Pick a directory via the native dialog; browser returns a mock path. */
export async function pickOutputFolder(): Promise<string> {
  if (IS_TAURI) {
    const dialog = await import("@tauri-apps/plugin-dialog");
    const picked = await dialog.open({ directory: true, title: "Pilih folder output" });
    return typeof picked === "string" ? picked : "";
  }
  return "D:/YouTube/AutoSplit Output (mock)";
}
