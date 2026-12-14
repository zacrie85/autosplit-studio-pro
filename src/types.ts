/** TypeScript mirrors of the Rust data contracts (src-tauri/src/types.rs).
 *  Serde uses rename_all = "camelCase" on both structs and enum variants. */

/** App version — must match package.json / tauri.conf.json / Cargo.toml.
 *  Shown in the TopBar so users can verify which build they run. */
export const APP_VERSION = "1.12.0";

export type SplitMode = "fixedDuration" | "partCount";

export type FrameStyle =
  | "none"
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

export type AspectMode = "original" | "verticalBlur" | "verticalFill";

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

/** How the poster intro animates between the title phase and the part phase.
 *  Viral style = ONE continuous motion so the two frames "menyatu". */
export type CardStyle = "classic" | "zoomThrough" | "slideSwap";

export interface PosterSettings {
  enabled: boolean;
  durationSec: number; // 2 | 2.5 | 3
  transition: PosterTransition;
  transitionDurationSec: number;
  frameStyle: FrameStyle;
  /** Independent frame style for the TITLE text layer (bug #5). */
  titleFrameStyle: FrameStyle;
  /** Normalized (0..1) CENTER position of the title / part label (bug #4). */
  titlePosX: number;
  titlePosY: number;
  partPosX: number;
  partPosY: number;
  fontFile: string;
  titleOverride: string;
  partLabelPrefix: string;
  autoExtractFrame: boolean;
  frameTimestampSec: number;
  /** v1.6.0: ONE poster for every part of the video. */
  sharedPoster: boolean;
  /** v1.6.0 scan window (seconds) for picking the best poster scene. */
  posterScanStartSec: number;
  posterScanEndSec: number;
  /** v1.6.0 card animation style. */
  cardStyle: CardStyle;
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
  /** v1.6.0: burn the title into the video part itself. */
  videoTitleText: boolean;
  /** v1.6.0: burn a small PART badge into the video part itself. */
  videoPartBadge: boolean;
  /** v1.9.0: frame style of the in-video overlay — 0 plain + 5 neon presets. */
  videoFrameStyle: number;
  /** v1.9.0: draggable in-video title position (0..1, center-anchored). */
  videoTitlePos: [number, number];
  /** v1.9.0: draggable in-video PART badge position (0..1, center-anchored). */
  videoPartPos: [number, number];
  /** v1.10.0: posisi FRAME KOMPOSIT (judul di box + badge kecil) style neon. */
  videoFramePos: [number, number];
  /** v1.11.0: ukuran frame komposit MANUAL (lebar % video; tinggi %, 0=auto). */
  videoFrameWidthPct: number;
  videoFrameHeightPct: number;
  /** v1.6.0: horizontal crop-window center for 9:16 Fill (0..100). */
  cropFocusX: number;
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
  if (aspect === "verticalBlur" || aspect === "verticalFill") {
    const w = even(presetHeight);
    return { w, h: even((w * 16) / 9), vertical: true };
  }
  const h = even(Math.min(srcH, presetHeight)) || 2;
  const w = srcH === 0 ? even(srcW) : Math.max(2, even(Math.round((srcW * h) / srcH)));
  return { w, h, vertical: false };
}

// ---------------------------------------------------------------------------
// Poster text layout — 1:1 mirror of poster_generator.rs (bugs #3/#4/#5)
// ---------------------------------------------------------------------------

/** Estimated advance width of one char in em units (bold display fonts).
 *  MUST stay in sync with `char_em_width` in src-tauri poster_generator.rs. */
export function charEmWidth(c: string): number {
  const code = c.codePointAt(0) ?? 0;
  if (/\s/.test(c)) return 0.32;
  if (code >= 0x2e80) return 1.02; // CJK / fullwidth
  if (c >= "A" && c <= "Z") return 0.7;
  if (c >= "0" && c <= "9") return 0.58;
  if (c >= "a" && c <= "z") return 0.55;
  return 0.44;
}

export function textEmWidth(s: string): number {
  let sum = 0;
  for (const c of s) sum += charEmWidth(c);
  return sum;
}

const EM_SAFETY = 1.1;

function clampU32(v: number, lo: number, hi: number): number {
  const r = Math.round(v);
  return Math.min(hi, Math.max(lo, r));
}

/** Base (pre-fit) font sizes — mirror of poster_layout(). */
export function posterFontSizes(vertical: boolean, h: number): { title: number; part: number } {
  if (vertical) {
    return { title: clampU32(h * 0.032, 24, 110), part: clampU32(h * 0.018, 14, 56) };
  }
  return { title: clampU32(h * 0.056, 22, 110), part: clampU32(h * 0.032, 14, 56) };
}

function minFontSize(h: number, title: boolean): number {
  const v = h * (title ? 0.018 : 0.014);
  return clampU32(v, title ? 14 : 11, 40);
}

function maxWidthFrac(title: boolean): number {
  return title ? 0.88 : 0.62;
}

export function clampPos(v: number): number {
  return Math.min(0.98, Math.max(0.02, v));
}

