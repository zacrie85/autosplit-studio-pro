//! The 4 mandatory export presets + the file-size bitrate formula.
//!
//! Size-capped presets (Max 50 MB / Max 70 MB) encode on CPU `libx264` with a
//! strict 2-pass ABR (or NVENC `-rc vbr -2pass 1` when the user opts in and
//! the encoder exists). "Normal" presets prefer a hardware h264 encoder with
//! automatic fallback to `libx264` CRF.
//!
//! Bitrate formula (kbps) for capped presets:
//!   Total Bitrate (kbps) = MaxMB * 8192 * 0.92 / T_total
//! (8192 = 8 bits * 1024, 0.92 = container/mux safety headroom)
//! T_total = cover intro (2-3 s) + part duration − transition overlap.

use crate::types::ExportPresetId;

pub struct PresetSpec {
    pub id: ExportPresetId,
    pub label: &'static str,
    pub short: &'static str,
    /// Vertical resolution cap for landscape output; portrait width for 9:16.
    pub target_height: u32,
    pub audio_kbps: f64,
    pub max_size_mb: Option<f64>,
    /// CRF quality for single-pass "Normal" presets.
    pub crf: Option<u32>,
    pub two_pass: bool,
    pub prefer_hw: bool,
    pub description: &'static str,
}

pub const PRESETS: [PresetSpec; 4] = [
    PresetSpec {
        id: ExportPresetId::P720Max50,
        label: "720p (Max 50 MB)",
        short: "720p Max 50MB",
        target_height: 720,
        audio_kbps: 128.0,
        max_size_mb: Some(50.0),
        crf: None,
        two_pass: true,
        prefer_hw: false,
        description: "Skala 720p · AAC 128k · 2-Pass bitrate kunci file ≤ 50 MB",
    },
    PresetSpec {
        id: ExportPresetId::P270Normal,
        label: "270p Normal",
        short: "270p",
        target_height: 270,
        audio_kbps: 96.0,
        max_size_mb: None,
        crf: Some(24),
        two_pass: false,
        prefer_hw: true,
        description: "Skala 270p · CRF 24 medium · AAC 96k · hemat storage",
    },
    PresetSpec {
        id: ExportPresetId::P1080Max70,
        label: "1080p (Max 70 MB)",
        short: "1080p Max 70MB",
        target_height: 1080,
        audio_kbps: 160.0,
        max_size_mb: Some(70.0),
        crf: None,
        two_pass: true,
        prefer_hw: false,
        description: "Skala 1080p · AAC 160k · 2-Pass bitrate kunci file ≤ 70 MB",
    },
    PresetSpec {
        id: ExportPresetId::P1080Normal,
        label: "1080p Normal",
        short: "1080p",
        target_height: 1080,
        audio_kbps: 192.0,
        max_size_mb: None,
        crf: Some(20),
        two_pass: false,
        prefer_hw: true,
        description: "Skala 1080p · CRF 20 medium · AAC 192k · kualitas terbaik",
    },
];

pub fn get_preset(id: ExportPresetId) -> &'static PresetSpec {
    PRESETS.iter().find(|p| p.id == id).expect("preset id always exists")
}

/// The mandatory size-cap bitrate formula.
pub fn compute_total_bitrate_kbps(max_size_mb: f64, total_duration_sec: f64) -> f64 {
    let t = if total_duration_sec < 0.5 { 0.5 } else { total_duration_sec };
    (max_size_mb * 8192.0 * 0.92) / t
}

/// Video bitrate = total − audio, floored so ultra-short parts stay sane.
pub fn video_bitrate_kbps(preset: &PresetSpec, total_duration_sec: f64) -> Option<f64> {
    preset.max_size_mb.map(|mb| {
        let total = compute_total_bitrate_kbps(mb, total_duration_sec);
        let v = total - preset.audio_kbps;
        if v < 300.0 { 300.0 } else { v }
    })
}

/// Rough VBR estimate (kbps) used when a hardware encoder cannot take CRF.
pub fn estimate_vbr_kbps(width: u32, height: u32, fps: f64) -> f64 {
    let raw = (width as f64) * (height as f64) * fps.max(15.0) * 0.09;
    raw.clamp(1200.0, 12000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formula_matches_spec() {
        // 50 MB / 60 s  ->  50 * 8192 * 0.92 / 60 = 6280.5333
        let t = compute_total_bitrate_kbps(50.0, 60.0);
        assert!((t - 6280.5333).abs() < 0.01, "got {t}");
        // 70 MB / 60 s  ->  70 * 8192 * 0.92 / 60 = 8792.7467
        let t70 = compute_total_bitrate_kbps(70.0, 60.0);
        assert!((t70 - 8792.7467).abs() < 0.01, "got {t70}");
    }

    #[test]
    fn video_bitrate_subtracts_audio() {
        let p = get_preset(ExportPresetId::P720Max50);
        let v = video_bitrate_kbps(p, 60.0).unwrap();
        assert!((v - (6280.5333 - 128.0)).abs() < 0.01);
        assert!(video_bitrate_kbps(get_preset(ExportPresetId::P270Normal), 60.0).is_none());
    }

    #[test]
    fn presets_are_complete() {
        assert_eq!(PRESETS.len(), 4);
        assert!(PRESETS.iter().all(|p| p.audio_kbps > 0.0));
    }
}
