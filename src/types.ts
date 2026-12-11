/** TypeScript mirrors of the Rust data contracts (src-tauri/src/types.rs).
 *  Serde uses rename_all = "camelCase" on both structs and enum variants. */

export type SplitMode = "fixedDuration" | "partCount";

export type FrameStyle =
  | "glassBox"
  | "neonBorder"
  | "cinematicRibbon"
  | "pillBadge"
  | "cleanShadow";

export type PosterTransition =
  | "fade"
  | "dissolve"
  | "wipeLeft"
  | "zoomIn"
  | "slideUp";

export type AspectMode = "original" | "verticalBlur";

export type ExportPresetId = "p720Max50" | "p270Normal" | "p1080Max70" | "p1080Normal";

export interface VideoJob {
  id: string;
  path: string;
  title: string;
  durationSec: number;
  width: number;
  height: number;
  fps: number;
  hasAudio: boolean;
}

export interface SplitConfig {
  mode: SplitMode;
  partDurationSec: number;
  partCount: number;
}

export interface PosterSettings {
  enabled: boolean;
  durationSec: number; // 2 | 2.5 | 3
  transition: PosterTransition;
  transitionDurationSec: number;
  frameStyle: FrameStyle;
  fontFile: string;
  titleOverride: string;
  partLabelPrefix: string;
  autoExtractFrame: boolean;
  frameTimestampSec: number;
  kenBurns: boolean;
  titleColor: string;
  accentColor: string;
}

export interface RenderSettings {
  outputFolder: string;
  subfolderPerVideo: boolean;
  split: SplitConfig;
  poster: PosterSettings;
  aspect: AspectMode;
  preset: ExportPresetId;
  fadeInOut: boolean;
  fadeDurationSec: number;
  nvencForCapped: boolean;
  hwForNormal: boolean;
}

export interface QueueEvent {
  kind:
    | "video-start"
    | "part-start"
    | "part-progress"
    | "part-done"
    | "part-error"
    | "video-done"
    | "queue-progress"
    | "queue-done"
    | "queue-cancelled"
    | "queue-error"
    | "log";
  videoId: string;
  videoIndex: number;
  videoTitle: string;
  partIndex: number;
  partCount: number;
  progress: number;
  overall: number;
  message: string;
  outputPath: string;
}

export interface OutputDirStatus {
  valid: boolean;
  exists: boolean;
  writable: boolean;
  created: boolean;
  message: string;
}

export interface FontInfo {
  name: string;
  fileName: string;
  absolutePath: string;
  category: "cinematic" | "entertainment" | "custom";
}

export interface VideoMeta {
  durationSec: number;
  width: number;
  height: number;
  fps: number;
  hasAudio: boolean;
}

export interface EnvStatus {
  ffmpegFound: boolean;
  ffprobeFound: boolean;
  ffmpegPath: string;
  ffprobePath: string;
  ffmpegVersion: string;
  encoders: string[];
  hwEncoder: string;
}

export interface PresetMeta {
  id: ExportPresetId;
  label: string;
  short: string;
  targetHeight: number;
  audioKbps: number;
  maxSizeMb: number | null;
  crf: number | null;
  twoPass: boolean;
  preferHw: boolean;
  description: string;
}

/** Client-side mirror of presets.rs (labels + formula for the UI). */
export const PRESETS: PresetMeta[] = [
  {
    id: "p720Max50",
    label: "720p (Max 50 MB)",
    short: "720p · 50MB",
    targetHeight: 720,
    audioKbps: 128,
    maxSizeMb: 50,
    crf: null,
    twoPass: true,
    preferHw: false,
    description: "Skala 720p · AAC 128k · 2-Pass bitrate kunci file ≤ 50 MB",
  },
  {
    id: "p270Normal",
    label: "270p Normal",
    short: "270p",
    targetHeight: 270,
    audioKbps: 96,
    maxSizeMb: null,
    crf: 24,
    twoPass: false,
    preferHw: true,
    description: "Skala 270p · CRF 24 medium · AAC 96k · hemat storage",
  },
  {
    id: "p1080Max70",
    label: "1080p (Max 70 MB)",
    short: "1080p · 70MB",
    targetHeight: 1080,
    audioKbps: 160,
    maxSizeMb: 70,
    crf: null,
    twoPass: true,
    preferHw: false,
    description: "Skala 1080p · AAC 160k · 2-Pass bitrate kunci file ≤ 70 MB",
  },
  {
    id: "p1080Normal",
    label: "1080p Normal",
    short: "1080p",
    targetHeight: 1080,
    audioKbps: 192,
    maxSizeMb: null,
    crf: 20,
    twoPass: false,
    preferHw: true,
    description: "Skala 1080p · CRF 20 medium · AAC 192k · kualitas terbaik",
  },
];

/** Total bitrate formula — same math as presets.rs. */
export function computeTotalBitrateKbps(maxSizeMb: number, totalDurationSec: number): number {
  const t = Math.max(0.5, totalDurationSec);
  return (maxSizeMb * 8192 * 0.92) / t;
}

export type PartSpan = { index: number; startSec: number; durationSec: number };

/** Client-side mirror of poster_generator::compute_parts (for the timeline). */
export function computeParts(job: { durationSec: number }, split: SplitConfig): PartSpan[] {
  const dur = Math.max(job.durationSec, 2);
  const spans: PartSpan[] = [];
  if (split.mode === "fixedDuration") {
    const d = Math.max(2, split.partDurationSec);
    let start = 0;
    while (start < dur - 0.25 && spans.length < 200) {
      const remaining = dur - start;
      if (remaining < 2 && spans.length > 0) {
        spans[spans.length - 1].durationSec += remaining;
        break;
      }
      spans.push({ index: spans.length + 1, startSec: start, durationSec: Math.min(remaining, d) });
      start += d;
    }
  } else {
    const n = Math.max(1, Math.min(200, Math.round(split.partCount)));
    const d = dur / n;
    for (let i = 0; i < n; i++) {
      spans.push({ index: i + 1, startSec: d * i, durationSec: d });
    }
  }
  return spans;
}

export function computeTargetDims(
  aspect: AspectMode,
  presetHeight: number,
  srcW: number,
  srcH: number,
): { w: number; h: number; vertical: boolean } {
  const even = (n: number) => n - (n % 2);
  if (aspect === "verticalBlur") {
    const w = even(presetHeight);
    return { w, h: even((w * 16) / 9), vertical: true };
  }
  const h = even(Math.min(srcH, presetHeight)) || 2;
  const w = srcH === 0 ? even(srcW) : Math.max(2, even(Math.round((srcW * h) / srcH)));
  return { w, h, vertical: false };
}

export const DEFAULT_SETTINGS: RenderSettings = {
  outputFolder: "",
  subfolderPerVideo: true,
  split: { mode: "fixedDuration", partDurationSec: 60, partCount: 4 },
  poster: {
    enabled: true,
    durationSec: 2.5,
    transition: "fade",
    transitionDurationSec: 0.5,
    frameStyle: "glassBox",
    fontFile: "Cinzel-Bold.ttf",
    titleOverride: "",
    partLabelPrefix: "PART",
    autoExtractFrame: true,
    frameTimestampSec: 1,
    kenBurns: true,
    titleColor: "#FFFFFF",
    accentColor: "#818CF8",
  },
  aspect: "original",
  preset: "p720Max50",
  fadeInOut: true,
  fadeDurationSec: 0.4,
  nvencForCapped: false,
  hwForNormal: true,
};
