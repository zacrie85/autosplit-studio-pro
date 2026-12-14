/** CenterCanvas: live poster composition preview — WYSIWYG mirror of the
 *  ffmpeg poster chain (auto-fit text, independent title/part frame styles,
 *  draggable title & part position), source-video player, safe-zone guides
 *  and aspect ratio toggle (16:9 ↔ 9:16 auto-blur). */

import { useEffect, useMemo, useRef, useState } from "react";
import { useStore } from "../store";
import { ipc, IS_TAURI } from "../ipc";
import {
  PRESETS,
  computeTargetDims,
  clampPos,
  defaultPosterPositions,
  fitPosterText,
  posterFontSizes,
  textEmWidth,
  type FrameStyle,
} from "../types";
import { CollapseSection, Segmented, Toggle } from "./ui";
import { Image as ImageIcon, MonitorPlay, Play, Smartphone, Sparkles, ShieldCheck } from "lucide-react";

/** Load every bundled font once so canvas text uses the real families. */
function useFontLoader(): Set<string> {
  const fonts = useStore((s) => s.fonts);
  const [loaded, setLoaded] = useState<Set<string>>(new Set());
  useEffect(() => {
    let cancelled = false;
    (async () => {
      for (const f of fonts) {
        const family = f.fileName.replace(/\.(ttf|otf)$/i, "");
        if (document.fonts.check(`16px "${family}"`)) continue;
        try {
          const face = new FontFace(family, `url("${ipc.fontPreviewUrl(f)}")`);
          await face.load();
          if (!cancelled) {
            document.fonts.add(face);
            setLoaded((prev) => new Set(prev).add(family));
          }
        } catch {
          /* font file missing in preview mode — fall back silently */
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [fonts]);
  return loaded;
}

const SAFE_ZONES = {
  tiktok: { top: 130, bottom: 320, side: 60, label: "TikTok" },
  reels: { top: 220, bottom: 350, side: 40, label: "Reels" },
  shorts: { top: 90, bottom: 180, side: 24, label: "Shorts" },
} as const;

interface Rect { x: number; y: number; w: number; h: number }

interface DrawOpts {
  vertical: boolean;
  titleStyle: FrameStyle;
  partStyle: FrameStyle;
  fontFamily: string;
  titleLines: string[];
  titleFontSize: number;
  partLines: string[];
  partFontSize: number;
  titlePos: { x: number; y: number };
  partPos: { x: number; y: number };
  accent: string;
  titleColor: string;
  kenBurns: boolean;
  posterDur: number;
  fadeInOut: boolean;
  highlight: "title" | "part" | null;
}

/** Draw the poster exactly like layer_filters() in Rust; fills bboxesRef. */
function drawPoster(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  t: number,
  opts: DrawOpts,
  bboxes: { title: Rect | null; part: Rect | null },
) {
  const { vertical, titleStyle, partStyle, fontFamily } = opts;

  // background: stylized video frame placeholder
  const zoom = opts.kenBurns ? 1 + (0.16 * (t % opts.posterDur)) / opts.posterDur : 1.02;
  ctx.save();
  ctx.translate(w / 2, h / 2);
  ctx.scale(zoom, zoom);
  ctx.translate(-w / 2, -h / 2);
  const bg = ctx.createLinearGradient(0, 0, w, h);
  bg.addColorStop(0, "#1e1b4b");
  bg.addColorStop(0.55, "#0f172a");
  bg.addColorStop(1, "#052e2b");
  ctx.fillStyle = bg;
  ctx.fillRect(-w, -h, w * 3, h * 3);
  ctx.strokeStyle = "rgba(255,255,255,0.05)";
  ctx.lineWidth = 2;
  for (let i = 1; i < 4; i++) {
    ctx.beginPath();
    ctx.moveTo((w * i) / 4, 0);
    ctx.lineTo((w * i) / 4, h);
    ctx.stroke();
  }
  ctx.fillStyle = "rgba(255,255,255,0.10)";
  ctx.beginPath();
  const cx = w * (vertical ? 0.5 : 0.42);
  const cy = h * (vertical ? 0.5 : 0.42);
  const r = w * 0.07;
  ctx.moveTo(cx - r * 0.6, cy - r);
  ctx.lineTo(cx - r * 0.6, cy + r);
  ctx.lineTo(cx + r, cy);
  ctx.closePath();
  ctx.fill();
  ctx.restore();

  if (vertical) {
    ctx.fillStyle = "rgba(0,0,0,0.45)";
    ctx.fillRect(0, 0, w, h * 0.16);
  }

  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  const accent = opts.accent;
  const lineH = (fs: number) => fs * 1.32;

  const setShadow = (dx: number, dy: number, alpha: number, blur = 0) => {
    ctx.shadowColor = `rgba(0,0,0,${alpha})`;
    ctx.shadowBlur = blur;
    ctx.shadowOffsetX = dx;
    ctx.shadowOffsetY = dy;
  };
  const clearShadow = () => {
    ctx.shadowColor = "transparent";
    ctx.shadowBlur = 0;
    ctx.shadowOffsetX = 0;
    ctx.shadowOffsetY = 0;
  };
  const roundRect = (x: number, y: number, ww: number, hh: number, rr: number) => {
    ctx.beginPath();
    ctx.moveTo(x + rr, y);
    ctx.arcTo(x + ww, y, x + ww, y + hh, rr);
    ctx.arcTo(x + ww, y + hh, x, y + hh, rr);
    ctx.arcTo(x, y + hh, x, y, rr);
    ctx.arcTo(x, y, x + ww, y, rr);
    ctx.closePath();
  };

  type Layer = {
    kind: "title" | "part";
    lines: string[];
    fs: number;
    pos: { x: number; y: number };
    style: FrameStyle;
  };
  const layers: Layer[] = [
    { kind: "title", lines: opts.titleLines, fs: opts.titleFontSize, pos: opts.titlePos, style: opts.titleStyle },
    { kind: "part", lines: opts.partLines, fs: opts.partFontSize, pos: opts.partPos, style: opts.partStyle },
  ];

  for (const layer of layers) {
    const fs = layer.fs;
    ctx.font = `700 ${fs}px "${fontFamily}", sans-serif`;
    const isTitle = layer.kind === "title";
    const color = isTitle ? opts.titleColor : accent;
    const n = layer.lines.length;
    const lineHpx = lineH(fs);
    // ribbon bands follow the title position (mirror of CinematicRibbon)
    if (layer.style === "cinematicRibbon" && isTitle) {
      const bandH = vertical ? h * 0.215 : h * 0.26;
      const bandY = Math.max(0, layer.pos.y * h - bandH / 2);
      ctx.fillStyle = "rgba(0,0,0,0.72)";
      ctx.fillRect(0, bandY, w, bandH);
      ctx.save();
      ctx.globalAlpha = 0.65;
      ctx.strokeStyle = accent;
      ctx.lineWidth = 2;
      ctx.strokeRect(0, bandY, w, bandH);
      ctx.restore();
    }
    // v1.12.0: box menutup SELURUH blok baris (mirror drawtext box=blok)
    const blockTw = Math.max(...layer.lines.map((l) => ctx.measureText(l).width), 1);
    const blockH = n * lineHpx;
    const blockTop = layer.pos.y * h - blockH / 2;
    layer.lines.forEach((line, i) => {
      const y = layer.pos.y * h + (i - (n - 1) / 2) * lineHpx;
      const cxp = layer.pos.x * w;
      const tw = ctx.measureText(line).width;
      const th = fs * 1.15;
      // per-layer frame styles (mirror of layer_filters per style)
      if (layer.style === "glassBox") {
        if (isTitle) {
          const bw = Math.round(fs * 0.55);
          roundRect(cxp - blockTw / 2 - bw, blockTop - bw * 0.4, blockTw + 2 * bw, blockH + bw * 0.8, 12);
          ctx.fillStyle = "rgba(255,255,255,0.16)";
          ctx.fill();
          ctx.strokeStyle = "rgba(255,255,255,0.30)";
          ctx.lineWidth = 1;
          ctx.stroke();
        } else {
          roundRect(cxp - blockTw / 2 - 12, blockTop - 8, blockTw + 24, blockH + 16, 8);
          ctx.fillStyle = "rgba(0,0,0,0.42)";
          ctx.fill();
          ctx.strokeStyle = "rgba(255,255,255,0.40)";
          ctx.lineWidth = 1;
          ctx.stroke();
        }
      } else if (layer.style === "pillBadge") {
        const bw = Math.max(8, Math.round(fs * 0.42));
        roundRect(cxp - blockTw / 2 - bw, blockTop - bw * 0.35, blockTw + 2 * bw, blockH + bw * 0.7, (blockH + bw * 0.7) / 2);
        ctx.fillStyle = accent;
        ctx.fill();
      } else if (layer.style === "cinematicRibbon" && !isTitle) {
        roundRect(cxp - blockTw / 2 - 10, blockTop - 6, blockTw + 20, blockH + 12, 6);
        ctx.fillStyle = "rgba(0,0,0,0.55)";
        ctx.fill();
      }
      // text passes (mirror of drawtext pass order)
      if (layer.style === "neonBorder") {
        setShadow(0, 0, 0, fs * 0.5);
        ctx.fillStyle = accent;
        ctx.fillText(line, cxp, y);
        clearShadow();
        ctx.strokeStyle = accent;
        ctx.lineWidth = Math.max(2, fs * 0.06);
        ctx.strokeText(line, cxp, y);
        ctx.fillStyle = isTitle ? opts.titleColor : color;
        ctx.fillText(line, cxp, y);
      } else if (layer.style === "cleanShadow") {
        setShadow(...(isTitle ? [4, 4, 0.85] : [2, 2, 0.8]) as [number, number, number]);
        ctx.fillStyle = color;
        ctx.fillText(line, cxp, y);
        clearShadow();
      } else if (layer.style === "cinematicRibbon" && isTitle) {
        setShadow(1, 1, 0.6);
        ctx.fillStyle = color;
        ctx.fillText(line, cxp, y);
        clearShadow();
      } else if (layer.style === "pillBadge") {
        ctx.fillStyle = "#0B0B0F";
        ctx.fillText(line, cxp, y);
      } else if (layer.style === "none") {
        setShadow(...(isTitle ? [3, 3, 0.65] : [2, 2, 0.65]) as [number, number, number]);
        ctx.fillStyle = color;
        ctx.fillText(line, cxp, y);
        clearShadow();
      } else {
        // glassBox: plain colored text on the box drawn above
        ctx.fillStyle = color;
        ctx.fillText(line, cxp, y);
      }
      // remember bbox for dragging (multi-line: merge into one box)
      const pad = layer.style === "glassBox" ? Math.round(fs * 0.55) + 4 : 10;
      const lineBox = { x: cxp - tw / 2 - pad, y: y - th / 2 - 8, w: tw + 2 * pad, h: th + 16 };
      const cur = bboxes[layer.kind];
      if (cur) {
        const x0 = Math.min(cur.x, lineBox.x);
        const y0 = Math.min(cur.y, lineBox.y);
        const x1 = Math.max(cur.x + cur.w, lineBox.x + lineBox.w);
        const y1 = Math.max(cur.y + cur.h, lineBox.y + lineBox.h);
        bboxes[layer.kind] = { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
      } else {
        bboxes[layer.kind] = lineBox;
      }
    });
  }

  // drag highlight
  if (opts.highlight) {
    const b = bboxes[opts.highlight];
    if (b) {
      ctx.save();
      ctx.setLineDash([6, 4]);
      ctx.strokeStyle = "rgba(129,140,248,0.9)";
      ctx.lineWidth = 2;
      ctx.strokeRect(b.x, b.y, b.w, b.h);
      ctx.restore();
    }
  }

  if (opts.fadeInOut) {
    const fade = ctx.createLinearGradient(0, 0, 0, h);
    fade.addColorStop(0, "rgba(0,0,0,0.55)");
    fade.addColorStop(0.08, "rgba(0,0,0,0)");
    fade.addColorStop(0.92, "rgba(0,0,0,0)");
    fade.addColorStop(1, "rgba(0,0,0,0.55)");
    ctx.fillStyle = fade;
    ctx.fillRect(0, 0, w, h);
  }
}

function drawSafeZone(ctx: CanvasRenderingContext2D, w: number, h: number, zone: keyof typeof SAFE_ZONES) {
  const z = SAFE_ZONES[zone];
  const sy = h / 1920;
  const sx = w / 1080;
  const x = z.side * sx;
  const y = z.top * sy;
  const ww = w - 2 * z.side * sx;
  const hh = h - (z.top + z.bottom) * sy;
  ctx.save();
  ctx.strokeStyle = "rgba(52,211,153,0.85)";
  ctx.setLineDash([6, 5]);
  ctx.lineWidth = 2;
  ctx.strokeRect(x, y, ww, hh);
  ctx.setLineDash([]);
  ctx.fillStyle = "rgba(52,211,153,0.9)";
  ctx.font = '600 16px "Inter", sans-serif';
  ctx.textAlign = "left";
  ctx.fillText(`${z.label} safe zone`, x + 8, y + 22);
  ctx.restore();
}

export function CenterCanvas() {
  const { settings, fonts, selectedVideoId, videos, showSafeZone, safeZone, setSafeZone, toggleSafeZone, setPoster, setSettings } = useStore();
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const bboxesRef = useRef<{ title: Rect | null; part: Rect | null }>({ title: null, part: null });
  const dragRef = useRef<"title" | "part" | null>(null);
  const hoverRef = useRef<"title" | "part" | null>(null);
  const [playing, setPlaying] = useState(false);
  const bgVideoRef = useRef<HTMLVideoElement | null>(null);
  const loadedFonts = useFontLoader();
  const rafRef = useRef<number>(0);

  const selected = videos.find((v) => v.id === selectedVideoId) ?? videos[0];
  const preset = PRESETS.find((p) => p.id === settings.preset) ?? PRESETS[0];
  const dims = useMemo(
    () => computeTargetDims(settings.aspect, preset.targetHeight, selected?.width ?? 1920, selected?.height ?? 1080),
    [settings.aspect, preset.targetHeight, selected],
  );
  const vertical = dims.vertical;

  const font = fonts.find((f) => f.fileName === settings.poster.fontFile) ?? fonts[0];
  const family = (font?.fileName ?? "Inter").replace(/\.(ttf|otf)$/i, "");
  const fontFamily = loadedFonts.has(family) ? family : "Inter";

  const title = settings.poster.titleOverride.trim() || selected?.title || "Judul Video Contoh";
  const partLabel = `${settings.poster.partLabelPrefix.trim().toUpperCase() || "PART"} 01`;

  // auto-fit mirror of plan_part(): fit against REAL render dims, then scale
  const fit = useMemo(() => {
    const sizes = posterFontSizes(vertical, dims.h);
    const fittedTitle = fitPosterText(title, dims.w * 0.88, sizes.title, /* min */ Math.max(14, Math.min(40, Math.round(dims.h * 0.018))));
    const fittedPart = fitPosterText(partLabel, dims.w * 0.62, sizes.part, Math.max(11, Math.min(40, Math.round(dims.h * 0.014))));
    return { title: fittedTitle, part: fittedPart };
  }, [title, partLabel, vertical, dims.w, dims.h]);

  // v1.10.0: layout frame komposit (mirror build_video_frame_plan) —
  // persentase di sini SAMA dengan piksel render di ffmpeg_builder
  const vframe = useMemo(() => {
    if (settings.videoFrameStyle < 6) return null; // v1.11.0: 6..11 = komposit
    if (!settings.poster.enabled) return null;
    // palet & posisi badge per style komposit (mirror plan_part di Rust)
    const st = settings.videoFrameStyle - 6; // 1..5 palet lama, 6 emerald
    // v1.13.0: PART selalu di bawah (semua style komposit)
    const badgeOnBottomSt = settings.videoFrameStyle >= 6;
    const hasTitle = settings.videoTitleText && title.trim().length > 0;
    const hasBadge = settings.videoPartBadge && partLabel.trim().length > 0;
    const unit = (s2: string, fs: number) => textEmWidth(s2) * 1.1 * fs;
    const w = dims.w;
    const h = dims.h;
    // v1.11.0: LEBAR manual — teks di-fit ke lebar frame pilihan user
    const wPct = settings.videoFrameWidthPct;
    const hPct = settings.videoFrameHeightPct;
    const targetW = wPct > 0 ? Math.min(w * 0.95, Math.max(w * 0.2, (w * wPct) / 100)) : w * 0.7;
    // v1.13.0: font ikut MEMBESAR saat frame dilebarkan (mirror Rust)
    const baseFs = Math.min(150, Math.max(22, h * 0.05, targetW * 0.105));
    // v1.11.1: TINGGI manual — font menyesuaikan lebar DAN tinggi frame
    const targetH = hPct > 0 ? Math.min(h * 0.9, Math.max(h * 0.05, (h * hPct) / 100)) : 0;
    const padMin = Math.max(6, h * 0.008);
    const maxHFit = targetH > 0 ? Math.max(h * 0.04, targetH - 2 * padMin) : null;
    const fitMaxW = Math.max(w * 0.12, targetW - 2 * w * 0.045);
    // fit sampai 4 baris TANPA pemotongan (mirror fit_video_title_real)
    let tfs = baseFs;
    let lines: string[] | null = null;
    const wrap = (fs: number, maxLines: number): string[] | null => {
      const words = title.split(/\s+/).filter(Boolean);
      if (words.length === 0) return [title.trim()];
      const out: string[] = [];
      let cur = "";
      for (const wd of words) {
        const cand = cur ? `${cur} ${wd}` : wd;
        if (unit(cand, fs) <= fitMaxW) {
          cur = cand;
        } else {
          if (cur) out.push(cur);
          if (unit(wd, fs) > fitMaxW) {
            let piece = "";
            for (const ch of wd) {
              const c2 = piece + ch;
              if (!piece || unit(c2, fs) <= fitMaxW) piece = c2;
              else {
                out.push(piece);
                piece = ch;
              }
            }
            cur = piece;
          } else cur = wd;
        }
        if (out.length > maxLines) return null;
      }
      if (cur) out.push(cur);
      return out.length > maxLines ? null : out;
    };
    while (tfs >= 12) {
      lines = wrap(tfs, 4);
      if (lines && (!maxHFit || lines.length * tfs * 1.17 + (lines.length - 1) * Math.max(2, tfs * 0.28) <= maxHFit)) break;
      lines = null;
      tfs -= 1;
    }
    if (!lines) lines = wrap(12, 7) ?? [title.trim()];
    tfs = Math.max(12, Math.round(tfs));
    const ls = Math.max(2, Math.round(tfs * 0.28));
    const n = lines.length;
    const blockW = Math.max(1, ...lines.map((l) => unit(l, tfs)));
    const lineH = tfs * 1.17; // tinggi baris nyata (mirror 1.17em freetype)
    const blockH = n * lineH + (n - 1) * ls;
    // v1.13.0: badge ikut ukuran font judul (mirror Rust)
    const bfs = Math.max(12, Math.min(44, tfs * 0.42));
    const bw = hasBadge ? Math.min(w * 0.6, Math.max(110, unit(partLabel, bfs) + 2 * bfs * 0.85)) : 0;
    const bh = hasBadge ? bfs * 1.85 : 0;
    // v1.11.0 FIX: badge tidak menutupi judul — pad sisi badge > penetrasi
    const badgeClear = hasBadge ? bh * 1.05 + 10 : 0; // mirror v1.11.1
    const padTop = hasBadge && !badgeOnBottomSt ? Math.max(tfs * 0.62, badgeClear) : tfs * 0.62;
    const padBot = hasBadge && badgeOnBottomSt ? Math.max(tfs * 0.62, badgeClear) : tfs * 0.62;
    const mainW = hasTitle
      ? wPct > 0
        ? targetW
        : Math.min(w * 0.92, Math.max(w * 0.3, blockW + 2 * w * 0.045))
      : 0;
    const mainHAuto = Math.max(blockH + padTop + padBot, tfs * 1.9);
    const mainH = hasTitle
      ? targetH > 0
        ? Math.max(targetH, blockH + 2 * padMin) // manual dipakai; min konten
        : mainHAuto
      : 0;
    const glow = Math.max(w * 0.02, 10);
    const margin = glow + 4;
    const badgeOnBottom = badgeOnBottomSt;
    const overhang = hasBadge ? bh / 2 + 2 : 0;
    const pngW = Math.ceil(Math.max(mainW, bw) + 2 * margin);
    const mainTop = margin + (hasBadge && !badgeOnBottom ? overhang : 0);
    const pngH = Math.ceil(2 * margin + mainH + overhang);
    const badgeCy = !hasBadge ? 0 : hasTitle ? (badgeOnBottom ? mainTop + mainH : mainTop) : margin + bh / 2;
    return {
      lines: hasTitle ? lines : [],
      tfs, ls, bfs,
      mainW, mainH, mainTop,
      bw, bh,
      badgeCy: badgeCy,
      badgeOnBottom,
      hasTitle, hasBadge,
      pngW, pngH,
      titleTop: mainTop + mainH / 2 - blockH / 2, // v1.11.1: center vertikal
      lineH,
      glow,
    };
  }, [settings.videoFrameStyle, settings.videoFrameWidthPct, settings.videoFrameHeightPct, settings.poster.enabled, settings.videoTitleText, settings.videoPartBadge, title, partLabel, dims.w, dims.h]);

  useEffect(() => {
    setPlaying(false);
  }, [selectedVideoId]);

  const cw = vertical ? 720 : 1280;
  const ch = vertical ? 1280 : 720;
  const scale = cw / dims.w; // canvas px per render px

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    canvas.width = cw;
    canvas.height = ch;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const start = performance.now();
    const render = (now: number) => {
      const t = (now - start) / 1000;
      ctx.clearRect(0, 0, cw, ch);
      drawPoster(
        ctx,
        cw,
        ch,
        t,
        {
          vertical,
          titleStyle: settings.poster.titleFrameStyle,
          partStyle: settings.poster.frameStyle,
          fontFamily,
          titleLines: fit.title.lines,
          titleFontSize: Math.max(6, fit.title.fontSize * scale),
          partLines: fit.part.lines,
          partFontSize: Math.max(6, fit.part.fontSize * scale),
          titlePos: { x: clampPos(settings.poster.titlePosX), y: clampPos(settings.poster.titlePosY) },
          partPos: { x: clampPos(settings.poster.partPosX), y: clampPos(settings.poster.partPosY) },
          accent: settings.poster.accentColor,
          titleColor: settings.poster.titleColor,
          kenBurns: settings.poster.kenBurns,
          posterDur: settings.poster.durationSec,
          fadeInOut: settings.fadeInOut,
          highlight: dragRef.current ?? hoverRef.current,
        },
        bboxesRef.current,
      );
      if (vertical && showSafeZone) {
        drawSafeZone(ctx, cw, ch, safeZone);
      }
      rafRef.current = requestAnimationFrame(render);
    };
    rafRef.current = requestAnimationFrame(render);
    return () => cancelAnimationFrame(rafRef.current);
  }, [vertical, cw, ch, scale, fontFamily, fit, settings.poster, settings.fadeInOut, showSafeZone, safeZone]);

  // ----- drag title / part labels (bug #4) -----
  const toCanvas = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current!;
    const rect = canvas.getBoundingClientRect();
    return {
      x: ((e.clientX - rect.left) / rect.width) * canvas.width,
      y: ((e.clientY - rect.top) / rect.height) * canvas.height,
    };
  };
  const hitTest = (px: number, py: number): "title" | "part" | null => {
    const inside = (b: Rect | null) => b && px >= b.x && px <= b.x + b.w && py >= b.y && py <= b.y + b.h;
    if (inside(bboxesRef.current.part)) return "part";
    if (inside(bboxesRef.current.title)) return "title";
    return null;
  };
  const onPointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const { x, y } = toCanvas(e);
    const target = hitTest(x, y);
    if (!target) return;
    dragRef.current = target;
    e.currentTarget.setPointerCapture(e.pointerId);
    setPoster(
      target === "title"
        ? { titlePosX: clampPos(x / cw), titlePosY: clampPos(y / ch) }
        : { partPosX: clampPos(x / cw), partPosY: clampPos(y / ch) },
    );
  };
  const onPointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const { x, y } = toCanvas(e);
    if (dragRef.current) {
      setPoster(
        dragRef.current === "title"
          ? { titlePosX: clampPos(x / cw), titlePosY: clampPos(y / ch) }
          : { partPosX: clampPos(x / cw), partPosY: clampPos(y / ch) },
      );
    } else {
      hoverRef.current = hitTest(x, y);
      e.currentTarget.style.cursor = hoverRef.current ? "grab" : "default";
    }
  };
  const onPointerUp = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (dragRef.current) {
      try { e.currentTarget.releasePointerCapture(e.pointerId); } catch { /* already released */ }
    }
    dragRef.current = null;
  };

  // ----- drag posisi judul / badge DI DALAM video (v1.9.0) -----
  const frameRef = useRef<HTMLDivElement>(null);
  const vDragRef = useRef<"vtitle" | "vpart" | "vframe" | null>(null);
  const vDragTo = (kind: "vtitle" | "vpart" | "vframe", clientX: number, clientY: number) => {
    const r = frameRef.current?.getBoundingClientRect();
    if (!r || r.width === 0) return;
    const fx = clampPos((clientX - r.left) / r.width);
    const fy = clampPos((clientY - r.top) / r.height);
    setSettings(
      kind === "vtitle"
        ? { videoTitlePos: [fx, fy] }
        : kind === "vpart"
          ? { videoPartPos: [fx, fy] }
          : { videoFramePos: [fx, fy] },
    );
  };
  const startVDrag = (kind: "vtitle" | "vpart" | "vframe", e: React.PointerEvent<HTMLDivElement>) => {
    e.stopPropagation();
    vDragRef.current = kind;
    e.currentTarget.setPointerCapture(e.pointerId);
    vDragTo(kind, e.clientX, e.clientY);
  };
  const moveVDrag = (e: React.PointerEvent<HTMLDivElement>) => {
    if (vDragRef.current) vDragTo(vDragRef.current, e.clientX, e.clientY);
  };
  const endVDrag = (e: React.PointerEvent<HTMLDivElement>) => {
    if (vDragRef.current) {
      try { e.currentTarget.releasePointerCapture(e.pointerId); } catch { /* already released */ }
    }
    vDragRef.current = null;
  };

  const videoUrl = selected && IS_TAURI ? ipc.videoPreviewUrl(selected.path) : "";

  return (
    <section className="flex min-w-0 flex-1 flex-col gap-3 bg-gradient-to-b from-ink-950 to-ink-900 p-3">
      <CollapseSection
        title="Live Preview — Cover / Poster Intro"
        icon={<MonitorPlay size={14} />}
        right={
          <div className="flex items-center gap-1.5">
            <span className="chip bg-white/[0.06] text-zinc-300">
              {dims.w}×{dims.h}
            </span>
            <span className="chip bg-indigo-500/20 text-indigo-300">
              {preset.short}
            </span>
          </div>
        }
      >
        <div className="flex flex-wrap items-center gap-2 pb-1">
          <div className="w-44">
            <Segmented
              options={[
                { value: "original", label: "16:9 Original" },
                { value: "verticalBlur", label: "9:16 Blur BG" },
                { value: "verticalFill", label: "9:16 Fill" },
              ]}
              value={settings.aspect}
              onChange={(v) => {
                setSettings({ aspect: v });
                // reset text positions to the new composition's defaults
                const d = defaultPosterPositions(v === "verticalBlur" || v === "verticalFill");
                setPoster({ titlePosX: d.title.x, titlePosY: d.title.y, partPosX: d.part.x, partPosY: d.part.y });
              }}
            />
          </div>
          <div className={vertical ? "w-64" : "pointer-events-none w-64 opacity-40"}>
            <Segmented
              size="sm"
              options={[
                { value: "tiktok", label: "TikTok" },
                { value: "reels", label: "Reels" },
                { value: "shorts", label: "Shorts" },
              ]}
              value={safeZone}
              onChange={(v) => setSafeZone(v)}
            />
          </div>
          <div className={settings.aspect === "verticalFill" ? "w-56" : "pointer-events-none w-56 opacity-40"}>
            <label className="block text-[11px] font-medium text-zinc-400">
              Pusat Zoom (Kiri ↔ Kanan) — {Math.round(settings.cropFocusX)}%
            </label>
            <input
              type="range"
              min={0}
              max={100}
              step={1}
              value={settings.cropFocusX}
              onChange={(e) => setSettings({ cropFocusX: Number(e.target.value) })}
              className="mt-1 w-full accent-indigo-400"
            />
          </div>
          <div className="w-56">
            <Toggle checked={showSafeZone} onChange={toggleSafeZone} label="Safe-zone overlay" desc="Area aman teks/tombol" />
          </div>
          <div className="w-52">
            <Toggle
              checked={settings.poster.kenBurns}
              onChange={(v) => setPoster({ kenBurns: v })}
              label="Ken Burns / Slow Zoom"
              desc="zoompan filter"
            />
          </div>
          {IS_TAURI && selected && videoUrl && (
            <button
              type="button"
              className={`chip ${playing ? "bg-emerald-500/20 text-emerald-200" : "bg-indigo-500/20 text-indigo-200"}`}
              onClick={() => setPlaying((p) => !p)}
              title={vertical ? "Putar video sumber DI DALAM frame 9:16 (crop mengikuti slider)" : "Putar video sumber di dalam aplikasi (bug #2)"}
            >
              {playing ? <ImageIcon size={11} /> : <Play size={11} />}
              {playing ? "Poster Preview" : "Putar Video"}
            </button>
          )}
        </div>

        <div className="relative mt-2 flex items-center justify-center rounded-xl border border-white/[0.05] bg-black/40 p-4">
          {playing && videoUrl && vertical ? (
            // v1.7.0: REAL video playing INSIDE the 9:16 frame.
            // Fill mode mirrors the ffmpeg crop exactly (cover + horizontal
            // window at the focal %) — sliding the zoom slider moves the crop
            // window LIVE. Blur mode mirrors the ffmpeg blur-background graph.
            <div
              ref={frameRef}
              className="relative overflow-hidden rounded-lg shadow-panel [container-type:size]"
              style={{ aspectRatio: "9 / 16", height: "min(430px, 62vh)" }}
            >
              {settings.aspect === "verticalFill" ? (
                <video
                  key={selected?.id}
                  src={videoUrl}
                  controls
                  autoPlay
                  loop
                  className="absolute inset-0 h-full w-full bg-black"
                  style={{ objectFit: "cover", objectPosition: `${Math.min(100, Math.max(0, settings.cropFocusX))}% 50%` }}
                />
              ) : (
                <>
                  <video
                    ref={bgVideoRef}
                    key={selected?.id}
                    src={videoUrl}
                    autoPlay
                    loop
                    muted
                    playsInline
                    className="absolute inset-0 h-full w-full"
                    style={{ objectFit: "cover", filter: "blur(24px) brightness(0.85)", transform: "scale(1.15)" }}
                  />
                  <video
                    key={`${selected?.id}-fg`}
                    src={videoUrl}
                    controls
                    autoPlay
                    loop
                    className="absolute inset-0 h-full w-full bg-black"
                    style={{ objectFit: "contain" }}
                    onTimeUpdate={(e) => {
                      const bg = bgVideoRef.current;
                      if (bg && Math.abs(bg.currentTime - e.currentTarget.currentTime) > 0.35) {
                        bg.currentTime = e.currentTarget.currentTime;
                      }
                    }}
                  />
                </>
              )}
              {/* v1.10.0: FRAME KOMPOSIT (style 1..5) — judul di dalam box
                  neon besar + badge PART di kotak kecil nempel di tepi frame,
                  satu unit draggable (persis gambar referensi user) */}
              {settings.poster.enabled && vframe && (settings.videoTitleText || settings.videoPartBadge) && (
                <div
                  className="absolute z-10 cursor-grab select-none touch-none active:cursor-grabbing"
                  style={{
                    left: `${clampPos(settings.videoFramePos[0]) * 100}%`,
                    top: `${clampPos(settings.videoFramePos[1]) * 100}%`,
                    width: `${(vframe.pngW / dims.w) * 100}%`,
                    height: `${(vframe.pngH / dims.h) * 100}%`,
                    transform: "translate(-50%, -50%)",
                  }}
                  title="Geser untuk memindahkan frame (judul + part)"
                  onPointerDown={(e) => startVDrag("vframe", e)}
                  onPointerMove={moveVDrag}
                  onPointerUp={endVDrag}
                >
                  {(() => {
                    const cs = videoCompositeColors(settings.videoFrameStyle, settings.poster.accentColor);
                    const cq = (v: number) => `${(v / dims.h) * 100}cqh`;
                    return (
                      <>
                        {vframe.hasTitle && (
                          <div
                            className="absolute flex flex-col items-center text-center"
                            style={{
                              left: "50%",
                              top: `${(vframe.titleTop / vframe.pngH) * 100}%`,
                              width: `${(vframe.mainW / vframe.pngW) * 100}%`,
                              height: `${(vframe.mainH / vframe.pngH) * 100}%`,
                              transform: "translate(-50%, 0)",
                              background: "rgba(8,10,24,0.45)",
                              lineHeight: `${vframe.lineH}px`,
                              border: `${cq(2)} solid ${cs.frame}`,
                              borderRadius: cq(Math.max(12, Math.min(30, vframe.mainH * 0.12))),
                              boxShadow: `0 0 ${cq(vframe.glow * 0.8)} ${cs.frame}66, 0 0 ${cq(vframe.glow * 1.6)} ${cs.frame}33`,
                              ...(cs.frame2
                                ? { outline: `${cq(1.6)} solid ${cs.frame2}`, outlineOffset: cq(4) }
                                : {}),
                            }}
                          >
                            {vframe.lines.map((line, i) => (
                              <span
                                key={i}
                                className="text-center whitespace-nowrap"
                                style={{
                                  fontSize: cq(vframe.tfs),
                                  lineHeight: 1.28,
                                  color: "#fff",
                                  textShadow: "0 1px 2px rgba(0,0,0,0.6)",
                                  maxWidth: "92%",
                                }}
                              >
                                {line}
                              </span>
                            ))}
                          </div>
                        )}
                        {vframe.hasBadge && (
                          <div
                            className="absolute whitespace-nowrap font-bold"
                            style={{
                              left: "50%",
                              top: `${(vframe.badgeCy / vframe.pngH) * 100}%`,
                              transform: "translate(-50%, -50%)",
                              fontSize: cq(vframe.bfs),
                              background: cs.badgeFill,
                              color: cs.badgeText,
                              border: `${cq(1.5)} solid ${cs.badgeStroke}`,
                              borderRadius: vframe.badgeOnBottom ? cq(3) : cq(vframe.bh * 0.24),
                              boxShadow: `0 0 ${cq(vframe.bfs * 0.9)} ${cs.badgeGlow}`,
                              padding: `${cq(vframe.bfs * 0.42)} ${cq(vframe.bfs * 0.85)}`,
                              textShadow: cs.badgeText === "#fff" ? "0 0 4px rgba(0,0,0,0.5)" : "none",
                            }}
                          >
                            {partLabel}
                          </div>
                        )}
                      </>
                    );
                  })()}
                </div>
              )}
              {/* v1.9.0: style 0 (polos) — judul & badge terpisah, draggable */}
              {settings.poster.enabled && settings.videoFrameStyle <= 5 && settings.videoPartBadge && (
                <div
                  className="absolute z-10 cursor-grab select-none whitespace-nowrap touch-none active:cursor-grabbing"
                  style={{
                    left: `${clampPos(settings.videoPartPos[0]) * 100}%`,
                    top: `${clampPos(settings.videoPartPos[1]) * 100}%`,
                    transform: "translate(-50%, -50%)",
                    fontSize: `${(fit.part.fontSize / dims.h) * 100}cqh`,
                    fontWeight: 700,
                    padding: "0.22em 0.55em",
                    ...videoBadgeStyle(settings.videoFrameStyle, settings.poster.accentColor),
                  }}
                  title="Geser untuk memindahkan badge PART"
                  onPointerDown={(e) => startVDrag("vpart", e)}
                  onPointerMove={moveVDrag}
                  onPointerUp={endVDrag}
                >
                  {fit.part.lines.join(" ")}
                </div>
              )}
              {settings.poster.enabled && settings.videoFrameStyle <= 5 && settings.videoTitleText && (
                <div
                  className="absolute z-10 flex max-w-[94%] -translate-x-1/2 -translate-y-1/2 cursor-grab select-none touch-none flex-col items-center active:cursor-grabbing"
                  style={{
                    left: `${clampPos(settings.videoTitlePos[0]) * 100}%`,
                    top: `${clampPos(settings.videoTitlePos[1]) * 100}%`,
                    gap: `${((fit.title.fontSize * 0.28) / dims.h) * 100}cqh`,
                  }}
                  title="Geser untuk memindahkan judul"
                  onPointerDown={(e) => startVDrag("vtitle", e)}
                  onPointerMove={moveVDrag}
                  onPointerUp={endVDrag}
                >
                  {fit.title.lines.map((line, i) => (
                    <span
                      key={i}
                      className="text-center whitespace-nowrap"
                      style={{
                        fontSize: `${(fit.title.fontSize / dims.h) * 100}cqh`,
                        lineHeight: 1.28,
                        padding: "0.14em 0.45em",
                        ...videoTitleStyle(settings.videoFrameStyle, settings.poster.titleColor),
                      }}
                    >
                      {line}
                    </span>
                  ))}
                </div>
              )}
              <div className="pointer-events-none absolute left-2 top-2 z-10">
                <span className="chip bg-black/75 text-indigo-200">
                  {settings.aspect === "verticalFill"
                    ? `Fokus ${Math.round(settings.cropFocusX)}% — pratinjau langsung`
                    : "9:16 Blur BG — pratinjau langsung"}
                </span>
              </div>
            </div>
          ) : playing && videoUrl ? (
            <video
              key={selected?.id}
              src={videoUrl}
              controls
              autoPlay
              className="max-h-[430px] w-auto rounded-lg shadow-panel"
              style={{ maxWidth: "100%", height: "auto" }}
            />
          ) : (
            <canvas
              ref={canvasRef}
              className="max-h-[430px] w-auto touch-none rounded-lg shadow-panel"
              style={{ maxWidth: "100%", height: "auto" }}
              onPointerDown={onPointerDown}
              onPointerMove={onPointerMove}
              onPointerUp={onPointerUp}
              onPointerLeave={() => (hoverRef.current = null)}
            />
          )}
          <div className="pointer-events-none absolute bottom-2 left-1/2 flex -translate-x-1/2 items-center gap-1.5">
            <span className="chip bg-black/70 text-indigo-200">
              <Smartphone size={11} /> Cover {settings.poster.durationSec}s
            </span>
            <span className="chip bg-black/70 text-emerald-300">
              <Sparkles size={11} /> {settings.poster.transition}
            </span>
            {!playing && (
              <span className="chip bg-black/70 text-zinc-300">
                <ShieldCheck size={11} /> seret judul/part untuk menggeser
              </span>
            )}
          </div>
        </div>
      </CollapseSection>
    </section>
  );
}

