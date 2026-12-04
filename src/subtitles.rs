// ============================================================================
// subtitles.rs — Vulkan SRT Subtitle Parser (UTF-8 + Windows-1255 Hebrew Auto)
// ============================================================================

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct SubtitleCue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// Decodes UTF-8 (stripping BOM) or falls back cleanly to Windows-1255 (Hebrew ANSI)
/// so both modern UTF-8 and classic Hebrew `.srt` files render cleanly in Pango.
fn decode_srt_bytes(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.strip_prefix('\u{FEFF}').unwrap_or(s).to_string();
    }

    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let ch = match b {
            0x00..=0x7F => b as char,
            0x80 => '\u{20AC}', // €
            0x82 => '\u{201A}',
            0x83 => '\u{0192}',
            0x84 => '\u{201E}',
            0x85 => '\u{2026}',
            0x86 => '\u{2020}',
            0x87 => '\u{2021}',
            0x88 => '\u{02C6}',
            0x89 => '\u{2030}',
            0x8B => '\u{2039}',
            0x91 => '\u{2018}',
            0x92 => '\u{2019}',
            0x93 => '\u{201C}',
            0x94 => '\u{201D}',
            0x95 => '\u{2022}',
            0x96 => '\u{2013}',
            0x97 => '\u{2014}',
            0x98 => '\u{02DC}',
            0x99 => '\u{2122}',
            0x9B => '\u{203A}',
            0xA0 => '\u{00A0}',
            0xA4 => '\u{20AA}', // ₪
            0xA1..=0xBF => b as char,
            0xE0..=0xFA => char::from_u32(0x05D0 + (b - 0xE0) as u32).unwrap_or(' '), // א..ת
            _ => ' ',
        };
        out.push(ch);
    }
    out
}

fn parse_timestamp_ms(raw: &str) -> Option<u64> {
    let clean = raw.trim().split_whitespace().next()?;
    let (hms, ms_part) = clean
        .split_once(',')
        .or_else(|| clean.split_once('.'))?;
    let mut parts = hms.split(':');
    let h: u64 = parts.next()?.trim().parse().ok()?;
    let m: u64 = parts.next()?.trim().parse().ok()?;
    let s: u64 = parts.next()?.trim().parse().ok()?;
    let ms_digits: String = ms_part.chars().take_while(|c| c.is_ascii_digit()).collect();
    let ms: u64 = match ms_digits.len() {
        0 => 0,
        1 => ms_digits.parse::<u64>().ok()? * 100,
        2 => ms_digits.parse::<u64>().ok()? * 10,
        _ => ms_digits[..3].parse::<u64>().ok()?,
    };
    Some(((h * 3600 + m * 60 + s) * 1000) + ms)
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
}

pub fn parse_srt_file(path: &Path) -> Result<Vec<SubtitleCue>, std::io::Error> {
    let bytes = fs::read(path)?;
    let text = decode_srt_bytes(&bytes).replace("\r\n", "\n").replace('\r', "\n");

    let mut cues = Vec::new();
    for block in text.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.len() < 2 {
            continue;
        }
        let Some(ts_idx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let Some((lhs, rhs)) = lines[ts_idx].split_once("-->") else {
            continue;
        };
        let (Some(start_ms), Some(end_ms)) = (parse_timestamp_ms(lhs), parse_timestamp_ms(rhs))
        else {
            continue;
        };
        if end_ms <= start_ms {
            continue;
        }
        let body: Vec<String> = lines[ts_idx + 1..]
            .iter()
            .map(|l| strip_html_tags(l))
            .filter(|l| !l.is_empty())
            .collect();
        if !body.is_empty() {
            cues.push(SubtitleCue {
                start_ms,
                end_ms,
                text: body.join("\n"),
            });
        }
    }

    cues.sort_by_key(|c| c.start_ms);
    Ok(cues)
}

pub fn find_companion_srt(video_path: &Path) -> Option<PathBuf> {
    let direct = video_path.with_extension("srt");
    if direct.is_file() {
        return Some(direct);
    }
    let dir = video_path.parent()?;
    let stem = video_path.file_stem()?.to_str()?;
    for suffix in ["he.srt", "heb.srt", "en.srt", "eng.srt"] {
        let cand = dir.join(format!("{stem}.{suffix}"));
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Fast O(log N) lookup for the active subtitle cue at `pos_ms`.
pub fn find_cue_at(cues: &[SubtitleCue], pos_ms: u64) -> Option<&str> {
    if cues.is_empty() {
        return None;
    }
    let idx = cues.partition_point(|c| c.start_ms <= pos_ms);
    if idx == 0 {
        return None;
    }
    // Check last few overlapping cues in case of simultaneous lines
    for i in (idx.saturating_sub(3)..idx).rev() {
        let cue = &cues[i];
        if pos_ms >= cue.start_ms && pos_ms <= cue.end_ms {
            return Some(cue.text.as_str());
        }
    }
    None
}
