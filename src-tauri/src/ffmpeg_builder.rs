//! FFmpeg command builder — pure functions that assemble every argument
//! vector the queue manager executes. No I/O happens here, which makes the
//! whole command surface unit-testable and E2E-testable against a real ffmpeg.
//!
//! Anti-bug rules implemented in this module:
//! * poster intro uses a dummy silent audio track (`anullsrc`, 44.1 kHz stereo)
//!   so the xfade/merge never hits a missing-audio-stream error;
//! * both streams are normalized (`fps`, `format=yuv420p`, `setsar=1`,
//!   `settb=AVTB`, `setpts=PTS-STARTPTS`) before `xfade` (timebase mismatch);
//! * both audio streams are resampled to 44.1 kHz stereo before `acrossfade`;
//! * 2-pass encodes run as two separate valid invocations with a unique
//!   `-passlogfile` per worker;
//! * "Normal" presets pick the first available hardware encoder with a
//!   guaranteed `libx264` fallback.

use crate::poster_generator::{
    anullsrc_input_args, build_poster_video_chain, clamp_pos, fit_poster_text, fit_poster_text_real, is_vertical,
    max_width_frac, min_font_size, poster_layout, TextLayer,
};
use crate::presets::{estimate_vbr_kbps, get_preset, video_bitrate_kbps};
use crate::sanitize::{escape_font_path, fmt_hex_color, fmt_secs};
use crate::types::{AspectMode, CardStyle, ExportPresetId, RenderSettings, VideoJob};

/// Even-number helper: FFmpeg encoders require even dimensions.
pub fn even(n: u32) -> u32 {
    n - (n % 2)
}

pub struct TargetDims {
    pub w: u32,
    pub h: u32,
    pub vertical: bool,
}

/// Resolve output dimensions for the chosen aspect mode + preset.
/// * Original  → source aspect, height clamped to the preset cap (no upscale).
/// * Vertical  → 9:16 canvas (1080x1920 / 720x1280 / 270x480).
pub fn compute_target_dims(aspect: AspectMode, preset_height: u32, src_w: u32, src_h: u32) -> TargetDims {
    let vertical = matches!(aspect, AspectMode::VerticalBlur | AspectMode::VerticalFill);
    if vertical {
        let w = even(preset_height);
        let h = even(w * 16 / 9);
        TargetDims { w, h, vertical }
    } else {
        let h = even(src_h.min(preset_height)).max(2);
        let w = if src_h == 0 {
            even(src_w)
        } else {
            even((src_w as f64 * (h as f64 / src_h as f64)).round() as u32).max(2)
        };
        TargetDims { w, h, vertical }
    }
}

#[derive(Clone, Copy)]
pub struct InputIndices {
    /// Part segment of the source video (opened with -ss/-t).
    pub part: usize,
    /// Extracted poster frame PNG (single image).
    pub frame: usize,
    /// `anullsrc` silent audio (lavfi).
    pub silence: usize,
}

pub const INPUTS: InputIndices = InputIndices { part: 0, frame: 1, silence: 2 };

/// The full render plan for one part, resolved against a real job.
pub struct PartPlan {
    pub part_index: usize, // 1-based
    pub start_sec: f64,
    pub part_duration: f64,
    /// poster + part − transition overlap
    pub total_duration: f64,
    pub frame_ts: f64,
    pub dims: TargetDims,
    /// Title text lines (auto-fitted & wrapped, ≤2 lines — bug #3).
    pub title_lines: Vec<String>,
    pub title_font_size: u32,
    /// Part label lines (normally 1).
    pub part_lines: Vec<String>,
    pub part_font_size: u32,
    /// Normalized center positions (bug #4).
    pub title_pos: (f64, f64),
    pub part_pos: (f64, f64),
    pub fps: u32,
}