// v1.10.0: warna frame KOMPOSIT per style — sinkron dengan frame_palette
// (poster_generator.rs) dan videoCompositeLayers.
function videoCompositeColors(style: number, accent: string) {
  switch (style) {
    case 6:
      return { frame: "#34D399", frame2: null, badgeFill: "#34D399", badgeStroke: "#fff", badgeGlow: "rgba(16,185,129,0.65)", badgeText: "#0B0B0F" };
    case 1:
      return { frame: "#22D3EE", frame2: null as string | null, badgeFill: "#22D3EE", badgeStroke: "#fff", badgeGlow: "rgba(232,121,249,0.65)", badgeText: "#0B0B0F" };
    case 2:
      return { frame: "#C084FC", frame2: null, badgeFill: "#EC4899", badgeStroke: "#fff", badgeGlow: "rgba(139,92,246,0.65)", badgeText: "#0B0B0F" };
    case 3:
      return { frame: "#3B82F6", frame2: null, badgeFill: "#EC4899", badgeStroke: "#fff", badgeGlow: "rgba(59,130,246,0.65)", badgeText: "#0B0B0F" };
    case 4:
      return { frame: "#22D3EE", frame2: "#F472B6" as string | null, badgeFill: "rgba(11,11,15,0.55)", badgeStroke: "#22D3EE", badgeGlow: "rgba(244,114,182,0.6)", badgeText: "#fff" };
    default:
      return { frame: "#F472B6", frame2: null, badgeFill: "rgba(11,11,15,0.85)", badgeStroke: accent, badgeGlow: "rgba(236,72,153,0.6)", badgeText: "#fff" };
  }
}

