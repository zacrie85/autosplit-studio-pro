//! Poster / cover-intro composition + part-split planning.
//!
//! Pure module (no I/O): builds the FFmpeg filter fragment that turns one
//! extracted frame into the 2-3 s poster intro, and computes how a video is
//! split into parts.
//!
//! Text layout (bugs #3/#4/#5):
//! * `fit_poster_text` shrinks/wraps the title so it can never overflow the
//!   canvas on the 9:16 vertical composition;
//! * every text layer (title, part label) has its own normalized position and
//!   its own frame style, independently draggable in the UI;
//! * text is passed to drawtext via `textfile=` (written by the queue manager
//!   from the `{{*_TXT}}` sentinels), which removes the whole class of
//!   text-escaping crashes (apostrophes, colons, %, CJK) and enables wrapping.

use crate::sanitize::{escape_font_path, fmt_hex_color, fmt_secs};
use ab_glyph::{Font, FontArc};
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use crate::types::{AspectMode, FrameStyle, SplitConfig, VideoJob};

/// A planned output part: source [start, start+duration).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartSpan {
    pub index: usize, // 1-based
    pub start_sec: f64,
    pub duration_sec: f64,
}

const MIN_PART_SEC: f64 = 2.0;
const MAX_PARTS: usize = 200;

/// Compute the part list for a job according to the split configuration.
pub fn compute_parts(job: &VideoJob, split: &SplitConfig) -> Vec<PartSpan> {
    let dur = job.duration_sec.max(MIN_PART_SEC);
    let mut spans: Vec<PartSpan> = Vec::new();
    match split.mode {
        crate::types::SplitMode::FixedDuration => {
            let d = split.part_duration_sec.max(MIN_PART_SEC);
            let mut start = 0.0f64;
            while start < dur - 0.25 && spans.len() < MAX_PARTS {
                let remaining = dur - start;
                // merge a tiny tail (< MIN_PART_SEC) into the previous part
                if remaining < MIN_PART_SEC && !spans.is_empty() {
                    let last = spans.last_mut().expect("non-empty");
                    last.duration_sec += remaining;
                    break;
                }
                spans.push(PartSpan {
                    index: spans.len() + 1,
                    start_sec: start,
                    duration_sec: remaining.min(d),
                });
                start += d;
            }
        }
        crate::types::SplitMode::PartCount => {
            let n = (split.part_count.max(1) as usize).min(MAX_PARTS);
            let d = dur / n as f64;
            for i in 0..n {
                spans.push(PartSpan {
                    index: i + 1,
                    start_sec: d * i as f64,
                    duration_sec: d,
                });
            }
        }
    }
    spans
}

/// Timestamp (absolute, inside the source) of the frame used for a part poster.
pub fn compute_frame_timestamp(part: &PartSpan, job: &VideoJob, auto: bool, fixed_ts: f64) -> f64 {
    if auto {
        // 30% into the segment, capped at 3 s from the segment start.
        let ts = part.start_sec + (part.duration_sec * 0.3).min(3.0);
        ts.min((job.duration_sec - 0.2).max(0.0))
    } else {
        fixed_ts.clamp(0.0, (job.duration_sec - 0.2).max(0.0))
    }
}

// ---------------------------------------------------------------------------
// Text fitting (bug #3) — mirrored 1:1 in src/types.ts for the live preview
// ---------------------------------------------------------------------------

/// Estimated advance width of one char in em units (bold display fonts).
/// MUST stay in sync with `charEmWidth` in src/types.ts.
pub fn char_em_width(c: char) -> f64 {
    if c.is_whitespace() {
        0.32
    } else if (c as u32) >= 0x2e80 {
        1.02 // CJK / fullwidth
    } else if c.is_ascii_uppercase() {
        0.70
    } else if c.is_ascii_digit() {
        0.58
    } else if c.is_ascii_lowercase() {
        0.55
    } else {
        0.44 // punctuation & other
    }
}

/// Estimated width of `s` in em units.
pub fn text_em_width(s: &str) -> f64 {
    s.chars().map(char_em_width).sum()
}

const EM_SAFETY: f64 = 1.10; // estimation error margin
const REAL_EM_SAFETY: f64 = 1.08; // margin over real font metrics (shaping/hinting)

fn font_cache() -> &'static Mutex<HashMap<String, Option<FontArc>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<FontArc>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Width of `s` rendered at `fs` px with the ACTUAL font file that the
/// ffmpeg drawtext will use (v1.8.0). Sum of advance widths; kerning is
/// ignored (covered by REAL_EM_SAFETY). Chars missing from the font fall
/// back to the per-char estimator. Returns None when the font cannot be
/// read/parsed — callers fall back to the estimator.
pub fn measure_text_px(s: &str, fs: f64, font_path: &str) -> Option<f64> {
    if s.is_empty() || fs <= 0.0 || font_path.trim().is_empty() {
        return None;
    }
    let mut cache = font_cache().lock().ok()?;
    let font = match cache.entry(font_path.to_string()) {
        Entry::Occupied(o) => o.get().clone()?,
        Entry::Vacant(v) => {
            let parsed = std::fs::read(font_path)
                .ok()
                .and_then(|d| FontArc::try_from_vec(d).ok());
            v.insert(parsed.clone());
            parsed?
        }
    };
    let upem = font.units_per_em().unwrap_or(0.0);
    if !(upem > 0.0) {
        return None;
    }
    let mut total = 0.0f64;
    for c in s.chars() {
        let gid = font.glyph_id(c);
        // glyph 0 = .notdef: char tidak ada di font ini -> pakai estimator
        let adv_units = if gid.0 == 0 && c != '\u{0}' {
            char_em_width(c) * upem as f64
        } else {
            font.h_advance_unscaled(gid) as f64
        };
        total += adv_units * fs / upem as f64;
    }
    if total <= 0.0 { None } else { Some(total) }
}

/// Greedy word-wrap into at most `max_lines` lines of width `max_w` at `fs`.
/// Returns the lines plus whether any words had to be dropped (overflow).
pub fn wrap_words(text: &str, max_w: f64, fs: f64, max_lines: usize) -> (Vec<String>, bool) {
    let unit = |s: &str| text_em_width(s) * fs * EM_SAFETY;
    wrap_with(text, max_w, max_lines, &unit)
}

