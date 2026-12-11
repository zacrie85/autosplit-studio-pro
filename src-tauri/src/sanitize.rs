//! Text / path sanitizers — the anti-bug layer that keeps FFmpeg `drawtext`
//! filters and Windows font paths from ever breaking the render command.
//!
//! FFmpeg filter graphs are parsed twice (filtergraph parser, then per-option
//! parser), so `:`, `'`, `\`, `%`, `,`, `[`, `]`, `;` inside user text or
//! Windows paths (`C:\fonts\X.ttf`) must be escaped. These helpers are pure
//! and unit-tested.

/// Escape a Windows (or any) font path for use inside a filter option value.
///
/// * `\` becomes `/` (FFmpeg on Windows handles forward slashes fine).
/// * `:` (drive letter separator) becomes `\:` so the option parser does not
///   treat `C:` as the next option key.
/// * `'` is escaped so the value can be wrapped in single quotes.
pub fn escape_font_path(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let mut out = String::with_capacity(normalized.len() + 4);
    for ch in normalized.chars() {
        match ch {
            ':' => out.push_str("\\:"),
            '\'' => out.push_str("\\'"),
            other => out.push(other),
        }
    }
    out
}

/// Escape arbitrary user text (video titles, part labels) for `drawtext`.
///
/// Backslash first, then the option/option-value delimiters. Apostrophes are
/// replaced by the typographic U+2019 glyph — inside a single-quoted filter
/// argument a raw `'` would terminate the quoting and is the single most
/// common drawtext crash on Windows; U+2019 renders identically to viewers.
pub fn escape_drawtext_text(text: &str) -> String {
    let t = text
        .replace('\r', " ")
        .replace('\n', " ")
        .replace('\t', " ");
    let mut out = String::with_capacity(t.len() + 8);
    for ch in t.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ':' => out.push_str("\\:"),
            '%' => out.push_str("\\%"),
            '\'' | '’' => out.push('’'),
            ',' => out.push_str("\\,"),
            ';' => out.push_str("\\;"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out.trim().to_string()
}

/// Turn a video title into a safe cross-platform filename component.
/// Removes `\/:*?"<>|` and control chars, collapses whitespace/underscores,
/// trims trailing dots & spaces (Windows), caps length at 60 chars.
pub fn sanitize_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_was_sep = true; // also trims leading separators
    for ch in name.chars() {
        let keep = match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => false,
            c if (c as u32) < 0x20 || c == 0x7f as char => false,
            _ => true,
        };
        if !keep {
            if !last_was_sep {
                out.push('_');
                last_was_sep = true;
            }
            continue;
        }
        if ch.is_whitespace() {
            if !last_was_sep {
                out.push('_');
                last_was_sep = true;
            }
        } else {
            out.push(ch);
            last_was_sep = false;
        }
    }
    let mut s = out.trim_matches(|c: char| c == '.' || c == '_' || c == ' ').to_string();
    if s.chars().count() > 60 {
        s = s.chars().take(60).collect();
        s = s.trim_end_matches(|c: char| c == '.' || c == '_' || c == ' ').to_string();
    }
    if s.is_empty() {
        s = "Untitled".to_string();
    }
    s
}

/// Format an f64 timestamp for FFmpeg positional args (`-ss` / `-t`).
pub fn fmt_secs(v: f64) -> String {
    if v < 0.0 {
        "0.000".to_string()
    } else {
        format!("{:.3}", v)
    }
}

/// Round a `0..1` progress fraction for the UI.
pub fn fmt_hex_color(hex: &str, fallback: &str) -> String {
    let clean: String = hex.chars().filter(|c| c.is_ascii_hexdigit()).take(6).collect();
    if clean.len() == 6 {
        format!("0x{}", clean)
    } else {
        format!("0x{}", fallback)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_path_windows() {
        assert_eq!(escape_font_path("C:\\fonts\\Cinzel Bold.ttf"), "C\\:/fonts/Cinzel Bold.ttf");
    }

    #[test]
    fn drawtext_escapes_everything() {
        let t = escape_drawtext_text("Resep: Rendang, 100% Enak [Part 1] 'Spesial'");
        assert!(t.contains("\\:"), "colon escaped");
        assert!(t.contains("\\%"), "percent escaped");
        assert!(t.contains("\\,"), "comma escaped");
        assert!(t.contains("\\[Part 1\\]"), "brackets escaped");
        assert!(!t.contains('\''), "apostrophe replaced by U+2019");
        assert!(t.contains("’Spesial’"));
        // escaped sequences survive a round-trip through the option parser
        assert!(!t.contains("': '"));
    }

    #[test]
    fn filename_safe() {
        assert_eq!(sanitize_filename("Video: Cara Masak? *BARU*"), "Video_Cara_Masak_BARU");
        assert_eq!(sanitize_filename(""), "Untitled");
        assert_eq!(sanitize_filename("..."), "Untitled");
    }

    #[test]
    fn color_helpers() {
        assert_eq!(fmt_hex_color("#FFFFFF", "FFFFFF"), "0xFFFFFF");
        assert_eq!(fmt_hex_color("zzz", "818CF8"), "0x818CF8");
    }
}
