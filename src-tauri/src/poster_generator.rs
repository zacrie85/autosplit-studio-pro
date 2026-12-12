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
        let (refit, refit_dropped) = wrap_with(text, max_w, 2, &unit2);
        if !refit_dropped && refit.len() <= 2 && fs_fit >= min_fs {
            let fs_final = fs_fit.floor().max(min_fs.round());
            return FittedText { lines: refit, font_size: fs_final as u32 };
        }
    }
    // 3) truncate at min_fs across 2 lines with an ellipsis
    let unit = |s: &str| width(s, min_fs);
    let (mut lines, _dropped) = wrap_with(text, max_w, 2, &unit);
    if let Some(last) = lines.last_mut() {
        last.push('…');
    }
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
fn line_pos_exprs(layer: &TextLayer, dims: (u32, u32), line_idx: usize, line_count: usize) -> (String, String) {
    let (_w, h) = dims;
    let line_h = layer.font_size as f64 * 1.32;
    let offset_lines = line_idx as f64 - (line_count as f64 - 1.0) / 2.0;
    let y = clamp_pos(layer.pos_y) + offset_lines * line_h / h as f64;
    let x = format!("{:.4}*w-text_w/2", clamp_pos(layer.pos_x));
    let y = format!("{:.4}*h-text_h/2", clamp_pos(y));
    (x, y)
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
    let tokens: [&str; 2] = if is_title {
        [TITLE_TXT_TOKEN, TITLE2_TXT_TOKEN]
    } else {
        [PART_TXT_TOKEN, PART2_TXT_TOKEN]
    };
    let mut out: Vec<String> = Vec::new();

    // shadow extra shared by several styles
    let shadow = |dx: u32, dy: u32, alpha: &str| {
        format!(":shadowcolor=black@{a}:shadowx={dx}:shadowy={dy}", a = alpha, dx = dx, dy = dy)
    };

    match layer.style {
        FrameStyle::None => {
            for (i, _line) in layer.lines.iter().enumerate() {
                let (x, y) = line_pos_exprs(layer, dims, i, layer.lines.len());
                out.push(drawtext_layer(
                    fontfile_escaped,
                    tokens[i.min(1)],
                    &layer.color,
                    fs,
                    &x,
                    &y,
                    &shadow(if is_title { 3 } else { 2 }, if is_title { 3 } else { 2 }, "0.65"),
                ));
            }
        }
        FrameStyle::GlassBox => {
            for (i, _line) in layer.lines.iter().enumerate() {
                let (x, y) = line_pos_exprs(layer, dims, i, layer.lines.len());
                let extra = if is_title {
                    format!(
                        ":box=1:boxcolor=white@0.16:boxborderw={bw}:borderw=1:bordercolor=white@0.30",
                        bw = (fs as f64 * 0.55).round()
                    )
                } else {
                    ":box=1:boxcolor=black@0.42:boxborderw=12:borderw=1:bordercolor=white@0.40".to_string()
                };
                out.push(drawtext_layer(fontfile_escaped, tokens[i.min(1)], &layer.color, fs, &x, &y, &extra));
            }
        }
        FrameStyle::NeonBorder => {
            // soft glow pass under a crisp neon-outlined text
            for (i, _line) in layer.lines.iter().enumerate() {
                let (x, y) = line_pos_exprs(layer, dims, i, layer.lines.len());
                out.push(drawtext_layer(
                    fontfile_escaped,
                    tokens[i.min(1)],
                    title_color_fallback,
                    fs,
                    &x,
                    &y,
                    ":borderw=10:bordercolor=0x818CF8@0.28",
                ));
            }
            for (i, _line) in layer.lines.iter().enumerate() {
                let (x, y) = line_pos_exprs(layer, dims, i, layer.lines.len());
                out.push(drawtext_layer(
                    fontfile_escaped,
                    tokens[i.min(1)],
                    &layer.color,
                    fs,
                    &x,
                    &y,
                    ":borderw=2:bordercolor=0x818CF8",
                ));
            }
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
            for (i, _line) in layer.lines.iter().enumerate() {
                let (x, y) = line_pos_exprs(layer, dims, i, layer.lines.len());
                let extra = if is_title {
                    shadow(1, 1, "0.6")
                } else {
                    ":box=1:boxcolor=black@0.55:boxborderw=10".to_string()
                };
                out.push(drawtext_layer(fontfile_escaped, tokens[i.min(1)], &layer.color, fs, &x, &y, &extra));
            }
        }
        FrameStyle::PillBadge => {
            // solid accent pill with dark text
            for (i, _line) in layer.lines.iter().enumerate() {
                let (x, y) = line_pos_exprs(layer, dims, i, layer.lines.len());
                let extra = format!(":box=1:boxcolor=0x818CF8:boxborderw={bw}", bw = (fs as f64 * 0.42).round().max(8.0));
                out.push(drawtext_layer(
                    fontfile_escaped,
                    tokens[i.min(1)],
                    "0x0B0B0F",
                    fs,
                    &x,
                    &y,
                    &extra,
                ));
            }
        }
        FrameStyle::CleanShadow => {
            for (i, _line) in layer.lines.iter().enumerate() {
                let (x, y) = line_pos_exprs(layer, dims, i, layer.lines.len());
                let extra = if is_title { shadow(4, 4, "0.85") } else { shadow(2, 2, "0.80") };
                out.push(drawtext_layer(fontfile_escaped, tokens[i.min(1)], &layer.color, fs, &x, &y, &extra));
            }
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
        assert!(chain.contains(TITLE2_TXT_TOKEN), "line 2 token");
        // the two title lines sit at different y
        let n = chain.matches(TITLE_TXT_TOKEN).count() + chain.matches(TITLE2_TXT_TOKEN).count();
        assert!(n >= 4, "glow+main passes per line for glassbox? got {n}");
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
        assert!(f.lines.len() <= 2, "max 2 lines: {:?}", f.lines);
    }

    #[test]
    fn fit_truncates_impossible_titles() {
        let long = "a ".repeat(200).trim().to_string();
        let f = fit_poster_text(&long, 300.0, 40.0, 14.0);
        assert_eq!(f.font_size, 14);
        let joined = f.lines.join(" ");
        assert!(joined.ends_with('…'), "truncated: {joined}");
        for l in &f.lines {
            let est = text_em_width(l) * f.font_size as f64 * EM_SAFETY;
            assert!(est <= 300.0 + 1e-6, "truncated line still overflows: {est:.0}");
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
}