/// Word-wrap with a pluggable px-width function (estimator or real metrics).
fn wrap_with(
    text: &str,
    max_w: f64,
    max_lines: usize,
    unit: &dyn Fn(&str) -> f64,
) -> (Vec<String>, bool) {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut dropped = false;
    for word in text.split_whitespace() {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && unit(&cand) > max_w {
            if lines.len() + 1 >= max_lines {
                dropped = true;
                break;
            }
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = cand;
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    (lines, dropped)
}

/// Width function: given (text, font_size) -> px width incl. safety margin.
type WidthFn<'a> = &'a dyn Fn(&str, f64) -> f64;

/// Core shrink -> wrap -> truncate fitting, parametrised by the width fn.
fn fit_poster_text_impl(text: &str, max_w: f64, base_fs: f64, min_fs: f64, width: WidthFn) -> FittedText {
    let text = text.trim();
    let base_fs = base_fs.max(1.0);
    let min_fs = min_fs.max(6.0);
    if text.is_empty() {
        return FittedText { lines: vec![String::new()], font_size: base_fs.round() as u32 };
    }
    // 1) single line, shrink to fit (floor: rounding up could overflow)
    let fs_single = (max_w / width(text, 1.0).max(1e-6)).min(base_fs).floor();
    if fs_single >= min_fs {
        return FittedText { lines: vec![text.to_string()], font_size: fs_single as u32 };
    }
    // 2) wrap into 2 lines, shrink until BOTH lines fit without dropping words
    for step in 0..=8usize {
        let fs = min_fs + (base_fs - min_fs) * (1.0 - step as f64 / 8.0);
        let unit = |s: &str| width(s, fs);
        let (lines, dropped) = wrap_with(text, max_w, 2, &unit);
        if dropped || lines.len() > 2 {
            continue;
        }
        let widest = lines.iter().map(|l| width(l, 1.0)).fold(0.0f64, f64::max);
        let fs_fit = (max_w / widest.max(1e-6)).min(base_fs);
        let unit2 = |s: &str| width(s, fs_fit);
        let (refit, refit_dropped) = wrap_with(text, max_w, 4, &unit2);
        if !refit_dropped && refit.len() <= 4 && fs_fit >= min_fs {
            let fs_final = fs_fit.floor().max(min_fs.round());
            return FittedText { lines: refit, font_size: fs_final as u32 };
        }
    }
    // 2b) v1.12.0: fit UTAH — wrap sampai 4 baris, shrink base -> min_fs;
    //     TANPA ellipsis (judul sangat panjang tetap tampil seluruhnya)
    for step in 0..=8usize {
        let fs = min_fs + (base_fs - min_fs) * (1.0 - step as f64 / 8.0);
        let unit = |s: &str| width(s, fs);
        let (refit, refit_dropped) = wrap_with(text, max_w, 4, &unit);
        if !refit_dropped && refit.len() <= 4 {
            return FittedText { lines: refit, font_size: fs.round() as u32 };
        }
    }
    // 3) v1.12.0: di min_fs pun belum muat 4 baris -> baris lebih banyak
    //    (tetap UTAH, tidak pernah ada '…')
    let unit = |s: &str| width(s, min_fs);
    for max_lines in [6usize, 8, 10, 12] {
        let (lines, dropped) = wrap_with(text, max_w, max_lines, &unit);
        if !dropped {
            return FittedText { lines, font_size: min_fs.round() as u32 };
        }
    }
    // fallback praktis-tak-terjadi: 16 baris di min_fs
    let (lines, _) = wrap_with(text, max_w, 16, &unit);
    FittedText { lines, font_size: min_fs.round() as u32 }
}

/// Result of fitting one text layer onto the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct FittedText {
    /// 1 or 2 lines (already wrapped); lines render as separate centered
    /// drawtext filters.
    pub lines: Vec<String>,
    pub font_size: u32,
}

/// Fit `text` inside `max_w` px: shrink from `base_fs` down to `min_fs`,
/// then wrap into 2 lines, then truncate with an ellipsis. Pure & unit-tested;
/// mirrored by the frontend preview. Uses the per-char ESTIMATOR.
pub fn fit_poster_text(text: &str, max_w: f64, base_fs: f64, min_fs: f64) -> FittedText {
    let unit = |s: &str, fs: f64| text_em_width(s) * EM_SAFETY * fs;
    fit_poster_text_impl(text, max_w, base_fs, min_fs, &unit)
}

/// Like `fit_poster_text`, but measures with the REAL font file the render
/// uses (v1.8.0 — fixes in-video titles clipped at the frame edges with wide
/// fonts). Falls back to the estimator when the font is missing/unreadable.
pub fn fit_poster_text_real(text: &str, max_w: f64, base_fs: f64, min_fs: f64, font_path: &str) -> FittedText {
    let fp = font_path.trim().to_string();
    let unit = move |s: &str, fs: f64| match measure_text_px(s, fs, &fp) {
        Some(w) => w * REAL_EM_SAFETY,
        None => text_em_width(s) * EM_SAFETY * fs,
    };
    fit_poster_text_impl(text, max_w, base_fs, min_fs, &unit)
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

pub struct PosterLayout {
    pub title_font_size: u32,
    pub part_font_size: u32,
}

fn clamp_u32(v: f64, lo: u32, hi: u32) -> u32 {
    let r = v.round();
    if r < lo as f64 {
        lo
    } else if r > hi as f64 {
        hi
    } else {
        r as u32
    }
}

/// Base (pre-fit) font sizes; the title/label then shrink-to-fit per canvas.
pub fn poster_layout(dims: (u32, u32), vertical: bool) -> PosterLayout {
    let h = dims.1 as f64;
    if vertical {
        PosterLayout {
            title_font_size: clamp_u32(h * 0.032, 24, 110),
            part_font_size: clamp_u32(h * 0.018, 14, 56),
        }
    } else {
        PosterLayout {
            title_font_size: clamp_u32(h * 0.056, 22, 110),
            part_font_size: clamp_u32(h * 0.032, 14, 56),
        }
    }
}

/// Minimum font size floor per canvas height (keeps tiny canvases readable).
pub fn min_font_size(h: u32, title: bool) -> u32 {
    let v = h as f64 * if title { 0.018 } else { 0.014 };
    let floor = if title { 14.0 } else { 11.0 };
    clamp_u32(v, floor as u32, 40)
}

/// Max text width fraction of the canvas per layer.
pub fn max_width_frac(title: bool) -> f64 {
    if title {
        0.88
    } else {
        0.62
    }
}

pub fn clamp_pos(v: f64) -> f64 {
    v.clamp(0.02, 0.98)
}

// ---------------------------------------------------------------------------
// drawtext emission
// ---------------------------------------------------------------------------

/// Sentinel tokens replaced by the queue manager with real textfile paths.
pub const TITLE_TXT_TOKEN: &str = "{{TITLE_TXT}}";
pub const TITLE2_TXT_TOKEN: &str = "{{TITLE2_TXT}}";
pub const PART_TXT_TOKEN: &str = "{{PART_TXT}}";

/// v1.8.0: combined (all fitted lines, \n-joined) text files for the in-video
/// overlay on the MAIN video — separate from the per-line poster card files.
pub const VTITLE_TXT_TOKEN: &str = "{{VTITLE_TXT}}";
pub const VPART_TXT_TOKEN: &str = "{{VPART_TXT}}";
pub const PART2_TXT_TOKEN: &str = "{{PART2_TXT}}";

/// One text layer on the poster.
#[derive(Clone, Debug)]
pub struct TextLayer {
    /// 1 or 2 lines; each renders as its own centered drawtext.
    pub lines: Vec<String>,
    pub font_size: u32,
    /// 0xRRGGBB (pre-formatted).
    pub color: String,
    pub pos_x: f64,
    pub pos_y: f64,
    pub style: FrameStyle,
    /// Optional visibility window in SECONDS on the card timeline. `None` =
    /// always visible (Classic single-card behaviour).
    pub phase_window: Option<(f64, f64)>,
    /// Slide-swap split point (seconds): title slides OUT to the left before
    /// this moment, the part label slides IN from the right after it.
    pub slide_at: Option<f64>,
}

impl TextLayer {
    pub fn new(lines: Vec<String>, font_size: u32, color: String, pos_x: f64, pos_y: f64, style: FrameStyle) -> Self {
        Self { lines, font_size, color, pos_x, pos_y, style, phase_window: None, slide_at: None }
    }
}

fn drawtext_layer(
    fontfile_escaped: &str,
    textfile_token: &str,
    color: &str,
    fs: u32,
    x_expr: &str,
    y_expr: &str,
    extra: &str,
) -> String {
    format!(
        "drawtext=fontfile='{f}':textfile='{t}':fontcolor={c}:fontsize={fs}:x='{x}':y='{y}'{extra}",
        f = fontfile_escaped,
        t = textfile_token,
        c = color,
        fs = fs,
        x = x_expr,
        y = y_expr,
        extra = extra,
    )
}

/// Center-anchored x/y expressions for one line of a layer.
/// `line_idx`/`line_count` offset multi-line titles vertically.
fn line_pos_exprs(layer: &TextLayer, dims: (u32, u32), _line_idx: usize, _line_count: usize) -> (String, String) {
    // v1.12.0: blok multiline di-CENTER di titik layer — drawtext memakai
    // text_h REAL (presisi, semua baris), bukan estimasi per-baris
    block_pos_exprs(layer, dims)
}

/// v1.12.0: x = center-x; y = titik layer minus setengah tinggi blok teks
/// REAL (text_h) — blok selalu di-tengah titik yang dipilih, seberapa pun
/// banyak barisnya.
fn block_pos_exprs(layer: &TextLayer, dims: (u32, u32)) -> (String, String) {
    let (_w, h) = dims;
    let x = format!("{:.4}*w-text_w/2", clamp_pos(layer.pos_x));
    let y = format!("{:.4}*h-text_h/2", clamp_pos(layer.pos_y));
    (x, y)
}

/// Jarak antar baris (px) untuk blok multiline drawtext.
fn block_line_spacing(layer: &TextLayer) -> u32 {
    ((layer.font_size as f64 * 0.32).round() as u32).max(3)
}

/// drawtext/drawbox fragments for ONE text layer with its own frame style.
/// Mirrors the canvas preview per style (see drawPoster in CenterCanvas.tsx).
pub fn layer_filters(
    layer: &TextLayer,
    is_title: bool,
    fontfile_escaped: &str,
    dims: (u32, u32),
    vertical: bool,
    title_color_fallback: &str,
) -> Vec<String> {
    let fs = layer.font_size;
    let (w, h) = dims;
    // v1.12.0: SATU textfile multiline utuh per layer (baris ke-3+ tidak
    // lagi duplikat baris 2); drawtext memakai text_align=center
    let token: &str = if is_title { TITLE_TXT_TOKEN } else { PART_TXT_TOKEN };
    let mut out: Vec<String> = Vec::new();
    let ls = block_line_spacing(layer);
    let block = |extra: &str, color: &str| {
        drawtext_layer(
            fontfile_escaped,
            token,
            color,
            fs,
            &format!("{:.4}*w-text_w/2", clamp_pos(layer.pos_x)),
            &format!("{:.4}*h-text_h/2", clamp_pos(layer.pos_y)),
            &format!(":line_spacing={ls}:text_align=center{extra}", ls = ls),
        )
    };

    // shadow extra shared by several styles
    let shadow = |dx: u32, dy: u32, alpha: &str| {
        format!(":shadowcolor=black@{a}:shadowx={dx}:shadowy={dy}", a = alpha, dx = dx, dy = dy)
    };

    match layer.style {
        FrameStyle::None => {
            out.push(block(
                &shadow(if is_title { 3 } else { 2 }, if is_title { 3 } else { 2 }, "0.65"),
                &layer.color,
            ));
        }
        FrameStyle::GlassBox => {
            let extra = if is_title {
                format!(
                    ":box=1:boxcolor=white@0.16:boxborderw={bw}:borderw=1:bordercolor=white@0.30",
                    bw = (fs as f64 * 0.55).round()
                )
            } else {
                ":box=1:boxcolor=black@0.42:boxborderw=12:borderw=1:bordercolor=white@0.40".to_string()
            };
            out.push(block(&extra, &layer.color));
        }
        FrameStyle::NeonBorder => {
            // soft glow pass under a crisp neon-outlined text
            out.push(block(":borderw=10:bordercolor=0x818CF8@0.28", title_color_fallback));
            out.push(block(":borderw=2:bordercolor=0x818CF8", &layer.color));
        }
        FrameStyle::CinematicRibbon => {
            if is_title {
                // horizontal band(s) behind the TITLE block — follow its position
                let band_h = if vertical { h as f64 * 0.215 } else { h as f64 * 0.26 };
                let band_y = ((clamp_pos(layer.pos_y) * h as f64) - band_h / 2.0).max(0.0).round() as u32;
                out.push(format!(
                    "drawbox=x=0:y={by}:w=iw:h={bh}:color=black@0.72:t=fill",
                    by = band_y,
                    bh = band_h.round() as u32
                ));
                out.push(format!(
                    "drawbox=x=0:y={by}:w=iw:h={bh}:color={ac}@0.65:t=2",
                    by = band_y,
                    bh = band_h.round() as u32,
                    ac = title_color_fallback
                ));
            }
            let extra = if is_title {
                shadow(1, 1, "0.6")
            } else {
                ":box=1:boxcolor=black@0.55:boxborderw=10".to_string()
            };
            out.push(block(&extra, &layer.color));
        }
        FrameStyle::PillBadge => {
            // solid accent pill with dark text
            let extra = format!(":box=1:boxcolor=0x818CF8:boxborderw={bw}", bw = (fs as f64 * 0.42).round().max(8.0));
            out.push(block(&extra, "0x0B0B0F"));
        }
        FrameStyle::CleanShadow => {
            let extra = if is_title { shadow(4, 4, "0.85") } else { shadow(2, 2, "0.80") };
            out.push(block(&extra, &layer.color));
        }
    }
    let _ = (w, vertical);
    out
}

// ---------------------------------------------------------------------------
// Poster chain
// ---------------------------------------------------------------------------

/// Parameters for the poster video chain.
pub struct PosterChainParams<'a> {
    pub input_index: usize,
    pub dims: (u32, u32),
    pub fps: u32,
    pub poster_duration: f64,
    pub ken_burns: bool,
    pub vertical: bool,
    pub font_path: &'a str,
    /// Title layer (lines pre-fitted by `fit_poster_text`).
    pub title: TextLayer,
    /// Part label layer.
    pub part: TextLayer,
    pub accent_color: &'a str,
    pub out_label: &'a str,
    /// Card animation style (v1.6.0): classic / zoom-through / slide-swap.
    pub card_style: crate::types::CardStyle,
    /// Horizontal crop-window center of the FILL crop (0..1, 0.5 = center).
    /// Applied to the card background so the cover matches the video framing.
    pub focus_x: f64,
}

/// Append visibility-window / slide expressions to every text fragment.
/// drawtext gets `enable` + a text `alpha` crossfade; drawbox (ribbon bands)
/// gets `enable` only. The slide shift is injected INSIDE the `x='...'` expr.
fn apply_phase(frags: Vec<String>, layer: &TextLayer) -> Vec<String> {
    let (win, slide) = match (layer.phase_window, layer.slide_at) {
        (None, None) => return frags,
        (w, s) => (w, s),
    };
    frags
        .into_iter()
        .map(|f| {
            let mut f = f;
            if f.starts_with("drawtext") {
                if let Some(pos) = f.find("x='") {
                    let after = pos + 3;
                    let end = f[after..].find("'").map(|e| after + e).unwrap_or(after);
                    let base = f[after..end].to_string();
                    if let Some(s) = slide {
                        // title: slides left in the 0.4 s before the split;
                        // part: enters from the right across 0.4 s after it
                        let shifted = if layer.phase_window == Some((0.0, s)) {
                            format!("x='({base})-clip((t-{sm})/0.4,0,1)*w*2.6'", sm = fmt_secs(s - 0.4))
                        } else {
                            format!("x='({base})+(1-clip((t-{s})/0.4,0,1))*w*2.6'", s = fmt_secs(s))
                        };
                        f.replace_range(pos..end + 1, &shifted);
                    }
                }
                if let Some((a, b)) = win {
                    f.push_str(&format!(
                        ":enable='between(t,{a},{b})':alpha='clip(min((t-{a})/0.25,({b}-t)/0.25),0,1)'",
                        a = fmt_secs(a),
                        b = fmt_secs(b)
                    ));
                }
            } else if f.starts_with("drawbox") {
                if let Some((a, b)) = win {
                    f.push_str(&format!(":enable='between(t,{a},{b})'", a = fmt_secs(a), b = fmt_secs(b)));
                }
            }
            f
        })
        .collect()
}

/// Build the full poster chain: cover image -> (Ken Burns) -> frame style
/// text layers -> normalized stream for xfade.
///
/// The frame is scaled to cover the canvas, cropped, and (for the slow zoom)
/// upscaled 2x before `zoompan` to avoid sub-pixel jitter.
///
/// `zoompan` is ALWAYS used — with `d=frames` it stretches the single PNG
/// into the full poster duration (a lone image would otherwise be 1 frame,
/// too short for the xfade). Without Ken Burns the zoom expression stays at 1.
/// `fps` is the LAST filter: `settb=AVTB` resets frame_rate, and `xfade`
/// rejects inputs whose frame rate is not constant (`1/0`).
pub fn build_poster_video_chain(p: &PosterChainParams) -> String {
    let (w, h) = p.dims;
    let frames = (p.poster_duration * p.fps as f64).ceil().max(1.0) as u32;
    let fx = p.focus_x.clamp(0.0, 1.0);
    let cover = format!(
        "scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}:x='(iw-{w})*{fx:.4}'",
        w = w,
        h = h,
        fx = fx
    );
    let rate = if p.ken_burns {
        format!("{:.5}", 0.18 / frames as f64)
    } else {
        "0".to_string()
    };
    let upscale = if p.ken_burns {
        format!(",scale={bw}:{bh}", bw = w * 2, bh = h * 2)
    } else {
        String::new()
    };
    let zoom = format!(
        "{upscale},zoompan=z='min(zoom+{rate},1.18)':x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':d={d}:s={w}x{h}:fps={fps}",
        upscale = upscale,
        rate = rate,
        d = frames,
        w = w,
        h = h,
        fps = p.fps
    );
    let font = escape_font_path(p.font_path);
    let accent_c = fmt_hex_color(p.accent_color, "818CF8");
    // Phase split for the seamless (viral) cards: the SAME continuous zoom
    // spans the whole card; only the text layers swap at `split`.
    let split = p.poster_duration * 0.5;
    let mut title = p.title.clone();
    let mut part = p.part.clone();
    match p.card_style {
        crate::types::CardStyle::Classic => {}
        crate::types::CardStyle::ZoomThrough => {
            title.phase_window = Some((0.0, split + 0.2));
            part.phase_window = Some((split - 0.2, p.poster_duration));
        }
        crate::types::CardStyle::SlideSwap => {
            title.phase_window = Some((0.0, split));
            part.phase_window = Some((split, p.poster_duration));
            title.slide_at = Some(split);
            part.slide_at = Some(split);
        }
    }
    let mut filters: Vec<String> = Vec::new();
    filters.extend(apply_phase(layer_filters(&title, true, &font, p.dims, p.vertical, &accent_c), &title));
    filters.extend(apply_phase(layer_filters(&part, false, &font, p.dims, p.vertical, &accent_c), &part));
    filters.push("format=yuv420p".to_string());
    filters.push("setsar=1".to_string());
    filters.push("settb=AVTB".to_string());
    filters.push("setpts=PTS-STARTPTS".to_string());
    filters.push(format!("fps={}", p.fps));
    format!(
        "[{i}:v]{cover}{zoom},{chain}[{out}]",
        i = p.input_index,
        cover = cover,
        zoom = zoom,
        chain = filters.join(","),
        out = p.out_label
    )
}

// ---------------------------------------------------------------------------
// Shared-poster scene scoring (v1.6.0)
// ---------------------------------------------------------------------------

/// Score one `w x h` grayscale frame (raw bytes, row-major) for poster
/// suitability: gradient sharpness x exposure (gaussian around mid luma)
/// with a contrast bonus. Deterministic — mirrors nothing, decides alone.
pub fn score_gray_frame(buf: &[u8], w: usize, h: usize) -> f64 {
    if w < 3 || h < 3 || buf.len() < w * h {
        return 0.0;
    }
    let at = |x: usize, y: usize| buf[y * w + x] as f64;
    let n = (w * h) as f64;
    let mut mean = 0.0;
    for y in 0..h {
        for x in 0..w {
            mean += at(x, y);
        }
    }
    mean /= n;
    let mut grad_sum = 0.0;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let gx = (at(x + 1, y) - at(x - 1, y)).abs();
            let gy = (at(x, y + 1) - at(x, y - 1)).abs();
            grad_sum += gx + gy;
        }
    }
    let sharpness = grad_sum / (((w - 2) * (h - 2)) as f64) / 255.0;
    let m = (mean / 255.0).clamp(0.0, 1.0);
    let exposure = (-(m - 0.46).powi(2) / (2.0 * 0.22_f64.powi(2))).exp();
    let mut var = 0.0;
    for y in 0..h {
        for x in 0..w {
            let d = at(x, y) - mean;
            var += d * d;
        }
    }
    let sd = (var / n).sqrt() / 255.0;
    let contrast = (sd / 0.22).clamp(0.0, 1.0);
    (sharpness * 3.0 + 0.05) * exposure * (0.6 + 0.4 * contrast)
}

