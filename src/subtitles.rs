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

/// Decodes UTF-8 (stripping BOM), UTF-16 LE/BE (with BOM), or falls back cleanly
/// to complete Windows-1255 (Hebrew ANSI) so modern and classic `.srt` files render cleanly.
fn decode_srt_bytes(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units = rest
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
        return char::decode_utf16(units)
            .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units = rest
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]));
        return char::decode_utf16(units)
            .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
    }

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
            0xAA => '\u{00D7}', // ×
            0xBA => '\u{00F7}', // ÷
            0xA1..=0xBF => b as char,
            0xC0..=0xD3 => char::from_u32(0x05B0 + (b - 0xC0) as u32).unwrap_or(' '), // niqqud & Hebrew punctuation
            0xD4 => '\u{05F0}', // װ
            0xD5 => '\u{05F1}', // ױ
            0xD6 => '\u{05F2}', // ײ
            0xD7 => '\u{05F3}', // ׳ (geresh)
            0xD8 => '\u{05F4}', // ״ (gershayim)
            0xE0..=0xFA => char::from_u32(0x05D0 + (b - 0xE0) as u32).unwrap_or(' '), // א..ת
            0xFD => '\u{200E}', // LRM
            0xFE => '\u{200F}', // RLM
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

fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';').filter(|&i| i > 0 && i <= 10) {
            let ent = &after[..semi];
            let decoded: Option<char> = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{00A0}'),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if ch == '{' && input[idx + 1..].starts_with('\\') {
            if let Some(close_rel) = input[idx + 1..].find('}') {
                let target_end = idx + 1 + close_rel + 1;
                while let Some(&(ni, _)) = chars.peek() {
                    if ni < target_end {
                        chars.next();
                    } else {
                        break;
                    }
                }
                continue;
            }
        }
        if ch == '<' {
            let after = &input[idx + 1..];
            let looks_like_tag = {
                let mut ac = after.chars();
                match ac.next() {
                    Some('/') => ac.next().map(|c| c.is_ascii_alphabetic()).unwrap_or(false),
                    Some(c) => c.is_ascii_alphabetic(),
                    None => false,
                }
            };
            if looks_like_tag {
                if let Some(close_rel) = after.find('>') {
                    let target_end = idx + 1 + close_rel + 1;
                    // Verify tag name has only tag characters before whitespace or end
                    let tag_body = &after[..close_rel];
                    let tag_name = tag_body
                        .strip_prefix('/')
                        .unwrap_or(tag_body)
                        .split_whitespace()
                        .next()
                        .unwrap_or("");
                    if !tag_name.is_empty()
                        && tag_name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                    {
                        while let Some(&(ni, _)) = chars.peek() {
                            if ni < target_end {
                                chars.next();
                            } else {
                                break;
                            }
                        }
                        continue;
                    }
                }
            }
        }
        out.push(ch);
    }
    decode_html_entities(&out).trim().to_string()
}

fn push_srt_block(lines: &mut Vec<&str>, cues: &mut Vec<SubtitleCue>) {
    if lines.len() >= 2 {
        if let Some(ts_idx) = lines.iter().position(|l| l.contains("-->")) {
            if let Some((lhs, rhs)) = lines[ts_idx].split_once("-->") {
                if let (Some(start_ms), Some(end_ms)) =
                    (parse_timestamp_ms(lhs), parse_timestamp_ms(rhs))
                {
                    if end_ms > start_ms {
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
                }
            }
        }
    }
    lines.clear();
}

pub fn parse_srt_file(path: &Path) -> Result<Vec<SubtitleCue>, std::io::Error> {
    let bytes = fs::read(path)?;
    let text = decode_srt_bytes(&bytes)
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let mut cues = Vec::new();
    let mut block_lines: Vec<&str> = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            push_srt_block(&mut block_lines, &mut cues);
        } else {
            block_lines.push(line);
        }
    }
    push_srt_block(&mut block_lines, &mut cues);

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
    for suffix in ["he.srt", "heb.srt", "iw.srt", "en.srt", "eng.srt"] {
        let cand = dir.join(format!("{stem}.{suffix}"));
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Fast O(log N) lookup for active subtitle cues at `pos_ms`, combining simultaneous overlaps.
pub fn find_cue_at(cues: &[SubtitleCue], pos_ms: u64) -> Option<String> {
    if cues.is_empty() {
        return None;
    }
    let idx = cues.partition_point(|c| c.start_ms <= pos_ms);
    if idx == 0 {
        return None;
    }
    let mut active: Vec<&str> = Vec::new();
    for i in (idx.saturating_sub(8)..idx).rev() {
        let cue = &cues[i];
        if pos_ms >= cue.start_ms && pos_ms <= cue.end_ms && !active.contains(&cue.text.as_str()) {
            active.push(cue.text.as_str());
        }
    }
    if active.is_empty() {
        return None;
    }
    active.reverse();
    Some(active.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf16_le_and_be_hebrew() {
        let sample = "שלום עולם";
        let mut le = vec![0xFF, 0xFE];
        let mut be = vec![0xFE, 0xFF];
        for unit in sample.encode_utf16() {
            le.extend_from_slice(&unit.to_le_bytes());
            be.extend_from_slice(&unit.to_be_bytes());
        }
        assert_eq!(decode_srt_bytes(&le), sample);
        assert_eq!(decode_srt_bytes(&be), sample);
    }

    #[test]
    fn decodes_windows_1255_extended_chars() {
        // צה״ל × ÷ + RLM/LRM + geresh ג׳
        let bytes = [
            0xF6, 0xE4, 0xD8, 0xEC, b' ', 0xAA, b' ', 0xBA, b' ', 0xE2, 0xD7, 0xFD, 0xFE,
        ];
        assert_eq!(decode_srt_bytes(&bytes), "צה״ל × ÷ ג׳\u{200E}\u{200F}");
    }

    #[test]
    fn strips_tags_ass_and_decodes_entities_safely() {
        assert_eq!(
            strip_html_tags(r#"{\an8}<i>ציון &lt; 100 &amp; טוב</i> {הערה}"#),
            "ציון < 100 & טוב {הערה}"
        );
        assert_eq!(strip_html_tags("ציון < 100"), "ציון < 100");
        assert_eq!(
            strip_html_tags(r##"<font color="#fff">&quot;שלום&quot;</font>"##),
            "\"שלום\""
        );
    }

    #[test]
    fn handles_whitespace_block_separator_and_overlaps() {
        let tmp = std::env::temp_dir().join(format!(
            "svc_test_{}.srt",
            std::process::id()
        ));
        let content = "1\n00:00:01,000 --> 00:00:04,000\nראשון\n   \n2\n00:00:02,000 --> 00:00:05,000\nשני\n";
        fs::write(&tmp, content).unwrap();
        let cues = parse_srt_file(&tmp).unwrap();
        let _ = fs::remove_file(&tmp);
        assert_eq!(cues.len(), 2);
        assert_eq!(find_cue_at(&cues, 1500).as_deref(), Some("ראשון"));
        assert_eq!(find_cue_at(&cues, 2500).as_deref(), Some("ראשון\nשני"));
        assert_eq!(find_cue_at(&cues, 4500).as_deref(), Some("שני"));
        assert_eq!(find_cue_at(&cues, 6000), None);
    }
}
