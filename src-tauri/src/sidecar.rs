//! Locates the FFmpeg / FFprobe binaries (sidecar mode) and caches the
//! environment (paths, version, available encoders).
//!
//! Resolution order (first hit wins):
//!   1. `AUTOSPLIT_FFMPEG_DIR` env var pointing at a folder with ffmpeg(.exe)
//!   2. `<exe_dir>/sidecars/`        — portable layout, next to the .exe
//!   3. `<exe_dir>/`                 — flat portable layout
//!   4. `<cwd>/sidecars/`, `<cwd>/`  — dev runs from the project folder
//!   5. `PATH`
//!   6. common Windows install dirs (C:\ffmpeg\bin, Program Files\ffmpeg\bin)
//!
//! Bundling the binaries via Tauri `externalBin` would hard-fail the build
//! when the sidecar is missing, so we resolve at runtime instead — the app
//! stays buildable and the UI shows exactly where FFmpeg was found.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::ffmpeg_builder::build_probe_args;
use crate::types::EnvStatus;

/// Hide the console window Windows opens for console-subsystem binaries
/// (ffmpeg/ffprobe). Without `CREATE_NO_WINDOW` every spawned worker pops a
/// black terminal window on screen while rendering.
#[cfg(windows)]
pub fn hide_console(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW)
}

#[cfg(not(windows))]
pub fn hide_console(cmd: &mut std::process::Command) -> &mut std::process::Command {
    cmd
}

/// True when ffmpeg can actually INITIALIZE the encoder on this machine
/// (a 1-frame 256x256 probe encode, ~0.3 s even when it fails).
pub fn hw_probe_ok(ffmpeg: &Path, enc: &str) -> bool {
    let mut cmd = std::process::Command::new(ffmpeg);
    cmd.args([
        "-hide_banner",
        "-nostdin",
        "-y",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=256x256:d=0.2:r=30",
        "-frames:v",
        "1",
        "-c:v",
        enc,
        "-f",
        "null",
        "-",
    ]);
    hide_console(&mut cmd)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub struct EnvCache {
    pub ffmpeg: OnceLock<Option<PathBuf>>,
    pub ffprobe: OnceLock<Option<PathBuf>>,
    pub encoders_output: OnceLock<String>,
    /// Result of the real-encode hardware probe (cached; may be None).
    pub hw_probed: OnceLock<Option<String>>,
}

impl EnvCache {
    pub fn new() -> Self {
        Self {
            ffmpeg: OnceLock::new(),
            ffprobe: OnceLock::new(),
            encoders_output: OnceLock::new(),
            hw_probed: OnceLock::new(),
        }
    }

    pub fn ffmpeg_path(&self) -> Option<PathBuf> {
        self.ffmpeg.get().cloned().flatten()
    }

    pub fn ffprobe_path(&self) -> Option<PathBuf> {
        self.ffprobe.get().cloned().flatten()
    }

    /// First WORKING hardware h264 encoder, cached.
    ///
    /// An encoder that is merely LISTED in `ffmpeg -encoders` can still fail
    /// at init: a machine without NVIDIA hardware still lists `h264_nvenc`,
    /// and every render that selects it dies with "Error initializing output
    /// stream" (exit 1) — the root cause of the "semua render gagal" report.
    /// So each listed candidate must pass a real 1-frame probe encode.
    pub fn hw_encoder(&self, ffmpeg: &Path) -> Option<String> {
        if let Some(hit) = self.hw_probed.get() {
            return hit.clone();
        }
        let out = self.encoders(ffmpeg);
        let listed: Vec<String> = crate::ffmpeg_builder::HW_ENCODER_PRIORITY
            .iter()
            .filter(|e| out.contains(**e))
            .map(|e| e.to_string())
            .collect();
        let working = listed.into_iter().find(|enc| hw_probe_ok(ffmpeg, enc));
        let _ = self.hw_probed.set(working.clone());
        working
    }

    pub fn encoders(&self, ffmpeg: &Path) -> String {
        if let Some(out) = self.encoders_output.get() {
            return out.clone();
        }
        let mut enc = std::process::Command::new(ffmpeg);
        enc.args(["-hide_banner", "-encoders"]);
        let out = hide_console(&mut enc)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default();
        let _ = self.encoders_output.set(out.clone());
        out
    }

    pub async fn status(&self) -> EnvStatus {
        let ff = self.ffmpeg.get_or_init(find_ffmpeg).clone();
        let fp = self.ffprobe.get_or_init(|| find_binary("ffprobe")).clone();

        let mut version = String::new();
        if let Some(p) = &ff {
        let mut ver = std::process::Command::new(p);
        ver.args(["-hide_banner", "-version"]);
        if let Ok(out) = hide_console(&mut ver).output() {
                let s = String::from_utf8_lossy(&out.stdout).to_string();
                if let Some(line) = s.lines().next() {
                    version = line.to_string();
                }
            }
        }

        let encoders = ff.as_ref().map(|p| self.encoders(p)).unwrap_or_default();
        let hw = ff.as_ref().and_then(|p| self.hw_encoder(p));

        EnvStatus {
            ffmpeg_found: ff.is_some(),
            ffprobe_found: fp.is_some(),
            ffmpeg_path: ff.map(|p| p.display().to_string()).unwrap_or_default(),
            ffprobe_path: fp.map(|p| p.display().to_string()).unwrap_or_default(),
            ffmpeg_version: version,
            encoders: [
                "libx264".to_string(),
                "h264_nvenc".to_string(),
                "h264_amf".to_string(),
                "h264_qsv".to_string(),
                "h264_videotoolbox".to_string(),
            ]
            .into_iter()
            .filter(|e| encoders.contains(e.as_str()))
            .collect(),
            hw_encoder: hw.unwrap_or_default(),
        }
    }
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()))
}