/// Clamp the configured scan window to the real video duration.
/// Returns `(start, end)` with `end >= start + 0.5`.
pub fn scan_window(job_dur: f64, start: f64, end: f64) -> (f64, f64) {
    let dur = job_dur.max(0.0);
    let s = start.max(0.0).min(dur);
    let e = end.max(s + 0.5).min(dur.max(s + 0.5));
    (s, e)
}

/// Dummy silent audio track injected under the static poster (anti-bug rule:
/// merging an image with no audio stream causes `xfade`/mux stream errors).
pub fn anullsrc_input_args(poster_duration: f64) -> Vec<String> {
    vec![
        "-f".into(),
        "lavfi".into(),
        "-t".into(),
        fmt_secs(poster_duration),
        "-i".into(),
        "anullsrc=channel_layout=stereo:sample_rate=44100".into(),
    ]
}

/// Does the poster intro use the 9:16 canvas (blurred bg OR full-crop fill)?
pub fn is_vertical(aspect: AspectMode) -> bool {
    matches!(aspect, AspectMode::VerticalBlur | AspectMode::VerticalFill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CardStyle, SplitMode};

    fn job(dur: f64) -> VideoJob {
        VideoJob {
            id: "v1".into(),
            path: "C:/video/a.mp4".into(),
            title: "A".into(),
            duration_sec: dur,
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_audio: true,
        }
    }

    #[test]
    fn fit_poster_text_real_falls_back_without_font() {
        let a = fit_poster_text("HELLO DUNIA TEKS PANJANG SEKALI", 300.0, 60.0, 20.0);
        let b = fit_poster_text_real("HELLO DUNIA TEKS PANJANG SEKALI", 300.0, 60.0, 20.0, "");
        let c = fit_poster_text_real("HELLO DUNIA TEKS PANJANG SEKALI", 300.0, 60.0, 20.0, "/nonexistent/font.ttf");
        assert_eq!(a, b);
        assert_eq!(a, c);
    }

    #[test]
    fn scene_scoring_prefers_sharp_well_exposed() {
        let (w, h) = (64usize, 36usize);
        let mut flat = vec![128u8; w * h]; // evenly lit, NO detail
        let mut busy = vec![90u8; w * h];
        for y in 0..h {
            for x in 0..w {
                busy[y * w + x] = if (x / 3) % 2 == 0 { 170 } else { 60 }; // sharp stripes
            }
        }
        let mut dark = vec![12u8; w * h]; // under-exposed
        dark[..100].fill(200);
        assert!(score_gray_frame(&busy, w, h) > score_gray_frame(&flat, w, h));
        assert!(score_gray_frame(&busy, w, h) > score_gray_frame(&dark, w, h));
        assert_eq!(score_gray_frame(&[0u8; 10], 64, 36), 0.0); // short buffer
    }

    #[test]
    fn scan_window_clamps() {
        let (s, e) = scan_window(12.0, 5.0, 30.0);
        assert_eq!((s, e), (5.0, 12.0));
        let (s, e) = scan_window(3.0, 5.0, 30.0);
        assert_eq!((s, e), (3.0, 3.5));
        assert_eq!(scan_window(0.0, 5.0, 30.0), (0.0, 0.5));
    }

    #[test]
    fn parts_fixed_duration() {
        let j = job(130.0);
        let parts = compute_parts(&j, &SplitConfig { mode: SplitMode::FixedDuration, part_duration_sec: 60.0, part_count: 0 });
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].duration_sec, 60.0);
        assert_eq!(parts[2].duration_sec, 10.0);
        assert_eq!(parts[2].start_sec, 120.0);
        assert_eq!(parts[2].index, 3);
    }

    #[test]
    fn parts_by_count() {
        let j = job(100.0);
        let parts = compute_parts(&j, &SplitConfig { mode: SplitMode::PartCount, part_duration_sec: 0.0, part_count: 4 });
        assert_eq!(parts.len(), 4);
        assert!((parts[1].duration_sec - 25.0).abs() < 1e-9);
    }

    fn layer(fs: u32, style: FrameStyle) -> TextLayer {
        TextLayer {
            lines: vec!["Judul".into()],
            font_size: fs,
            color: "0xFFFFFF".into(),
            pos_x: 0.5,
            pos_y: 0.2,
            style,
            phase_window: None,
            slide_at: None,
        }
    }

    #[test]
    fn poster_chain_has_zoom_and_textfiles() {
        let p = PosterChainParams {
            input_index: 1,
            dims: (720, 1280),
            fps: 30,
            poster_duration: 2.5,
            ken_burns: true,
            vertical: true,
            font_path: "C:\\fonts\\Cinzel Bold.ttf",
            title: layer(41, FrameStyle::GlassBox),
            part: layer(23, FrameStyle::GlassBox),
            accent_color: "#818CF8",
            out_label: "pv",
            card_style: CardStyle::ZoomThrough,
            focus_x: 0.5,
        };
        let chain = build_poster_video_chain(&p);
        assert!(chain.starts_with("[1:v]"));
        assert!(chain.contains("zoompan="));
        assert!(chain.contains("C\\:/fonts/Cinzel Bold.ttf"));
        assert!(chain.contains(&format!("textfile='{TITLE_TXT_TOKEN}'")), "title via textfile");
        assert!(chain.contains(&format!("textfile='{PART_TXT_TOKEN}'")), "part via textfile");
        assert!(chain.contains("0.5000*w-text_w/2"), "center-anchored x");
        assert!(chain.contains("force_original_aspect_ratio=increase"));
        assert!(chain.ends_with("[pv]"));
    }

    #[test]
    fn all_styles_render() {
        for style in [FrameStyle::None, FrameStyle::GlassBox, FrameStyle::NeonBorder, FrameStyle::CinematicRibbon, FrameStyle::PillBadge, FrameStyle::CleanShadow] {
            let p = PosterChainParams {
                input_index: 0,
                dims: (1280, 720),
                fps: 30,
                poster_duration: 2.0,
                ken_burns: false,
                vertical: false,
                font_path: "/fonts/x.ttf",
                title: layer(40, style),
                part: layer(23, style),
                accent_color: "#34D399",
                out_label: "pv",
                card_style: CardStyle::Classic,
                focus_x: 0.5,
            };
            let chain = build_poster_video_chain(&p);
            assert!(chain.contains("drawtext="), "{:?} missing drawtext", style);
        }
    }

    #[test]
    fn two_line_title_emits_two_textfiles() {
        let mut t = layer(40, FrameStyle::NeonBorder);
        t.lines = vec!["BARIS SATU".into(), "BARIS DUA".into()];
        let p = PosterChainParams {
            input_index: 0,
            dims: (720, 1280),
            fps: 30,
            poster_duration: 2.5,
            ken_burns: false,
            vertical: true,
            font_path: "f.ttf",
            title: t,
            part: layer(20, FrameStyle::None),
            accent_color: "#818CF8",
            out_label: "pv",
            card_style: CardStyle::Classic,
            focus_x: 0.5,
        };
        let chain = build_poster_video_chain(&p);
        assert!(chain.contains(TITLE_TXT_TOKEN), "line 1 token");
        assert!(chain.contains("text_align=center"), "v1.12.0: blok rata tengah per baris");
        // v1.12.0: blok multiline utuh (neon = 2 pass glow+core, bukan
        // per-baris); TITLE2 tidak dipakai lagi
        let n = chain.matches(TITLE_TXT_TOKEN).count();
        assert!(n == 2, "2 pass neon blok judul, got {n}");
        assert!(!chain.contains(TITLE2_TXT_TOKEN), "TITLE2 tidak lagi dipakai");
    }

    #[test]
    fn fit_shrinks_long_title_on_vertical() {
        // 720px canvas: a very long title must shrink well below the base size
        let long = "AJENG FEBRIA HELIKOPTER TURUN KE PADANG IDOL IDOL OFFICIAL MV AMBYAR EVERYWHERE";
        let base = 41.0;
        let f = fit_poster_text(long, 720.0 * 0.88, base, 18.0);
        assert!(f.font_size < base as u32, "must shrink: {}", f.font_size);
        for l in &f.lines {
            let est = text_em_width(l) * f.font_size as f64 * EM_SAFETY;
            assert!(est <= 720.0 * 0.88 + 1e-6, "line '{l}' est {est:.0}px overflows");
        }
    }

    #[test]
    fn fit_wraps_into_two_lines_when_needed() {
        let long = "Tutorial Membuat Konten Video Sinematik Dengan Kamera HP Untuk Pemula Sampai Mahir";
        let f = fit_poster_text(long, 400.0, 40.0, 16.0);
        assert!(f.lines.len() >= 2, "should wrap: {:?}", f.lines);
        assert!(f.lines.len() <= 4, "v1.12.0 max 4 lines (utuh): {:?}", f.lines);
        // v1.12.0: seluruh teks terjaga (tanpa '…')
        assert_eq!(f.lines.join(" "), long, "judul utuh tanpa pemotongan");
    }

    #[test]
    fn fit_very_long_title_fully_visible() {
        // v1.12.0: judul SANGAT panjang tetap tampil SELURUHNYA, tanpa '…'
        let long = "AJENG FEBRIA - HELIKOPTER TURUN KE PADANG _ IDOL IDOL (OFFICIAL MV AMBYAR EVERYWHERE)";
        let f = fit_poster_text(long, 720.0 * 0.88, 46.0, 16.0);
        assert!(f.lines.len() >= 2, "panjang -> beberapa baris: {:?}", f.lines);
        assert_eq!(f.lines.join(" "), long, "seluruh kata ada, tanpa '…'");
        for l in &f.lines {
            let est = text_em_width(l) * f.font_size as f64 * EM_SAFETY;
            assert!(est <= 720.0 * 0.88 + 1e-6, "line '{l}' est {est:.0}px overflows");
        }
    }

    #[test]
    fn fit_impossible_titles_stay_full() {
        // v1.12.0: TIDAK ada lagi pemotongan — judul tak-muapun tampil utuh
        // (baris dibanyakan sampai muat, font tetap di min_fs)
        let long = "a ".repeat(200).trim().to_string();
        let f = fit_poster_text(&long, 300.0, 40.0, 14.0);
        assert_eq!(f.font_size, 14);
        let joined = f.lines.join(" ");
        assert!(!joined.contains('…'), "tanpa ellipsis");
        assert_eq!(joined, long, "SELURUH kata tetap ada");
        for l in &f.lines {
            let est = text_em_width(l) * f.font_size as f64 * EM_SAFETY;
            assert!(est <= 300.0 + 1e-6, "line still overflows: {est:.0}");
        }
    }

    #[test]
    fn fit_short_title_untouched() {
        let f = fit_poster_text("PART 01", 800.0, 23.0, 11.0);
        assert_eq!(f.font_size, 23);
        assert_eq!(f.lines, vec!["PART 01"]);
    }

    #[test]
    fn ribbon_band_follows_title_position() {
        let mut t = layer(40, FrameStyle::CinematicRibbon);
        t.pos_y = 0.5;
        let f = layer_filters(&t, true, "f.ttf", (720, 1280), true, "0x818CF8");
        let band = f.iter().find(|s| s.contains("drawbox")).expect("band exists");
        // band top = 0.5*1280 - (1280*0.215)/2 = 640 - 137.6 = 502
        assert!(band.contains("y=502"), "band follows title: {band}");
    }
    #[test]
    fn video_frame_manual_size() {
        // v1.11.0: LEBAR manual — frame 40% jauh lebih kecil dari auto
        let vpa = build_video_frame_plan("AJENG FEBRIA TERBARU FULL ALBUM POP SUKSE", "PART 01", (1280, 720), 1, "", 70.0, 0.0, false);
        let vpb = build_video_frame_plan("AJENG FEBRIA TERBARU FULL ALBUM POP SUKSE", "PART 01", (1280, 720), 1, "", 40.0, 0.0, false);
        assert!(vpb.main_box.2 < vpa.main_box.2, "lebar manual 40% lebih kecil");
        assert!((vpb.main_box.2 as f64) <= 1280.0 * 0.40 + 1.0, "main = pilihan user");
        assert!(vpb.main_box.2 >= 1280 * 20 / 100, "min 20% lebar video");
        // TINGGI manual 30% — font menyesuaikan; frame = pilihan user
        let vph = build_video_frame_plan("Judul Panjang Satu Baris Saja", "PART 01", (1280, 720), 1, "", 60.0, 30.0, false);
        assert!(vph.main_box.3 as f64 >= 720.0 * 0.30 - 1.0, "tinggi manual dipakai bila >= konten");
        assert!(vph.main_box.3 as f64 <= 720.0 * 0.90 + 1.0);
        // TINGGI manual 5% — font mengecil (min 12) dan frame MENKECIL jauh
        let vpt = build_video_frame_plan("Judul Cukup Panjang Sekali Sekali", "PART 01", (1280, 720), 1, "", 50.0, 5.0, false);
        assert!((vpt.main_box.3 as f64) < 720.0 * 0.16, "tinggi 5% jauh lebih kecil dari auto");
        assert!(vpt.title_fs >= 12, "font tidak di bawah batas baca");
        let n = vpt.title_lines.len() as f64;
        let min_h = n * vpt.title_line_h as f64 + (n - 1.0) * vpt.line_spacing as f64;
        assert!(vpt.main_box.3 as f64 >= min_h, "teks tetap muat di frame");
        // teks tetap UTUH (tanpa pemotongan)
        assert_eq!(vpt.title_lines.join(" "), "Judul Cukup Panjang Sekali Sekali");
    }

    #[test]
    fn title_centered_in_frame() {
        // v1.11.1: garis tengah judul = garis tengah frame (±2px)
        for (wp, hp) in [(70.0f64, 0.0), (40.0, 25.0), (55.0, 55.0), (85.0, 90.0)] {
            let vp = build_video_frame_plan(
                "AJENG FEBRIA TERBARU FULL ALBUM POP SUKSE TERPOPULER DUNIA",
                "PART 12",
                (1280, 720),
                1,
                "",
                wp,
                hp,
                false,
            );
            let cy_rel = vp.title_cy - vp.main_box.1;
            let half = vp.main_box.3 / 2;
            assert!((cy_rel - half).abs() <= 2, "w{wp} h{hp}: judul tidak di tengah ({} vs {})", cy_rel, half);
        }
    }

    #[test]
    fn badge_never_covers_title() {
        // v1.11.0 FIX: badge di tepi atas tidak boleh menyentuh area teks
        for pal in 1..=6u32 {
            let vp = build_video_frame_plan(
                "AJENG FEBRIA TERBARU FULL ALBUM POP SUKSE TERPOPULER DUNIA",
                "PART 12",
                (1280, 720),
                pal,
                "",
                70.0,
                0.0,
                false,
            );
            let badge_bottom = vp.badge_box.1 + vp.badge_box.3;
            let clearance = vp.title_top - badge_bottom;
            assert!(clearance >= 8, "palette {pal}: badge menutupi judul (clearance {clearance}px)");
        }
    }

    #[test]
    fn fit_video_title_long_shows_fully() {
        // permintaan user v1.10.0: judul sangat panjang TAMPIL UTUH (3-4 baris)
        let t = "AJENG FEBRIA TERBARU FULL ALBUM POP SUKSE TERPOPULER DUNIA PENGHurang RAHSIA HATMU SAYANG";
        let f = fit_video_title_real(t, 900.0, 40.0, 14.0, "", 4, None);
        assert!(f.lines.len() <= 4, "maksimal 4 baris, dapat {}", f.lines.len());
        let joined = f.lines.join(" ");
        for w in t.split_whitespace() {
            assert!(joined.contains(w), "kata '{w}' hilang — judul tidak boleh terpotong");
        }
        assert!(!joined.contains('\u{2026}'), "tanpa elipsis");
    }

    #[test]
    fn fit_video_title_cjk_hard_wrap_never_truncates() {
        let t = "这是一段非常长的中文标题没有任何空格需要自动换行保证完整显示全部文字内容不能再被截断了".repeat(3);
        let f = fit_video_title_real(&t, 800.0, 40.0, 14.0, "", 4, None);
        let joined: String = f.lines.join("");
        let clean_t: String = t.chars().filter(|c| !c.is_whitespace()).collect();
        let clean_j: String = joined.chars().filter(|c| !c.is_whitespace()).collect();
        assert_eq!(clean_j.chars().count(), clean_t.chars().count(), "semua karakter harus tampil");
    }

    #[test]
    fn video_frame_plan_layout_sane() {
        let label = "PART 01";
        // style 1: badge di tepi ATAS
        let vp = build_video_frame_plan("Judul Pendek", label, (1280, 720), 1, "", 70.0, 0.0, false);
        assert!(vp.has_title_box && vp.has_badge);
        assert!(!vp.badge_on_bottom);
        assert!(vp.badge_box.1 < vp.main_box.1, "kotak badge di atas box judul");
        assert!(vp.badge_box.1 + (vp.badge_box.3 as i32) / 2 >= vp.main_box.1 - 2, "badge menempel tepi atas");
        assert_eq!(vp.title_cx, (vp.png_w as f64 / 2.0).round() as i32);
        // style 5: badge di tepi BAWAH
        let vp5 = build_video_frame_plan("Judul Pendek", label, (1280, 720), 5, "", 70.0, 0.0, true);
        assert!(vp5.badge_on_bottom);
        assert!(vp5.badge_box.1 > vp5.main_box.1, "kotak badge di bawah box judul");
        // judul kosong → hanya badge
        let vpb = build_video_frame_plan("", label, (1280, 720), 1, "", 70.0, 0.0, false);
        assert!(!vpb.has_title_box && vpb.has_badge);
    }

    #[test]
    fn render_video_frame_png_valid() {
        let vp = build_video_frame_plan(
            "AJENG FEBRIA TERBARU FULL ALBUM POP SUKSE TERPOPULER",
            "PART 07",
            (1280, 720),
            3,
            "",
            70.0,
            0.0,
            false,
        );
        let bytes = render_video_frame_png(&vp, "0x818CF8", "").expect("render sukses");
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']), "magic PNG");
        let img = image::load_from_memory(&bytes).expect("parse PNG");
        assert_eq!((img.width(), img.height()), (vp.png_w, vp.png_h));
        // ada piksel neon (non-transparan) di area frame dan transparan di pojok
        let rgba = img.to_rgba8();
        let corner = rgba.get_pixel(0, 0);
        assert_eq!(corner[3], 0, "pojok PNG transparan (glow margin)");
        let mut ada_neon = false;
        for p in rgba.pixels() {
            if p[3] > 200 {
                ada_neon = true;
                break;
            }
        }
        assert!(ada_neon, "ada piksel frame terlihat");
    }
}

