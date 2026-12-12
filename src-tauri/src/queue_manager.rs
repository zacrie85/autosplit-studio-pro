//! The parallel render queue — Tokio orchestration for the bulk playlist.
//!
//! Guarantees implemented here:
//! * **Strict FIFO** — videos start in playlist order; at most
//!   `MAX_CONCURRENT_VIDEOS` (2) render simultaneously (video `Semaphore`).
//! * **Parallel multi-worker** — parts render concurrently, capped by a global
//!   part `Semaphore` (`MAX_CONCURRENT_PARTS`, 8) so 2 videos × 4+ workers
//!   never overload RAM/CPU.
//! * **Locked output naming** — `[001]_[Title]_Part_01.mp4` is pre-computed
//!   from the playlist index, so parallel completion order cannot shuffle it.
//! * **Unique `-passlogfile` per worker** in the OS temp dir, deleted after.
//! * **Graceful cancellation** — the cancel flag + killing every tracked child
//!   process; partial `.mp4` outputs, extracted frames and pass logs are removed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex as AsyncMutex, Semaphore};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::ffmpeg_builder::{
    build_extract_frame_args, build_part_render_args, compute_target_dims, plan_part,
    VFRAME_IMG_PLACEHOLDER,
};
use crate::poster_generator::{
    PartSpan, PART2_TXT_TOKEN, PART_TXT_TOKEN, TITLE2_TXT_TOKEN, TITLE_TXT_TOKEN, VPART_TXT_TOKEN,
    VTITLE_TXT_TOKEN,
};
use crate::presets::get_preset;
use crate::sanitize::sanitize_filename;
use crate::sidecar::EnvCache;
use crate::types::{OutputDirStatus, QueueEvent, RenderSettings, VideoJob};

pub const MAX_CONCURRENT_VIDEOS: usize = 2;
pub const MAX_CONCURRENT_PARTS: usize = 8;
pub const QUEUE_EVENT: &str = "queue-event";
pub const MAX_PLAYLIST: usize = 100;

/// Everything the cancel button needs to reach.
pub struct RunningQueue {
    pub cancelled: Arc<AtomicBool>,
    /// Tracked child processes: (key, child). cancel_queue kills them all.
    pub children: Arc<AsyncMutex<Vec<(String, Arc<AsyncMutex<Child>>)>>>,
}

#[derive(Default)]
pub struct QueueState {
    /// Shared slot so the completion watcher (spawned task) can clear it.
    pub running: Arc<Mutex<Option<RunningQueue>>>,
}

pub struct AppState {
    pub queue: QueueState,
    pub env: EnvCache,
}