pub fn plan_part(
    job: &VideoJob,
    video_index: usize,
    part_index: usize,
    start_sec: f64,
    part_duration: f64,
    settings: &RenderSettings,
    fps: u32,
    font_path: &str,
) -> PartPlan {
    let preset = get_preset(settings.preset);
    let dims = compute_target_dims(settings.aspect, preset.target_height, job.width, job.height);
    let poster = &settings.poster;
    let td = if poster.enabled { poster.transition_duration_sec.min(poster.duration_sec - 0.25).max(0.2) } else { 0.0 };
    let pd = if poster.enabled { poster.duration_sec } else { 0.0 };
    let title = if poster.title_override.trim().is_empty() {
        job.title.clone()
    } else {
        poster.title_override.trim().to_string()
    };
    let label = if poster.part_label_prefix.trim().is_empty() {
        format!("PART {:02}", part_index)
    } else {
        format!("{} {:02}", poster.part_label_prefix.trim().to_uppercase(), part_index)
    };
    let _ = video_index;

    // Auto-fit both text layers (bug #3): shrink → wrap → truncate.
    let layout = poster_layout((dims.w, dims.h), dims.vertical);
    // v1.8.0: fit with the REAL font metrics (same file ffmpeg renders with);
    // falls back to the estimator when the font is unavailable.
    let fitted_title = fit_poster_text_real(
        &title,
        dims.w as f64 * max_width_frac(true),
        layout.title_font_size as f64,
        min_font_size(dims.h, true) as f64,
        font_path,
    );
    let fitted_part = fit_poster_text_real(
        &label,
        dims.w as f64 * max_width_frac(false),
        layout.part_font_size as f64,
        min_font_size(dims.h, false) as f64,
        font_path,
    );

    PartPlan {
        part_index,
        start_sec,
        part_duration,
        total_duration: (pd + part_duration - td).max(1.0),
        frame_ts: crate::poster_generator::compute_frame_timestamp(
            &crate::poster_generator::PartSpan {
                index: part_index,
                start_sec,
                duration_sec: part_duration,
            },
            job,
            poster.auto_extract_frame,
            poster.frame_timestamp_sec,
        ),
        dims,
        title_lines: fitted_title.lines,
        title_font_size: fitted_title.font_size,
        part_lines: fitted_part.lines,
        part_font_size: fitted_part.font_size,
        title_pos: (clamp_pos(poster.title_pos_x), clamp_pos(poster.title_pos_y)),
        part_pos: (clamp_pos(poster.part_pos_x), clamp_pos(poster.part_pos_y)),
        fps,
    }
}

