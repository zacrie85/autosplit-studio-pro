/** Shared UI primitives — dark glass style, indigo/emerald accents.
 *  CollapseSection implements the "hidden arrow" pattern: every menu/section
 *  is collapsible via a chevron button. */

import { type ReactNode, useState } from "react";
import { ChevronRight, ChevronDown, Lock, FolderOpen, X } from "lucide-react";

export function CollapseSection({
  title,
  icon,
  defaultOpen = true,
  right,
  children,
  dense = false,
}: {
  title: string;
  icon?: ReactNode;
  defaultOpen?: boolean;
  right?: ReactNode;
  children: ReactNode;
  dense?: boolean;
}) {
  const [open, setOpen] = useState(defaultOpen);
  return (
    <div className="rounded-xl border border-white/[0.06] bg-ink-900/60">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        className="flex w-full items-center gap-2 px-3 py-2.5 text-left group"
        title={open ? "Sembunyikan" : "Tampilkan"}
      >
        <span
          className={`chevron ${open ? "open" : ""} text-indigo-300 group-hover:text-indigo-200`}
        >
          <ChevronRight size={14} />
        </span>
        {icon && <span className="text-emerald-300">{icon}</span>}
        <span className="panel-title flex-1 truncate whitespace-nowrap">{title}</span>
        {right}
      </button>
      {open && (
        <div className={dense ? "px-3 pb-3" : "border-t border-white/[0.05] px-3 py-3"}>
          {children}
        </div>
      )}
    </div>
  );
}

export function Field({ label, children, hint }: { label: string; children: ReactNode; hint?: string }) {
  return (
    <label className="block space-y-1">
      <span className="text-[11px] font-medium text-zinc-400">{label}</span>
      {children}
      {hint && <span className="block text-[10px] text-zinc-500">{hint}</span>}
    </label>
  );
}

export function Toggle({
  checked,
  onChange,
  label,
  desc,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label: string;
  desc?: string;
}) {
  return (
    <button
      type="button"
      onClick={() => onChange(!checked)}
      className="flex w-full items-center gap-3 rounded-lg px-1 py-1.5 text-left hover:bg-white/[0.03]"
    >
      <span
        className={`relative h-5 w-9 shrink-0 rounded-full transition ${
          checked ? "bg-emerald-500" : "bg-zinc-700"
        }`}
      >
        <span
          className={`absolute top-0.5 h-4 w-4 rounded-full bg-white transition-all ${
            checked ? "left-4.5 translate-x-0" : "left-0.5"
          }`}
          style={{ left: checked ? 18 : 2 }}
        />
      </span>
      <span className="flex-1">
        <span className="block text-[13px] font-medium text-zinc-200">{label}</span>
        {desc && <span className="block text-[10.5px] text-zinc-500">{desc}</span>}
      </span>
    </button>
  );
}

export function Segmented<T extends string | number>({
  options,
  value,
  onChange,
  size = "md",
}: {
  options: { value: T; label: string; title?: string }[];
  value: T;
  onChange: (v: T) => void;
  size?: "sm" | "md";
}) {
  return (
    <div className="inline-flex w-full rounded-lg border border-white/10 bg-ink-800 p-0.5">
      {options.map((o) => (
        <button
          key={String(o.value)}
          type="button"
          title={o.title}
          onClick={() => onChange(o.value)}
          className={`flex-1 rounded-md ${size === "sm" ? "px-1.5 py-1 text-[11px]" : "px-2 py-1.5 text-[12px]"} font-semibold transition ${
            value === o.value
              ? "bg-indigo-500 text-white shadow-glow"
              : "text-zinc-400 hover:text-zinc-200"
          }`}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Slider({
  value,
  min,
  max,
  step,
  onChange,
  format,
}: {
  value: number;
  min: number;
  max: number;
  step: number;
  onChange: (v: number) => void;
  format?: (v: number) => string;
}) {
  const pct = ((value - min) / (max - min)) * 100;
  return (
    <div className="flex items-center gap-2">
      <input
        type="range"
        className="w-full"
        min={min}
        max={max}
        step={step}
        value={value}
        style={{ ["--fill" as string]: `${pct}%` }}
        onChange={(e) => onChange(Number(e.target.value))}
      />
      <span className="w-14 shrink-0 text-right text-[11px] font-semibold text-indigo-200">
        {format ? format(value) : value}
      </span>
    </div>
  );
}

export function ColorInput({
  value,
  onChange,
}: {
  value: string;
  onChange: (v: string) => void;
}) {
  return (
    <div className="flex items-center gap-2">
      <input
        type="color"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className="h-7 w-9 cursor-pointer rounded border border-white/10 bg-ink-800 p-0.5"
      />
      <span className="text-[11px] font-mono text-zinc-400">{value.toUpperCase()}</span>
    </div>
  );
}

export function Select({
  value,
  onChange,
  children,
}: {
  value: string;
  onChange: (v: string) => void;
  children: ReactNode;
}) {
  return (
    <div className="relative">
      <select
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className="field appearance-none pr-8"
      >
        {children}
      </select>
      <ChevronDown
        size={14}
        className="pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 text-indigo-300"
      />
    </div>
  );
}

export function ProgressBar({ value, tone = "indigo" }: { value: number; tone?: "indigo" | "emerald" }) {
  return (
    <div className="h-1.5 w-full overflow-hidden rounded-full bg-white/[0.06]">
      <div
        className={`h-full rounded-full transition-all ${
          tone === "indigo"
            ? "bg-gradient-to-r from-indigo-500 to-emerald-400"
            : "bg-emerald-400"
        }`}
        style={{ width: `${Math.round(Math.min(1, Math.max(0, value)) * 100)}%` }}
      />
    </div>
  );
}

export function StatusChip({ status }: { status: string }) {
  const map: Record<string, string> = {
    queued: "bg-zinc-700/60 text-zinc-300",
    probing: "bg-sky-500/20 text-sky-300",
    rendering: "bg-indigo-500/25 text-indigo-300",
    done: "bg-emerald-500/20 text-emerald-300",
    partial: "bg-amber-500/20 text-amber-300",
    error: "bg-red-500/20 text-red-300",
  };
  const label: Record<string, string> = {
    queued: "Antre",
    probing: "Probing",
    rendering: "Render",
    done: "Selesai",
    partial: "Sebagian",
    error: "Gagal",
  };
  return <span className={`chip ${map[status] ?? map.queued}`}>{label[status] ?? status}</span>;
}

export function LockedStartButton({ disabled, onClick, running, onCancel }: {
  disabled: boolean;
  onClick: () => void;
  running: boolean;
  onCancel: () => void;
}) {
  if (running) {
    return (
      <button type="button" className="btn-danger w-full py-2.5 text-sm" onClick={onCancel}>
        <X size={15} /> Cancel Batch Render
      </button>
    );
  }
  return (
    <button
      type="button"
      className="btn-emerald w-full py-2.5 text-sm"
      disabled={disabled}
      onClick={onClick}
      title={disabled ? "Pilih folder output terlebih dahulu" : "Mulai render semua part secara paralel"}
    >
      {disabled ? (
        <>
          <Lock size={15} /> Start Batch Render (Terkunci)
        </>
      ) : (
        <>
          <FolderOpen size={15} /> Start Batch Render
        </>
      )}
    </button>
  );
}