// ---------------------------------------------------------------------------
// v1.10.0 — frame neon KOMPOSIT untuk teks in-video (permintaan user: frame
// persis gambar referensi — judul di dalam box besar, badge PART di kotak
// kecil yang menempel di tepi frame). PNG digambar di sini (crate `image`,
// rounded rect + glow neon via SDF + blur); teks tetap digambar drawtext di
// atasnya sehingga centering memakai text_w/text_h ffmpeg (selalu presisi).
// Layout di-mirror 1:1 oleh `videoFrameLayout` di src/types.ts.
// ---------------------------------------------------------------------------

/// Fit `text` menjadi ≤ `max_lines` baris yang SEMUA muat di `max_w` px:
/// font mengecil sampai SELURUH teks muat (tidak pernah dipotong selama
/// masih di atas `min_fs`) — permintaan user v1.10.0: judul sangat panjang
/// tampil utuh dalam 3-4 baris. Tanpa font real → fallback estimator.
/// v1.11.1: fit DUA DIMENSI — `max_h` (Opsional) = tinggi maksimal blok teks;
/// estimasi tinggi baris = fs*1.17 (Noto), line_spacing = fs*0.28.
pub fn fit_video_title_real(
    text: &str,
    max_w: f64,
    base_fs: f64,
    min_fs: f64,
    font_path: &str,
    max_lines: usize,
    max_h: Option<f64>,
) -> FittedText {
    let fp = font_path.trim().to_string();
    let unit = move |s: &str, fs: f64| match measure_text_px(s, fs, &fp) {
        Some(w) => w * REAL_EM_SAFETY,
        None => text_em_width(s) * EM_SAFETY * fs,
    };
    let h_ok = |lines: &[String], fs: f64| match max_h {
        None => true,
        Some(mh) => {
            let n = lines.len() as f64;
            let ls = (fs * 0.28).round().max(2.0);
            n * (fs * 1.17) + (n - 1.0) * ls <= mh
        }
    };
    let mut fs = base_fs.max(min_fs);
    while fs >= min_fs {
        if let Some(lines) = wrap_words_into(&unit, text, max_w, fs, max_lines) {
            if h_ok(&lines, fs) {
                return FittedText { lines, font_size: fs.round() as u32 };
            }
        }
        fs -= 1.0;
    }
    // upaya terakhir: min_fs dengan jumlah baris longgar (praktis tak terjadi)
    match wrap_words_into(&unit, text, max_w, min_fs, max_lines + 3) {
        Some(lines) => FittedText { lines, font_size: min_fs.round() as u32 },
        None => FittedText { lines: vec![text.trim().to_string()], font_size: min_fs.round() as u32 },
    }
}