/// Build the `-filter_complex` graph for one part render.
///
/// `include_audio=false` (2-pass analysis) emits a video-only graph so no
/// filter output is left unconnected when `-an` is in effect.
pub fn build_filter_complex(
    job_has_audio: bool,
    plan: &PartPlan,
    settings: &RenderSettings,
    font_path: &str,
    fps: u32,
    include_audio: bool,
) -> String {
    let poster = &settings.poster;
    let dims = (plan.dims.w, plan.dims.h);
    let vertical = plan.dims.vertical;
    let td = poster.transition_duration_sec.min(poster.duration_sec - 0.25).max(0.2);
    let pd = poster.duration_sec;
    let total = plan.total_duration;
    let fade_d = settings.fade_duration_sec.clamp(0.1, 1.0);

    let mut chains: Vec<String> = Vec::new();

    // ---------- poster intro (video) ----------
    if poster.enabled {
        let title_layer = TextLayer::new(
            plan.title_lines.clone(),
            plan.title_font_size,
            fmt_hex_color(&poster.title_color, "FFFFFF"),
            plan.title_pos.0,
            plan.title_pos.1,
            poster.title_frame_style,
        );
        let part_layer = TextLayer::new(
            plan.part_lines.clone(),
            plan.part_font_size,
            fmt_hex_color(&poster.accent_color, "818CF8"),
            plan.part_pos.0,
            plan.part_pos.1,
            poster.frame_style,
        );
        chains.push(build_poster_video_chain(&crate::poster_generator::PosterChainParams {
            input_index: INPUTS.frame,
            dims,
            fps,
            poster_duration: pd,
            ken_burns: poster.ken_burns,
            vertical,
            font_path,
            title: title_layer,
            part: part_layer,
            accent_color: &poster.accent_color,
            out_label: "pv",
            card_style: poster.card_style,
            focus_x: (settings.crop_focus_x / 100.0).clamp(0.0, 1.0),
        }));
    }

    // ---------- main part (video) ----------
    // IMPORTANT: `fps` must come AFTER `settb=AVTB` — settb resets frame_rate
    // and `xfade` refuses inputs whose frame rate is not constant.
    let normalize = format!(
        "setpts=PTS-STARTPTS,settb=AVTB,fps={fps},format=yuv420p,setsar=1",
        fps = fps
    );
    if vertical && settings.aspect == AspectMode::VerticalFill {
        // FULL-CROP fill (v1.6.0): scale to cover, then crop a 9:16 window
        // whose horizontal center follows the user slider (0..100, 50=center).
        let (w, h) = dims;
        let fx = (settings.crop_focus_x / 100.0).clamp(0.0, 1.0);
        chains.push(format!(
            "[{i}:v]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}:x='(iw-{w})*{fx:.4}',{norm}[mv]",
            i = INPUTS.part,
            w = w,
            h = h,
            fx = fx,
            norm = normalize
        ));
    } else if vertical {
        let (w, h) = dims;
        chains.push(format!(
            "[{i}:v]split=2[bga][fga];\
[bga]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},boxblur=24:6,eq=brightness=-0.08[bgb];\
[fga]scale={w}:{h}:force_original_aspect_ratio=decrease[fgb];\
[bgb][fgb]overlay=(W-w)/2:(H-h)/2,{norm}[mv]",
            i = INPUTS.part,
            w = w,
            h = h,
            norm = normalize
        ));
    } else {
        chains.push(format!(
            "[{i}:v]scale={w}:{h},{norm}[mv]",
            i = INPUTS.part,
            w = dims.0,
            h = dims.1,
            norm = normalize
        ));
    }

    // ---------- in-video text overlays (v1.6.0, relayout v1.8.0) ----------
    // Title + "PART NN" burned INTO the video part itself (not only on the
    // poster cover). v1.8.0 FIX: use the SAME fitted lines/sizes as the
    // poster card (fit_poster_text_real) instead of re-rendering the raw
    // one-line title at a fixed larger size — long titles no longer overflow
    // the frame edges — and stack the badge ABOVE the title block so the two
    // never overlap.
    let mut main_label = "mv".to_string();
    if poster.enabled && (settings.video_title_text || settings.video_part_badge) {
        let font = escape_font_path(font_path);
        let (w, h) = dims;
        let badge_fs = plan.part_font_size.max(14);
        let title_fs = plan.title_font_size.max(16);
        let badge_y = ((h as f64 * 0.030).round() as u32).max(8);
        let title_y = badge_y + ((badge_fs as f64 * 1.62).round() as u32);
        let mut layers: Vec<String> = Vec::new();
        if settings.video_part_badge {
            layers.push(format!(
                "drawtext=fontfile='{f}':textfile='{t}':fontcolor=0x0B0B0F:fontsize={fs}:x='w-text_w-{m}':y={y}:box=1:boxcolor=0x{ac}@0.92:boxborderw=9",
                f = font,
                t = crate::poster_generator::VPART_TXT_TOKEN,
                ac = poster.accent_color.trim_start_matches("0x").trim_start_matches('#'),
                fs = badge_fs,
                m = (w as f64 * 0.035).round().max(16.0),
                y = badge_y
            ));
        }
        if settings.video_title_text {
            layers.push(format!(
                "drawtext=fontfile='{f}':textfile='{t}':fontcolor={c}:fontsize={fs}:line_spacing={ls}:x='(w-text_w)/2':y={y}:box=1:boxcolor=black@0.45:boxborderw=10:shadowcolor=black@0.6:shadowx=1:shadowy=1",
                f = font,
                t = crate::poster_generator::VTITLE_TXT_TOKEN,
                c = fmt_hex_color(&poster.title_color, "FFFFFF"),
                fs = title_fs,
                ls = ((title_fs as f64 * 0.28).round() as u32).max(2),
                y = title_y
            ));
        }
        if !layers.is_empty() {
            chains.push(format!("[mv]{layers}[mvt]", layers = layers.join(",")));
            main_label = "mvt".to_string();
        }
    }

    // ---------- audio ----------
    if include_audio {
        if poster.enabled && job_has_audio {
            // dummy silence under the static poster, resampled real audio,
            // then acrossfade merge (equal 44.1 kHz stereo on both inputs)
            chains.push(format!(
                "[{s}:a]atrim=0:{pd},asetpts=PTS-STARTPTS[sila]",
                s = INPUTS.silence,
                pd = fmt_secs(pd)
            ));
            chains.push(format!(
                "[{p}:a]aresample=44100,aformat=sample_fmts=fltp:channel_layouts=stereo,asetpts=PTS-STARTPTS[sa]",
                p = INPUTS.part
            ));
            chains.push(format!("[sila][sa]acrossfade=d={}[af0]", fmt_secs(td)));
        } else if poster.enabled {
            // no source audio: the (extended) silence covers the whole part
            chains.push(format!(
                "[{s}:a]atrim=0:{tot},asetpts=PTS-STARTPTS[af0]",
                s = INPUTS.silence,
                tot = fmt_secs(total)
            ));
        } else if job_has_audio {
            chains.push(format!(
                "[{p}:a]aresample=44100,aformat=sample_fmts=fltp:channel_layouts=stereo,asetpts=PTS-STARTPTS[af0]",
                p = INPUTS.part
            ));
        } else {
            chains.push(format!(
                "[{s}:a]atrim=0:{tot},asetpts=PTS-STARTPTS[af0]",
                s = INPUTS.silence,
                tot = fmt_secs(total)
            ));
        }
    }

    // ---------- video xfade (poster -> main) ----------
    if poster.enabled {
        chains.push(format!(
            "[pv]{ml}xfade=transition={t}:duration={td}:offset={off}[xf0]",
            ml = format!("[{}]", main_label),
            t = poster.transition.xfade_name(),
            td = fmt_secs(td),
            off = fmt_secs((pd - td).max(0.05))
        ));
    }

    // ---------- global fades ----------
    let video_label = if poster.enabled { "xf0" } else { &main_label };
    if settings.fade_in_out {
        let out_start = (total - fade_d).max(0.0);
        chains.push(format!(
            "[{v}]fade=t=in:st=0:d={d},fade=t=out:st={os}:d={d}[vout]",
            v = video_label,
            d = fmt_secs(fade_d),
            os = fmt_secs(out_start)
        ));
        if include_audio {
            chains.push(format!(
                "[af0]afade=t=in:st=0:d={d},afade=t=out:st={os}:d={d}[aout]",
                d = fmt_secs(fade_d),
                os = fmt_secs(out_start)
            ));
        }
    } else {
        chains.push(format!("[{v}]null[vout]", v = video_label));
        if include_audio {
            chains.push("[af0]anull[aout]".to_string());
        }
    }

    chains.join(";")
}