impl AppState {
    pub fn new() -> Self {
        Self { queue: QueueState::default(), env: EnvCache::new() }
    }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn start_queue(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: RenderSettings,
    videos: Vec<VideoJob>,
) -> Result<String, String> {
    // ---- MANDATORY OUTPUT GUARD (backend re-validation) ----
    if settings.output_folder.trim().is_empty() {
        return Err("Output Guard: pilih folder output terlebih dahulu.".into());
    }
    if videos.is_empty() {
        return Err("Playlist kosong — tambahkan minimal 1 video.".into());
    }
    if videos.len() > MAX_PLAYLIST {
        return Err(format!("Playlist maksimal {} video.", MAX_PLAYLIST));
    }
    let status = validate_output_dir_internal(Path::new(settings.output_folder.trim()), true)
        .map_err(|e| format!("Output Guard: {}", e))?;
    if !status.valid {
        return Err(format!("Output Guard: {}", status.message));
    }

    let ffmpeg = state
        .env
        .ffmpeg_path()
        .ok_or("FFmpeg tidak ditemukan — jalankan scripts/setup-sidecars.ps1 atau install ffmpeg ke PATH.")?;
    let _ffprobe_available = state
        .env
        .ffprobe_path()
        .ok_or("FFprobe tidak ditemukan — jalankan scripts/setup-sidecars.ps1.")?;
    let hw = state.env.hw_encoder(&ffmpeg);

    // ---- Filter work dir (bug #1 root fix): the filter graph must NEVER
    // contain absolute user paths (spaces/apostrophes/`C:` break the ffmpeg
    // filter parser even when quoted). Instead we copy the font and write the
    // text layers into a short-lived work folder and run ffmpeg with
    // `current_dir(work)` — the graph only references short relative names.
    let font_abs = resolve_font_path(&app, &settings.poster.font_file);
    let work_dir = std::env::temp_dir().join(format!("autosplit-work-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&work_dir).map_err(|e| format!("gagal membuat folder kerja render: {e}"))?;
    let mut font_rel = String::new();
    if !font_abs.trim().is_empty() {
        let dst = work_dir.join("font.ttf");
        match std::fs::copy(&font_abs, &dst) {
            Ok(_) => font_rel = "font.ttf".into(),
            Err(e) => {
                let _ = std::fs::remove_dir_all(&work_dir);
                return Err(format!("gagal menyalin font render ({}): {e}", font_abs));
            }
        }
    }
    if settings.poster.enabled && font_rel.is_empty() {
        let _ = std::fs::remove_dir_all(&work_dir);
        return Err(
            "Font poster intro tidak ditemukan — folder assets/fonts kosong dan font sistem tidak tersedia.".into(),
        );
    }
    // Pre-flight self-test: a tiny REAL encode with the SAME font/drawtext/
    // encoder setup. Windows-specific breakage fails HERE with a clear message
    // instead of silently producing no output files.
    let pf = pre_flight_render(
        &ffmpeg,
        if settings.poster.enabled { Some(work_dir.as_path()) } else { None },
    );
    if let Err(e) = pf {
        let _ = std::fs::remove_dir_all(&work_dir);
        return Err(format!("Self-test render gagal — {e}"));
    }

    let cancelled = Arc::new(AtomicBool::new(false));
    let children: Arc<AsyncMutex<Vec<(String, Arc<AsyncMutex<Child>>)> > > =
        Arc::new(AsyncMutex::new(Vec::new()));

    let slot = state.queue.running.clone();
    {
        let mut guard = slot.lock().expect("queue slot lock");
        if guard.is_some() {
            return Err("Antrean masih berjalan — tekan Cancel dulu.".into());
        }
        *guard = Some(RunningQueue {
            cancelled: cancelled.clone(),
            children: children.clone(),
        });
    }

    app.emit(
        QUEUE_EVENT,
        QueueEvent::new("queue-progress", None, 0, 0, 0, 0.0, 0.0, "Antrean dimulai", ""),
    )
    .ok();

    let app2 = app.clone();
    let slot_for_watcher = slot.clone();
    let handle = tauri::async_runtime::spawn(run_queue(
        app2,
        ffmpeg,
        hw,
        settings,
        videos,
        cancelled.clone(),
        children.clone(),
        work_dir.clone(),
        font_rel.clone(),
    ));

    // Free the queue slot when the engine finishes (normal end or panic-free exit).
    tauri::async_runtime::spawn(async move {
        let _ = handle.await;
        *slot_for_watcher.lock().expect("queue slot lock") = None;
    });

    Ok("started".into())
}

#[tauri::command]
pub async fn cancel_queue(state: State<'_, AppState>) -> Result<String, String> {
    let running = state.queue.running.lock().expect("queue slot lock").take();
    if let Some(rq) = running {
        rq.cancelled.store(true, Ordering::SeqCst);
        // Kill every tracked child immediately — ffmpeg exits and the worker
        // tasks then remove their partial outputs.
        let kids: Vec<(String, Arc<AsyncMutex<Child>>)> =
            std::mem::take(&mut *rq.children.lock().await);
        for (_key, child) in kids {
            let mut c = child.lock().await;
            let _ = c.kill().await;
        }
        Ok("cancelling".into())
    } else {
        Ok("not-running".into())
    }
}

// ---------------------------------------------------------------------------
// Output guard helpers
// ---------------------------------------------------------------------------

pub fn validate_output_dir_internal(path: &Path, create: bool) -> Result<OutputDirStatus, String> {
    let mut created = false;
    if !path.as_os_str().is_empty() && !path.exists() {
        if create {
            std::fs::create_dir_all(path).map_err(|e| format!("tidak bisa membuat folder: {e}"))?;
            created = true;
        } else {
            return Ok(OutputDirStatus {
                valid: false,
                exists: false,
                writable: false,
                created: false,
                message: "Folder belum ada".into(),
            });
        }
    }
    if !path.exists() {
        return Ok(OutputDirStatus {
            valid: false,
            exists: false,
            writable: false,
            created: false,
            message: "Folder output belum dipilih".into(),
        });
    }
    if !path.is_dir() {
        return Ok(OutputDirStatus {
            valid: false,
            exists: true,
            writable: false,
            created,
            message: "Path bukan sebuah folder".into(),
        });
    }
    // write-permission probe: create + delete a temp marker file
    let probe = path.join(format!(".autosplit_write_test_{}", uuid::Uuid::new_v4()));
    let writable = std::fs::write(&probe, b"ok").is_ok();
    if writable {
        let _ = std::fs::remove_file(&probe);
    }
    Ok(OutputDirStatus {
        valid: writable,
        exists: true,
        writable,
        created,
        message: if writable {
            "Folder output valid & bisa ditulis".into()
        } else {
            "Tidak ada izin menulis di folder ini".into()
        },
    })
}

// ---------------------------------------------------------------------------
// Queue engine
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
async fn run_queue(
    app: AppHandle,
    ffmpeg: PathBuf,
    hw_encoder: Option<String>,
    settings: RenderSettings,
    videos: Vec<VideoJob>,
    cancelled: Arc<AtomicBool>,
    children: Arc<AsyncMutex<Vec<(String, Arc<AsyncMutex<Child>>)>>>,
    work_dir: PathBuf,
    font_rel: String,
) {
    let root = PathBuf::from(settings.output_folder.trim());
    let video_sem = Arc::new(Semaphore::new(MAX_CONCURRENT_VIDEOS));
    let part_sem = Arc::new(Semaphore::new(MAX_CONCURRENT_PARTS));
    let aggregate = Arc::new(Aggregate::new(&videos));
    let last_emit: Arc<Mutex<HashMap<String, Instant>>> = Arc::new(Mutex::new(HashMap::new()));

    let mut video_handles: Vec<tauri::async_runtime::JoinHandle<()>> = Vec::new();

    for (idx, job) in videos.into_iter().enumerate() {
        // Strict FIFO: acquire a video permit BEFORE spawning, so the start
        // order equals the playlist order and at most 2 videos run at once.
        let Ok(permit) = video_sem.clone().acquire_owned().await else { break };
        if cancelled.load(Ordering::SeqCst) {
            break;
        }
        video_handles.push(tauri::async_runtime::spawn(render_video(
            app.clone(),
            ffmpeg.clone(),
            hw_encoder.clone(),
            settings.clone(),
            job,
            idx + 1,
            root.clone(),
            part_sem.clone(),
            aggregate.clone(),
            cancelled.clone(),
            children.clone(),
            last_emit.clone(),
            work_dir.clone(),
            font_rel.clone(),
            permit,
        )));
    }

    for h in video_handles {
        let _ = h.await;
    }

    // clean up the filter work dir (font copy + leftover textfiles)
    let _ = std::fs::remove_dir_all(&work_dir);

    if cancelled.load(Ordering::SeqCst) {
        app.emit(
            QUEUE_EVENT,
            QueueEvent::new(
                "queue-cancelled",
                None,
                0,
                0,
                0,
                0.0,
                aggregate.overall(),
                "Antrean dibatalkan — file setengah jadi & log sementara dibersihkan",
                "",
            ),
        )
        .ok();
    } else {
        let s = aggregate.summary();
        let msg = format!(
            "Antrean selesai: {}/{} part berhasil{}",
            s.finished - s.failed,
            s.total,
            if s.failed > 0 {
                format!(", {} part gagal", s.failed)
            } else {
                String::new()
            }
        );
        app.emit(
            QUEUE_EVENT,
            QueueEvent::new("queue-done", None, 0, 0, 0, 1.0, 1.0, &msg, ""),
        )
        .ok();
    }
}

#[allow(clippy::too_many_arguments)]
async fn render_video(
    app: AppHandle,
    ffmpeg: PathBuf,
    hw_encoder: Option<String>,
    settings: RenderSettings,
    job: VideoJob,
    video_index: usize,
    root: PathBuf,
    part_sem: Arc<Semaphore>,
    aggregate: Arc<Aggregate>,
    cancelled: Arc<AtomicBool>,
    children: Arc<AsyncMutex<Vec<(String, Arc<AsyncMutex<Child>>)>>>,
    last_emit: Arc<Mutex<HashMap<String, Instant>>>,
    work_dir: PathBuf,
    font_rel: String,
    _permit: tokio::sync::OwnedSemaphorePermit,
) {
    let fps = if job.fps > 1.0 && job.fps < 200.0 {
        job.fps.round() as u32
    } else {
        30
    };
    let preset = get_preset(settings.preset);
    let dims = compute_target_dims(settings.aspect, preset.target_height, job.width, job.height);
    let dims2 = (dims.w, dims.h);

    let title_for_naming = sanitize_filename(&job.title);
    let output_dir = if settings.subfolder_per_video {
        let d = root.join(format!("[{:03}]_{}", video_index, title_for_naming));
        if let Err(e) = std::fs::create_dir_all(&d) {
            app.emit(
                QUEUE_EVENT,
                QueueEvent::new(
                    "video-done",
                    Some(&job),
                    video_index,
                    0,
                    0,
                    1.0,
                    aggregate.overall(),
                    &format!("gagal membuat folder video: {e}"),
                    "",
                ),
            )
            .ok();
            return;
        }
        d
    } else {
        root.clone()
    };

    let spans = crate::poster_generator::compute_parts(&job, &settings.split);
    aggregate.register_video(&job, spans.len());

    app.emit(
        QUEUE_EVENT,
        QueueEvent::new(
            "video-start",
            Some(&job),
            video_index,
            0,
            spans.len(),
            0.0,
            aggregate.overall(),
            &format!("Mulai render {} ({} part)", title_for_naming, spans.len()),
            &output_dir.display().to_string(),
        ),
    )
    .ok();

    // ---------- shared poster (v1.6.0): ONE frame for every part ----------
    let shared_frame: Option<(f64, PathBuf)> = if settings.poster.enabled && settings.poster.shared_poster {
        match pick_shared_poster(&ffmpeg, &job, &settings, &work_dir, &cancelled).await {
            Ok((ts, path)) => {
                app.emit(
                    QUEUE_EVENT,
                    QueueEvent::new(
                        "log",
                        Some(&job),
                        video_index,
                        0,
                        spans.len(),
                        0.0,
                        aggregate.overall(),
                        &format!("Poster bersama dipilih: adegan pada detik {:.1} (pemindaian {:.0}-{:.0} dtk)", ts, settings.poster.poster_scan_start_sec, settings.poster.poster_scan_end_sec),
                        "",
                    ),
                )
                .ok();
                Some((ts, path))
            }
            Err(e) => {
                app.emit(
                    QUEUE_EVENT,
                    QueueEvent::new("log", Some(&job), video_index, 0, spans.len(), 0.0, aggregate.overall(), &format!("Pemindaian poster bersama gagal ({e}) — pakai frame per-part"), ""),
                )
                .ok();
                None
            }
        }
    } else {
        None
    };

    let mut handles = Vec::new();
    for span in &spans {
        let Ok(permit) = part_sem.clone().acquire_owned().await else { break };
        if cancelled.load(Ordering::SeqCst) {
            break;
        }
        handles.push(tauri::async_runtime::spawn(render_part(
            app.clone(),
            ffmpeg.clone(),
            hw_encoder.clone(),
            settings.clone(),
            job.clone(),
            video_index,
            *span,
            dims2,
            fps,
            work_dir.clone(),
            font_rel.clone(),
            output_dir.clone(),
            shared_frame.clone(),
            aggregate.clone(),
            cancelled.clone(),
            children.clone(),
            last_emit.clone(),
            permit,
        )));
    }
    for h in handles {
        let _ = h.await;
    }

    let partial = aggregate.video_partial(&job);
    let failed = aggregate.video_failed(&job);
    let msg = if failed == 0 {
        "Selesai".to_string()
    } else if partial {
        format!("Sebagian part gagal / dibatalkan ({failed} part gagal)")
    } else {
        format!("GAGAL — semua {failed} part gagal")
    };
    app.emit(
        QUEUE_EVENT,
        QueueEvent::new(
            "video-done",
            Some(&job),
            video_index,
            0,
            spans.len(),
            1.0,
            aggregate.overall(),
            &msg,
            "",
        ),
    )
    .ok();
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_lines)]
async fn render_part(
    app: AppHandle,
    ffmpeg: PathBuf,
    hw_encoder: Option<String>,
    settings: RenderSettings,
    job: VideoJob,
    video_index: usize,
    span: PartSpan,
    dims: (u32, u32),
    fps: u32,
    work_dir: PathBuf,
    font_rel: String,
    output_dir: PathBuf,
    // v1.6.0 shared poster: (chosen timestamp, extracted PNG path) reused by
    // every part of this video when `poster.shared_poster` is on.
    shared_frame: Option<(f64, PathBuf)>,
    aggregate: Arc<Aggregate>,
    cancelled: Arc<AtomicBool>,
    children: Arc<AsyncMutex<Vec<(String, Arc<AsyncMutex<Child>>)>>>,
    last_emit: Arc<Mutex<HashMap<String, Instant>>>,
    _permit: tokio::sync::OwnedSemaphorePermit,
) {
    let part_index = span.index;
    let part_key = format!("{}-{}", job.id, part_index);
    let part_count = aggregate.parts_of(&job);

    app.emit(
        QUEUE_EVENT,
        QueueEvent::new(
            "part-start",
            Some(&job),
            video_index,
            part_index,
            part_count,
            0.0,
            aggregate.overall(),
            "",
            "",
        ),
    )
    .ok();

    let mut plan =
        plan_part(
            &job,
            video_index,
            part_index,
            span.start_sec,
            span.duration_sec,
            &settings,
            fps,
            &resolve_font_path(&app, &settings.poster.font_file),
        );
    if let Some((ts, _)) = &shared_frame {
        plan.frame_ts = *ts;
    }
    let preset = get_preset(settings.preset);
    let final_name = format!(
        "[{:03}]_{}_Part_{:02}.mp4",
        video_index,
        sanitize_filename(&job.title),
        part_index
    );
    let final_path = output_dir.join(&final_name);
    let tmp_path = output_dir.join(format!(
        ".tmp_{}_{}_{}.mp4",
        sanitize_filename(&job.title),
        part_index,
        &uuid::Uuid::new_v4().to_string()[..8]
    ));

    let tmp = std::env::temp_dir();
    let (frame_png, frame_is_shared) = match &shared_frame {
        Some((_, p)) => (p.clone(), true),
        None => (
            tmp.join(format!(
                "asp_frame_{}_{}.png",
                part_index,
                &uuid::Uuid::new_v4().to_string()[..8]
            )),
            false,
        ),
    };

    // ---------- text layers via `textfile=` (bugs #1/#3/#5) ----------
    // Written into the filter work dir with SHORT relative names; ffmpeg runs
    // with cwd=work_dir so the filter graph never sees absolute user paths
    // (spaces/apostrophes/`C:` cannot break the filter parser anymore).
    let uid8 = uuid::Uuid::new_v4().to_string()[..8].to_string();
    let title1_name = format!("t1-{part_index}-{uid8}.txt");
    let title2_name = format!("t2-{part_index}-{uid8}.txt");
    let part1_name = format!("p1-{part_index}-{uid8}.txt");
    let part2_name = format!("p2-{part_index}-{uid8}.txt");
    let title1_path = work_dir.join(&title1_name);
    let title2_path = work_dir.join(&title2_name);
    let part1_path = work_dir.join(&part1_name);
    let part2_path = work_dir.join(&part2_name);
    // v1.8.0: combined (semua baris hasil fit, \n-joined) untuk overlay in-video
    let vtitle_name = format!("vt-{part_index}-{uid8}.txt");
    let vpart_name = format!("vp-{part_index}-{uid8}.txt");
    let vtitle_path = work_dir.join(&vtitle_name);
    let vpart_path = work_dir.join(&vpart_name);
    let mut text_files: Vec<PathBuf> = Vec::new();
    let mut text_error: Option<String> = None;
    if settings.poster.enabled {
        let write = |p: &Path, content: &str| -> Result<(), String> {
            std::fs::write(p, content).map_err(|e| format!("gagal menulis file teks {}: {e}", p.display()))
        };
        // v1.10.0: saat frame komposit aktif, judul memakai fit 4 baris TANPA
        // pemotongan (bukan fit poster 2 baris)
        let vtitle_content = plan
            .video_frame
            .as_ref()
            .map(|f| f.title_lines.join("\n"))
            .unwrap_or_else(|| plan.title_lines.join("\n"));
        let vpart_content = plan.part_lines.join("\n");
        let mut steps: Vec<(&Path, &str)> = vec![
            (title1_path.as_path(), plan.title_lines.first().map(String::as_str).unwrap_or("")),
            (part1_path.as_path(), plan.part_lines.first().map(String::as_str).unwrap_or("")),
        ];
        if settings.video_title_text || settings.video_part_badge {
            steps.push((vtitle_path.as_path(), vtitle_content.as_str()));
            steps.push((vpart_path.as_path(), vpart_content.as_str()));
        }
        if plan.title_lines.len() > 1 {
            steps.push((title2_path.as_path(), plan.title_lines[1].as_str()));
        }
        if plan.part_lines.len() > 1 {
            steps.push((part2_path.as_path(), plan.part_lines[1].as_str()));
        }
        for (p, content) in steps {
            if let Err(e) = write(p, content) {
                text_error = Some(e);
                break;
            }
            text_files.push(p.to_path_buf());
        }
    }
    // v1.10.0: gambar + tulis PNG frame neon komposit ke work_dir
    let mut frame_img_name = String::new();
    if text_error.is_none() {
        if let Some(vp) = &plan.video_frame {
            frame_img_name = format!("fr-{part_index}-{uid8}.png");
            let font_abs = resolve_font_path(&app, &settings.poster.font_file);
            match crate::poster_generator::render_video_frame_png(
                vp,
                &settings.poster.accent_color,
                &font_abs,
            ) {
                Ok(bytes) => {
                    let fp = work_dir.join(&frame_img_name);
                    if let Err(e) = std::fs::write(&fp, &bytes) {
                        text_error = Some(format!("gagal menulis PNG frame: {e}"));
                    } else {
                        text_files.push(fp);
                    }
                }
                Err(e) => text_error = Some(e),
            }
        }
    }
    if let Some(e) = text_error {
        cleanup_partial(&PathBuf::new(), &frame_png, None, &text_files);
        aggregate.part_failed(&job);
        app.emit(
            QUEUE_EVENT,
            QueueEvent::new(
                "part-error",
                Some(&job),
                video_index,
                part_index,
                part_count,
                1.0,
                aggregate.overall(),
                &e,
                &final_path.display().to_string(),
            ),
        )
        .ok();
        return;
    }

    // ---------- 1. extract poster frame ----------
    if settings.poster.enabled && !frame_is_shared {
        let ext_args =
            build_extract_frame_args(&job.path, plan.frame_ts, frame_png.to_string_lossy().as_ref());
        if let Err(e) = run_tracked(
            &ffmpeg,
            &ext_args,
            &children,
            &cancelled,
            None,
            &last_emit,
            &part_key,
            &app,
            &job,
            video_index,
            part_index,
            part_count,
            &aggregate,
            &work_dir,
            0.0..0.10,
        )
        .await
        {
            let cancelled_now = cancelled.load(Ordering::SeqCst);
            cleanup_partial(&tmp_path, &frame_png, None, &text_files);
            aggregate.part_failed(&job);
            app.emit(
                QUEUE_EVENT,
                QueueEvent::new(
                    "part-error",
                    Some(&job),
                    video_index,
                    part_index,
                    part_count,
                    1.0,
                    aggregate.overall(),
                    &format!("frame poster gagal: {e}"),
                    &final_path.display().to_string(),
                ),
            )
            .ok();
            let _ = cancelled_now;
            return;
        }
    }

    // ---------- 2. render (1 or 2 passes) ----------
    let two_pass = preset.two_pass;
    let passlogfile_prefix = tmp.join(format!("asp_pass_{}", uuid::Uuid::new_v4()));
    let passlog_str = passlogfile_prefix.to_string_lossy().to_string();

    let passes: Vec<Option<u32>> = if two_pass { vec![Some(1), Some(2)] } else { vec![None] };
    let progress_range = |pass: Option<u32>| -> std::ops::Range<f64> {
        match (two_pass, pass) {
            (true, Some(1)) => 0.10..0.45,
            (true, Some(2)) => 0.45..0.98,
            _ => 0.10..0.98,
        }
    };

    let mut render_error: Option<String> = None;
    let mut used_hw: Option<String> = hw_encoder.clone();
    // Retry chain (each rung only if the previous one actually failed and the
    // queue was not cancelled):
    //   1. as configured (hw encoder if detected, 1 or 2 passes)
    //   2. software two-pass (protects against drivers that pass the probe
    //      but die on real video)
    //   3. software SINGLE-pass (protects against ffmpeg builds whose two-pass
    //      is broken — ffmpeg master regressed the x264 stats-file naming:
    //      pass 1 wrote <prefix>-0.log while pass 2 reads <prefix>-1.log, so
    //      every two-pass render failed; single-pass keeps the app working)
    let mut retried_on_software = used_hw.is_none();
    let mut forced_single_pass = false;
    loop {
        render_error = None;
        let plist: &[Option<u32>] = if forced_single_pass { &[None] } else { passes.as_slice() };
        for &pass in plist.iter() {
            if cancelled.load(Ordering::SeqCst) {
                render_error = Some("dibatalkan".into());
                break;
            }
            let args = build_part_render_args(
                ffmpeg.to_string_lossy().as_ref(),
                &job.path,
                frame_png.to_string_lossy().as_ref(),
                tmp_path.to_string_lossy().as_ref(),
                &plan,
                &settings,
                &font_rel,
                job.has_audio,
                fps,
                used_hw.as_deref(),
                pass,
                if two_pass { Some(passlog_str.as_str()) } else { None },
            );
            // swap textfile sentinels for the SHORT relative work-dir names
            // (ffmpeg runs with cwd=work_dir — no absolute paths in the graph)
            let args: Vec<String> = if settings.poster.enabled {
                args.into_iter()
                    .map(|a| {
                        let mut s = a;
                        if s.contains(TITLE_TXT_TOKEN) {
                            s = s.replace(TITLE_TXT_TOKEN, &title1_name);
                        }
                        if title2_path.exists() && s.contains(TITLE2_TXT_TOKEN) {
                            s = s.replace(TITLE2_TXT_TOKEN, &title2_name);
                        }
                        if s.contains(PART_TXT_TOKEN) {
                            s = s.replace(PART_TXT_TOKEN, &part1_name);
                        }
                        if part2_path.exists() && s.contains(PART2_TXT_TOKEN) {
                            s = s.replace(PART2_TXT_TOKEN, &part2_name);
                        }
                        if s.contains(VTITLE_TXT_TOKEN) {
                            s = s.replace(VTITLE_TXT_TOKEN, &vtitle_name);
                        }
                        if s.contains(VPART_TXT_TOKEN) {
                            s = s.replace(VPART_TXT_TOKEN, &vpart_name);
                        }
                        if !frame_img_name.is_empty() && s.contains(VFRAME_IMG_PLACEHOLDER) {
                            s = s.replace(VFRAME_IMG_PLACEHOLDER, &frame_img_name);
                        }
                        s
                    })
                    .collect()
            } else {
                args
            };
            if let Err(e) = run_tracked(
                &ffmpeg,
                &args,
                &children,
                &cancelled,
                Some(plan.total_duration),
                &last_emit,
                &part_key,
                &app,
                &job,
                video_index,
                part_index,
                part_count,
                &aggregate,
                &work_dir,
                progress_range(pass),
            )
            .await
            {
                render_error = Some(e);
                break;
            }
        }
        if render_error.is_some() && !cancelled.load(Ordering::SeqCst) {
            if used_hw.is_some() && !retried_on_software {
                // rung 2: retry entirely on the software encoder
                retried_on_software = true;
                used_hw = None;
                continue;
            }
            if two_pass && !forced_single_pass {
                // rung 3: two-pass is broken on this ffmpeg — degrade to one
                // single VBR-capped invocation so the part still gets written
                forced_single_pass = true;
                continue;
            }
        }
        break;
    }

    // ---------- 3. finalize ----------
    if let Some(err) = render_error {
        append_render_log(
            &output_dir,
            &format!(
                "{} PART {} — [{}x{}, preset {:?}, hw {:?}, single-pass {}] {}",
                job.title,
                part_index,
                dims.0,
                dims.1,
                settings.preset,
                used_hw,
                forced_single_pass,
                err
            ),
        );
        cleanup_partial(&tmp_path, &frame_png, Some(&passlogfile_prefix), &text_files);
        aggregate.part_failed(&job);
        app.emit(
            QUEUE_EVENT,
            QueueEvent::new(
                "part-error",
                Some(&job),
                video_index,
                part_index,
                part_count,
                1.0,
                aggregate.overall(),
                &err,
                &final_path.display().to_string(),
            ),
        )
        .ok();
        return;
    }

    // Move tmp -> final; index-locked naming survives parallel completion.
    let renamed = match std::fs::rename(&tmp_path, &final_path) {
        Ok(()) => true,
        Err(_) => std::fs::copy(&tmp_path, &final_path)
            .map(|_| std::fs::remove_file(&tmp_path))
            .is_ok(),
    };
    cleanup_partial(&PathBuf::new(), &frame_png, Some(&passlogfile_prefix), &text_files);
    if renamed {
        aggregate.part_done(&job);
        app.emit(
            QUEUE_EVENT,
            QueueEvent::new(
                "part-done",
                Some(&job),
                video_index,
                part_index,
                part_count,
                1.0,
                aggregate.overall(),
                "OK",
                &final_path.display().to_string(),
            ),
        )
        .ok();
    } else {
        cleanup_partial(&tmp_path, &frame_png, Some(&passlogfile_prefix), &text_files);
        aggregate.part_failed(&job);
        app.emit(
            QUEUE_EVENT,
            QueueEvent::new(
                "part-error",
                Some(&job),
                video_index,
                part_index,
                part_count,
                1.0,
                aggregate.overall(),
                "gagal memindahkan file hasil",
                &final_path.display().to_string(),
            ),
        )
        .ok();
    }
}

/// Scan `poster_scan_*` seconds of the video for the most poster-worthy
/// frame: small grayscale candidates stream over stdout, the sharpest
/// well-exposed one wins, then it is extracted at full resolution.
async fn pick_shared_poster(
    ffmpeg: &PathBuf,
    job: &VideoJob,
    settings: &RenderSettings,
    work_dir: &Path,
    cancelled: &AtomicBool,
) -> Result<(f64, PathBuf), String> {
    let poster = &settings.poster;
    let (s, e) = crate::poster_generator::scan_window(job.duration_sec, poster.poster_scan_start_sec, poster.poster_scan_end_sec);
    let rate = 1.0_f64;
    let args = crate::ffmpeg_builder::build_scan_scene_args(&job.path, s, e, rate);
    let out = tokio::process::Command::new(ffmpeg)
        .args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .await
        .map_err(|err| format!("ffmpeg scan tidak bisa dijalankan: {err}"))?;
    if !out.status.success() {
        return Err(format!("ffmpeg scan exit {:?}", out.status.code()));
    }
    const W: usize = 64;
    const H: usize = 36;
    let fl = W * H;
    let raw = &out.stdout;
    let n = raw.len() / fl;
    if n == 0 {
        return Err("tidak ada frame kandidat di jendela pemindaian".into());
    }
    let mut best: usize = 0;
    let mut best_score = -1.0_f64;
    for i in 0..n {
        if cancelled.load(Ordering::SeqCst) {
            return Err("dibatalkan".into());
        }
        let score = crate::poster_generator::score_gray_frame(&raw[i * fl..(i + 1) * fl], W, H);
        if score > best_score {
            best_score = score;
            best = i;
        }
    }
    let ts = (s + best as f64 / rate).min((job.duration_sec - 0.2).max(0.0));
    let png = work_dir.join("asp_frame_shared.png");
    let ext_args = crate::ffmpeg_builder::build_extract_frame_args(&job.path, ts, png.to_string_lossy().as_ref());
    let ext = tokio::process::Command::new(ffmpeg)
        .args(&ext_args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .await
        .map_err(|err| format!("ekstraksi frame poster gagal: {err}"))?;
    if !ext.status.success() || !png.exists() {
        return Err(format!("ekstraksi frame poster exit {:?}", ext.status.code()));
    }
    Ok((ts, png))
}

/// Append one diagnostic line to <output_dir>/render-errors.log so failures
/// stay readable after the fact (the playlist row only shows a truncated text).
fn append_render_log(dir: &Path, line: &str) {
    use std::io::Write;
    let path = dir.join("render-errors.log");
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{ts}] {line}");
    }
}

// ---------------------------------------------------------------------------
// Child process tracking (kill registry + -progress parsing)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
async fn run_tracked(
    ffmpeg: &Path,
    args: &[String],
    children: &Arc<AsyncMutex<Vec<(String, Arc<AsyncMutex<Child>>)>>>,
    cancelled: &Arc<AtomicBool>,
    total_duration: Option<f64>,
    last_emit: &Arc<Mutex<HashMap<String, Instant>>>,
    part_key: &str,
    app: &AppHandle,
    job: &VideoJob,
    video_index: usize,
    part_index: usize,
    part_count: usize,
    aggregate: &Arc<Aggregate>,
    work_dir: &Path,
    progress: std::ops::Range<f64>,
) -> Result<(), String> {
    use std::process::Stdio;

    if cancelled.load(Ordering::SeqCst) {
        return Err("dibatalkan".into());
    }

    let mut cmd = Command::new(ffmpeg);
    cmd.args(args)
        .current_dir(work_dir) // short relative names inside the filter graph
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // Hide the console window Windows would open for every ffmpeg worker.
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let mut child = cmd.spawn().map_err(|e| format!("spawn ffmpeg gagal: {e}"))?;
    let stdout = child.stdout.take().expect("stdout piped");
    let stderr = child.stderr.take().expect("stderr piped");

    let registry_key = uuid::Uuid::new_v4().to_string();
    let child_arc = Arc::new(AsyncMutex::new(child));
    children
        .lock()
        .await
        .push((registry_key.clone(), child_arc.clone()));

    // ---- stderr tail reader (last 30 lines for error reporting) ----
    let stderr_tail: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let tail = stderr_tail.clone();
        tauri::async_runtime::spawn(async move {
            let reader = BufReader::new(stderr);
            let mut lines = reader.lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let mut t = tail.lock().expect("tail lock");
                if t.len() >= 30 {
                    t.remove(0);
                }
                t.push(line);
            }
        });
    }

    // ---- stdout `-progress pipe:1` reader: out_time_us -> seconds ----
    let out_time = Arc::new(AsyncMutex::new(0.0f64));
    {
        let out_time = out_time.clone();
        tauri::async_runtime::spawn(async move {
            let reader = BufReader::new(stdout);
            let mut lines = reader.lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(us) = line
                    .strip_prefix("out_time_us=")
                    .or_else(|| line.strip_prefix("out_time_ms="))
                    .and_then(|v| v.trim().parse::<f64>().ok())
                {
                    *out_time.lock().await = (us / 1_000_000.0).max(0.0);
                }
            }
        });
    }

    // ---- wait: child exit OR cancel-watcher (which also emits progress) ----
    let wait_arc = child_arc.clone();
    let cancel_arc = child_arc.clone();
    let cancelled_for_loop = cancelled.clone();
    let out_time_for_loop = out_time.clone();
    let last_emit_for_loop = last_emit.clone();
    let part_key_for_loop = part_key.to_string();
    let app_for_loop = app.clone();
    let job_for_loop = job.clone();
    let aggregate_for_loop = aggregate.clone();
    let (video_index_for_loop, part_index_for_loop, part_count_for_loop) =
        (video_index, part_index, part_count);
    let total_for_loop = total_duration;
    let range_for_loop = progress.clone();

    let status = tokio::select! {
        st = async move { wait_arc.lock().await.wait().await } => st,
        _ = async move {
            let mut last: Option<Instant> = None;
            loop {
                tokio::time::sleep(Duration::from_millis(200)).await;
                if cancelled_for_loop.load(Ordering::SeqCst) {
                    let mut c = cancel_arc.lock().await;
                    let _ = c.kill().await;
                    // keep polling until the child actually reaps
                }
                // throttled part-progress events (max ~every 300 ms)
                let now = Instant::now();
                let emit = {
                    let mut map = last_emit_for_loop.lock().expect("last_emit lock");
                    match map.get(part_key_for_loop.as_str()) {
                        Some(t) if now.duration_since(*t) < Duration::from_millis(300) => false,
                        _ => { map.insert(part_key_for_loop.clone(), now); true }
                    }
                };
                if emit {
                    let t = *out_time_for_loop.lock().await;
                    let span = range_for_loop.end - range_for_loop.start;
                    let frac = match total_for_loop {
                        Some(total) if total > 0.5 => (t / total).clamp(0.0, 1.0),
                        _ => 0.5,
                    };
                    let unit = range_for_loop.start + span * frac;
                    app_for_loop
                        .emit(
                            QUEUE_EVENT,
                            QueueEvent::new(
                                "part-progress",
                                Some(&job_for_loop),
                                video_index_for_loop,
                                part_index_for_loop,
                                part_count_for_loop,
                                unit,
                                aggregate_for_loop.overall(),
                                "",
                                "",
                            ),
                        )
                        .ok();
                    last = Some(now);
                }
                if last.is_some() {
                    // emit at most one event per loop tick; continue polling
                }
            }
        } => Err(std::io::Error::new(std::io::ErrorKind::Other, "cancel watcher exited")),
    };

    // deregister self from the kill registry
    {
        let mut list = children.lock().await;
        list.retain(|(k, _)| k != &registry_key);
    }

    match status {
        Ok(st) if st.success() => Ok(()),
        Ok(st) => {
            // join the last 3 stderr lines — a single line is often a useless
            // fragment (e.g. just "Error while opening encoder...")
            let last_err = {
                let t = stderr_tail.lock().expect("tail lock");
                let n = t.len();
                let take = 3.min(n);
                t[n - take..].join(" | ")
            };
            if cancelled.load(Ordering::SeqCst) {
                Err(format!("dibatalkan (ffmpeg exit {:?})", st.code()))
            } else {
                Err(format!("ffmpeg exit {:?}: {}", st.code(), last_err))
            }
        }
        Err(_) => Err("dibatalkan".into()),
    }
}

