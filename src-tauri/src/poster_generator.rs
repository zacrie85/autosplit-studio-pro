//! Poster / cover-intro composition + part-split planning.
//!
//! Pure module (no I/O): builds the FFmpeg filter fragment that turns one
//! extracted frame into the 2-3 s poster intro, and computes how a video is
//! split into parts.

use crate::sanitize::{escape_drawtext_text, escape_font_path, fmt_hex_color, fmt_secs};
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

pub struct PosterLayout {
    pub title_font_size: u32,
    pub part_font_size: u32,
    pub title_x: &'static str,
    pub title_y: &'static str,
    pub part_x: &'static str,
    pub part_y: &'static str,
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

/// Text geometry depends on the canvas: vertical 9:16 puts the title block in
/// the blurred upper zone; landscape uses a lower-third composition.
pub fn poster_layout(dims: (u32, u32), vertical: bool) -> PosterLayout {
    let h = dims.1 as f64;
    if vertical {
        PosterLayout {
            title_font_size: clamp_u32(h * 0.032, 24, 110),
            part_font_size: clamp_u32(h * 0.018, 14, 56),
            title_x: "(w-text_w)/2",
            title_y: "0.185*h",
            part_x: "(w-text_w)/2",
            part_y: "0.115*h",
        }
    } else {
        PosterLayout {
            title_font_size: clamp_u32(h * 0.056, 22, 110),
            part_font_size: clamp_u32(h * 0.032, 14, 56),
            title_x: "(w-text_w)/2",
            title_y: "0.72*h-th",
            part_x: "(w-text_w)/2",
            part_y: "0.60*h-th",
        }
    }
}

fn drawtext(
    fontfile_escaped: &str,
    text_escaped: &str,
    color_0x: &str,
    font_size: u32,
    x: &str,
    y: &str,
    extra: &str,
) -> String {
    format!(
        "drawtext=fontfile='{f}':text='{t}':fontcolor={c}:fontsize={fs}:x='{x}':y='{y}'{extra}",
        f = fontfile_escaped,
        t = text_escaped,
        c = color_0x,
        fs = font_size,
        x = x,
        y = y,
        extra = extra,
    )
}

/// Drawtext/drawbox fragments for the selected frame style.
/// `dims` + `vertical` are needed by `CinematicRibbon` to place its bands.
pub fn style_filters(
    style: FrameStyle,
    fontfile_escaped: &str,
    title_escaped: &str,
    part_label_escaped: &str,
    title_color: &str,
    accent_color: &str,
    dims: (u32, u32),
    vertical: bool,
) -> Vec<String> {
    let layout = poster_layout(dims, vertical);
    let title_c = fmt_hex_color(title_color, "FFFFFF");
    let accent_c = fmt_hex_color(accent_color, "818CF8");
    let tf = layout.title_font_size;
    let pf = layout.part_font_size;
    let (tx, ty, px, py) =
        (layout.title_x, layout.title_y, layout.part_x, layout.part_y);

    match style {
        FrameStyle::GlassBox => vec![
            drawtext(fontfile_escaped, part_label_escaped, &accent_c, pf, px, py,
                ":box=1:boxcolor=black@0.42:boxborderw=12:borderw=1:bordercolor=white@0.40"),
            drawtext(fontfile_escaped, title_escaped, &title_c, tf, tx, ty,
                ":box=1:boxcolor=white@0.16:boxborderw=22:borderw=1:bordercolor=white@0.30"),
        ],
        FrameStyle::NeonBorder => vec![
            // soft glow pass under a crisp neon-outlined title
            drawtext(fontfile_escaped, title_escaped, &accent_c, tf, tx, ty,
                ":borderw=10:bordercolor=0x818CF8@0.28"),
            drawtext(fontfile_escaped, title_escaped, &title_c, tf, tx, ty,
                ":borderw=2:bordercolor=0x818CF8"),
            drawtext(fontfile_escaped, part_label_escaped, &title_c, pf, px, py,
                ":box=1:boxcolor=black@0.55:borderw=2:bordercolor=0x818CF8"),
        ],
        FrameStyle::CinematicRibbon => {
            // horizontal band(s) behind the text — "ribbon" look
            let h = dims.1 as f64;
            let (band_y, band_h) = if vertical {
                (h * 0.085, h * 0.215)
            } else {
                (h * 0.55, h * 0.26)
            };
            vec![
                format!(
                    "drawbox=x=0:y={}:w=iw:h={}:color=black@0.72:t=fill",
                    band_y.round() as u32, band_h.round() as u32
                ),
                format!(
                    "drawbox=x=0:y={}:w=iw:h={}:color={}@0.65:t=2",
                    band_y.round() as u32, band_h.round() as u32, accent_c
                ),
                drawtext(fontfile_escaped, part_label_escaped, &accent_c, pf, px, py,
                    ":box=1:boxcolor=black@0.55:boxborderw=10"),
                drawtext(fontfile_escaped, title_escaped, &title_c, tf, tx, ty,
                    ":shadowcolor=black@0.6:shadowx=1:shadowy=1"),
            ]
        }
        FrameStyle::PillBadge => vec![
            drawtext(fontfile_escaped, part_label_escaped, "0x0B0B0F", pf, px, py,
                ":box=1:boxcolor=0x818CF8:boxborderw=16"),
            drawtext(fontfile_escaped, title_escaped, &title_c, tf, tx, ty,
                ":shadowcolor=black@0.60:shadowx=0:shadowy=5"),
        ],
        FrameStyle::CleanShadow => vec![
            drawtext(fontfile_escaped, part_label_escaped, &accent_c, pf, px, py,
                ":shadowcolor=black@0.80:shadowx=2:shadowy=2"),
            drawtext(fontfile_escaped, title_escaped, &title_c, tf, tx, ty,
                ":shadowcolor=black@0.85:shadowx=4:shadowy=4"),
        ],
    }
}

/// Parameters for the poster video chain.
pub struct PosterChainParams<'a> {
    pub input_index: usize,
    pub dims: (u32, u32),
    pub fps: u32,
    pub poster_duration: f64,
    pub ken_burns: bool,
    pub vertical: bool,
    pub font_path: &'a str,
    pub title: &'a str,
    pub part_label: &'a str,
    pub title_color: &'a str,
    pub accent_color: &'a str,
    pub frame_style: FrameStyle,
    pub out_label: &'a str,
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
    let cover = format!(
        "scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}",
        w = w,
        h = h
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
    let title = escape_drawtext_text(p.title);
    let label = escape_drawtext_text(p.part_label);
    let mut filters = style_filters(
        p.frame_style,
        &font,
        &title,
        &label,
        p.title_color,
        p.accent_color,
        p.dims,
        p.vertical,
    );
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

/// Does the poster intro use the 9:16 blurred-background canvas?
pub fn is_vertical(aspect: AspectMode) -> bool {
    matches!(aspect, AspectMode::VerticalBlur)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SplitMode;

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

    #[test]
    fn poster_chain_has_zoom_and_escaped_text() {
        let p = PosterChainParams {
            input_index: 1,
            dims: (720, 1280),
            fps: 30,
            poster_duration: 2.5,
            ken_burns: true,
            vertical: true,
            font_path: "C:\\fonts\\Cinzel Bold.ttf",
            title: "Judul: Enak",
            part_label: "PART 01",
            title_color: "#FFFFFF",
            accent_color: "#818CF8",
            frame_style: FrameStyle::GlassBox,
            out_label: "pv",
        };
        let chain = build_poster_video_chain(&p);
        assert!(chain.starts_with("[1:v]"));
        assert!(chain.contains("zoompan="));
        assert!(chain.contains("C\\:/fonts/Cinzel Bold.ttf"));
        assert!(chain.contains("Judul\\: Enak"));
        assert!(chain.contains("force_original_aspect_ratio=increase"));
        assert!(chain.ends_with("[pv]"));
    }

    #[test]
    fn all_styles_render() {
        for style in [FrameStyle::GlassBox, FrameStyle::NeonBorder, FrameStyle::CinematicRibbon, FrameStyle::PillBadge, FrameStyle::CleanShadow] {
            let p = PosterChainParams {
                input_index: 0,
                dims: (1280, 720),
                fps: 30,
                poster_duration: 2.0,
                ken_burns: false,
                vertical: false,
                font_path: "/fonts/x.ttf",
                title: "T",
                part_label: "PART 1",
                title_color: "#FFFFFF",
                accent_color: "#34D399",
                frame_style: style,
                out_label: "pv",
            };
            let chain = build_poster_video_chain(&p);
            assert!(chain.contains("drawtext="), "{:?} missing drawtext", style);
        }
    }
}