/// Core argument vector shared by every render invocation.
/// `map_audio=false` (2-pass analysis pass) maps video only, matching `-an`.
fn base_render_args(
    input: &str,
    plan: &PartPlan,
    settings: &RenderSettings,
    _font_path: &str, // drawtext lives inside the filter graph, not the args
    job_has_audio: bool,
    map_audio: bool,
    graph: &str,
) -> Vec<String> {
    let poster = &settings.poster;
    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-y".into(),
        "-loglevel".into(),
        "error".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-nostats".into(),
        // part segment (fast, accurate seek: -ss before -i)
        "-ss".into(),
        fmt_secs(plan.start_sec),
        "-t".into(),
        fmt_secs(plan.part_duration),
        "-i".into(),
        input.to_string(),
    ];
    if poster.enabled {
        args.push("-i".into());
        args.push(POSTER_FRAME_PLACEHOLDER.into());
    }
    args.extend(anullsrc_input_args(if poster.enabled && job_has_audio {
        poster.duration_sec
    } else {
        plan.total_duration
    }));
    args.push("-filter_complex".into());
    args.push(graph.to_string());
    args.push("-map".into());
    args.push("[vout]".into());
    if map_audio {
        args.push("-map".into());
        args.push("[aout]".into());
    }
    args
}

/// Sentinel replaced by the queue manager with the extracted frame path
/// (kept so builders stay pure & testable without touching the filesystem).
pub const POSTER_FRAME_PLACEHOLDER: &str = "{{POSTER_FRAME}}";