fn cleanup_partial(tmp_out: &Path, frame_png: &Path, passlog_prefix: Option<&Path>, text_files: &[PathBuf]) {
    if !tmp_out.as_os_str().is_empty() && tmp_out.exists() {
        let _ = std::fs::remove_file(tmp_out);
    }
    if frame_png.exists() {
        let _ = std::fs::remove_file(frame_png);
    }
    for f in text_files {
        if f.exists() {
            let _ = std::fs::remove_file(f);
        }
    }
    if let Some(prefix) = passlog_prefix {
        if let Some(parent) = prefix.parent() {
            let stem = prefix
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            if let Ok(entries) = std::fs::read_dir(parent) {
                for e in entries.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.starts_with(&stem) {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Aggregate progress
// ---------------------------------------------------------------------------

pub struct Aggregate {
    total_parts: Mutex<usize>,
    finished_parts: Mutex<usize>,
    failed_parts: Mutex<usize>,
    /// video id -> (declared parts, finished parts)
    per_video: Mutex<HashMap<String, (usize, usize, usize)>>, // (declared, finished, failed)
    playlist_len: usize,
}

pub struct QueueSummary {
    pub total: usize,
    pub finished: usize,
    pub failed: usize,
}

impl Aggregate {
    pub fn new(videos: &[VideoJob]) -> Self {
        Self {
            total_parts: Mutex::new(0),
            finished_parts: Mutex::new(0),
            failed_parts: Mutex::new(0),
            per_video: Mutex::new(videos.iter().map(|v| (v.id.clone(), (0, 0, 0))).collect()),
            playlist_len: videos.len(),
        }
    }

    pub fn playlist_len(&self) -> usize {
        self.playlist_len
    }

    pub fn register_video(&self, job: &VideoJob, parts: usize) {
        *self.total_parts.lock().expect("agg lock") += parts;
        self.per_video
            .lock()
            .expect("agg lock")
            .insert(job.id.clone(), (parts, 0, 0));
    }

    pub fn parts_of(&self, job: &VideoJob) -> usize {
        self.per_video
            .lock()
            .expect("agg lock")
            .get(&job.id)
            .map(|(declared, _, _)| *declared)
            .unwrap_or(0)
    }

    pub fn part_done(&self, job: &VideoJob) {
        *self.finished_parts.lock().expect("agg lock") += 1;
        if let Some(entry) = self.per_video.lock().expect("agg lock").get_mut(&job.id) {
            entry.1 += 1;
        }
    }

    pub fn part_failed(&self, job: &VideoJob) {
        *self.finished_parts.lock().expect("agg lock") += 1;
        *self.failed_parts.lock().expect("agg lock") += 1;
        if let Some(entry) = self.per_video.lock().expect("agg lock").get_mut(&job.id) {
            entry.1 += 1;
            entry.2 += 1;
        }
    }

    /// number of FAILED parts of this video (failed never means done — the
    /// status chip must not show a green "Selesai" for a fully failed render)
    pub fn video_failed(&self, job: &VideoJob) -> usize {
        self.per_video
            .lock()
            .expect("agg lock")
            .get(&job.id)
            .map(|(_, _, failed)| *failed)
            .unwrap_or(0)
    }

    /// true when some parts of this video never finished
    pub fn video_partial(&self, job: &VideoJob) -> bool {
        self.per_video
            .lock()
            .expect("agg lock")
            .get(&job.id)
            .map(|(declared, finished, _)| finished < declared)
            .unwrap_or(false)
    }

    pub fn overall(&self) -> f64 {
        let total = *self.total_parts.lock().expect("agg lock");
        if total == 0 {
            return 0.0;
        }
        let finished = *self.finished_parts.lock().expect("agg lock");
        finished as f64 / total as f64
    }

    pub fn summary(&self) -> QueueSummary {
        QueueSummary {
            total: *self.total_parts.lock().expect("agg lock"),
            finished: *self.finished_parts.lock().expect("agg lock"),
            failed: *self.failed_parts.lock().expect("agg lock"),
        }
    }
}

// ---------------------------------------------------------------------------
// Misc helpers
// ---------------------------------------------------------------------------

/// Resolve the selected font file with a resilient fallback chain (bug #1):
/// 1. the chosen font in every plausible dir (resource, config, exe, cwd),
/// 2. ANY font bundled in the resource `assets/fonts` dir,
/// 3. common system fonts (Windows first, then Linux),
/// 4. last resort: the bare name — the pre-flight self-test then fails with
///    a clear error instead of every part silently erroring.
pub fn resolve_font_path(app: &AppHandle, font_file: &str) -> String {
    if font_file.trim().is_empty() {
        return String::new();
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut res_fonts_dir: Option<PathBuf> = None;
    if let Ok(res) = app.path().resolve("assets/fonts", tauri::path::BaseDirectory::Resource) {
        res_fonts_dir = Some(res.clone());
        candidates.push(res.join(font_file));
    }
    if let Ok(cfg) = app.path().resolve("fonts", tauri::path::BaseDirectory::AppConfig) {
        candidates.push(cfg.join(font_file));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets").join("fonts").join(font_file));
            candidates.push(dir.join("fonts").join(font_file));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("assets").join("fonts").join(font_file));
        if let Some(root) = cwd.parent() {
            candidates.push(root.join("src-tauri").join("assets").join("fonts").join(font_file));
        }
    }
    for c in candidates {
        if c.is_file() {
            return c.to_string_lossy().to_string();
        }
    }
    // fallback 2: any bundled font in the resource dir
    if let Some(dir) = res_fonts_dir {
        if let Some(f) = first_font_in_dir(&dir) {
            return f;
        }
    }
    // fallback 3: system fonts
    let sys_dirs = ["C:/Windows/Fonts", "/usr/share/fonts/truetype/dejavu", "/usr/share/fonts"];
    let sys_fonts = [
        "arialbd.ttf", "arial.ttf", "segoeui.ttf", "calibrib.ttf", "calibri.ttf", "tahoma.ttf",
        "DejaVuSans-Bold.ttf", "DejaVuSans.ttf",
    ];
    for d in sys_dirs {
        for f in sys_fonts {
            let p = PathBuf::from(d).join(f);
            if p.is_file() {
                return p.to_string_lossy().to_string();
            }
        }
    }
    // last resort: return the bare name; ffmpeg will fail and the error is surfaced
    font_file.to_string()
}

/// First .ttf/.otf file in a directory (stable-ish order: sorted by name).
fn first_font_in_dir(dir: &Path) -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let ext = p.extension()?.to_string_lossy().to_lowercase();
            (ext == "ttf" || ext == "otf").then(|| p.to_string_lossy().to_string())
        })
        .collect();
    names.sort();
    names.into_iter().next()
}

/// Minimal REAL ffmpeg encode used as a pre-flight self-test (bug #1):
/// validates the binary, libx264 and — when the poster intro is enabled —
/// the drawtext filter with the copied work-dir font (`font.ttf` relative to
/// the work dir cwd, exactly like the real render). Returns the last stderr
/// line on failure so the UI can show the precise cause.
fn pre_flight_render(ffmpeg: &Path, work_dir: Option<&Path>) -> Result<(), String> {
    use std::process::Stdio;

    let tmp = std::env::temp_dir().join(format!("asp_selftest_{}.mp4", uuid::Uuid::new_v4()));
    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-y".into(),
        "-loglevel".into(),
        "error".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        "nullsrc=s=320x180:d=1:r=25".into(),
    ];
    if let Some(work) = work_dir {
        // drawtext exactly like the render pipeline: relative font + textfile
        let txt = work.join("selftest.txt");
        std::fs::write(&txt, "AutoSplit Self Test")
            .map_err(|e| format!("gagal menulis file selftest: {e}"))?;
        args.push("-vf".into());
        args.push(
            "drawtext=fontfile=font.ttf:textfile=selftest.txt:fontcolor=white:fontsize=24:x=10:y=10"
                .into(),
        );
    }
    args.extend([
        "-frames:v".into(),
        "25".into(),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "ultrafast".into(),
    ]);
    args.push(tmp.to_string_lossy().to_string());

    let mut cmd = std::process::Command::new(ffmpeg);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if let Some(work) = work_dir {
        cmd.current_dir(work);
    }
    {
        let _ = crate::sidecar::hide_console(&mut cmd);
    }
    let out = cmd.output().map_err(|e| format!("ffmpeg tidak bisa dijalankan: {e}"))?;
    let ok = out.status.success() && tmp.is_file();
    let _ = std::fs::remove_file(&tmp);
    if ok {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let last = stderr.lines().last().unwrap_or("(stderr kosong)").to_string();
    Err(format!("ffmpeg exit {:?}: {}", out.status.code(), last.chars().take(300).collect::<String>()))
}