// v1.9.0: CSS mirror dari 6 style frame teks in-video (harus sinkron dengan
// video_title_filters / video_badge_filters di src-tauri ffmpeg_builder.rs).
function videoTitleStyle(style: number, fallbackColor: string): React.CSSProperties {
  switch (style) {
    case 1:
      return {
        color: "#fff", background: "rgba(11,11,15,0.35)",
        border: "1.5px solid rgba(103,232,249,0.85)", borderRadius: 6,
        textShadow: "0 0 4px #22D3EE, 0 0 12px #22D3EE, 0 0 24px rgba(34,211,238,0.7)",
        boxShadow: "0 0 12px rgba(34,211,238,0.35)",
      };
    case 2:
      return {
        color: "#fff", background: "rgba(11,11,15,0.35)",
        border: "1.5px solid rgba(233,213,255,0.85)", borderRadius: 6,
        textShadow: "0 0 4px #C084FC, 0 0 12px #C084FC, 0 0 24px rgba(192,132,252,0.7)",
        boxShadow: "0 0 12px rgba(192,132,252,0.35)",
      };
    case 3:
      return {
        color: "#fff", background: "rgba(11,11,15,0.35)",
        border: "1.5px solid rgba(147,197,253,0.85)", borderRadius: 6,
        textShadow: "0 0 4px #3B82F6, 0 0 12px #3B82F6, 0 0 24px rgba(59,130,246,0.7)",
        boxShadow: "0 0 12px rgba(59,130,246,0.35)",
      };
    case 4:
      return {
        color: "#fff", background: "rgba(11,11,15,0.4)",
        border: "2px solid rgba(34,211,238,0.95)", outline: "2px solid rgba(244,114,182,0.95)",
        outlineOffset: 3, borderRadius: 4, textShadow: "0 1px 2px rgba(0,0,0,0.8)",
      };
    case 5:
      return {
        color: "#fff", background: "transparent",
        textShadow: "0 0 5px #EC4899, 0 0 14px #EC4899, 0 6px 0 rgba(244,114,182,0.75)",
      };
    default:
      return { color: fallbackColor, background: "rgba(0,0,0,0.45)", borderRadius: 4, textShadow: "1px 1px 2px rgba(0,0,0,0.6)" };
  }
}