/// Video codec arguments for the chosen preset & encoder availability.
pub fn codec_args_for_pass(
    preset_id: ExportPresetId,
    pass: Option<u32>,
    passlogfile: Option<&str>,
    hw_encoder: Option<&str>,
    dims: (u32, u32),
    fps: f64,
    total_duration: f64,
    nvenc_for_capped: bool,
    hw_for_normal: bool,
) -> Vec<String> {
    let preset = get_preset(preset_id);
    let mut args: Vec<String> = Vec::new();

    if preset.two_pass {
        match pass {
            Some(1) => {
                args.extend(vec!["-c:v".into(), "libx264".into()]);
                if let Some(v) = video_bitrate_kbps(preset, total_duration) {
                    args.extend(vec!["-b:v".into(), format!("{:.0}k", v)]);
                }
                args.extend(vec!["-preset".into(), "medium".into()]);
                args.extend(vec!["-pass".into(), "1".into()]);
                if let Some(pl) = passlogfile {
                    args.extend(vec!["-passlogfile".into(), pl.into()]);
                }
                args.extend(vec!["-an".into(), "-f".into(), "null".into()]);
                return args;
            }
            Some(2) => {
                if nvenc_for_capped && hw_encoder == Some("h264_nvenc") {
                    args.extend(vec!["-c:v".into(), "h264_nvenc".into()]);
                    if let Some(v) = video_bitrate_kbps(preset, total_duration) {
                        args.extend(vec![
                            "-rc".into(), "vbr".into(),
                            "-2pass".into(), "1".into(),
                            "-b:v".into(), format!("{:.0}k", v),
                            "-maxrate".into(), format!("{:.0}k", v),
                            "-bufsize".into(), format!("{:.0}k", v * 2.0),
                        ]);
                    }
                } else {
                    args.extend(vec!["-c:v".into(), "libx264".into()]);
                    if let Some(v) = video_bitrate_kbps(preset, total_duration) {
                        args.extend(vec![
                            "-b:v".into(), format!("{:.0}k", v),
                            "-maxrate".into(), format!("{:.0}k", v),
                            "-bufsize".into(), format!("{:.0}k", v * 2.0),
                            "-preset".into(), "medium".into(),
                        ]);
                    }
                }
                args.extend(vec!["-pass".into(), "2".into()]);
                if let Some(pl) = passlogfile {
                    args.extend(vec!["-passlogfile".into(), pl.into()]);
                }
                return args;
            }
            None | Some(_) => {
                // Defensive fallback: treat like pass 2 without pass flags.
                args.extend(vec!["-c:v".into(), "libx264".into()]);
                if let Some(v) = video_bitrate_kbps(preset, total_duration) {
                    args.extend(vec![
                        "-b:v".into(), format!("{:.0}k", v),
                        "-maxrate".into(), format!("{:.0}k", v),
                        "-bufsize".into(), format!("{:.0}k", v * 2.0),
                        "-preset".into(), "medium".into(),
                    ]);
                }
                return args;
            }
        }
    }

    // Single-pass "Normal" presets.
    let hw = hw_for_normal.then(|| hw_encoder).flatten().map(str::to_string);
    match hw.as_deref() {
        Some(enc @ ("h264_nvenc" | "h264_amf" | "h264_qsv" | "h264_videotoolbox")) => {
            args.extend(vec!["-c:v".into(), enc.into()]);
            match enc {
                "h264_nvenc" => {
                    args.extend(vec!["-rc".into(), "vbr".into(), "-cq".into(), preset.crf.unwrap_or(23).to_string(), "-b:v".into(), "0".into()]);
                }
                "h264_qsv" => {
                    args.extend(vec!["-global_quality".into(), preset.crf.unwrap_or(23).to_string(), "-preset".into(), "medium".into()]);
                }
                "h264_amf" => {
                    args.extend(vec!["-quality".into(), "quality".into()]);
                }
                "h264_videotoolbox" => {
                    args.extend(vec!["-b:v".into(), format!("{:.0}k", estimate_vbr_kbps(dims.0, dims.1, fps))]);
                }
                _ => {}
            }
        }
        _ => {
            args.extend(vec![
                "-c:v".into(), "libx264".into(),
                "-crf".into(), preset.crf.unwrap_or(23).to_string(),
                "-preset".into(), "medium".into(),
            ]);
        }
    }
    args
}

