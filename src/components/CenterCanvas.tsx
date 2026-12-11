/** CenterCanvas: live poster composition preview + safe-zone guides
 *  (TikTok / Reels / Shorts) + aspect ratio toggle (16:9 ↔ 9:16 auto-blur). */

import { useEffect, useMemo, useRef, useState } from "react";
import { useStore } from "../store";
import { ipc } from "../ipc";
import { PRESETS, computeTargetDims, type FrameStyle } from "../types";
import { CollapseSection, Segmented, Toggle } from "./ui";
import { MonitorPlay, Smartphone, ShieldCheck, Sparkles } from "lucide-react";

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

function drawPoster(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  t: number,
  opts: {
    vertical: boolean;
    style: FrameStyle;
    fontFamily: string;
    title: string;
    partLabel: string;
    accent: string;
    titleColor: string;
    kenBurns: boolean;
    posterDur: number;
    fadeInOut: boolean;
  },
) {
  const { vertical, style, fontFamily, title, partLabel, accent } = opts;

  // background: stylized video frame placeholder
  const zoom = opts.kenBurns ? 1 + 0.16 * (t % opts.posterDur) / opts.posterDur : 1.02;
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
  // faint "frame" texture
  ctx.strokeStyle = "rgba(255,255,255,0.05)";
  ctx.lineWidth = 2;
  for (let i = 1; i < 4; i++) {
    ctx.beginPath();
    ctx.moveTo((w * i) / 4, 0);
    ctx.lineTo((w * i) / 4, h);
    ctx.stroke();
  }
  // play triangle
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

  // 9:16 blurred background bar zones
  if (vertical) {
    ctx.fillStyle = "rgba(0,0,0,0.45)";
    ctx.fillRect(0, 0, w, h * 0.16);
  }

  const titleFont = Math.round(vertical ? h * 0.032 : h * 0.056);
  const partFont = Math.round(vertical ? h * 0.018 : h * 0.032);
  ctx.textAlign = "center";
  ctx.textBaseline = "alphabetic";

  const titleY = vertical ? h * 0.185 + titleFont : h * 0.72;
  const partY = vertical ? h * 0.115 + partFont : h * 0.60;
  const cxT = w / 2;

  ctx.font = `700 ${partFont}px "${fontFamily}", sans-serif`;
  const partW = ctx.measureText(partLabel).width;

  const drawTitle = (shadow: boolean) => {
    ctx.font = `700 ${titleFont}px "${fontFamily}", sans-serif`;
    if (shadow) {
      ctx.shadowColor = "rgba(0,0,0,0.85)";
      ctx.shadowBlur = Math.round(titleFont * 0.18);
      ctx.shadowOffsetX = 0;
      ctx.shadowOffsetY = Math.round(titleFont * 0.08);
    }
    ctx.fillStyle = opts.titleColor;
    ctx.fillText(title, cxT, titleY);
    ctx.shadowColor = "transparent";
    ctx.shadowBlur = 0;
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

  if (style === "glassBox") {
    ctx.font = `700 ${partFont}px "${fontFamily}", sans-serif`;
    roundRect(cxT - partW / 2 - 14, partY - partFont, partW + 28, partFont + 14, 8);
    ctx.fillStyle = "rgba(0,0,0,0.42)";
    ctx.fill();
    ctx.strokeStyle = "rgba(255,255,255,0.4)";
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.fillStyle = accent;
    ctx.fillText(partLabel, cxT, partY);

    ctx.font = `700 ${titleFont}px "${fontFamily}", sans-serif`;
    const tw = ctx.measureText(title).width;
    roundRect(cxT - tw / 2 - 22, titleY - titleFont, tw + 44, titleFont + 24, 12);
    ctx.fillStyle = "rgba(255,255,255,0.16)";
    ctx.fill();
    ctx.strokeStyle = "rgba(255,255,255,0.30)";
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.fillStyle = opts.titleColor;
    ctx.fillText(title, cxT, titleY);
  } else if (style === "neonBorder") {
    ctx.font = `700 ${titleFont}px "${fontFamily}", sans-serif`;
    ctx.shadowColor = accent;
    ctx.shadowBlur = titleFont * 0.5;
    ctx.fillStyle = accent;
    ctx.fillText(title, cxT, titleY);
    ctx.shadowBlur = 0;
    ctx.strokeStyle = accent;
    ctx.lineWidth = Math.max(2, titleFont * 0.06);
    ctx.strokeText(title, cxT, titleY);
    drawTitle(false);
    ctx.font = `700 ${partFont}px "${fontFamily}", sans-serif`;
    roundRect(cxT - partW / 2 - 12, partY - partFont, partW + 24, partFont + 14, 8);
    ctx.fillStyle = "rgba(0,0,0,0.55)";
    ctx.fill();
    ctx.strokeStyle = accent;
    ctx.lineWidth = 2;
    ctx.stroke();
    ctx.fillStyle = opts.titleColor;
    ctx.fillText(partLabel, cxT, partY);
  } else if (style === "cinematicRibbon") {
    const bandY = vertical ? h * 0.085 : h * 0.55;
    const bandH = vertical ? h * 0.215 : h * 0.26;
    ctx.fillStyle = "rgba(0,0,0,0.72)";
    ctx.fillRect(0, bandY, w, bandH);
    ctx.strokeStyle = accent;
    ctx.globalAlpha = 0.65;
    ctx.lineWidth = 2;
    ctx.strokeRect(0, bandY, w, bandH);
    ctx.globalAlpha = 1;
    ctx.fillStyle = accent;
    ctx.font = `700 ${partFont}px "${fontFamily}", sans-serif`;
    ctx.fillText(partLabel, cxT, partY);
    drawTitle(true);
  } else if (style === "pillBadge") {
    ctx.font = `700 ${partFont}px "${fontFamily}", sans-serif`;
    roundRect(cxT - partW / 2 - 16, partY - partFont, partW + 32, partFont + 16, (partFont + 16) / 2);
    ctx.fillStyle = accent;
    ctx.fill();
    ctx.fillStyle = "#0B0B0F";
    ctx.fillText(partLabel, cxT, partY);
    drawTitle(true);
  } else {
    // cleanShadow
    ctx.font = `700 ${partFont}px "${fontFamily}", sans-serif`;
    ctx.shadowColor = "rgba(0,0,0,0.8)";
    ctx.shadowOffsetX = 2;
    ctx.shadowOffsetY = 2;
    ctx.fillStyle = accent;
    ctx.fillText(partLabel, cxT, partY);
    ctx.shadowColor = "transparent";
    drawTitle(true);
  }

  // fade edges hint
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

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const cw = vertical ? 720 : 1280;
    const ch = vertical ? 1280 : 720;
    canvas.width = cw;
    canvas.height = ch;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const start = performance.now();
    const render = (now: number) => {
      const t = (now - start) / 1000;
      ctx.clearRect(0, 0, cw, ch);
      drawPoster(ctx, cw, ch, t, {
        vertical,
        style: settings.poster.frameStyle,
        fontFamily,
        title,
        partLabel,
        accent: settings.poster.accentColor,
        titleColor: settings.poster.titleColor,
        kenBurns: settings.poster.kenBurns,
        posterDur: settings.poster.durationSec,
        fadeInOut: settings.fadeInOut,
      });
      if (vertical && showSafeZone) {
        drawSafeZone(ctx, cw, ch, safeZone);
      }
      rafRef.current = requestAnimationFrame(render);
    };
    rafRef.current = requestAnimationFrame(render);
    return () => cancelAnimationFrame(rafRef.current);
  }, [vertical, fontFamily, title, partLabel, settings.poster, settings.fadeInOut, showSafeZone, safeZone]);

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
              ]}
              value={settings.aspect}
              onChange={(v) => setSettings({ aspect: v })}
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
        </div>

        <div className="relative mt-2 flex items-center justify-center rounded-xl border border-white/[0.05] bg-black/40 p-4">
          <canvas
            ref={canvasRef}
            className="max-h-[430px] w-auto rounded-lg shadow-panel"
            style={{ maxWidth: "100%", height: "auto" }}
          />
          <div className="absolute bottom-2 left-1/2 flex -translate-x-1/2 items-center gap-1.5">
            <span className="chip bg-black/70 text-indigo-200">
              <Smartphone size={11} /> Cover {settings.poster.durationSec}s
            </span>
            <span className="chip bg-black/70 text-emerald-300">
              <Sparkles size={11} /> {settings.poster.transition}
            </span>
            {settings.poster.enabled && (
              <span className="chip bg-black/70 text-zinc-300">
                <ShieldCheck size={11} /> anullsrc 44.1 kHz
              </span>
            )}
          </div>
        </div>
      </CollapseSection>
    </section>
  );
}