/// Word-wrap greedy; kata yang lebih panjang dari `max_w` dipecah per karakter.
/// `None` bila butuh lebih dari `max_lines` baris.
fn wrap_words_into(
    unit: &dyn Fn(&str, f64) -> f64,
    text: &str,
    max_w: f64,
    fs: f64,
    max_lines: usize,
) -> Option<Vec<String>> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Some(vec![text.trim().to_string()]);
    }
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for w in words {
        let cand = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
        if unit(&cand, fs) <= max_w {
            cur = cand;
        } else {
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
            }
            if unit(w, fs) > max_w {
                // satu kata melebihi lebar → pecah per karakter (CJK tanpa spasi)
                let mut piece = String::new();
                for ch in w.chars() {
                    let c2 = format!("{piece}{ch}");
                    if piece.is_empty() || unit(&c2, fs) <= max_w {
                        piece = c2;
                    } else {
                        lines.push(std::mem::take(&mut piece));
                        piece = ch.to_string();
                    }
                }
                cur = piece;
            } else {
                cur = w.to_string();
            }
        }
        if lines.len() > max_lines {
            return None;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.len() > max_lines {
        None
    } else {
        Some(lines)
    }
}

/// Layout frame komposit: ukuran PNG, posisi box judul & kotak badge — semua
/// dalam piksel video; digambar `render_video_frame_png` dan dipakai
/// `ffmpeg_builder` untuk posisi drawtext.
#[derive(Clone, Debug)]
pub struct VideoFramePlan {
    pub style: u32,
    /// Judul ter-fit (≤4 baris, TIDAK dipotong) — ditulis queue manager ke
    /// textfile VTITLE.
    pub title_lines: Vec<String>,
    pub title_fs: u32,
    pub line_spacing: u32,
    /// Pusat-x area teks judul & top-y blok teks di dalam PNG.
    pub title_cx: i32,
    pub title_top: i32,
    pub badge_label: String,
    pub badge_fs: u32,
    /// Pusat kotak badge di dalam PNG (drawtext center via text_w/text_h).
    pub badge_cx: i32,
    pub badge_cy: i32,
    pub badge_on_bottom: bool,
    /// v1.11.0: warna teks badge (gelap di badge terang, putih di gelap).
    pub badge_text_dark: bool,
    /// v1.11.1: garis tengah vertikal judul di PNG (drawtext: y = cy - text_h/2).
    pub title_cy: i32,
    /// v1.11.1: tinggi satu baris (≈ fs*1.17) untuk preview mirror.
    pub title_line_h: u32,
    pub has_title_box: bool,
    pub has_badge: bool,
    /// Geometri box utama (x, y, w, h) dalam piksel PNG — dipakai renderer
    /// langsung agar tidak ada rekonstruksi yang bisa meleset.
    pub main_box: (i32, i32, i32, i32),
    /// Geometri kotak badge (x, y, w, h); (0,0,0,0) bila tanpa badge.
    pub badge_box: (i32, i32, i32, i32),
    pub png_w: u32,
    pub png_h: u32,
}

