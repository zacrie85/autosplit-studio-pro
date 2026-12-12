//! AutoSplit Studio Pro — Tauri v2 application entry (library form so the
//! mobile targets stay buildable and the commands stay testable).

pub mod ffmpeg_builder;
pub mod poster_generator;
pub mod presets;
pub mod queue_manager;
pub mod sanitize;
mod sidecar;
pub mod types;

use tauri::Manager;

use queue_manager::{cancel_queue, start_queue, validate_output_dir_internal, AppState};

/// `check_environment` — surfaces FFmpeg discovery to the Export tab.
#[tauri::command]
async fn check_environment(state: tauri::State<'_, AppState>) -> Result<types::EnvStatus, String> {
    Ok(state.env.status().await)
}

/// `probe_video` — ffprobe one file and return metadata for the playlist row.
#[tauri::command]
async fn probe_video(
    state: tauri::State<'_, AppState>,
    path: String,
) -> Result<types::VideoMeta, String> {
    let ffprobe = state.env.ffprobe_path().ok_or_else(|| {
        "FFprobe tidak ditemukan — jalankan scripts/setup-sidecars.ps1 atau install ffmpeg.".to_string()
    })?;
    let p = ffprobe.clone();
    let path2 = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || sidecar::probe_video(&p, &path2))
        .await
        .map_err(|e| format!("probe task gagal: {e}"))?;
    result
}

/// `validate_output_dir` — the Output Guard check the UI calls live.
#[tauri::command]
async fn validate_output_dir(
    path: String,
    create: Option<bool>,
) -> Result<types::OutputDirStatus, String> {
    let create = create.unwrap_or(true);
    if path.trim().is_empty() {
        return Ok(types::OutputDirStatus {
            valid: false,
            exists: false,
            writable: false,
            created: false,
            message: "Folder output belum dipilih".into(),
        });
    }
    let path = std::path::PathBuf::from(path.trim());
    // run blocking FS work off the async runtime
    let r = tauri::async_runtime::spawn_blocking(move || {
        validate_output_dir_internal(&path, create)
    })
    .await
    .map_err(|e| format!("validasi gagal: {e}"))?;
    r
}

/// `list_fonts` — discover bundled + user fonts for the dropdown.
#[tauri::command]
fn list_fonts(app: tauri::AppHandle) -> Result<Vec<types::FontInfo>, String> {
    let mut out: Vec<types::FontInfo> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(res) = app.path().resolve("assets/fonts", tauri::path::BaseDirectory::Resource) {
        dirs.push(res);
    }
    if let Ok(cfg) = app.path().resolve("fonts", tauri::path::BaseDirectory::AppConfig) {
        dirs.push(cfg);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            dirs.push(d.join("assets").join("fonts"));
            dirs.push(d.join("fonts"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("assets").join("fonts"));
        dirs.push(cwd.join("public").join("fonts"));
        if let Some(root) = cwd.parent() {
            dirs.push(root.join("src-tauri").join("assets").join("fonts"));
            dirs.push(root.join("public").join("fonts"));
        }
    }

    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if ext != "ttf" && ext != "otf" {
                continue;
            }
            let file_name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            if !seen.insert(file_name.clone()) {
                continue;
            }
            let stem = file_name.trim_end_matches(".ttf").trim_end_matches(".otf").to_string();
            let category = if CINEMATIC.iter().any(|f| file_name.eq_ignore_ascii_case(f)) {
                "cinematic"
            } else if ENTERTAINMENT.iter().any(|f| file_name.eq_ignore_ascii_case(f)) {
                "entertainment"
            } else {
                "custom"
            };
            out.push(types::FontInfo {
                name: stem.replace(['-', '_'], " "),
                file_name,
                absolute_path: path.to_string_lossy().to_string(),
                category: category.to_string(),
            });
        }
    }
    out.sort_by(|a, b| a.category.cmp(&b.category).then(a.name.cmp(&b.name)));
    Ok(out)
}

const CINEMATIC: [&str; 3] = ["Cinzel-Bold.ttf", "Montserrat-Bold.ttf", "BebasNeue-Regular.ttf"];
const ENTERTAINMENT: [&str; 3] = ["Poppins-ExtraBold.ttf", "LuckiestGuy-Regular.ttf", "Oswald-SemiBold.ttf"];

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            probe_video,
            validate_output_dir,
            list_fonts,
            check_environment,
            start_queue,
            cancel_queue,
        ])
        .run(tauri::generate_context!())
        .expect("error while running AutoSplit Studio Pro");
}
