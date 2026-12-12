//! REAL-FFMPEG end-to-end render tests.
//!
//! These tests execute the exact argument vectors the app builds
//! (`build_part_render_args`) against a REAL ffmpeg binary, mirroring
//! `render_part` in queue_manager.rs: work dir with a short-named font,
//! textfile sentinels swapped to short relative names, cwd=work_dir,
//! frame extraction first, then 1 or 2 render passes.
//!
//! Skipped automatically when no ffmpeg/ffprobe is on PATH.

#![allow(clippy::too_many_arguments)]

use autosplit_studio_pro_lib::ffmpeg_builder::{
    build_extract_frame_args, build_part_render_args, build_probe_args, plan_part,
    POSTER_FRAME_PLACEHOLDER,
};
use autosplit_studio_pro_lib::poster_generator::{
    compute_parts, PART2_TXT_TOKEN, PART_TXT_TOKEN, TITLE2_TXT_TOKEN, TITLE_TXT_TOKEN,
};
use autosplit_studio_pro_lib::types::{
    AspectMode, CardStyle, ExportPresetId, RenderSettings, SplitConfig, SplitMode, VideoJob,
};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn ffmpeg_bin() -> PathBuf {
    PathBuf::from(std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".into()))
}

fn have(tool: &str) -> bool {
    Command::new(tool)
        .arg("-version")
        .stdin(Stdio::null())
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn run_ffmpeg(args: &[String], cwd: &Path) -> (bool, String) {
    let out = Command::new(ffmpeg_bin())
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .output()
        .expect("spawn ffmpeg");
    let stderr_txt = String::from_utf8_lossy(&out.stderr).to_string();
    let all: Vec<&str> = stderr_txt.lines().collect();
    let n = all.len();
    let err = all[n.saturating_sub(6)..].join(" | ");
    (out.status.success(), err)
}

fn find_font() -> Option<PathBuf> {
    let candidates = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/chinese/NotoSansSC-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        "C:/Windows/Fonts/arialbd.ttf",
    ];
    candidates.iter().map(PathBuf::from).find(|p| p.exists())
}

fn job(path: &Path, dur: f64, has_audio: bool) -> VideoJob {
    job_dims(path, dur, has_audio, 1280, 720)
}

fn job_dims(path: &Path, dur: f64, has_audio: bool, w: u32, h: u32) -> VideoJob {
    VideoJob {
        id: format!("v-{}", std::process::id()),
        path: path.display().to_string(),
        title: "E2E: Judul 'Test' Video".into(),
        duration_sec: dur,
        width: w,
        height: h,
        fps: 30.0,
        has_audio,
    }
}

/// 8 s testsrc2 with 440 Hz sine audio (or silent video).
fn make_source(dir: &Path, with_audio: bool) -> PathBuf {
    make_source_res(dir, with_audio, 1280, 720)
}

/// The reported failing case: Full-HD source (1920x1080) split to 9:16.
fn make_source_1080p(dir: &Path, with_audio: bool) -> PathBuf {
    make_source_res(dir, with_audio, 1920, 1080)
}

fn make_source_res(dir: &Path, with_audio: bool, w: u32, h: u32) -> PathBuf {
    let src = dir.join("src.mp4");
    let mut args: Vec<String> = [
        "-hide_banner", "-y", "-loglevel", "error",
        "-f", "lavfi", "-i", &format!("testsrc2=size={w}x{h}:rate=30:duration=8"),
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if with_audio {
        args.extend(
            ["-f", "lavfi", "-i", "sine=frequency=440:duration=8"]
                .iter()
                .map(|s| s.to_string()),
        );
    }
    args.extend(
        [
            "-c:v", "libx264", "-crf", "30", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "96k", "-shortest", "-movflags", "+faststart",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    args.push(src.display().to_string());
    let (ok, err) = run_ffmpeg(&args, dir);
    assert!(ok, "gagal membuat video sumber: {err}");
    src
}

/// One full part render exactly like render_part does it.
/// Returns Err with the ffmpeg stderr tail on failure.
fn render_one_part(
    settings: &RenderSettings,
    src: &Path,
    work: &Path,
    out_path: &Path,
    has_audio: bool,
    hw: Option<&str>,
    mode: SplitMode,
) -> Result<f64, String> {
    render_one_part_dims(settings, src, work, out_path, has_audio, hw, mode, 1280, 720)
}

#[allow(clippy::too_many_arguments)]
fn render_one_part_dims(
    settings: &RenderSettings,
    src: &Path,
    work: &Path,
    out_path: &Path,
    has_audio: bool,
    hw: Option<&str>,
    mode: SplitMode,
    jw: u32,
    jh: u32,
) -> Result<f64, String> {
    let j = job_dims(src, 8.0, has_audio, jw, jh);
    let split = match mode {
        SplitMode::FixedDuration => SplitConfig { mode, part_duration_sec: 4.0, part_count: 0 },
        SplitMode::PartCount => SplitConfig { mode, part_duration_sec: 0.0, part_count: 3 },
    };
    let span = compute_parts(&j, &split)[0];

    let font_src = find_font().expect("tidak ada font TTF di sistem");
    let font_rel = "font.ttf";
    std::fs::copy(&font_src, work.join(font_rel)).expect("copy font");

    let plan = plan_part(&j, 1, span.index, span.start_sec, span.duration_sec, settings, 30);

    // 1. extract poster frame
    let frame_png = work.join(format!("asp_frame_{}.png", span.index));
    if settings.poster.enabled {
        let ext = build_extract_frame_args(&j.path, plan.frame_ts, frame_png.display().to_string().as_ref());
        let (ok, err) = run_ffmpeg(&ext, work);
        assert!(ok, "extract frame gagal: {err}");
    }

    // 2. textfiles with SHORT relative names
    let mut names: Vec<(String, String)> = Vec::new();
    if settings.poster.enabled {
        names.push((format!("t1-{}.txt", span.index), plan.title_lines.first().cloned().unwrap_or_default()));
        names.push((format!("p1-{}.txt", span.index), plan.part_lines.first().cloned().unwrap_or_default()));
        if plan.title_lines.len() > 1 {
            names.push((format!("t2-{}.txt", span.index), plan.title_lines[1].clone()));
        }
        if plan.part_lines.len() > 1 {
            names.push((format!("p2-{}.txt", span.index), plan.part_lines[1].clone()));
        }
        for (n, c) in &names {
            std::fs::write(work.join(n), c).expect("tulis textfile");
        }
    }

    // 3. render passes
    let preset = asp_e2e::presets::get_preset(settings.preset);
    let passlog = work.join(format!("asp_pass_{}", std::process::id()));
    let passes: Vec<Option<u32>> =
        if preset.two_pass { vec![Some(1), Some(2)] } else { vec![None] };
    for pass in passes {
        let passlog_str = passlog.display().to_string();
        let mut args = build_part_render_args(
            "ffmpeg",
            &j.path,
            frame_png.display().to_string().as_ref(),
            out_path.display().to_string().as_ref(),
            &plan,
            settings,
            font_rel,
            has_audio,
            30,
            hw,
            pass,
            if preset.two_pass { Some(passlog_str.as_str()) } else { None },
        );
        for a in args.iter_mut() {
            for (tok, suffix) in [
                (TITLE_TXT_TOKEN, format!("t1-{}.txt", span.index)),
                (TITLE2_TXT_TOKEN, format!("t2-{}.txt", span.index)),
                (PART_TXT_TOKEN, format!("p1-{}.txt", span.index)),
                (PART2_TXT_TOKEN, format!("p2-{}.txt", span.index)),
            ] {
                if a.contains(tok) {
                    *a = a.replace(tok, &suffix);
                }
            }
            if a.contains(POSTER_FRAME_PLACEHOLDER) {
                *a = a.replace(POSTER_FRAME_PLACEHOLDER, frame_png.display().to_string().as_str());
            }
        }
        let (ok, err) = run_ffmpeg(&args, work);
        if !ok {
            return Err(format!("pass {pass:?} gagal: {err}"));
        }
    }
    assert!(out_path.exists(), "output tidak ada setelah render sukses");

    // 4. probe duration
    let probe = build_probe_args("ffprobe", out_path.display().to_string().as_ref());
    let out = Command::new(&probe[0])
        .args(&probe[1..])
        .output()
        .expect("spawn ffprobe");
    let json = String::from_utf8_lossy(&out.stdout).to_string();
    let dur: f64 = json
        .split("\"duration\": \"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    Ok(dur)
}

fn fresh_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("asp-e2e-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("work dir");
    d
}

fn must_pass(name: &str, settings: &RenderSettings, with_audio: bool, hw: Option<&str>, mode: SplitMode) {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skip {name}: ffmpeg/ffprobe tidak ada");
        return;
    }
    let dir = fresh_dir(name);
    let src = make_source(&dir, with_audio);
    let out = dir.join("part.mp4");
    match render_one_part(settings, &src, &dir, &out, with_audio, hw, mode) {
        Ok(dur) => {
            assert!(dur > 0.5, "{name}: durasi output {dur} tidak masuk akal");
            println!("PASS {name}: output {dur:.2}s");
        }
        Err(e) => panic!("FAIL {name}: {e}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// THE user default: p720Max50 two-pass + poster + fade + original aspect.
#[test]
fn e2e_default_two_pass_poster_original() {
    must_pass("two-pass-default", &RenderSettings::default(), true, None, SplitMode::FixedDuration);
}

/// "Normal" preset single pass (hw detection returns None -> libx264).
#[test]
fn e2e_normal_single_pass_libx264() {
    let mut s = RenderSettings::default();
    s.preset = ExportPresetId::P1080Normal;
    must_pass("normal-libx264", &s, true, None, SplitMode::FixedDuration);
}

/// 9:16 blurred background composition.
#[test]
fn e2e_vertical_blur_two_pass() {
    let mut s = RenderSettings::default();
    s.aspect = AspectMode::VerticalBlur;
    must_pass("vertical-blur", &s, true, None, SplitMode::FixedDuration);
}

/// Poster disabled: plain scale graph.
#[test]
fn e2e_poster_disabled() {
    let mut s = RenderSettings::default();
    s.preset = ExportPresetId::P1080Normal;
    s.poster.enabled = false;
    must_pass("poster-off", &s, true, None, SplitMode::FixedDuration);
}

/// Video without an audio stream: silence fallback graph.
#[test]
fn e2e_no_audio_silence_fallback() {
    must_pass("no-audio", &RenderSettings::default(), false, None, SplitMode::FixedDuration);
}

/// PartCount mode -> odd decimal durations everywhere.
#[test]
fn e2e_part_count_odd_durations() {
    must_pass("part-count", &RenderSettings::default(), true, None, SplitMode::PartCount);
}

/// THE EXACT reported case: Full-HD source, 9:16 Blur BG (Shorts, 720x1280),
/// default preset (two-pass) + poster + Ken Burns.
#[test]
fn e2e_user_case_1080p_vertical_shorts() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skip user-case: ffmpeg/ffprobe tidak ada");
        return;
    }
    let dir = fresh_dir("user-case-1080p-vertical");
    let src = make_source_1080p(&dir, true);
    let out = dir.join("part.mp4");
    let mut s = RenderSettings::default();
    s.aspect = AspectMode::VerticalBlur;
    match render_one_part_dims(&s, &src, &dir, &out, true, None, SplitMode::FixedDuration, 1920, 1080) {
        Ok(dur) => {
            assert!(dur > 0.5, "user-case: durasi output {dur} tidak masuk akal");
            println!("PASS user-case-1080p-vertical: output {dur:.2}s");
        }
        Err(e) => panic!("FAIL user-case-1080p-vertical: {e}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// v1.6.0 feature path: 9:16 FULL-CROP fill with a left-of-center focal point.
#[test]
fn e2e_fill_crop_focal_left() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skip fill-crop: ffmpeg/ffprobe tidak ada");
        return;
    }
    let dir = fresh_dir("fill-crop-focal");
    let src = make_source_1080p(&dir, true);
    let out = dir.join("part.mp4");
    let mut s = RenderSettings::default();
    s.aspect = AspectMode::VerticalFill;
    s.crop_focus_x = 25.0; // crop window pulled to the left quarter
    match render_one_part_dims(&s, &src, &dir, &out, true, None, SplitMode::FixedDuration, 1920, 1080) {
        Ok(dur) => {
            assert!(dur > 0.5, "fill-crop: durasi {dur} tidak masuk akal");
            println!("PASS fill-crop-focal-left: {dur:.2}s");
        }
        Err(e) => panic!("FAIL fill-crop-focal-left: {e}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// v1.6.0: the viral seamless card — title phase flows into the part phase
/// inside ONE continuous zoompan (single card segment, text swaps at midpoint).
#[test]
fn e2e_card_zoom_through_seamless() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skip zoom-through: ffmpeg/ffprobe tidak ada");
        return;
    }
    let dir = fresh_dir("card-zoom-through");
    let src = make_source(&dir, true);
    let out = dir.join("part.mp4");
    let mut s = RenderSettings::default(); // default card style IS zoom-through
    s.aspect = AspectMode::VerticalBlur;
    match render_one_part(&s, &src, &dir, &out, true, None, SplitMode::FixedDuration) {
        Ok(dur) => {
            assert!(dur > 1.0, "zoom-through: durasi {dur} terlalu pendek");
            println!("PASS card-zoom-through: {dur:.2}s");
        }
        Err(e) => panic!("FAIL card-zoom-through: {e}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// v1.6.0: slide-swap card — title slides out left, part label slides in right.
#[test]
fn e2e_card_slide_swap() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skip slide-swap: ffmpeg/ffprobe tidak ada");
        return;
    }
    let dir = fresh_dir("card-slide-swap");
    let src = make_source(&dir, true);
    let out = dir.join("part.mp4");
    let mut s = RenderSettings::default();
    s.poster.card_style = CardStyle::SlideSwap;
    s.poster.ken_burns = true;
    match render_one_part(&s, &src, &dir, &out, true, None, SplitMode::FixedDuration) {
        Ok(_) => println!("PASS card-slide-swap"),
        Err(e) => panic!("FAIL card-slide-swap: {e}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// v1.6.0: classic card must keep working (regression guard for the old style).
#[test]
fn e2e_card_classic_regression() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skip classic: ffmpeg/ffprobe tidak ada");
        return;
    }
    let dir = fresh_dir("card-classic");
    let src = make_source(&dir, true);
    let out = dir.join("part.mp4");
    let mut s = RenderSettings::default();
    s.poster.card_style = CardStyle::Classic;
    match render_one_part(&s, &src, &dir, &out, true, None, SplitMode::FixedDuration) {
        Ok(_) => println!("PASS card-classic"),
        Err(e) => panic!("FAIL card-classic: {e}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// v1.6.0 smoke test — everything the user asked for at once:
/// Full-HD MV -> 9:16 Fill (focal 60%) + zoom-through card + title & PART
/// badge burned into the video + fade in/out.
#[test]
fn e2e_v160_full_combo() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skip v160-combo: ffmpeg/ffprobe tidak ada");
        return;
    }
    let dir = fresh_dir("v160-combo");
    let src = make_source_1080p(&dir, true);
    let out = dir.join("part.mp4");
    let mut s = RenderSettings::default();
    s.aspect = AspectMode::VerticalFill;
    s.crop_focus_x = 60.0;
    s.poster.card_style = CardStyle::ZoomThrough;
    s.poster.shared_poster = true; // queue-level; harmless here
    s.video_title_text = true;
    s.video_part_badge = true;
    s.fade_in_out = true;
    match render_one_part_dims(&s, &src, &dir, &out, true, None, SplitMode::FixedDuration, 1920, 1080) {
        Ok(dur) => {
            assert!(dur > 1.0, "v160-combo: durasi {dur} terlalu pendek");
            println!("PASS v160-full-combo: {dur:.2}s");
        }
        Err(e) => panic!("FAIL v160-full-combo: {e}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Documents the reported bug: an encoder that is merely LISTED in
/// `ffmpeg -encoders` (h264_nvenc on a machine without NVIDIA HW) must not
/// be trusted. On a GPU-less machine this renders MUST fail — which is why
/// the app has to PROBE encoders instead of grepping the list.
#[test]
fn e2e_nvenc_without_gpu_fails_so_probe_required() {
    if !have("ffmpeg") {
        eprintln!("skip nvenc probe: ffmpeg tidak ada");
        return;
    }
    // 1-frame nvenc probe
    let probe_ok = Command::new(ffmpeg_bin())
        .args([
            "-hide_banner", "-y", "-loglevel", "error",
            "-f", "lavfi", "-i", "color=c=black:s=256x256:d=0.2:r=30",
            "-frames:v", "1", "-c:v", "h264_nvenc", "-f", "null", "-",
        ])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if probe_ok {
        eprintln!("mesin ini punya NVENC fungsional — tes dokumentasi dilewati");
        return;
    }
    // nvenc listed but broken: a render forced to h264_nvenc must fail here.
    let mut s = RenderSettings::default();
    s.preset = ExportPresetId::P1080Normal;
    let dir = fresh_dir("nvenc-doc");
    let src = make_source(&dir, true);
    let out = dir.join("part.mp4");
    let r = render_one_part(&s, &src, &dir, &out, true, Some("h264_nvenc"), SplitMode::FixedDuration);
    assert!(r.is_err(), "nvenc tanpa GPU seharusnya gagal di mesin ini");
    let err = r.err().unwrap();
    // the failure mode differs per platform (init error / invalid argument /
    // "Nothing was written") — any of these proves the encoder did not work
    assert!(
        err.contains("Error") || err.contains("nvenc") || err.contains("Nothing was written"),
        "pesan error harus dari ffmpeg: {err}"
    );
    println!("DOKUMENTASI BUG: render paksa nvenc gagal saat init -> {err}");
    let _ = std::fs::remove_dir_all(&dir);
}
