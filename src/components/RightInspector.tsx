/** RightInspector: 4 tabs — Text & Font · Frame & Poster Cover ·
 *  Transitions · Export & Output Guard. */

import { useStore } from "../store";
import { ipc } from "../ipc";
import {
  PRESETS,
  computeParts,
  computeTotalBitrateKbps,
  defaultPosterPositions,
  VIDEO_FRAME_STYLES,
  type FrameStyle,
  type RenderSettings,
} from "../types";
import type { ReactNode } from "react";
import {
  CollapseSection,
  ColorInput,
  Field,
  LockedStartButton,
  Segmented,
  Select,
  Slider,
  Toggle,
} from "./ui";
import {
  Type,
  ImageIcon,
  ArrowLeftRight,
  Move,
  RotateCcw,
  SlidersHorizontal,
  FolderOpen,
  ShieldAlert,
  ShieldCheck,
  Cpu,
  CheckCircle2,
  AlertTriangle,
  SplitSquareHorizontal,
  Info,
} from "lucide-react";

const FRAME_STYLES: { id: FrameStyle; label: string; desc: string }[] = [
  { id: "none", label: "Tanpa Bingkai", desc: "Teks polos + bayangan tipis" },
  { id: "glassBox", label: "Modern Glass Box", desc: "Kaca buram transparan" },
  { id: "neonBorder", label: "Neon Border", desc: "Glow neon aksen" },
  { id: "cinematicRibbon", label: "Cinematic Ribbon", desc: "Pita film horizontal" },
  { id: "pillBadge", label: "Solid Pill Badge", desc: "Badge pill solid" },
  { id: "cleanShadow", label: "Clean Shadow", desc: "Bayangan halus" },
];

function FrameStyleGrid({
  value,
  onChange,
}: {
  value: FrameStyle;
  onChange: (id: FrameStyle) => void;
}) {
  return (
    <div className="grid grid-cols-2 gap-2">
      {FRAME_STYLES.map((s) => (
        <button
          key={s.id}
          type="button"
          onClick={() => onChange(s.id)}
          className={`rounded-lg border px-2.5 py-2 text-left transition ${
            value === s.id
              ? "border-indigo-400/70 bg-indigo-500/15 shadow-glow"
              : "border-white/10 bg-ink-800 hover:border-white/25"
          }`}
        >
          <div className="text-[12px] font-semibold text-zinc-200">{s.label}</div>
          <div className="text-[10px] text-zinc-500">{s.desc}</div>
        </button>
      ))}
    </div>
  );
}

const TRANSITIONS = [
  { value: "fade", label: "Fade" },
  { value: "dissolve", label: "Dissolve" },
  { value: "wipeLeft", label: "Wipe Left" },
  { value: "zoomIn", label: "Zoom In" },
  { value: "slideUp", label: "Slide Up" },
];

function TabButton({ active, label, icon, onClick }: { active: boolean; label: string; icon: ReactNode; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`flex flex-1 items-center justify-center gap-1.5 rounded-lg px-1 py-2 text-[11px] font-semibold transition ${
        active ? "bg-indigo-500 text-white shadow-glow" : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
      }`}
    >
      {icon}
      <span className="truncate">{label}</span>
    </button>
  );
}