/// Complete argument vector for ONE ffmpeg invocation of a part.
/// `pass` selects 1 / 2 (two-pass presets) or None (single pass).
#[allow(clippy::too_many_arguments)]
pub fn build_part_render_args(
    _ffmpeg: &str,
    input: &str,
    poster_frame_path: &str,
    output_path: &str,
    plan: &PartPlan,
    settings: &RenderSettings,
    font_path: &str,
    job_has_audio: bool,
    fps: u32,
    hw_encoder: Option<&str>,
    pass: Option<u32>,
    passlogfile: Option<&str>,
) -> Vec<String> {
    let graph = build_filter_complex(job_has_audio, plan, settings, font_path, fps, pass != Some(1));
    let mut args = base_render_args(
        input,
        plan,
        settings,
        font_path,
        job_has_audio,
        pass != Some(1), // analysis pass maps video only
        &graph,
    );
    // swap the sentinel for the real extracted frame path
    if let Some(pos) = args.iter().position(|a| a == POSTER_FRAME_PLACEHOLDER) {
        args[pos] = poster_frame_path.to_string();
    }

    let preset = get_preset(settings.preset);
    let audio_kbps = format!("{}k", preset.audio_kbps as u32);
    args.extend(codec_args_for_pass(
        settings.preset,
        pass,
        passlogfile,
        hw_encoder,
        (plan.dims.w, plan.dims.h),
        fps as f64,
        plan.total_duration,
        settings.nvenc_for_capped,
        settings.hw_for_normal,
    ));

    if pass != Some(1) {
        args.extend(vec!["-c:a".into(), "aac".into(), "-b:a".into(), audio_kbps]);
        args.extend(vec!["-pix_fmt".into(), "yuv420p".into()]);
        args.extend(vec!["-movflags".into(), "+faststart".into()]);
        args.extend(vec!["-t".into(), fmt_secs(plan.total_duration)]);
        args.push(output_path.to_string());
    } else {
        // pass 1 writes to null; null path depends on the host OS
        if cfg!(windows) {
            args.push("NUL".into());
        } else {
            args.push("/dev/null".into());
        }
    }
    args
}

/// ffprobe argument vector (JSON metadata).
pub fn build_probe_args(ffprobe: &str, input: &str) -> Vec<String> {
    vec![
        ffprobe.into(),
        "-v".into(),
        "error".into(),
        "-print_format".into(),
        "json".into(),
        "-show_format".into(),
        "-show_streams".into(),
        input.into(),
    ]
}

/// Extract a single high-quality frame for the poster background.
pub fn build_extract_frame_args(input: &str, ts_sec: f64, out_png: &str) -> Vec<String> {
    vec![
        "-hide_banner".into(),
        "-y".into(),
        "-loglevel".into(),
        "error".into(),
        "-ss".into(),
        fmt_secs(ts_sec),
        "-i".into(),
        input.into(),
        "-frames:v".into(),
        "1".into(),
        "-q:v".into(),
        "2".into(),
        out_png.into(),
    ]
}

/// Which hw encoders do we care about, in priority order.
pub const HW_ENCODER_PRIORITY: [&str; 4] =
    ["h264_nvenc", "h264_amf", "h264_qsv", "h264_videotoolbox"];

/// Pick the first available hardware encoder from `ffmpeg -encoders` output.
/// Arguments for streaming small grayscale candidate frames from the
/// shared-poster scan window (5-30 s by default) over stdout as rawvideo.
pub fn build_scan_scene_args(input: &str, start_sec: f64, end_sec: f64, rate: f64) -> Vec<String> {
    vec![
        "-hide_banner".into(),
        "-loglevel".into(), "error".into(),
        "-nostdin".into(),
        "-y".into(),
        "-ss".into(), fmt_secs(start_sec.max(0.0)),
        "-to".into(), fmt_secs(end_sec),
        "-i".into(), input.into(),
        "-vf".into(),
        format!("fps={r},scale=64:36,format=gray", r = fmt_secs(rate)),
        "-map".into(), "0:v:0".into(),
        "-f".into(), "rawvideo".into(),
        "pipe:1".into(),
    ]
}