/// v1.11.0: `w_pct` = lebar frame (% lebar video, teks di-fit ke dalam);
/// `h_pct` = tinggi frame (% tinggi video, 0 = otomatis mengikuti konten);
/// `palette_style` = 1..6 (cyan-magenta, pink-purple, pink-blue, ganda,
/// ribbon, emerald); `badge_on_bottom` = badge menempel di tepi bawah.
pub fn build_video_frame_plan(
    title: &str,
    label: &str,
    dims: (u32, u32),
    palette_style: u32,
    font_path: &str,
    w_pct: f64,
    h_pct: f64,
    badge_on_bottom: bool,
) -> VideoFramePlan {
    let (w, h) = (dims.0 as f64, dims.1 as f64);
    let fp = font_path.trim().to_string();
    let unit = move |s: &str, fs: f64| match measure_text_px(s, fs, &fp) {
        Some(w2) => w2 * REAL_EM_SAFETY,
        None => text_em_width(s) * EM_SAFETY * fs,
    };
    let has_title = !title.trim().is_empty();
    let has_badge = !label.trim().is_empty();

    // v1.11.0: LEBAR manual — teks di-fit ke lebar frame yang dipilih user;
    // v1.11.1: TINGGI manual juga (font menyesuaikan lebar & tinggi frame)
    let target_w = if w_pct > 0.0 {
        (w * w_pct / 100.0).clamp(w * 0.20, w * 0.95)
    } else {
        w * 0.70
    };
    let target_h = if h_pct > 0.0 {
        (h * h_pct / 100.0).clamp(h * 0.05, h * 0.90)
    } else {
        0.0
    };
    let pad_x = w * 0.045;
    let pad_min = (h * 0.008).max(6.0);
    // judul: shrink sampai muat penuh LEBAR dan TINGGI frame (≤4 baris,
    // tanpa pemotongan; fs minimum 12 agar bisa jauh lebih kecil)
    // v1.13.0: font ikut MEMBESAR saat frame dilebarkan (base juga dari
    // LEBAR frame), dibatasi agar tidak absurd (150px)
    let base_fs = (h * 0.050).clamp(22.0, 92.0).max(target_w * 0.105).min(150.0);
    let max_h_fit = if target_h > 0.0 {
        Some((target_h - 2.0 * pad_min).max(h * 0.04))
    } else {
        None
    };
    let fitted = fit_video_title_real(
        title,
        (target_w - 2.0 * pad_x).max(w * 0.12),
        base_fs,
        12.0,
        font_path,
        4,
        max_h_fit,
    );
    let tfs = fitted.font_size.max(12) as f64;
    let ls = (tfs * 0.28).round().max(2.0);
    let n = fitted.lines.len() as f64;
    let block_w = fitted.lines.iter().map(|l| unit(l, tfs)).fold(0.0f64, f64::max);
    // tinggi blok nyata (freetype ascent+descent ≈ 1.17em) — dasar center
    let line_h = tfs * 1.17;
    let block_h = n * line_h + (n - 1.0) * ls;
    // ukuran badge dihitung lebih dulu (dipakai clearance di bawah)
    // v1.13.0: badge ikut ukuran font judul — mengecil saat frame judul
    // mengecil, membesar saat frame dilebarkan (cap 44px)
    let bfs = (tfs * 0.42).clamp(12.0, 44.0);
    let bw = if has_badge { (unit(label, bfs) + 2.0 * bfs * 0.85).clamp(110.0, w * 0.60) } else { 0.0 };
    let bh = if has_badge { bfs * 1.85 } else { 0.0 };
    // v1.11.0 FIX: badge tidak boleh MENUTUPI judul — padding di sisi badge
    // diperbesar melebihi penetrasi badge ke dalam box (bh/2) + jarak aman.
    // v1.11.1: dengan judul di-CENTER, gap atas = (pad_top+pad_bot)/2 — pad
    // sisi badge dibuat >= tinggi badge + jarak aman agar tak pernah dekat
    let badge_clear = if has_badge { bh * 1.05 + 10.0 } else { 0.0 };
    let pad_x = w * 0.045;
    let (pad_y_top, pad_y_bot) = if has_badge && !badge_on_bottom {
        ((tfs * 0.62).max(badge_clear), tfs * 0.62)
    } else if has_badge {
        (tfs * 0.62, (tfs * 0.62).max(badge_clear))
    } else {
        (tfs * 0.62, tfs * 0.62)
    };
    let main_w = if has_title {
        if w_pct > 0.0 {
            target_w // lebar eksplisit pilihan user
        } else {
            (block_w + 2.0 * pad_x).clamp(w * 0.30, w * 0.92)
        }
    } else {
        0.0
    };
    let main_h_auto = (block_h + pad_y_top + pad_y_bot).max(tfs * 1.9);
    let main_h = if has_title {
        if target_h > 0.0 {
            // v1.11.1: tinggi manual DIPAKAI langsung — font sudah di-shrink
            // agar teks muat; minimum hanya tinggi blok teks + pad tipis
            target_h.max(block_h + 2.0 * pad_min)
        } else {
            main_h_auto
        }
    } else {
        0.0
    };

    let glow = (w * 0.020).max(10.0);
    let margin = glow + 4.0;
    let badge_overhang = if has_badge { bh / 2.0 + 2.0 } else { 0.0 };

    let png_w = (main_w.max(bw) + 2.0 * margin).ceil() as u32;
    let main_top = margin + if has_badge && !badge_on_bottom { badge_overhang } else { 0.0 };
    let png_h = (2.0 * margin + main_h + badge_overhang).ceil() as u32;
    let badge_cy = if !has_badge {
        0.0
    } else if has_title {
        if badge_on_bottom { main_top + main_h } else { main_top }
    } else {
        margin + bh / 2.0
    };
    // v1.11.1: judul di-CENTER vertikal di dalam frame (drawtext memakai
    // text_h real freetype, jadi presisi); title_top = perkiraan atas blok
    let title_cy = main_top + main_h / 2.0;
    let title_top = title_cy - block_h / 2.0;

    let main_box = if has_title {
        (
            ((png_w as f64 - main_w) / 2.0).round() as i32,
            main_top.round() as i32,
            main_w.round() as i32,
            main_h.round() as i32,
        )
    } else {
        (0, 0, 0, 0)
    };
    let badge_box = if has_badge {
        (
            // kotak badge di-TENGAH frame (center-x) — nempel di tepi atas/bawah
            ((png_w as f64 - bw) / 2.0).round() as i32,
            (badge_cy - bh / 2.0).round() as i32,
            bw.round() as i32,
            bh.round() as i32,
        )
    } else {
        (0, 0, 0, 0)
    };
    VideoFramePlan {
        style: palette_style,
        badge_text_dark: frame_palette(palette_style, "").badge_text_dark,
        title_cy: title_cy.round() as i32,
        title_line_h: line_h.round() as u32,
        title_lines: fitted.lines,
        title_fs: tfs.round() as u32,
        line_spacing: ls as u32,
        title_cx: (png_w as f64 / 2.0).round() as i32,
        title_top: title_top.round() as i32,
        badge_label: label.to_string(),
        badge_fs: bfs.round() as u32,
        badge_cx: (png_w as f64 / 2.0).round() as i32,
        badge_cy: badge_cy.round() as i32,
        badge_on_bottom,
        has_title_box: has_title,
        has_badge,
        main_box,
        badge_box,
        png_w,
        png_h,
    }
}