function TextFontTab() {
  const { settings, fonts, setPoster } = useStore();
  return (
    <div className="space-y-3">
      <CollapseSection title="Font Sinematik / Entertainment" icon={<Type size={13} />}>
        <div className="space-y-3">
          <Field label="Font bawaan (.ttf)">
            <Select value={settings.poster.fontFile} onChange={(v) => setPoster({ fontFile: v })}>
              {fonts.map((f) => (
                <option key={f.fileName} value={f.fileName}>
                  {f.name} — {f.category}
                </option>
              ))}
            </Select>
          </Field>
          <div
            className="rounded-lg border border-white/10 bg-ink-800 px-3 py-3 text-center"
            style={{ fontFamily: `"${settings.poster.fontFile.replace(/\.(ttf|otf)$/i, "")}", Inter, sans-serif` }}
          >
            <div className="text-[10px] uppercase tracking-widest text-zinc-500">Pratinjau</div>
            <div className="mt-1 text-[20px] leading-tight text-white">
              Judul Video 01 — PART 01
            </div>
          </div>
          <Field label="Teks Judul Utama (kosong = pakai judul tiap video)">
            <input
              className="field"
              placeholder="Contoh: Kumpulan Resep Viral"
              value={settings.poster.titleOverride}
              onChange={(e) => setPoster({ titleOverride: e.target.value })}
            />
          </Field>
          <Field label="Label Part / Episode">
            <input
              className="field"
              value={settings.poster.partLabelPrefix}
              onChange={(e) => setPoster({ partLabelPrefix: e.target.value })}
            />
          </Field>
        </div>
      </CollapseSection>

      <CollapseSection title="Posisi Teks — Geser Judul & Part" icon={<Move size={13} />}>
        <p className="mb-2 text-[10.5px] leading-relaxed text-zinc-500">
          Posisi pusat teks (bug #4). Bisa juga digeser langsung di preview dengan menyeret teksnya.
        </p>
        <div className="space-y-2.5">
          <Field label="Judul — horizontal (kiri ↔ kanan)">
            <Slider
              min={0.02}
              max={0.98}
              step={0.01}
              value={settings.poster.titlePosX}
              onChange={(v) => setPoster({ titlePosX: v })}
              format={(v) => `${Math.round(v * 100)}%`}
            />
          </Field>
          <Field label="Judul — vertikal (atas ↔ bawah)">
            <Slider
              min={0.02}
              max={0.98}
              step={0.01}
              value={settings.poster.titlePosY}
              onChange={(v) => setPoster({ titlePosY: v })}
              format={(v) => `${Math.round(v * 100)}%`}
            />
          </Field>
          <Field label="Part — horizontal (kiri ↔ kanan)">
            <Slider
              min={0.02}
              max={0.98}
              step={0.01}
              value={settings.poster.partPosX}
              onChange={(v) => setPoster({ partPosX: v })}
              format={(v) => `${Math.round(v * 100)}%`}
            />
          </Field>
          <Field label="Part — vertikal (atas ↔ bawah)">
            <Slider
              min={0.02}
              max={0.98}
              step={0.01}
              value={settings.poster.partPosY}
              onChange={(v) => setPoster({ partPosY: v })}
              format={(v) => `${Math.round(v * 100)}%`}
            />
          </Field>
          <button
            type="button"
            className="btn-ghost w-full justify-center py-1.5 text-[12px]"
            onClick={() => {
              const d = defaultPosterPositions(settings.aspect === "verticalBlur" || settings.aspect === "verticalFill");
              setPoster({ titlePosX: d.title.x, titlePosY: d.title.y, partPosX: d.part.x, partPosY: d.part.y });
            }}
          >
            <RotateCcw size={13} /> Reset ke posisi standar
          </button>
        </div>
      </CollapseSection>

      <CollapseSection title="Warna Teks & Aksen" icon={<SlidersHorizontal size={13} />} defaultOpen={false}>
        <div className="grid grid-cols-2 gap-3">
          <Field label="Warna judul">
            <ColorInput value={settings.poster.titleColor} onChange={(v) => setPoster({ titleColor: v })} />
          </Field>
          <Field label="Warna aksen">
            <ColorInput value={settings.poster.accentColor} onChange={(v) => setPoster({ accentColor: v })} />
          </Field>
        </div>
      </CollapseSection>
    </div>
  );
}

function FramePosterTab() {
  const { settings, setPoster, setSettings } = useStore();
  return (
    <div className="space-y-3">
      <CollapseSection title="Cover / Poster Intro" icon={<ImageIcon size={13} />}>
        <div className="space-y-2">
          <Toggle
            checked={settings.poster.enabled}
            onChange={(v) => setPoster({ enabled: v })}
            label="Poster intro otomatis"
            desc="Tempel cover di awal setiap part (dengan audio hening dummy)"
          />
          <Field label="Durasi poster">
            <Segmented
              options={[
                { value: 2, label: "2s" },
                { value: 2.5, label: "2.5s" },
                { value: 3, label: "3s" },
              ]}
              value={settings.poster.durationSec}
              onChange={(v) => setPoster({ durationSec: v })}
            />
          </Field>
          <Field label="Gaya kartu intro (v1.6.0)">
            <Segmented
              options={[
                { value: "zoomThrough", label: "Zoom Viral" },
                { value: "slideSwap", label: "Geser" },
                { value: "classic", label: "Klasik" },
              ]}
              value={settings.poster.cardStyle}
              onChange={(v) => setPoster({ cardStyle: v })}
            />
          </Field>
          {settings.poster.cardStyle !== "classic" && (
            <p className="rounded-lg border border-indigo-500/20 bg-indigo-500/[0.07] px-2.5 py-2 text-[11px] leading-relaxed text-indigo-200">
              Gaya Zoom Viral / Geser: frame judul dan frame part MENYATU — satu gerakan kamera
              berkelanjutan, teks judul berganti jadi label part di tengah kartu.
            </p>
          )}
          <Toggle
            checked={settings.poster.kenBurns}
            onChange={(v) => setPoster({ kenBurns: v })}
            label="Efek Ken Burns (slow zoom)"
            desc="filter zoompan FFmpeg"
          />
        </div>
      </CollapseSection>

      <CollapseSection title="Sumber Gambar Frame" icon={<ImageIcon size={13} />}>
        <div className="space-y-3">
          <Toggle
            checked={settings.poster.sharedPoster}
            onChange={(v) => setPoster({ sharedPoster: v })}
            label="Satu poster untuk semua part (v1.6.0)"
            desc="adegan terbaik dipilih otomatis dari jendela pemindaian di bawah"
          />
          {settings.poster.sharedPoster && (
            <>
              <Field label="Pemindaian mulai (detik)">
                <Slider min={0} max={60} step={1} value={settings.poster.posterScanStartSec} onChange={(v) => setPoster({ posterScanStartSec: v })} format={(v) => `${v}s`} />
              </Field>
              <Field label="Pemindaian selesai (detik)">
                <Slider min={6} max={120} step={1} value={settings.poster.posterScanEndSec} onChange={(v) => setPoster({ posterScanEndSec: Math.max(v, settings.poster.posterScanStartSec + 1) })} format={(v) => `${v}s`} />
              </Field>
            </>
          )}
          <Segmented
            options={[
              { value: "auto", label: "Auto per segmen" },
              { value: "fixed", label: "Timestamp tetap" },
            ]}
            value={settings.poster.autoExtractFrame ? "auto" : "fixed"}
            onChange={(v) => setPoster({ autoExtractFrame: v === "auto" })}
          />
          {!settings.poster.autoExtractFrame && (
            <Field label="Timestamp frame (detik)">
              <Slider
                min={0}
                max={60}
                step={0.5}
                value={settings.poster.frameTimestampSec}
                onChange={(v) => setPoster({ frameTimestampSec: v })}
                format={(v) => `${v}s`}
              />
            </Field>
          )}
          <p className="text-[10.5px] leading-relaxed text-zinc-500">
            Mode auto mengambil frame dari ±30% awal setiap segmen, sehingga tiap Part punya cover berbeda.
          </p>
        </div>
      </CollapseSection>

      <CollapseSection title="Bingkai Judul / Nama Video" icon={<SparkleIcon />}>
        <p className="mb-2 text-[10.5px] leading-relaxed text-zinc-500">
          Bingkai khusus untuk judul video — sekarang independen dari bingkai part (bug #5).
        </p>
        <FrameStyleGrid
          value={settings.poster.titleFrameStyle}
          onChange={(id) => setPoster({ titleFrameStyle: id })}
        />
      </CollapseSection>

      <CollapseSection title="Bingkai Part / Label" icon={<SparkleIcon />} defaultOpen={false}>
        <FrameStyleGrid
          value={settings.poster.frameStyle}
          onChange={(id) => setPoster({ frameStyle: id })}
        />
      </CollapseSection>

      <CollapseSection title="Teks di Dalam Video (v1.6.0)" icon={<SparkleIcon />} defaultOpen={false}>
        <p className="mb-2 text-[10.5px] leading-relaxed text-zinc-500">
          Tulisan judul dan nomor part tidak hanya di cover — dibakar juga ke dalam
          video (selama part berjalan). Butuh poster intro aktif (memakai font & teks yang sama).
        </p>
        <div className="space-y-2">
          <Toggle
            checked={settings.videoTitleText}
            onChange={(v) => setSettings({ videoTitleText: v })}
            label="Judul di dalam video"
            desc="teks kecil berlatar gelap di atas, selama video berjalan"
          />
          <Toggle
            checked={settings.videoPartBadge}
            onChange={(v) => setSettings({ videoPartBadge: v })}
            label="Badge PART di dalam video"
            desc="label part warna aksen di pojok kanan atas"
          />
          <div className="pt-1">
            <p className="mb-1 text-[10.5px] font-medium text-zinc-400">Frame teks video (v1.9.0)</p>
            <Select
              value={String(settings.videoFrameStyle)}
              onChange={(v) => setSettings({ videoFrameStyle: Number(v) })}
            >
              {VIDEO_FRAME_STYLES.map((nama, i) => (
                <option key={i} value={i}>
                  {nama}
                </option>
              ))}
            </Select>
            <p className="mt-1.5 text-[10px] leading-relaxed text-zinc-500">
              {settings.videoFrameStyle >= 6
                ? "Frame komposit: JUDUL di dalam box + PART di kotak kecil — satu unit. Geser langsung di pratinjau video atau pakai slider:"
                : "Geser langsung judul / badge di pratinjau video, atau atur presisi dengan slider:"}
            </p>
            {settings.videoFrameStyle >= 6 && (
              <div className="mt-1 grid grid-cols-2 gap-x-2 gap-y-1">
                <label className="text-[10px] text-zinc-400">
                  Lebar Frame (%) — {settings.videoFrameWidthPct}%
                  <input
                    type="range"
                    min={20}
                    max={95}
                    step={1}
                    value={settings.videoFrameWidthPct}
                    onChange={(e) => setSettings({ videoFrameWidthPct: Number(e.target.value) })}
                    className="w-full accent-indigo-400"
                  />
                </label>
                <label className="text-[10px] text-zinc-400">
                  Tinggi Frame (%) — {settings.videoFrameHeightPct === 0 ? "Auto" : `${settings.videoFrameHeightPct}%`} (5–90; font ikut menyesuaikan)
                  <input
                    type="range"
                    min={0}
                    max={90}
                    step={1}
                    value={settings.videoFrameHeightPct}
                    onChange={(e) => setSettings({ videoFrameHeightPct: Number(e.target.value) })}
                    className="w-full accent-indigo-400"
                  />
                </label>
              </div>
            )}
            <div className="mt-1 grid grid-cols-2 gap-x-2 gap-y-1">
              {(settings.videoFrameStyle >= 6
                ? ([
                    ["Frame X", "videoFramePos", 0],
                    ["Frame Y", "videoFramePos", 1],
                  ] as const)
                : ([
                    ["Judul X", "videoTitlePos", 0],
                    ["Judul Y", "videoTitlePos", 1],
                    ["Badge X", "videoPartPos", 0],
                    ["Badge Y", "videoPartPos", 1],
                  ] as const)
              ).map(([label, key, idx]) => (
                <label key={`${key}-${idx}`} className="text-[10px] text-zinc-400">
                  {label}
                  <input
                    type="range"
                    min={2}
                    max={98}
                    step={1}
                    value={Math.round(settings[key][idx] * 100)}
                    onChange={(e) => {
                      const next = [...settings[key]] as [number, number];
                      next[idx] = Number(e.target.value) / 100;
                      setSettings({ [key]: next } as Partial<RenderSettings>);
                    }}
                    className="w-full accent-indigo-400"
                  />
                </label>
              ))}
            </div>
          </div>
        </div>
      </CollapseSection>
    </div>
  );
}

function SparkleIcon() {
  return <ImageIcon size={13} />;
}

function TransitionsTab() {
  const { settings, setPoster, setSettings } = useStore();
  return (
    <div className="space-y-3">
      <CollapseSection title="Transisi Poster → Video Utama" icon={<ArrowLeftRight size={13} />}>
        <div className="space-y-3">
          <div className="grid grid-cols-3 gap-2">
            {TRANSITIONS.map((t) => (
              <button
                key={t.value}
                type="button"
                onClick={() => setPoster({ transition: t.value as typeof settings.poster.transition })}
                className={`rounded-lg border px-2 py-2 text-[11.5px] font-semibold transition ${
                  settings.poster.transition === t.value
                    ? "border-emerald-400/70 bg-emerald-500/15 text-emerald-200"
                    : "border-white/10 bg-ink-800 text-zinc-400 hover:border-white/25"
                }`}
              >
                {t.label}
              </button>
            ))}
          </div>
          <Field label="Durasi transisi (xfade)">
            <Slider
              min={0.3}
              max={1}
              step={0.1}
              value={settings.poster.transitionDurationSec}
              onChange={(v) => setPoster({ transitionDurationSec: v })}
              format={(v) => `${v.toFixed(1)}s`}
            />
          </Field>
          <div className="flex items-start gap-2 rounded-lg border border-emerald-500/20 bg-emerald-500/[0.07] px-2.5 py-2">
            <Info size={13} className="mt-0.5 shrink-0 text-emerald-300" />
            <p className="text-[10.5px] leading-relaxed text-zinc-400">
              Audio otomatis digabung <b>acrossfade</b> 44.1 kHz stereo; kedua stream
              dinormalisasi <code className="text-emerald-300">fps · yuv420p · settb=AVTB</code> agar
              bebas error timebase mismatch.
            </p>
          </div>
        </div>
      </CollapseSection>

      <CollapseSection title="Fade In / Out Tiap Part" icon={<ArrowLeftRight size={13} />} defaultOpen={false}>
        <div className="space-y-2">
          <Toggle
            checked={settings.fadeInOut}
            onChange={(v) => setSettings({ fadeInOut: v })}
            label="Fade in & fade out"
            desc="fade + afade di awal/akhir setiap part"
          />
          {settings.fadeInOut && (
            <Field label="Durasi fade">
              <Slider
                min={0.1}
                max={1}
                step={0.1}
                value={settings.fadeDurationSec}
                onChange={(v) => setSettings({ fadeDurationSec: v })}
                format={(v) => `${v.toFixed(1)}s`}
              />
            </Field>
          )}
        </div>
      </CollapseSection>
    </div>
  );
}

function ExportGuardTab() {
  const { settings, setSettings, setSplit, videos, dirStatus, chooseOutputFolder, queueRunning, startQueue, cancelQueue, env, selectedVideoId, videoStates } = useStore();
  const preset = PRESETS.find((p) => p.id === settings.preset) ?? PRESETS[0];
  const selected = videos.find((v) => v.id === selectedVideoId) ?? videos[0];
  const guardOk = !!dirStatus?.valid;

  // demo math for the bitrate formula card
  const demoParts = selected ? computeParts(selected, settings.split) : [];
  const demoPart = demoParts[0];
  const demoTotal = demoPart
    ? (settings.poster.enabled ? settings.poster.durationSec : 0) + demoPart.durationSec - (settings.poster.enabled ? settings.poster.transitionDurationSec : 0)
    : 0;
  const demoKbps = preset.maxSizeMb ? computeTotalBitrateKbps(preset.maxSizeMb, demoTotal) : null;

  const st = selected ? videoStates.get(selected.id) : undefined;

  return (
    <div className="space-y-3">
      <CollapseSection title="Preset Render" icon={<Cpu size={13} />}>
        <div className="space-y-2">
          {PRESETS.map((p) => (
            <button
              key={p.id}
              type="button"
              onClick={() => setSettings({ preset: p.id })}
              className={`w-full rounded-lg border px-3 py-2.5 text-left transition ${
                settings.preset === p.id
                  ? "border-indigo-400/70 bg-indigo-500/15 shadow-glow"
                  : "border-white/10 bg-ink-800 hover:border-white/25"
              }`}
            >
              <div className="flex items-center justify-between">
                <span className="text-[13px] font-bold text-zinc-100">{p.label}</span>
                {p.twoPass ? (
                  <span className="chip bg-amber-500/15 text-amber-300">2-Pass</span>
                ) : (
                  <span className="chip bg-emerald-500/15 text-emerald-300">HW CRF</span>
                )}
              </div>
              <div className="mt-0.5 text-[10.5px] text-zinc-500">{p.description}</div>
            </button>
          ))}
          {preset.maxSizeMb && demoKbps && (
            <div className="rounded-lg border border-white/10 bg-ink-800 px-3 py-2 font-mono text-[10.5px] leading-relaxed text-zinc-400">
              Total Bitrate = {preset.maxSizeMb}×8192×0.92 / T<sub>total</sub>
              <br />= <span className="text-indigo-300">{Math.round(demoKbps)} kbps</span>
              <span className="text-zinc-600"> (part 1, T ≈ {demoTotal.toFixed(1)}s)</span>
            </div>
          )}
          <Toggle
            checked={settings.nvencForCapped}
            onChange={(v) => setSettings({ nvencForCapped: v })}
            label="NVENC VBR 2-pass untuk preset Max"
            desc={env?.hwEncoder === "h264_nvenc" ? "h264_nvenc tersedia" : "fallback otomatis ke libx264"}
          />
          <Toggle
            checked={settings.hwForNormal}
            onChange={(v) => setSettings({ hwForNormal: v })}
            label="Hardware encoder untuk preset Normal"
            desc="nvenc → amf → qsv → videotoolbox → libx264"
          />
        </div>
      </CollapseSection>

      <CollapseSection title="Split & Penamaan Output" icon={<SplitSquareHorizontal size={13} />}>
        <div className="space-y-3">
          <Field label="Mode pemecahan">
            <Segmented
              options={[
                { value: "fixedDuration", label: "Durasi tetap" },
                { value: "partCount", label: "Jumlah part" },
              ]}
              value={settings.split.mode}
              onChange={(v) => setSplit({ mode: v })}
            />
          </Field>
          {settings.split.mode === "fixedDuration" ? (
            <Field label="Durasi tiap part (detik)">
              <Slider min={10} max={300} step={5} value={settings.split.partDurationSec} onChange={(v) => setSplit({ partDurationSec: v })} format={(v) => `${v}s`} />
            </Field>
          ) : (
            <Field label="Jumlah part per video">
              <Slider min={2} max={20} step={1} value={settings.split.partCount} onChange={(v) => setSplit({ partCount: v })} />
            </Field>
          )}
          <Toggle
            checked={settings.subfolderPerVideo}
            onChange={(v) => setSettings({ subfolderPerVideo: v })}
            label="Subfolder per video"
            desc="buat [001]_Judul_Video/ otomatis"
          />
        </div>
      </CollapseSection>

      <CollapseSection title="Output Guard — Folder Output" icon={guardOk ? <ShieldCheck size={13} /> : <ShieldAlert size={13} />}>
        <div className="space-y-2.5">
          <div className="flex gap-2">
            <input
              className="field flex-1"
              readOnly
              placeholder="BELUM DIPILIH — klik tombol di samping"
              value={settings.outputFolder}
            />
            <button type="button" className="btn-ghost shrink-0" onClick={() => void chooseOutputFolder()}>
              <FolderOpen size={14} /> Pilih
            </button>
          </div>
          {dirStatus && (
            <div
              className={`flex items-start gap-2 rounded-lg px-2.5 py-2 ${
                dirStatus.valid
                  ? "border border-emerald-500/20 bg-emerald-500/[0.07]"
                  : "border border-red-500/30 bg-red-500/[0.08]"
              }`}
            >
              {dirStatus.valid ? (
                <CheckCircle2 size={14} className="mt-0.5 shrink-0 text-emerald-300" />
              ) : (
                <AlertTriangle size={14} className="mt-0.5 shrink-0 text-red-300" />
              )}
              <span className={`text-[11px] leading-relaxed ${dirStatus.valid ? "text-emerald-200" : "text-red-200"}`}>
                {dirStatus.message}
                {dirStatus.created && " (dibuat otomatis)"}
              </span>
            </div>
          )}
          <LockedStartButton
            running={queueRunning}
            disabled={!guardOk}
            onClick={() => void startQueue()}
            onCancel={() => void cancelQueue()}
          />
          {!guardOk && (
            <p className="text-[10.5px] leading-relaxed text-amber-300/90">
              Tombol render terkunci — backend memvalidasi ulang izin tulis folder sebelum antrean dimulai.
            </p>
          )}
        </div>
      </CollapseSection>
    </div>
  );
}

export function RightInspector() {
  const { inspectorTab, setInspectorTab } = useStore();
  return (
    <aside className="flex w-[360px] shrink-0 flex-col gap-3 overflow-y-auto border-l border-white/[0.06] bg-ink-950/60 p-3">
      <div className="flex gap-1 rounded-xl border border-white/[0.06] bg-ink-900/70 p-1">
        <TabButton active={inspectorTab === "text"} label="Text & Font" icon={<Type size={13} />} onClick={() => setInspectorTab("text")} />
        <TabButton active={inspectorTab === "frame"} label="Frame" icon={<ImageIcon size={13} />} onClick={() => setInspectorTab("frame")} />
        <TabButton active={inspectorTab === "transitions"} label="Transisi" icon={<ArrowLeftRight size={13} />} onClick={() => setInspectorTab("transitions")} />
        <TabButton active={inspectorTab === "export"} label="Export" icon={<SlidersHorizontal size={13} />} onClick={() => setInspectorTab("export")} />
      </div>
      {inspectorTab === "text" && <TextFontTab />}
      {inspectorTab === "frame" && <FramePosterTab />}
      {inspectorTab === "transitions" && <TransitionsTab />}
      {inspectorTab === "export" && <ExportGuardTab />}
    </aside>
  );
}