/** Greedy word-wrap, mirror of wrap_words() — returns [lines, dropped]. */
function wrapWords(text: string, maxW: number, fs: number, maxLines: number): [string[], boolean] {
  const unit = (s: string) => textEmWidth(s) * fs * EM_SAFETY;
  const lines: string[] = [];
  let cur = "";
  let dropped = false;
  for (const word of text.split(/\s+/).filter(Boolean)) {
    const cand = cur ? `${cur} ${word}` : word;
    if (cur && unit(cand) > maxW) {
      if (lines.length + 1 >= maxLines) {
        dropped = true;
        break;
      }
      lines.push(cur);
      cur = word;
    } else {
      cur = cand;
    }
  }
  if (cur || lines.length === 0) lines.push(cur);
  return [lines, dropped];
}

export interface FittedText {
  lines: string[];
  fontSize: number;
}

/** Fit text inside maxW px: shrink → wrap to 2 lines → truncate with "…".
 *  Mirror of fit_poster_text() in Rust. */
export function fitPosterText(text: string, maxW: number, baseFs: number, minFs: number): FittedText {
  const t = text.trim();
  baseFs = Math.max(1, baseFs);
  minFs = Math.max(6, minFs);
  if (!t) return { lines: [""], fontSize: Math.round(baseFs) };
  // 1) single line, shrink to fit (floor: rounding up could overflow)
  const fsSingle = Math.floor(Math.min(maxW / Math.max(textEmWidth(t) * EM_SAFETY, 1e-6), baseFs));
  if (fsSingle >= minFs) return { lines: [t], fontSize: fsSingle };
  // 2) wrap into 2 lines, shrink until both fit without dropping words
  for (let step = 0; step <= 8; step++) {
    const fs = minFs + (baseFs - minFs) * (1 - step / 8);
    const [lines, dropped] = wrapWords(t, maxW, fs, 2);
    if (dropped || lines.length > 2) continue;
    const widest = Math.max(...lines.map((l) => textEmWidth(l) * EM_SAFETY), 1e-6);
    const fsFit = Math.min(maxW / widest, baseFs);
    const [refit, refitDropped] = wrapWords(t, maxW, fsFit, 4);
    if (!refitDropped && refit.length <= 4 && fsFit >= minFs) {
      return { lines: refit, fontSize: Math.max(Math.floor(fsFit), Math.round(minFs)) };
    }
  }
  // 2b) v1.12.0: fit UTAH — 4 baris shrink base -> minFs, TANPA ellipsis
  for (let step = 0; step <= 8; step++) {
    const fs = minFs + (baseFs - minFs) * (1 - step / 8);
    const [lines, dropped] = wrapWords(t, maxW, fs, 4);
    if (!dropped && lines.length <= 4) return { lines, fontSize: Math.round(fs) };
  }
  // 3) di minFs belum muat 4 baris -> baris lebih banyak (tetap utuh)
  for (const maxLines of [6, 8, 10, 12]) {
    const [lines, dropped] = wrapWords(t, maxW, minFs, maxLines);
    if (!dropped) return { lines, fontSize: Math.round(minFs) };
  }
  const [lines] = wrapWords(t, maxW, minFs, 16);
  return { lines, fontSize: Math.round(minFs) };
}

/** Per-mode default CENTER positions (matches the legacy ffmpeg composition). */
export function defaultPosterPositions(vertical: boolean): { title: { x: number; y: number }; part: { x: number; y: number } } {
  if (vertical) {
    return { title: { x: 0.5, y: 0.203 }, part: { x: 0.5, y: 0.125 } };
  }
  return { title: { x: 0.5, y: 0.688 }, part: { x: 0.5, y: 0.582 } };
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
    titleFrameStyle: "glassBox",
    titlePosX: 0.5,
    titlePosY: 0.688,
    partPosX: 0.5,
    partPosY: 0.582,
    fontFile: "Cinzel-Bold.ttf",
    titleOverride: "",
    partLabelPrefix: "PART",
    autoExtractFrame: true,
    frameTimestampSec: 1,
    sharedPoster: true,
    posterScanStartSec: 5,
    posterScanEndSec: 30,
    cardStyle: "zoomThrough",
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
  videoTitleText: true,
  videoPartBadge: true,
  videoFrameStyle: 0,
  videoTitlePos: [0.5, 0.105],
  videoPartPos: [0.85, 0.047],
  videoFramePos: [0.5, 0.115],
  /** v1.11.0: ukuran frame komposit MANUAL — lebar (% lebar video, teks
   *  di-fit ke dalam) dan tinggi (% tinggi video, 0 = otomatis). */
  videoFrameWidthPct: 70,
  videoFrameHeightPct: 0,
  cropFocusX: 50,
};

/** v1.9.0→v1.10.0: frame teks di dalam video (indeks = videoFrameStyle).
 * Style 1..5 = FRAME KOMPOSIT persis referensi: judul di dalam box besar,
 * badge PART di kotak kecil yang menempel di tepi frame — satu unit. */
export const VIDEO_FRAME_STYLES = [
  "Polos (judul & badge terpisah)",
  "Klasik Cyan–Magenta (judul & badge terpisah)",
  "Klasik Pink–Purple (judul & badge terpisah)",
  "Klasik Pink–Blue (judul & badge terpisah)",
  "Klasik Ganda (judul & badge terpisah)",
  "Klasik Ribbon (judul & badge terpisah)",
  "Komposit Cyan–Magenta (judul di dalam box)",
  "Komposit Pink–Purple (judul di dalam box)",
  "Komposit Pink–Blue (judul di dalam box)",
  "Komposit Ganda (judul di dalam box)",
  "Komposit Ribbon (badge di bawah)",
  "Komposit Emerald (judul di dalam box)",
] as const;