// --------------------------- penggambar PNG --------------------------------

/// Parse hex `0xRRGGBB` / `#RRGGBB` → rgb; fallback indigo bila rusak.
fn parse_hex_rgb(s: &str) -> [u8; 3] {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X").trim_start_matches('#');
    if t.len() >= 6 {
        let hx = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).unwrap_or(0);
        [hx(0), hx(2), hx(4)]
    } else {
        [129, 140, 248]
    }
}

/// Signed distance ke rounded-rect (negatif = di dalam).
fn rr_sdf(px: f64, py: f64, x: f64, y: f64, w: f64, h: f64, r: f64) -> f64 {
    let hx = w / 2.0;
    let hy = h / 2.0;
    let dx = (px - (x + hx)).abs() - (hx - r);
    let dy = (py - (y + hy)).abs() - (hy - r);
    let ox = dx.max(0.0);
    let oy = dy.max(0.0);
    (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0) - r
}

struct RgbaCanvas {
    w: u32,
    h: u32,
    px: Vec<u8>, // RGBA
}

impl RgbaCanvas {
    fn new(w: u32, h: u32) -> Self {
        Self { w, h, px: vec![0; (w as usize) * (h as usize) * 4] }
    }

    fn blend(&mut self, x: u32, y: u32, col: [u8; 3], a: f32) {
        if a <= 0.0 {
            return;
        }
        let i = ((y as usize) * self.w as usize + x as usize) * 4;
        let da = self.px[i + 3] as f32 / 255.0;
        let na = (a + da * (1.0 - a)).clamp(0.0, 1.0);
        if na <= 0.0 {
            return;
        }
        for k in 0..3 {
            let src = col[k] as f32 / 255.0;
            let dst = self.px[i + k] as f32 / 255.0;
            let v = (src * a + dst * da * (1.0 - a)) / na;
            self.px[i + k] = (v * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        self.px[i + 3] = (na * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    /// Rounded-rect dengan fill dan/atau stroke (anti-aliased via SDF).
    fn paint_rr(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        r: f64,
        fill: Option<([u8; 3], f32)>,
        stroke: Option<([u8; 3], f32, f64)>,
    ) {
        let x0 = x.floor().max(0.0) as i32;
        let y0 = y.floor().max(0.0) as i32;
        let x1 = (x + w).ceil().min(self.w as f64) as i32;
        let y1 = (y + h).ceil().min(self.h as f64) as i32;
        for py in y0..y1 {
            for pxx in x0..x1 {
                let fx = pxx as f64 + 0.5;
                let fy = py as f64 + 0.5;
                let d = rr_sdf(fx, fy, x, y, w, h, r);
                if let Some((col, a)) = fill {
                    let cov = ((0.5 - d) as f32).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        self.blend(pxx as u32, py as u32, col, a * cov);
                    }
                }
                if let Some((col, a, t)) = stroke {
                    let cov = ((t / 2.0 + 0.5 - d.abs()) as f32).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        self.blend(pxx as u32, py as u32, col, a * cov);
                    }
                }
            }
        }
    }

    /// Cat mask (blurred) sebagai lapisan glow berwarna.
    fn paint_mask_glow(&mut self, mask: &image::GrayImage, col: [u8; 3], strength: f32) {
        for py in 0..self.h {
            for pxx in 0..self.w {
                let a = mask.get_pixel(pxx, py)[0] as f32 / 255.0 * strength;
                if a > 0.004 {
                    self.blend(pxx, py, col, a);
                }
            }
        }
    }
}

/// Mask cakupan stroke rounded-rect (untuk glow: di-blur lalu dicat).
fn stroke_mask(w: u32, h: u32, x: f64, y: f64, rw: f64, rh: f64, r: f64, t: f64) -> image::GrayImage {
    let mut m = image::GrayImage::new(w, h);
    let x0 = x.floor().max(0.0) as i32;
    let y0 = y.floor().max(0.0) as i32;
    let x1 = (x + rw).ceil().min(w as f64) as i32;
    let y1 = (y + rh).ceil().min(h as f64) as i32;
    for py in y0..y1 {
        for pxx in x0..x1 {
            let d = rr_sdf(pxx as f64 + 0.5, py as f64 + 0.5, x, y, rw, rh, r).abs();
            let cov = (t / 2.0 + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                m.put_pixel(pxx as u32, py as u32, image::Luma([(cov * 255.0) as u8]));
            }
        }
    }
    m
}

/// Palet per style — SINKRON dengan videoTitleStyle/videoBadgeStyle (CSS) dan
/// palet v1.9.0: 1 cyan-magenta (ON AIR), 2 pink-purple (LIVE), 3 pink-blue
/// (LIVE), 4 ring ganda, 5 ribbon tebal (badge di bawah).
struct FramePalette {
    frame: [u8; 3],
    frame_stroke2: Option<[u8; 3]>,
    badge_fill: [u8; 3],
    badge_fill_alpha: f32,
    badge_stroke: [u8; 3],
    badge_glow: [u8; 3],
    badge_text_dark: bool,
}

fn frame_palette(style: u32, accent: &str) -> FramePalette {
    match style {
        1 => FramePalette {
            frame: [34, 211, 238],
            frame_stroke2: None,
            badge_fill: [34, 211, 238],
            badge_fill_alpha: 0.92,
            badge_stroke: [255, 255, 255],
            badge_glow: [232, 121, 249],
            badge_text_dark: true,
        },
        2 => FramePalette {
            frame: [192, 132, 252],
            frame_stroke2: None,
            badge_fill: [236, 72, 153],
            badge_fill_alpha: 0.92,
            badge_stroke: [255, 255, 255],
            badge_glow: [139, 92, 246],
            badge_text_dark: true,
        },
        3 => FramePalette {
            frame: [59, 130, 246],
            frame_stroke2: None,
            badge_fill: [236, 72, 153],
            badge_fill_alpha: 0.92,
            badge_stroke: [255, 255, 255],
            badge_glow: [59, 130, 246],
            badge_text_dark: true,
        },
        4 => FramePalette {
            frame: [34, 211, 238],
            frame_stroke2: Some([244, 114, 182]),
            badge_fill: [11, 11, 15],
            badge_fill_alpha: 0.55,
            badge_stroke: [34, 211, 238],
            badge_glow: [244, 114, 182],
            badge_text_dark: false,
        },
        6 => FramePalette {
            // v1.11.0: Emerald (pilihan ke-12)
            frame: [52, 211, 153],
            frame_stroke2: None,
            badge_fill: [52, 211, 153],
            badge_fill_alpha: 0.92,
            badge_stroke: [255, 255, 255],
            badge_glow: [16, 185, 129],
            badge_text_dark: true,
        },
        _ => FramePalette {
            frame: [244, 114, 182],
            frame_stroke2: None,
            badge_fill: [11, 11, 15],
            badge_fill_alpha: 0.85,
            badge_stroke: parse_hex_rgb(accent),
            badge_glow: [236, 72, 153],
            badge_text_dark: false,
        },
    }
}

/// Gambar PNG frame komposit (transparan di luar frame) — overlay ffmpeg.
pub fn render_video_frame_png(
    vp: &VideoFramePlan,
    accent: &str,
    font_path: &str,
) -> Result<Vec<u8>, String> {
    let _ = font_path; // dipakai pemanggil untuk ukuran; layout sudah di vp
    let pal = frame_palette(vp.style, accent);
    let mut c = RgbaCanvas::new(vp.png_w.max(4), vp.png_h.max(4));
    let glow = ((vp.png_w as f64) * 0.020).max(10.0);
    let margin = glow + 4.0;

    if vp.has_title_box {
        let (mx, my, mw, mh) = (vp.main_box.0 as f64, vp.main_box.1 as f64, vp.main_box.2 as f64, vp.main_box.3 as f64);
        let r = (mh * 0.12).clamp(12.0, 30.0);
        // 1. interior glassy gelap agar judul terbaca di video apa pun
        c.paint_rr(mx, my, mw, mh, r, Some(([8, 10, 24], 0.45)), None);
        // 2. glow neon (dua lapis blur)
        let m = stroke_mask(vp.png_w, vp.png_h, mx, my, mw, mh, r, 5.0);
        let g1 = image::imageops::blur(&m, (glow * 0.55) as f32);
        c.paint_mask_glow(&g1, pal.frame, 0.30);
        let g2 = image::imageops::blur(&m, (glow * 0.30) as f32);
        c.paint_mask_glow(&g2, pal.frame, 0.55);
        // 3. stroke inti (+ ring kedua untuk style 4)
        c.paint_rr(mx, my, mw, mh, r, None, Some((pal.frame, 1.0, 5.0)));
        if let Some(c2) = pal.frame_stroke2 {
            let inset = 9.0;
            c.paint_rr(mx + inset, my + inset, mw - 2.0 * inset, mh - 2.0 * inset, (r - inset * 0.6).max(6.0), None, Some((c2, 0.95, 3.0)));
        }
    }

    if vp.has_badge && vp.badge_box.2 > 0 {
        let bfs = vp.badge_fs as f64;
        let (bx, by, bw, bh) = (vp.badge_box.0 as f64, vp.badge_box.1 as f64, vp.badge_box.2 as f64, vp.badge_box.3 as f64);
        let r = if vp.style == 5 { 4.0 } else { (bh * 0.24).clamp(6.0, 16.0) };
        // glow badge + fill + stroke
        let bm = stroke_mask(vp.png_w, vp.png_h, bx, by, bw, bh, r, 4.0);
        let bg = image::imageops::blur(&bm, (bfs * 0.5) as f32);
        c.paint_mask_glow(&bg, pal.badge_glow, 0.55);
        c.paint_rr(bx, by, bw, bh, r, Some((pal.badge_fill, pal.badge_fill_alpha)), None);
        c.paint_rr(bx, by, bw, bh, r, None, Some((pal.badge_stroke, 0.95, 3.0)));
        if vp.style == 4 {
            let inset = 6.0;
            c.paint_rr(bx + inset, by + inset, bw - 2.0 * inset, bh - 2.0 * inset, (r - 3.0).max(3.0), None, Some((pal.badge_glow, 0.9, 2.0)));
        }
    }

    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(image::ImageBuffer::from_raw(c.w, c.h, c.px).ok_or("canvas rusak")?)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|e| format!("gagal encode PNG frame: {e}"))?;
    Ok(out)
}