pub fn pick_hw_encoder(encoders_output: &str) -> Option<String> {
    HW_ENCODER_PRIORITY
        .iter()
        .find(|e| encoders_output.contains(*e))
        .map(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{SplitConfig, SplitMode};

    fn settings() -> RenderSettings {
        RenderSettings {
            split: SplitConfig { mode: SplitMode::FixedDuration, part_duration_sec: 10.0, part_count: 4 },
            ..Default::default()
        }
    }

    fn plan() -> PartPlan {
        plan_part(
            &VideoJob {
                id: "v".into(),
                path: "C:/v/a.mp4".into(),
                title: "Judul: Test, 'Quote'".into(),
                duration_sec: 120.0,
                width: 1920,
                height: 1080,
                fps: 30.0,
                has_audio: true,
            },
            1,
            1,
            0.0,
            10.0,
            &settings(),
            30,
            "",
        )
    }

    #[test]
    fn dims_original_no_upscale() {
        let d = compute_target_dims(AspectMode::Original, 720, 1920, 1080);
        assert_eq!((d.w, d.h), (1280, 720));
        // 4k source down to 1080
        let d2 = compute_target_dims(AspectMode::Original, 1080, 3840, 2160);
        assert_eq!((d2.w, d2.h), (1920, 1080));
        // small source is NOT upscaled
        let d3 = compute_target_dims(AspectMode::Original, 1080, 640, 360);
        assert_eq!((d3.w, d3.h), (640, 360));
    }

    #[test]
    fn dims_vertical() {
        let d = compute_target_dims(AspectMode::VerticalBlur, 1080, 1920, 1080);
        assert_eq!((d.w, d.h), (1080, 1920));
        let d2 = compute_target_dims(AspectMode::VerticalBlur, 720, 1920, 1080);
        assert_eq!((d2.w, d2.h), (720, 1280));
        let d3 = compute_target_dims(AspectMode::VerticalBlur, 270, 1920, 1080);
        assert_eq!((d3.w, d3.h), (270, 480));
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
    fn mv_overlay_uses_fitted_sizes_and_stacks_badge_above_title() {
        let mut s = settings();
        s.aspect = AspectMode::VerticalFill;
        s.poster.enabled = true;
        s.video_title_text = true;
        s.video_part_badge = true;
        let j = VideoJob {
            id: "v".into(),
            path: "C:/v/a.mp4".into(),
            // judul panjang ala YouTube — dulu dirender satu baris fs tetap 65px
            // dan terpotong di tepi kiri/kanan frame (laporan user v1.7.0)
            title: "AJENG FEBRIA - HELIKOPTER TURUN KE PADANG _ IDOL IDOL (OFFICIAL MV AMBEYAR)".into(),
            duration_sec: 120.0,
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_audio: true,
        };
        let p = plan_part(&j, 1, 1, 0.0, 10.0, &s, 30, "");
        let g = build_filter_complex(true, &p, &s, "f.ttf", 30, true);
        // (1) ukuran judul overlay = hasil fit (bukan lagi fs tetap h*0.034)
        assert!(g.contains(&format!("fontsize={}", p.title_font_size.max(16))), "mv title pakai ukuran fit");
        // (2) SEMUA baris hasil fit ikut (file gabungan), bukan hanya baris 1
        assert!(g.contains(crate::poster_generator::VTITLE_TXT_TOKEN), "file gabungan judul");
        assert!(g.contains(crate::poster_generator::VPART_TXT_TOKEN), "file gabungan badge");
        assert!(g.contains("line_spacing="), "jarak antar baris diatur");
        // (3) setiap baris hasil fit muat di dalam 88% lebar frame (estimator)
        let max_w = p.dims.w as f64 * max_width_frac(true);
        for line in &p.title_lines {
            let w = crate::poster_generator::text_em_width(line) * 1.10 * p.title_font_size as f64;
            assert!(w <= max_w + 0.5, "baris judul muat di frame: {line:?}");
        }
        // (4) badge berada DI ATAS blok judul (tidak pernah menimpa teks)
        let seg = |token: &str| {
            let a = g.find(token).unwrap();
            let b = g[a..].find("drawtext=").map(|i| a + i).unwrap_or(g.len());
            g[a..b].to_string()
        };
        let y_of = |segm: &str| -> u32 {
            let i = segm.find("y=").unwrap();
            let rest = &segm[i + 2..];
            let d: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            d.parse().unwrap()
        };
        let part_seg = seg(crate::poster_generator::VPART_TXT_TOKEN);
        let title_seg = seg(crate::poster_generator::VTITLE_TXT_TOKEN);
        assert!(y_of(&part_seg) < y_of(&title_seg), "badge di atas judul");
        // (5) badge berada di dalam margin kanan frame
        let m = ((p.dims.w as f64 * 0.035).round() as u32).max(16);
        assert!(part_seg.contains(&format!("w-text_w-{m}")), "badge rata kanan dengan margin");
    }

    #[test]
    fn graph_contains_every_required_element() {
        let p = plan();
        let s = settings();
        let g = build_filter_complex(true, &p, &s, "C\\:/fonts/Cinzel-Bold.ttf", 30, true);
        assert!(g.contains("anullsrc") == false); // anullsrc lives in inputs, not graph
        // v1.6.0: in-video title/badge overlays rename the main video label
        assert!(g.contains("[mv]drawtext="), "in-video overlays on main video");
        assert!(g.contains("[pv][mvt]xfade=transition=fade"));
        assert!(g.contains("acrossfade="));
        assert!(g.contains("aresample=44100"));
        assert!(g.contains("format=yuv420p"));
        assert!(g.contains("settb=AVTB"));
        assert!(g.contains("fade=t=in"));
        assert!(g.contains("[vout]") && g.contains("[aout]"));
        assert!(!g.contains("{{POSTER_FRAME}}"));
    }

    #[test]
    fn graph_no_audio_source_falls_back_to_silence() {
        let p = plan();
        let s = settings();
        let g = build_filter_complex(false, &p, &s, "f.ttf", 30, true);
        assert!(!g.contains("[0:a]"), "graph must not reference the missing audio stream");
        assert!(g.contains("[2:a]atrim"));
    }

    #[test]
    fn vertical_graph_has_blur_background() {
        let mut s = settings();
        s.aspect = AspectMode::VerticalBlur;
        let p = plan_part(
            &VideoJob { id: "v".into(), path: "p".into(), title: "T".into(), duration_sec: 120.0, width: 1920, height: 1080, fps: 30.0, has_audio: true },
            1, 1, 0.0, 10.0, &s, 30, "",
        );
        let g = build_filter_complex(true, &p, &s, "f.ttf", 30, true);
        assert!(g.contains("boxblur=24:6"));
        assert!(g.contains("force_original_aspect_ratio=decrease"));
        assert!(g.contains("overlay=(W-w)/2:(H-h)/2"));
    }

    #[test]
    fn render_args_two_pass_valid_separate_invocations() {
        let p = plan();
        let s = settings();
        let f = "ffmpeg";
        let a1 = build_part_render_args(f, "in.mp4", "frame.png", "out.mp4", &p, &s, "C\\:/f.ttf", true, 30, None, Some(1), Some("/tmp/pl1"));
        let a2 = build_part_render_args(f, "in.mp4", "frame.png", "out.mp4", &p, &s, "C\\:/f.ttf", true, 30, None, Some(2), Some("/tmp/pl1"));
        assert!(a1.contains(&"-pass".to_string()) && a1.contains(&"1".to_string()));
        assert!(a1.contains(&"-an".to_string()) && a1.contains(&"-f".to_string()) && a1.contains(&"null".to_string()));
        // analysis pass maps video ONLY (audio would fight `-an`)
        assert!(!a1.iter().any(|a| a == "[aout]"), "pass 1 must not map audio");
        assert!(a2.iter().any(|a| a == "[aout]"), "pass 2 maps audio");
        assert!(a2.contains(&"-pass".to_string()) && a2.contains(&"2".to_string()));
        assert!(a2.iter().any(|a| a == "-b:v"));
        assert!(a2.iter().any(|a| a == "-maxrate"));
        assert!(a2.contains(&"out.mp4".to_string()));
        assert!(!a1.contains(&"out.mp4".to_string()));
        assert!(a1.contains(&"frame.png".to_string()), "sentinel replaced by real frame path");
        assert!(!a1.contains(&"{{POSTER_FRAME}}".to_string()));
    }

    #[test]
    fn render_args_crf_single_pass() {
        let mut s = settings();
        s.preset = ExportPresetId::P1080Normal;
        let p = plan();
        let a = build_part_render_args("ffmpeg", "in.mp4", "frame.png", "out.mp4", &p, &s, "f.ttf", true, 30, None, None, None);
        assert!(a.contains(&"-crf".to_string()) && a.contains(&"20".to_string()));
        assert!(a.contains(&"h264_nvenc".to_string()) == false);
    }

    #[test]
    fn hw_encoder_picking() {
        let out = " A... h264_amf  ... libx264";
        assert_eq!(pick_hw_encoder(out).unwrap(), "h264_amf");
        assert_eq!(pick_hw_encoder(" A... h264_nvenc h264_amf ...").unwrap(), "h264_nvenc");
        assert_eq!(pick_hw_encoder("only libx264 here"), None);
    }

    #[test]
    fn extract_frame_args() {
        let a = build_extract_frame_args("in.mp4", 12.5, "f.png");
        assert_eq!(a.iter().filter(|x| *x == "-ss").count(), 1);
        assert!(a.contains(&"12.500".to_string()));
        assert!(a.contains(&"f.png".to_string()));
    }
}