fn candidate_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(custom) = std::env::var("AUTOSPLIT_FFMPEG_DIR") {
        if !custom.trim().is_empty() {
            dirs.push(PathBuf::from(custom));
        }
    }
    if let Some(d) = exe_dir() {
        dirs.push(d.join("sidecars"));
        dirs.push(d.clone());
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("sidecars"));
        dirs.push(cwd.clone());
        // `tauri dev` runs from src-tauri; the sidecars folder is at project root
        if let Some(root) = cwd.parent() {
            dirs.push(root.join("sidecars"));
            dirs.push(root.join("src-tauri").join("sidecars"));
        }
    }
    // The dev working dir may be src-tauri itself
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("..").join("sidecars"));
    }
    if cfg!(windows) {
        for base in [
            "C:\\ffmpeg\\bin",
            "C:\\ffmpeg",
            "C:\\Program Files\\ffmpeg\\bin",
            "C:\\Program Files (x86)\\ffmpeg\\bin",
        ] {
            dirs.push(PathBuf::from(base));
        }
    }
    dirs
}

fn dir_has(dir: &Path, name: &str) -> Option<PathBuf> {
    let p = dir.join(name);
    if p.is_file() {
        return Some(p);
    }
    #[cfg(windows)]
    {
        let p = dir.join(format!("{}.exe", name));
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Find a binary by name across the search strategy. Returns the path.
pub fn find_binary(name: &str) -> Option<PathBuf> {
    for dir in candidate_dirs() {
        if let Some(p) = dir_has(&dir, name) {
            return Some(p);
        }
    }
    // PATH lookup
    let path_var = std::env::var("PATH").unwrap_or_default();
    let mut exts: Vec<String> = vec![String::new()];
    if cfg!(windows) {
        exts.extend(
            std::env::var("PATHEXT")
                .unwrap_or_else(|_| ".EXE".into())
                .split(';')
                .map(|s| s.to_lowercase()),
        );
    }
    for dir in std::env::split_paths(&path_var) {
        for ext in &exts {
            let candidate = if ext.is_empty() {
                dir.join(name)
            } else {
                dir.join(format!("{}{}", name, ext))
            };
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn find_ffmpeg() -> Option<PathBuf> {
    find_binary("ffmpeg")
}

/// Run ffprobe and parse the JSON into `VideoMeta`. Sync (called from async
/// commands through `tokio::task::spawn_blocking`).
pub fn probe_video(ffprobe: &Path, input: &str) -> Result<crate::types::VideoMeta, String> {
    let mut probe = std::process::Command::new(ffprobe);
    probe
        .args(build_probe_args(ffprobe.to_string_lossy().as_ref(), input).into_iter().skip(1));
    let out = hide_console(&mut probe)
        .output()
        .map_err(|e| format!("gagal menjalankan ffprobe: {e}"))?;

    if !out.status.success() {
        return Err(format!(
            "ffprobe gagal (exit {:?}): {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    parse_probe_json(&String::from_utf8_lossy(&out.stdout))
}

/// Pure parser for ffprobe JSON output — unit-tested.
pub fn parse_probe_json(json: &str) -> Result<crate::types::VideoMeta, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("ffprobe JSON tidak valid: {e}"))?;

    let format = v.get("format").ok_or("ffprobe: blok 'format' hilang")?;
    let duration = format
        .get("duration")
        .and_then(|d| d.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);

    let streams = v.get("streams").and_then(|s| s.as_array()).ok_or("ffprobe: 'streams' hilang")?;

    let video = streams
        .iter()
        .find(|s| s.get("codec_type").and_then(|c| c.as_str()) == Some("video"))
        .ok_or("ffprobe: tidak ada stream video")?;

    let width = video.get("width").and_then(|w| w.as_u64()).unwrap_or(0) as u32;
    let height = video.get("height").and_then(|h| h.as_u64()).unwrap_or(0) as u32;
    let fps = video
        .get("avg_frame_rate")
        .and_then(|r| r.as_str())
        .and_then(|r| {
            let mut it = r.split('/');
            let num: f64 = it.next()?.parse().ok()?;
            let den: f64 = it.next().unwrap_or("1").parse().ok()?;
            if den == 0.0 { None } else { Some(num / den) }
        })
        .filter(|f| f.is_finite() && *f > 0.0)
        .unwrap_or(30.0);

    let has_audio = streams
        .iter()
        .any(|s| s.get("codec_type").and_then(|c| c.as_str()) == Some("audio"));

    Ok(crate::types::VideoMeta {
        duration_sec: duration,
        width,
        height,
        fps,
        has_audio,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_probe_json_ok() {
        let json = r#"{
          "format": {"duration": "125.5"},
          "streams": [
            {"codec_type":"video","width":1920,"height":1080,"avg_frame_rate":"30000/1001"},
            {"codec_type":"audio","codec_name":"aac"}
          ]
        }"#;
        let m = parse_probe_json(json).unwrap();
        assert!((m.duration_sec - 125.5).abs() < 1e-9);
        assert_eq!((m.width, m.height), (1920, 1080));
        assert!((m.fps - 29.97).abs() < 0.02);
        assert!(m.has_audio);
    }

    #[test]
    fn parse_probe_no_audio() {
        let json = r#"{
          "format": {"duration": "10"},
          "streams": [{"codec_type":"video","width":640,"height":360,"avg_frame_rate":"30/1"}]
        }"#;
        let m = parse_probe_json(json).unwrap();
        assert!(!m.has_audio);
        assert!((m.fps - 30.0).abs() < 1e-9);
    }

    #[test]
    fn parse_probe_bad_json() {
        assert!(parse_probe_json("{oops").is_err());
    }

    #[test]
    fn probe_rejects_unknown_encoder() {
        if !std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return; // no ffmpeg on PATH (CI/Windows dev box) — skip
        }
        assert!(!hw_probe_ok(Path::new("ffmpeg"), "definitely_not_an_encoder"));
        // nvenc may or may not work here; the probe must simply answer boolean.
        let _ = hw_probe_ok(Path::new("ffmpeg"), "h264_nvenc");
        assert!(hw_probe_ok(Path::new("ffmpeg"), "libx264"));
    }
}