function videoBadgeStyle(style: number, accent: string): React.CSSProperties {
  switch (style) {
    case 1:
      return { background: "#22D3EE", color: "#0B0B0F", border: "2px solid rgba(255,255,255,0.9)", borderRadius: 6, boxShadow: "0 0 14px rgba(232,121,249,0.6)" };
    case 2:
      return { background: "#EC4899", color: "#0B0B0F", border: "2px solid rgba(255,255,255,0.9)", borderRadius: 6, boxShadow: "0 0 14px rgba(139,92,246,0.6)" };
    case 3:
      return { background: "#EC4899", color: "#0B0B0F", border: "2px solid rgba(255,255,255,0.9)", borderRadius: 6, boxShadow: "0 0 14px rgba(59,130,246,0.6)" };
    case 4:
      return { background: "transparent", color: "#fff", border: "2px solid rgba(34,211,238,0.95)", outline: "1.5px solid rgba(244,114,182,0.95)", outlineOffset: 2, borderRadius: 4, textShadow: "0 1px 2px rgba(0,0,0,0.8)" };
    case 5:
      return { background: "rgba(11,11,15,0.85)", color: "#fff", border: `3px solid ${accent}`, borderRadius: 2, textShadow: "0 0 6px rgba(236,72,153,0.8)" };
    default:
      return { background: `${accent}EB`, color: "#0B0B0F", borderRadius: 6 };
  }
}
