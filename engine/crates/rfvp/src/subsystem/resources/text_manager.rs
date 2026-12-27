#[cfg(all(windows, not(feature = "no_std"), not(feature = "old_school")))]
#[path = "system_faces.rs"]
mod system_faces;
#[cfg(feature = "no_std")]
use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
#[cfg(not(feature = "no_std"))]
use std::{
    fs,
    path::{Path, PathBuf},
};
#[cfg(feature = "no_std")]
use crate::path::Path;

use super::gaiji_manager::GaijiManager;
#[cfg(not(feature = "no_std"))]
use crate::utils::file::app_base_path;
use crate::{font::Font, subsystem::resources::color_manager::ColorItem};
use anyhow::{anyhow, bail, Result};
#[cfg(feature = "no_std")]
use core_maths::CoreFloat;
use serde::{Deserialize, Serialize};

// Current font (reverse-engineered special id used by TextFont(..., -1, ...)).
pub const FONTFACE_CURRENT: i32 = -1;
// ＭＳ ゴシック
pub const FONTFACE_MS_GOTHIC: i32 = -2;
// ＭＳ 明朝
pub const FONTFACE_MS_MINCHO: i32 = -3;
// ＭＳ Ｐゴシック
pub const FONTFACE_MS_PGOTHIC: i32 = -4;
// ＭＳ Ｐ明朝
pub const FONTFACE_MS_PMINCHO: i32 = -5;

#[derive(Debug, Clone)]
enum FontItem {
    Font(char),
    RubyFont(Vec<char>, Vec<char>),
    SpecialUnit(String),
    Wait(i32),
}

fn push_literal(items: &mut Vec<FontItem>, chars: &[char]) {
    for &ch in chars {
        items.push(FontItem::Font(ch));
    }
}

fn tokenize_content_text(
    content_text: &str,
    special_unit_mode: u8,
    ruby_text_mode: u8,
    wait_control_mode: u8,
) -> Vec<FontItem> {
    let chrs = content_text.chars().collect::<Vec<_>>();
    let mut items: Vec<FontItem> = Vec::new();
    let mut i: usize = 0;

    while i < chrs.len() {
        let chr = chrs[i];

        if chr == '[' && ruby_text_mode != 0 {
            let mut bar_idx: Option<usize> = None;
            let mut end_idx: Option<usize> = None;
            let mut j = i + 1;
            while j < chrs.len() {
                if chrs[j] == '|' {
                    bar_idx = Some(j);
                    break;
                }
                if chrs[j] == ']' {
                    break;
                }
                j += 1;
            }
            if let Some(bar) = bar_idx {
                let mut k = bar + 1;
                while k < chrs.len() {
                    if chrs[k] == ']' {
                        end_idx = Some(k);
                        break;
                    }
                    k += 1;
                }
            }
            if let (Some(bar), Some(end)) = (bar_idx, end_idx) {
                let ruby = chrs[i + 1..bar].to_vec();
                let base = chrs[bar + 1..end].to_vec();
                if ruby_text_mode == 1 {
                    push_literal(&mut items, &base);
                } else {
                    items.push(FontItem::RubyFont(ruby, base));
                }
                i = end + 1;
                continue;
            }
        }

        if chr == '{' && wait_control_mode != 0 {
            let mut end_idx: Option<usize> = None;
            let mut j = i + 1;
            let mut digits = String::new();
            while j < chrs.len() {
                if chrs[j] == '}' {
                    end_idx = Some(j);
                    break;
                }
                if !chrs[j].is_ascii_digit() {
                    end_idx = None;
                    break;
                }
                digits.push(chrs[j]);
                j += 1;
            }
            if let Some(end) = end_idx {
                if wait_control_mode == 2 {
                    let n = digits.parse::<i32>().unwrap_or(0);
                    let wait = if n == 0 { -1 } else { n.saturating_mul(100) };
                    items.push(FontItem::Wait(wait));
                }
                i = end + 1;
                continue;
            }
        }

        if chr == '<' && special_unit_mode != 0 {
            let mut end_idx: Option<usize> = None;
            let mut j = i + 1;
            let mut inner = String::new();
            while j < chrs.len() {
                if chrs[j] == '>' {
                    end_idx = Some(j);
                    break;
                }
                inner.push(chrs[j]);
                j += 1;
            }
            if let Some(end) = end_idx {
                items.push(FontItem::SpecialUnit(inner));
                i = end + 1;
                continue;
            }
        }

        items.push(FontItem::Font(chr));
        i += 1;
    }

    items
}

fn fontitem_char_count(it: &FontItem) -> usize {
    match it {
        FontItem::Font(_) => 1,
        FontItem::RubyFont(_ruby, base) => base.len(),
        FontItem::SpecialUnit(_) => 1,
        FontItem::Wait(_) => 0,
    }
}

fn is_builtin_line_start_prohibited(ch: char) -> bool {
    matches!(
        ch,
        ')' | ']'
            | '}'
            | '）'
            | '］'
            | '｝'
            | '〉'
            | '》'
            | '」'
            | '』'
            | '】'
            | '〕'
            | '〗'
            | '〙'
            | '〛'
            | '﹂'
            | '﹄'
            | '｠'
            | '»'
            | '、'
            | '。'
            | '，'
            | '．'
            | '・'
            | '：'
            | '；'
            | '！'
            | '？'
            | '!'
            | '?'
            | 'ヽ'
            | 'ヾ'
            | 'ゝ'
            | 'ゞ'
            | '々'
            | '〻'
            | 'ー'
            | '〜'
            | '゠'
            | 'ぁ'
            | 'ぃ'
            | 'ぅ'
            | 'ぇ'
            | 'ぉ'
            | 'っ'
            | 'ゃ'
            | 'ゅ'
            | 'ょ'
            | 'ゎ'
            | 'ァ'
            | 'ィ'
            | 'ゥ'
            | 'ェ'
            | 'ォ'
            | 'ッ'
            | 'ャ'
            | 'ュ'
            | 'ョ'
            | 'ヮ'
            | 'ヵ'
            | 'ヶ'
    )
}

fn fontitem_first_char(it: &FontItem) -> Option<char> {
    match it {
        FontItem::Font(ch) => Some(*ch),
        FontItem::RubyFont(_ruby, base) => base.first().copied(),
        FontItem::SpecialUnit(_) | FontItem::Wait(_) => None,
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct RectI32 {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl RectI32 {
    fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    fn right(&self) -> i32 {
        self.x + self.w
    }

    fn bottom(&self) -> i32 {
        self.y + self.h
    }

    fn union(self, other: RectI32) -> RectI32 {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = self.right().max(other.right());
        let y1 = self.bottom().max(other.bottom());
        RectI32 {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        }
    }

    fn clamp_to_buffer(self, bw: u32, bh: u32) -> RectI32 {
        if self.is_empty() {
            return self;
        }
        let bw = bw as i32;
        let bh = bh as i32;
        let x0 = self.x.clamp(0, bw);
        let y0 = self.y.clamp(0, bh);
        let x1 = self.right().clamp(0, bw);
        let y1 = self.bottom().clamp(0, bh);
        RectI32 {
            x: x0,
            y: y0,
            w: (x1 - x0).max(0),
            h: (y1 - y0).max(0),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct RevealQueueItem {
    rect: RectI32,
    logical_cols: i32,
}

#[cfg(not(feature = "no_std"))]
#[derive(Clone)]
struct LoadedFont {
    // Primary face name exposed to TextFontName/TextFontSet, matching how the original
    // engine enumerates installed/private fonts by face name rather than by file name.
    name: String,
    file_name: String,
    font: Font,
}

#[cfg(not(feature = "no_std"))]
impl LoadedFont {
    fn matches_name(&self, requested: &str) -> bool {
        self.name.eq_ignore_ascii_case(requested)
            || self.file_name.eq_ignore_ascii_case(requested)
            || PathBuf::from(self.file_name.as_str())
                .file_stem()
                .and_then(|x| x.to_str())
                .map(|stem| stem.eq_ignore_ascii_case(requested))
                .unwrap_or(false)
    }
}

#[derive(Clone)]
pub(crate) struct FontFallbackSet {
    primary: Font,
    preferred_cjk: Vec<Font>,
    fallbacks: Vec<Font>,
}

impl FontFallbackSet {
    fn new(primary: Font, preferred_cjk: Vec<Font>, fallbacks: Vec<Font>) -> Self {
        Self {
            primary,
            preferred_cjk,
            fallbacks,
        }
    }

    // Prefer one face for a whole annotation. In particular, a Japanese face
    // may cover only the second character of a simplified Chinese gloss.
    fn ruby_face(&self, chars: &[char], main: &Self) -> Option<Self> {
        let covers = |font: &Font| chars.iter().all(|&c| c.is_whitespace() || font.has_glyph(c));
        if covers(&self.primary) { return None; }
        std::iter::once(&main.primary)
            .chain(self.preferred_cjk.iter())
            .chain(self.fallbacks.iter())
            .find(|font| covers(font))
            .map(|font| Self::new(font.clone(),Vec::new(),Vec::new()))
    }

    pub(crate) fn primary(&self) -> &Font {
        &self.primary
    }

    // Menu captions can contain a mixture of Japanese and simplified Chinese
    // glyphs. Keep one weight across the caption if a single face covers it.
    #[cfg(windows)]
    pub(crate) fn caption_face(&self, text: &str) -> Option<&Font> {
        std::iter::once(&self.primary)
            .chain(&self.preferred_cjk)
            .chain(&self.fallbacks)
            .find(|font| text.chars().all(|ch| ch.is_whitespace() || font.has_glyph(ch)))
    }

    pub(crate) fn for_char(&self, ch: char) -> &Font {
        // The original engine selects one HFONT for the text style and asks GDI
        // to rasterize every glyph with that face. Therefore the selected primary
        // face must win whenever it actually contains the glyph. A packaged CJK
        // font is only a fallback for characters missing from the selected face.
        //
        // Checking preferred_cjk first made ordinary Japanese kanji use a different
        // face from the requested MS Gothic face, which also changed vertical
        // metrics and shifted option text inside its fixed GDI character cell.
        if self.primary.has_glyph(ch) {
            return &self.primary;
        }
        if is_cjk_text_char(ch) {
            if let Some(font) = self.preferred_cjk.iter().find(|font| font.has_glyph(ch)) {
                return font;
            }
        }
        self.fallbacks
            .iter()
            .find(|font| font.has_glyph(ch))
            .unwrap_or(&self.primary)
    }
}

fn is_cjk_text_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x2E80..=0x2EFF
            | 0x3000..=0x303F
            // Keep Japanese kana on the same preferred CJK face as kanji.
            // Without these ranges, a Japanese sentence can mix the primary
            // MS Gothic face for kana with a packaged CJK face for kanji.
            | 0x3040..=0x309F
            | 0x30A0..=0x30FF
            | 0x31C0..=0x31EF
            | 0x31F0..=0x31FF
            | 0x3200..=0x32FF
            | 0x3300..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE1F
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFFEF
            | 0x1B000..=0x1B16F
            | 0x20000..=0x2A6DF
            | 0x2A700..=0x2B73F
            | 0x2B740..=0x2B81F
            | 0x2B820..=0x2CEAF
            | 0x2CEB0..=0x2EBEF
            | 0x30000..=0x3134F
    )
}

#[cfg(not(feature = "no_std"))]
fn is_font_file(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    ext == "ttf" || ext == "otf" || ext == "ttc"
}

#[cfg(not(feature = "no_std"))]
fn load_font_file(path: &Path) -> Result<Option<LoadedFont>> {
    let md = match path.metadata() {
        Ok(md) => md,
        Err(e) => {
            log::warn!("Font metadata skipped for {}: {}", path.display(), e);
            return Ok(None);
        }
    };
    if !md.is_file() || md.len() == 0 || !is_font_file(path) {
        return Ok(None);
    }

    let buf = fs::read(path)?;
    let file_name = path
        .file_name()
        .and_then(|x| x.to_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());
    let name = extract_font_face_name(&buf)
        .or_else(|| {
            path.file_stem()
                .and_then(|x| x.to_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| file_name.clone());
    let font = match Font::from_vec(buf) {
        Ok(f) => f,
        Err(e) => {
            log::error!("Warning: failed to load font {:?}: {}", path, e);
            return Ok(None);
        }
    };

    Ok(Some(LoadedFont {
        name,
        file_name,
        font,
    }))
}

#[cfg(not(feature = "no_std"))]
fn normalized_font_file_name(path: &Path) -> String {
    path.file_name()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace() && *ch != '-' && *ch != '_')
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

#[cfg(not(feature = "no_std"))]
fn is_cjk_fallback_font_candidate(path: &Path) -> bool {
    if !is_font_file(path) {
        return false;
    }
    let name = normalized_font_file_name(path);
    [
        "simsun",
        "simhei",
        "msyh",
        "microsoftyahei",
        "deng",
        "mingliu",
        "msjh",
        "pingfang",
        "songti",
        "heiti",
        "hiraginosansgb",
        "notosanscjk",
        "notoserifcjk",
        "notosanssc",
        "notoserifsc",
        "sourcehansans",
        "sourcehanserif",
        "droidsansfallback",
    ]
    .iter()
    .any(|needle| name.contains(needle))
}

#[cfg(all(not(feature = "no_std"), not(target_arch = "wasm32")))]
fn system_font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "windows")]
    {
        if let Some(windir) = std::env::var_os("WINDIR") {
            dirs.push(PathBuf::from(windir).join("Fonts"));
        }
        dirs.push(PathBuf::from(r"C:\Windows\Fonts"));
    }
    #[cfg(target_os = "macos")]
    {
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/Library/Fonts"));
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join("Library/Fonts"));
        }
    }
    #[cfg(target_os = "linux")]
    {
        dirs.push(PathBuf::from("/usr/share/fonts"));
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(&home).join(".local/share/fonts"));
            dirs.push(PathBuf::from(home).join(".fonts"));
        }
    }
    #[cfg(target_os = "android")]
    {
        dirs.push(PathBuf::from("/system/fonts"));
    }
    dirs
}

#[cfg(all(not(feature = "no_std"), target_arch = "wasm32"))]
fn system_font_dirs() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(not(feature = "no_std"))]
fn read_be_u16(bytes: &[u8], off: usize) -> Option<u16> {
    let end = off.checked_add(2)?;
    let b = bytes.get(off..end)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

#[cfg(not(feature = "no_std"))]
fn read_be_u32(bytes: &[u8], off: usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    let b = bytes.get(off..end)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

#[cfg(not(feature = "no_std"))]
fn decode_utf16be(bytes: &[u8]) -> Option<String> {
    if bytes.len() % 2 != 0 {
        return None;
    }
    let mut units = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        units.push(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
        i += 2;
    }
    String::from_utf16(&units)
        .ok()
        .map(|s| s.trim_matches('\0').trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(not(feature = "no_std"))]
fn decode_mac_roman_ascii_subset(bytes: &[u8]) -> Option<String> {
    let s: String = bytes
        .iter()
        .map(|&b| if b < 0x80 { b as char } else { '?' })
        .collect();
    let s = s.trim_matches('\0').trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

#[cfg(not(feature = "no_std"))]
fn font_face_table_offset(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 12 {
        return None;
    }
    if bytes.get(0..4)? == b"ttcf".as_slice() {
        let num_faces = read_be_u32(bytes, 8)?;
        if num_faces == 0 {
            return None;
        }
        return usize::try_from(read_be_u32(bytes, 12)?).ok();
    }
    Some(0)
}

#[cfg(not(feature = "no_std"))]
fn find_sfnt_table(bytes: &[u8], face_off: usize, tag: &[u8; 4]) -> Option<(usize, usize)> {
    let num_tables = read_be_u16(bytes, face_off.checked_add(4)?)? as usize;
    let records_off = face_off.checked_add(12)?;
    for i in 0..num_tables {
        let rec = records_off.checked_add(i.checked_mul(16)?)?;
        if bytes.get(rec..rec.checked_add(4)?)? == &tag[..] {
            let off = usize::try_from(read_be_u32(bytes, rec.checked_add(8)?)?).ok()?;
            let len = usize::try_from(read_be_u32(bytes, rec.checked_add(12)?)?).ok()?;
            if off.checked_add(len)? <= bytes.len() {
                return Some((off, len));
            }
            return None;
        }
    }
    None
}

#[cfg(not(feature = "no_std"))]
fn font_name_record_score(
    name_id: u16,
    platform_id: u16,
    encoding_id: u16,
    language_id: u16,
) -> i32 {
    let mut score = match name_id {
        16 => 300, // typographic family
        1 => 200,  // family
        4 => 100,  // full name fallback
        _ => return -1,
    };
    match platform_id {
        3 => {
            score += 50;
            if encoding_id == 10 || encoding_id == 1 {
                score += 10;
            }
            if language_id == 0x0411 {
                score += 10;
            } else if language_id == 0x0409 {
                score += 9;
            }
        }
        0 => score += 40,
        1 => score += 10,
        _ => {}
    }
    score
}

#[cfg(not(feature = "no_std"))]
fn extract_font_face_name(bytes: &[u8]) -> Option<String> {
    extract_family(bytes, font_face_table_offset(bytes)?)
}

#[cfg(not(feature = "no_std"))]
fn extract_family(bytes: &[u8], face_off: usize) -> Option<String> {
    let (name_off, name_len) = find_sfnt_table(bytes, face_off, b"name")?;
    let name_end = name_off.checked_add(name_len)?;
    let count = read_be_u16(bytes, name_off.checked_add(2)?)? as usize;
    let string_base =
        name_off.checked_add(read_be_u16(bytes, name_off.checked_add(4)?)? as usize)?;

    let mut best_score = -1;
    let mut best_name: Option<String> = None;

    for i in 0..count {
        let rec = name_off.checked_add(6)?.checked_add(i.checked_mul(12)?)?;
        let platform_id = read_be_u16(bytes, rec)?;
        let encoding_id = read_be_u16(bytes, rec.checked_add(2)?)?;
        let language_id = read_be_u16(bytes, rec.checked_add(4)?)?;
        let name_id = read_be_u16(bytes, rec.checked_add(6)?)?;
        let len = read_be_u16(bytes, rec.checked_add(8)?)? as usize;
        let off = read_be_u16(bytes, rec.checked_add(10)?)? as usize;
        let score = font_name_record_score(name_id, platform_id, encoding_id, language_id);
        if score < 0 || score < best_score {
            continue;
        }
        let start = string_base.checked_add(off)?;
        let end = start.checked_add(len)?;
        if start < name_off || end > name_end || end > bytes.len() {
            continue;
        }
        let raw = &bytes[start..end];
        let decoded = match platform_id {
            0 | 3 => decode_utf16be(raw),
            1 => decode_mac_roman_ascii_subset(raw),
            _ => None,
        };
        if let Some(name) = decoded {
            best_score = score;
            best_name = Some(name);
        }
    }

    best_name
}

#[cfg(not(feature = "no_std"))]
pub(crate) static PMINCHO_BYTES: &[u8] = include_bytes!("./fonts/MS-PMincho-2.ttf");

#[cfg(not(feature = "no_std"))]
pub struct FontEnumerator {
    // Default fallback font used when a requested font is missing.
    default_font: Font,

    // Built-in/system fontfaces indexed by negative ids (-4..-1).
    sys_ms_gothic: Font,
    sys_ms_mincho: Font,
    sys_ms_pgothic: Font,
    sys_ms_pmincho: Font,

    // User-loaded fonts list, 0-based id: 0..fonts.len().
    fonts: Vec<LoadedFont>,
    #[cfg(all(windows, not(feature = "no_std"), not(feature = "old_school")))]
    menu_faces: Vec<system_faces::Face>,
    // Hidden OS CJK fallbacks used only when the requested/game font lacks a glyph.
    system_fallback_fonts: Vec<LoadedFont>,
    system_fallback_scan_done: bool,
    system_fallback_enabled: bool,

    system_fontface_id: i32,
    current_font_name: String,
    // Host-provided "force this font for all rendering" override (Android/iOS hosts).
    // Index into `fonts`; cleared on font re-scan to avoid dangling ids.
    forced_font_id: Option<i32>,
}

#[cfg(not(feature = "no_std"))]
impl Default for FontEnumerator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(not(feature = "no_std"))]
impl FontEnumerator {
    pub fn new() -> Self {
        // System fontfaces (special negative ids).
        // These font files are shipped with the project under ./fonts/.
        // ab_glyph parses the font header lazily and only outlines glyphs on
        // demand, so this is cheap (~MB of resident bytes vs ~80 MB of
        // pre-outlined geometry under fontdue).
        let msgothic_b = include_bytes!("./fonts/MSGOTHIC.TTF") as &[u8];
        let msmincho_b = include_bytes!("./fonts/MSMINCHO.TTF") as &[u8];
        let mspgothic_b = include_bytes!("./fonts/MS-PGothic.ttf") as &[u8];
        let mspmincho_b = PMINCHO_BYTES;

        let msgothic = Font::from_static(msgothic_b).expect("MSGOTHIC.TTF must be valid");
        // Cloning a `Font` is a refcount bump, not a deep copy.
        let msmincho = Font::from_static(msmincho_b).unwrap_or_else(|_| msgothic.clone());
        let mspgothic = Font::from_static(mspgothic_b).unwrap_or_else(|_| msgothic.clone());
        let mspmincho = Font::from_static(mspmincho_b).unwrap_or_else(|_| msgothic.clone());

        Self {
            default_font: msgothic.clone(),
            sys_ms_gothic: msgothic,
            sys_ms_mincho: msmincho,
            sys_ms_pgothic: mspgothic,
            sys_ms_pmincho: mspmincho,
            fonts: vec![],
            #[cfg(all(windows, not(feature = "no_std"), not(feature = "old_school")))]
            menu_faces: Vec::new(),
            system_fallback_fonts: vec![],
            system_fallback_scan_done: false,
            system_fallback_enabled: false,
            system_fontface_id: FONTFACE_MS_GOTHIC,
            current_font_name: "MS Gothic".to_string(),
            forced_font_id: None,
        }
    }

    pub fn set_system_font_fallback_enabled(&mut self, enabled: bool) {
        self.system_fallback_enabled = enabled;
    }

    /// Load system CJK fallback fonts on demand.
    ///
    /// Used by host-driven platforms that toggle the fallback after engine
    /// creation (e.g. the Android host calls this once from the host ABI).
    /// No-op when the fallback is disabled or the scan already ran.
    pub fn load_system_fallback_fonts(&mut self) {
        if !self.system_fallback_enabled {
            return;
        }
        self.init_system_fallback_fonts();
    }

    /// Append a font file at runtime (host-provided custom font).
    ///
    /// Returns the new font id (0-based index into the user font list), or
    /// `None` when the file is missing/invalid/unsupported.
    pub fn add_font_file(&mut self, path: &Path) -> Option<i32> {
        match load_font_file(path) {
            Ok(Some(loaded)) => {
                log::info!(
                    "Added custom font face '{}' from {} (id={})",
                    loaded.name,
                    path.display(),
                    self.fonts.len()
                );
                self.fonts.push(loaded);
                Some((self.fonts.len() - 1) as i32)
            }
            Ok(None) => None,
            Err(e) => {
                log::warn!("Failed to add font {}: {}", path.display(), e);
                None
            }
        }
    }

    #[cfg(all(windows, feature = "gpu-render", not(feature = "old_school")))]
    pub(crate) fn load_sakura_font_choices(&mut self, default_font: Option<&Path>) {
        // Keep existing private font IDs and CN legacy menu indices stable.
        let saved_name = self.current_font_name.clone();
        let saved_id = self.system_fontface_id;
        if let Some(path) = default_font { self.load_legacy_choices(path); }
        self.menu_faces = system_faces::scan(&self.fonts);
        if let Some(i) = self.menu_faces.iter().position(|f| f.name.eq_ignore_ascii_case(&saved_name)) {
            if saved_id >= 0 || !saved_name.eq_ignore_ascii_case("MS Gothic") {
                self.system_fontface_id = (self.fonts.len() + i) as i32;
                self.current_font_name = self.menu_faces[i].name.clone();
            }
        } else if default_font.is_none() && saved_id >= 0 {
            self.system_fontface_id = self.fonts.iter().position(|f| f.matches_name(&saved_name))
                .map(|i| i as i32).unwrap_or(FONTFACE_MS_GOTHIC);
            if self.system_fontface_id == FONTFACE_MS_GOTHIC { self.current_font_name = "MS Gothic".into(); }
        }
    }

    #[cfg(all(windows, not(feature = "old_school")))]
    fn load_legacy_choices(&mut self, default_font: &Path) {
        let default_id = self
            .fonts
            .iter()
            .position(|loaded| loaded.matches_name("HanaMinA.ttf"))
            .map(|index| index as i32)
            .or_else(|| {
                default_font.is_file().then_some(default_font).and_then(|path| self.add_font_file(path))
            });

        let dirs = system_font_dirs();
        // Stable order and one regular-weight face per family. A game's font/
        // entries and the existing HanaMinA id come before the Windows choices.
        for filename in ["msyh.ttc", "Deng.ttf", "simsun.ttc", "simhei.ttf", "simkai.ttf", "simfang.ttf"] {
            if self.fonts.iter().any(|loaded| loaded.matches_name(filename)) {
                continue;
            }
            if let Some(loaded) = self.system_fallback_fonts.iter().find(|f| f.matches_name(filename)) {
                self.fonts.push(loaded.clone());
            } else if let Some(path) = dirs.iter().map(|dir| dir.join(filename)).find(|p| p.is_file()) {
                self.add_font_file(&path);
            }
        }

        // The earlier launcher forced HanaMinA while saves often still named
        // MS Gothic. Treat that old value as the default and honor explicit
        // choices by name when restoring a newer save.
        let selected = self.fonts.iter()
            .position(|loaded| loaded.matches_name(&self.current_font_name))
            .map(|index| index as i32)
            .or(default_id)
            .or_else(|| (!self.fonts.is_empty()).then_some(0));
        if let Some(id) = selected {
            self.system_fontface_id = id;
            self.current_font_name = self.fonts[id as usize].name.clone();
        }
    }

    /// Force a user font (by id) as the primary font for all rendering.
    ///
    /// While forced, scripts' `TextFontSet` requests and the built-in MS
    /// faces are ignored in favor of this font; missing glyphs still fall
    /// back to the remaining loaded fonts, system fallbacks and built-ins.
    /// `None` (or an invalid id) restores the default behavior.
    pub fn set_forced_font(&mut self, id: Option<i32>) {
        self.forced_font_id = match id {
            Some(idx) if idx >= 0 && (idx as usize) < self.fonts.len() => Some(idx),
            _ => None,
        };
    }

    pub fn forced_font_id(&self) -> Option<i32> {
        self.forced_font_id
    }

    fn is_font_forced(&self) -> bool {
        self.forced_font_id
            .map(|idx| (idx as usize) < self.fonts.len())
            .unwrap_or(false)
    }

    fn forced_font(&self) -> Option<Font> {
        self.forced_font_id
            .and_then(|idx| self.fonts.get(idx as usize))
            .map(|loaded| loaded.font.clone())
    }

    pub fn init_fontface(&mut self) -> Result<()> {
        // Re-scanning rebuilds the user font list, so any previously forced id
        // would dangle; hosts re-apply the forced font after re-initialization.
        self.forced_font_id = None;

        let mut path = app_base_path().join("font");
        if !path.exists() {
            // Android/Linux file systems are case-sensitive; many games ship `FONT`/`Font`.
            let alt_font = app_base_path().join("Font");
            let alt_upper = app_base_path().join("FONT");
            if alt_font.exists() {
                path = alt_font;
            } else if alt_upper.exists() {
                path = alt_upper;
            }
        }
        if path.exists() {
            let mut loaded_count: usize = 0;
            for entry in fs::read_dir(path.get_path())? {
                let entry = entry?;
                let p = entry.path();
                if let Some(loaded) = load_font_file(&p)? {
                    log::info!(
                        "Loaded custom font face '{}' from {}",
                        loaded.name,
                        p.display()
                    );
                    self.fonts.push(loaded);
                    loaded_count += 1;
                }
            }

            log::info!(
                "Font scan done: loaded {} custom font(s) from {}",
                loaded_count,
                path.get_path().display()
            );
        } else {
            log::info!(
                "Font scan skipped: no font dir under {}",
                app_base_path().get_path().display()
            );
        }

        if self.system_fallback_enabled {
            self.init_system_fallback_fonts();
        }

        // default: MSGOTHIC
        self.system_fontface_id = FONTFACE_MS_GOTHIC;
        if self.current_font_name.is_empty() {
            self.current_font_name = "MS Gothic".to_string();
        }
        Ok(())
    }

    fn init_system_fallback_fonts(&mut self) {
        if self.system_fallback_scan_done {
            return;
        }
        self.system_fallback_scan_done = true;

        const MAX_SYSTEM_FALLBACK_FONTS: usize = 12;
        let mut stack = system_font_dirs();
        let mut loaded_count = 0usize;

        while let Some(dir) = stack.pop() {
            if loaded_count >= MAX_SYSTEM_FALLBACK_FONTS || !dir.exists() {
                continue;
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if loaded_count >= MAX_SYSTEM_FALLBACK_FONTS {
                    break;
                }
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if !is_cjk_fallback_font_candidate(&p) {
                    continue;
                }
                match load_font_file(&p) {
                    Ok(Some(loaded)) => {
                        log::info!(
                            "Loaded hidden system CJK fallback font '{}' from {}",
                            loaded.name,
                            p.display()
                        );
                        self.system_fallback_fonts.push(loaded);
                        loaded_count += 1;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        log::warn!("System font fallback skipped for {}: {}", p.display(), e);
                    }
                }
            }
        }

        log::info!(
            "System CJK fallback font scan done: loaded {} font(s)",
            loaded_count
        );
    }

    pub fn set_current_font_name(&mut self, name: &str) {
        self.current_font_name = name.into();
    }

    pub fn get_current_font_name(&self) -> &str {
        &self.current_font_name
    }

    #[cfg(all(windows, not(feature = "no_std"), not(feature = "old_school")))]
    fn menu_face(&self, id: i32) -> Option<&system_faces::Face> {
        self.menu_faces.get(usize::try_from(id).ok()?.checked_sub(self.fonts.len())?)
    }

    fn current_font_is_user_loaded(&self) -> bool {
        #[cfg(all(windows, not(feature = "no_std"), not(feature = "old_school")))]
        if self.menu_face(self.system_fontface_id).is_some() { return true; }
        let cur = self.current_font_name.as_str();
        self.fonts.iter().any(|loaded| {
            loaded.matches_name(cur)
                || std::path::PathBuf::from(cur)
                    .file_name()
                    .and_then(|x| x.to_str())
                    .map(|legacy_file_name| loaded.matches_name(legacy_file_name))
                    .unwrap_or(false)
        })
    }

    fn resolve_current_font(&self) -> Font {
        #[cfg(all(windows, not(feature = "no_std"), not(feature = "old_school")))]
        if let Some(face) = self.menu_face(self.system_fontface_id) {
            if let Some(font) = face.font() { return font; }
        }
        let cur = self.current_font_name.as_str();
        if cur.eq_ignore_ascii_case("MS Gothic") || cur.eq_ignore_ascii_case("ＭＳ ゴシック")
        {
            return self.sys_ms_gothic.clone();
        }
        if cur.eq_ignore_ascii_case("MS Mincho") || cur.eq_ignore_ascii_case("ＭＳ 明朝") {
            return self.sys_ms_mincho.clone();
        }
        if cur.eq_ignore_ascii_case("MS PGothic") || cur.eq_ignore_ascii_case("ＭＳ Ｐゴシック")
        {
            return self.sys_ms_pgothic.clone();
        }
        if cur.eq_ignore_ascii_case("MS PMincho") || cur.eq_ignore_ascii_case("ＭＳ Ｐ明朝") {
            return self.sys_ms_pmincho.clone();
        }
        for loaded in &self.fonts {
            if loaded.matches_name(cur) {
                return loaded.font.clone();
            }
            // Backward compatibility: old builds persisted absolute font paths.
            if let Some(legacy_file_name) = std::path::PathBuf::from(cur)
                .file_name()
                .and_then(|x| x.to_str())
            {
                if loaded.matches_name(legacy_file_name) {
                    return loaded.font.clone();
                }
            }
        }
        match self.system_fontface_id {
            FONTFACE_MS_GOTHIC => self.sys_ms_gothic.clone(),
            FONTFACE_MS_MINCHO => self.sys_ms_mincho.clone(),
            FONTFACE_MS_PGOTHIC => self.sys_ms_pgothic.clone(),
            FONTFACE_MS_PMINCHO => self.sys_ms_pmincho.clone(),
            _ => self.default_font.clone(),
        }
    }

    /// Font id semantics:
    /// - id < 0: original engine fixed fontface ids. These constants must not move.
    /// - id >= 0: enumerated user/private fonts, 0-based, matching TextFontCount/TextFontName loops.
    pub fn get_font(&self, id: i32) -> Font {
        // Host-forced font takes precedence over every script/face request.
        if let Some(forced) = self.forced_font() {
            return forced;
        }
        match id {
            FONTFACE_CURRENT => self.resolve_current_font(),
            FONTFACE_MS_GOTHIC => self.sys_ms_gothic.clone(),
            FONTFACE_MS_MINCHO => self.sys_ms_mincho.clone(),
            FONTFACE_MS_PGOTHIC => self.sys_ms_pgothic.clone(),
            FONTFACE_MS_PMINCHO => self.sys_ms_pmincho.clone(),
            _ if id >= 0 => {
                #[cfg(all(windows, not(feature = "no_std"), not(feature = "old_school")))]
                if let Some(font) = self.menu_face(id).and_then(|face| face.font()) { return font; }
                let idx = id as usize;
                if idx >= self.fonts.len() {
                    self.default_font.clone()
                } else {
                    self.fonts[idx].font.clone()
                }
            }
            _ => self.default_font.clone(),
        }
    }

    pub(crate) fn get_font_fallback_set(&self, id: i32) -> FontFallbackSet {
        let primary = self.get_font(id);
        let prefer_game_cjk = if self.is_font_forced() {
            // The forced font is already the primary; do not re-order CJK
            // fallbacks around it.
            false
        } else {
            match id {
                FONTFACE_MS_GOTHIC | FONTFACE_MS_MINCHO | FONTFACE_MS_PGOTHIC | FONTFACE_MS_PMINCHO => {
                    true
                }
                FONTFACE_CURRENT => !self.current_font_is_user_loaded(),
                _ => false,
            }
        };
        let mut preferred_cjk = if prefer_game_cjk {
            Vec::with_capacity(self.fonts.len() + self.system_fallback_fonts.len())
        } else {
            Vec::new()
        };
        let mut fallbacks =
            Vec::with_capacity(self.fonts.len() + self.system_fallback_fonts.len() + 4);

        // Chinese localizations often ship a CJK font but still request one of
        // the original MS Gothic faces in script. For built-in/default faces,
        // let those packaged fonts own CJK glyphs even when MS Gothic has a
        // Japanese glyph for the same codepoint.
        for loaded in &self.fonts {
            if prefer_game_cjk {
                preferred_cjk.push(loaded.font.clone());
            }
            fallbacks.push(loaded.font.clone());
        }
        for loaded in &self.system_fallback_fonts {
            if prefer_game_cjk {
                preferred_cjk.push(loaded.font.clone());
            }
            fallbacks.push(loaded.font.clone());
        }

        fallbacks.push(self.sys_ms_gothic.clone());
        fallbacks.push(self.sys_ms_mincho.clone());
        fallbacks.push(self.sys_ms_pgothic.clone());
        fallbacks.push(self.sys_ms_pmincho.clone());
        // Preserve the Japanese primary, but cover Chinese font names in its menu.
        #[cfg(all(windows, not(feature = "no_std"), not(feature = "old_school")))]
        if let Some(font) = self.menu_faces.iter()
            .find(|f| f.name.eq_ignore_ascii_case("Microsoft YaHei"))
            .and_then(|f| f.font()) {
            fallbacks.push(font);
        }
        FontFallbackSet::new(primary, preferred_cjk, fallbacks)
    }

    pub fn get_font_name(&self, id: i32) -> Option<String> {
        match id {
            FONTFACE_CURRENT => {
                if self.current_font_name.is_empty() {
                    None
                } else {
                    Some(self.current_font_name.clone())
                }
            }
            FONTFACE_MS_GOTHIC => Some("MS Gothic".to_string()),
            FONTFACE_MS_MINCHO => Some("MS Mincho".to_string()),
            FONTFACE_MS_PGOTHIC => Some("MS PGothic".to_string()),
            FONTFACE_MS_PMINCHO => Some("MS PMincho".to_string()),
            _ if id >= 0 => {
                #[cfg(all(windows, not(feature = "no_std"), not(feature = "old_school")))]
                if let Some(face) = self.menu_face(id) { return Some(face.name.clone()); }
                let idx = id as usize;
                if idx >= self.fonts.len() {
                    None
                } else {
                    Some(self.fonts[idx].name.clone())
                }
            }
            _ => None,
        }
    }

    pub fn get_font_count(&self) -> i32 {
        let count = self.fonts.len();
        #[cfg(all(windows, not(feature = "no_std"), not(feature = "old_school")))]
        let count = count + self.menu_faces.len();
        count as i32
    }

    pub fn is_valid_fontface_id(&self, id: i32) -> bool {
        match id {
            FONTFACE_CURRENT | FONTFACE_MS_GOTHIC | FONTFACE_MS_MINCHO | FONTFACE_MS_PGOTHIC
            | FONTFACE_MS_PMINCHO => true,
            _ if id >= 0 => id < self.get_font_count(),
            _ => false,
        }
    }

    pub fn get_system_fontface_id(&self) -> i32 {
        self.system_fontface_id
    }

    pub fn set_system_fontface_id(&mut self, id: i32) {
        self.system_fontface_id = id;
    }
}

#[cfg(feature = "no_std")]
pub struct FontEnumerator {
    default_font: Option<Font>,
    system_fontface_id: i32,
    current_font_name: String,
}

#[cfg(feature = "no_std")]
impl Default for FontEnumerator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "no_std")]
impl FontEnumerator {
    pub fn new() -> Self {
        Self {
            default_font: None,
            system_fontface_id: FONTFACE_MS_GOTHIC,
            current_font_name: "default font".to_string(),
        }
    }

    pub fn from_default_font(default_font: Font) -> Self {
        Self {
            default_font: Some(default_font),
            system_fontface_id: FONTFACE_MS_GOTHIC,
            current_font_name: "default font".to_string(),
        }
    }

    pub fn set_default_font(&mut self, default_font: Font) {
        self.default_font = Some(default_font);
        self.current_font_name = "default font".to_string();
        self.system_fontface_id = FONTFACE_MS_GOTHIC;
    }

    pub fn set_system_font_fallback_enabled(&mut self, _enabled: bool) {}

    pub fn load_system_fallback_fonts(&mut self) {}

    pub fn add_font_file(&mut self, _path: &Path) -> Option<i32> {
        None
    }

    pub fn set_forced_font(&mut self, _id: Option<i32>) {}

    pub fn forced_font_id(&self) -> Option<i32> {
        None
    }

    pub fn init_fontface(&mut self) -> Result<()> {
        if self.default_font.is_some() {
            Ok(())
        } else {
            bail!("Required font file default.ttf was not found in the game directory.")
        }
    }

    pub fn set_current_font_name(&mut self, _name: &str) {
        self.current_font_name = "default font".to_string();
    }

    pub fn get_current_font_name(&self) -> &str {
        "default font"
    }

    pub fn get_font(&self, id: i32) -> Font {
        if !self.is_valid_fontface_id(id) {
            return self
                .default_font
                .as_ref()
                .expect("no_std default.ttf must be initialized before text rendering")
                .clone();
        }
        self.default_font
            .as_ref()
            .expect("no_std default.ttf must be initialized before text rendering")
            .clone()
    }

    fn get_font_fallback_set(&self, id: i32) -> FontFallbackSet {
        FontFallbackSet::new(self.get_font(id), Vec::new(), Vec::new())
    }

    pub fn get_font_name(&self, id: i32) -> Option<String> {
        if self.is_valid_fontface_id(id) {
            Some("default font".to_string())
        } else {
            None
        }
    }

    pub fn get_font_count(&self) -> i32 {
        0
    }

    pub fn is_valid_fontface_id(&self, id: i32) -> bool {
        matches!(
            id,
            FONTFACE_CURRENT
                | FONTFACE_MS_GOTHIC
                | FONTFACE_MS_MINCHO
                | FONTFACE_MS_PGOTHIC
                | FONTFACE_MS_PMINCHO
        )
    }

    pub fn get_system_fontface_id(&self) -> i32 {
        self.system_fontface_id
    }

    pub fn set_system_fontface_id(&mut self, id: i32) {
        if self.is_valid_fontface_id(id) {
            self.system_fontface_id = id;
        }
    }
}

#[derive(Debug, Clone)]
// TextItem mirrors the reverse-engineered text object state.
// Names here are corrected to reflect confirmed parser / layout semantics rather than
// older guessed meanings.
pub struct TextItem {
    offset_x: u16,
    offset_y: u16,
    line_head_forbidden_chars: Vec<char>,

    text_content: String,
    content_text: String,
    content_items: Vec<FontItem>,

    // Keep the original idx1/idx2 naming here. These are the two text style slots copied
    // into the parser / reveal state before TextPrint runs.
    text_font_idx1: i32,
    text_font_idx2: i32,
    text_size1: u8,
    text_size2: u8,
    outline_size1: u8,
    outline_size2: u8,
    // Reverse-engineered TextShadowDist target. This participates in layout width, not only shading.
    shadow_distance: u8,
    color1: ColorItem,
    color2: ColorItem,
    color3: ColorItem,
    // Reverse-engineered TextFunction mapping:
    //   special_unit_mode -> <...>
    //   ruby_text_mode    -> [...]
    //   wait_control_mode -> {n}
    special_unit_mode: u8,
    ruby_text_mode: u8,
    wait_control_mode: u8,
    line_gap_y: i16,
    main_gap_x: i16,
    line_start_x: u16,
    wrap_reserve_right: u16,
    // IDA: ruby_gap_x (TextFormat arg5) and ruby_extra_y (arg6) are signed in [-16,16]
    ruby_extra_y: i16,
    ruby_gap_x: i16,

    skip_mode: u8,
    is_suspended: bool,
    x: u16,
    y: u16,
    w: u16,
    h: u16,
    render_scale: f32,
    // IDA: speed is signed and allows -1
    speed: i32,
    loaded: bool,
    pixel_buffer: Vec<u8>,
    surface_origin_x_px: u32,
    surface_origin_y_px: u32,
    surface_width_px: u32,
    surface_height_px: u32,
    dirty: bool,
    elapsed: u32,

    // reveal-by-time state (column sweep)
    // total_chars: total required reveal columns in pixels across all lines (computed during rasterization)
    // visible_chars: current reveal budget in pixels (0..=total_chars)
    total_chars: usize,
    visible_chars: usize,
    wait_points: Vec<(usize, i32)>,
    next_wait_index: usize,
    pending_wait_ms: u32,
    pending_special_wait: bool,
    reveal_carry: i64,

    // Runtime-only incremental text surface state.
    // Reverse-engineered draw_text_to_texture/copy_to_texture appends newly revealed columns
    // into an already submitted texture; it does not rebuild the visible surface from column 0
    // every tick. Keep the fully rasterized sentence and the reveal queue here so reveal ticks can
    // append only the delta.
    pub(crate) glyph_cells: Vec<[f32;6]>,
    full_buffer: Vec<u8>,
    reveal_queue: Vec<RevealQueueItem>,
    applied_visible_chars: usize,
    layout_dirty: bool,

    // Runtime-only sync-print wait state used by preview slots.
    sync_wait_thread: Option<u32>,
    sync_wait_active: bool,
}

// Process-local preferences are independent of script state and rewind snapshots.
static READING: std::sync::OnceLock<std::sync::atomic::AtomicU16> = std::sync::OnceLock::new();
pub(crate) static READING_FILE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
fn preference() -> &'static std::sync::atomic::AtomicU16 {
    READING.get_or_init(|| {
        let mut value = 612; // 100%, adaptive
        if let Some(data) = READING_FILE.get().and_then(|path|std::fs::read_to_string(path).ok()) {
            if let Some((a,b)) = data.trim().split_once(' ') {
                if let (Ok(p @ 60..=150),Ok(m @ 0..=2)) = (a.parse::<u16>(),b.parse::<u16>()) {
                    value = p | (m << 8);
                }
            }
        }
        std::sync::atomic::AtomicU16::new(value)
    })
}
pub fn reading() -> (u8,u8) {
    let v = preference().load(std::sync::atomic::Ordering::Relaxed);
    (v as u8,(v >> 8) as u8)
}
fn set_reading(p:u8,m:u8) {
    preference().store(p as u16 | ((m as u16)<<8),std::sync::atomic::Ordering::Relaxed);
}

impl TextItem {
    fn speaker(&self) -> bool {
        (self.w,self.h,self.text_size1)==(330,99,33)
    }
    fn dialogue(&self) -> bool {
        if self.speaker() { return true; }
        matches!((self.w,self.h,self.text_size1),(851,150,33)|(830,360,33)|(800,120,30))
    }
    fn option_preview(&self) -> bool {
        // Both OPTION pages bind this buffer to a 383x73 cutout. The
        // font name field and the list of available faces use other sizes.
        (self.w, self.h, self.main_gap_x) == (383, 100, -5)
    }
    pub(crate) fn adaptive_luma(&self) -> Option<f32> {
        if !self.dialogue() || reading().1 != 2 {return None;}
        let linear = |v:u8| ((v as f32 / 255.0 + 0.055)/1.055).powf(2.4);
        Some(0.2126*linear(self.color1.get_r())+0.7152*linear(self.color1.get_g())+0.0722*linear(self.color1.get_b()))
    }

    pub fn new() -> Self {
        Self {
            offset_x: 0,
            offset_y: 0,
            line_head_forbidden_chars: vec![],
            text_content: String::new(),
            content_text: String::new(),
            content_items: vec![],
            text_font_idx1: 0,
            text_font_idx2: 0,
            text_size1: 0,
            text_size2: 0,
            outline_size1: 0,
            outline_size2: 0,
            shadow_distance: 0,
            color1: ColorItem::new(),
            color2: ColorItem::new(),
            color3: ColorItem::new(),
            special_unit_mode: 0,
            ruby_text_mode: 0,
            wait_control_mode: 0,
            line_gap_y: 0,
            main_gap_x: 0,
            line_start_x: 0,
            wrap_reserve_right: 0,
            ruby_extra_y: 0,
            ruby_gap_x: 0,
            skip_mode: 0,
            is_suspended: false,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            render_scale: 1.0,
            speed: 0,
            loaded: false,
            pixel_buffer: vec![],
            surface_origin_x_px: 0,
            surface_origin_y_px: 0,
            surface_width_px: 0,
            surface_height_px: 0,
            dirty: false,
            elapsed: 0,
            total_chars: 0,
            visible_chars: 0,
            wait_points: vec![],
            next_wait_index: 0,
            pending_wait_ms: 0,
            pending_special_wait: false,
            reveal_carry: 0,
            glyph_cells: Vec::new(),
            full_buffer: vec![],
            reveal_queue: vec![],
            applied_visible_chars: 0,
            layout_dirty: false,
            sync_wait_thread: None,
            sync_wait_active: false,
        }
    }

    pub fn get_loaded(&self) -> bool {
        self.loaded
    }

    pub fn get_dirty(&self) -> bool {
        self.dirty
    }

    pub fn get_suspend(&self) -> bool {
        self.is_suspended
    }

    pub fn set_suspend(&mut self, suspend: bool) {
        self.is_suspended = suspend;
    }

    fn mark_layout_dirty(&mut self) {
        if !self.pixel_buffer.is_empty() || !self.full_buffer.is_empty() {
            self.release_surfaces();
        }
        self.layout_dirty = true;
        self.dirty = true;
    }

    pub fn set_w(&mut self, w: u16) {
        self.w = w;
    }

    pub fn set_h(&mut self, h: u16) {
        self.h = h;
    }

    fn effective_render_scale(&self) -> f32 {
        let scale = if self.render_scale.is_finite() && self.render_scale > 1.0 {
            self.render_scale
        } else {
            return 1.0;
        };
        // HiDPI must never push a text surface past MAX_HIDPI_TEXT_SURFACE_DIM on either axis.
        // Large script TextBuffs (scrolling logs, full-screen pages) would otherwise multiply into
        // hundreds of MB across the CPU raster, reveal cache, GraphBuff copy and GPU texture.
        let longest = self.w.max(self.h) as f32;
        if longest <= 0.0 || longest * scale <= MAX_HIDPI_TEXT_SURFACE_DIM {
            return scale;
        }
        (MAX_HIDPI_TEXT_SURFACE_DIM / longest).clamp(1.0, scale)
    }

    fn raster_dimensions(&self) -> (u32, u32) {
        let scale = self.effective_render_scale();
        let w = ((self.w as f32) * scale)
            .round()
            .max(self.w as f32)
            .max(0.0) as u32;
        let h = ((self.h as f32) * scale)
            .round()
            .max(self.h as f32)
            .max(0.0) as u32;
        (w, h)
    }

    fn scale_len_i32(value: i32, scale: f32) -> i32 {
        if value <= 0 {
            0
        } else {
            (((value as f32) * scale).round() as i32).max(1)
        }
    }

    fn scale_len_u8(value: u8, scale: f32) -> u8 {
        if value == 0 {
            0
        } else {
            Self::scale_len_i32(value as i32, scale).clamp(0, u8::MAX as i32) as u8
        }
    }

    fn scale_pos_i32(value: i32, scale: f32) -> i32 {
        ((value as f32) * scale).round() as i32
    }

    fn logical_cols_from_actual(actual_cols: i32, scale: f32) -> i32 {
        if actual_cols <= 0 {
            0
        } else {
            (((actual_cols as f32) / scale).ceil() as i32).max(1)
        }
    }

    pub fn set_render_scale(&mut self, render_scale: f32) {
        let normalized = if render_scale.is_finite() && render_scale > 1.0 {
            render_scale
        } else {
            1.0
        };
        if (self.render_scale - normalized).abs() > f32::EPSILON {
            self.render_scale = normalized;
            if self.loaded || self.w != 0 || self.h != 0 {
                self.mark_layout_dirty();
            }
        }
    }

    pub fn set_color1(&mut self, color: &ColorItem) {
        self.color1 = color.clone();
        self.mark_layout_dirty();
    }

    pub fn set_color2(&mut self, color: &ColorItem) {
        self.color2 = color.clone();
        self.mark_layout_dirty();
    }

    pub fn set_color3(&mut self, color: &ColorItem) {
        self.color3 = color.clone();
        self.mark_layout_dirty();
    }

    pub fn set_text_font_idx1(&mut self, id: i32) {
        self.text_font_idx1 = id;
        self.mark_layout_dirty();
    }

    pub fn set_text_font_idx2(&mut self, id: i32) {
        self.text_font_idx2 = id;
        self.mark_layout_dirty();
    }

    pub fn set_horizon_space(&mut self, space: i16) {
        self.main_gap_x = space;
        self.mark_layout_dirty();
    }

    pub fn set_vertical_space(&mut self, space: i16) {
        self.line_gap_y = space;
        self.mark_layout_dirty();
    }

    pub fn set_text_skip(&mut self, skip: u8) {
        self.skip_mode = skip;
    }

    pub fn set_text_size1(&mut self, size: u8) {
        // The PlayStation's font has one size (see font.rs).
        #[cfg(feature = "psx")]
        let size = crate::font::psx_cell() as u8;
        self.text_size1 = size;
        self.mark_layout_dirty();
    }

    pub fn set_text_size2(&mut self, size: u8) {
        // The PlayStation's font has one size (see font.rs).
        #[cfg(feature = "psx")]
        let size = crate::font::psx_cell() as u8;
        self.text_size2 = size;
        self.mark_layout_dirty();
    }

    pub fn set_outline_size1(&mut self, outline: u8) {
        // No outlines or shadows on the PlayStation: its text is plain bitmap glyphs.
        #[cfg(feature = "psx")]
        let outline = {
            let _ = outline;
            0
        };
        self.outline_size1 = outline;
        self.mark_layout_dirty();
    }

    pub fn set_outline_size2(&mut self, outline: u8) {
        // No outlines or shadows on the PlayStation: its text is plain bitmap glyphs.
        #[cfg(feature = "psx")]
        let outline = {
            let _ = outline;
            0
        };
        self.outline_size2 = outline;
        self.mark_layout_dirty();
    }

    pub fn set_shadow_dist(&mut self, dist: u8) {
        // No outlines or shadows on the PlayStation: its text is plain bitmap glyphs.
        #[cfg(feature = "psx")]
        let dist = {
            let _ = dist;
            0
        };
        self.shadow_distance = dist;
        self.mark_layout_dirty();
    }

    pub fn set_special_unit_mode(&mut self, func: u8) {
        self.special_unit_mode = func;
    }

    pub fn set_ruby_text_mode(&mut self, func: u8) {
        // On the small consoles (`old_school`) ruby would be a few pixels high: show only the
        // base text (mode 1), which also gives the line back the room the ruby took.
        #[cfg(feature = "old_school")]
        let func = if func == 2 { 1 } else { func };
        self.ruby_text_mode = func;
    }

    pub fn set_wait_control_mode(&mut self, func: u8) {
        self.wait_control_mode = func;
    }

    pub fn set_text_pos_x(&mut self, x: u16) {
        self.x = x;
        // TextPos affects layout immediately.
        self.mark_layout_dirty();
    }

    pub fn set_text_pos_y(&mut self, y: u16) {
        self.y = y;
        // TextPos affects layout immediately.
        self.mark_layout_dirty();
    }

    pub fn set_line_head_forbidden_chars(&mut self, chrs: &str) {
        self.line_head_forbidden_chars = chrs.chars().collect();
        self.mark_layout_dirty();
    }

    pub fn set_speed(&mut self, speed: i32) {
        self.speed = speed;
        self.elapsed = 0;
        // Reset reveal budget; immediate modes show all.
        self.next_wait_index = 0;
        self.pending_wait_ms = 0;
        self.pending_special_wait = false;
        self.reveal_carry = 0;
        self.applied_visible_chars = 0;
        if self.speed == 0 {
            self.visible_chars = self.total_chars;
        } else {
            self.visible_chars = 0;
        }
        self.mark_layout_dirty();
    }

    fn release_surfaces(&mut self) {
        self.glyph_cells.clear();
        self.pixel_buffer = Vec::new();
        self.full_buffer = Vec::new();
        self.surface_origin_x_px = 0;
        self.surface_origin_y_px = 0;
        self.surface_width_px = 0;
        self.surface_height_px = 0;
        self.reveal_queue.clear();
        self.applied_visible_chars = 0;
    }

    fn ensure_visible_buffer(&mut self, width: u32, height: u32) -> Result<()> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|v| v.checked_mul(4))
            .ok_or_else(|| anyhow!("text surface size overflow: {}x{}", width, height))?;
        if expected == 0 {
            self.pixel_buffer = Vec::new();
            return Ok(());
        }
        if self.pixel_buffer.len() != expected {
            self.pixel_buffer = vec![0; expected];
        } else {
            self.pixel_buffer.fill(0);
        }
        Ok(())
    }

    fn clear_buffer(&mut self) {
        self.release_surfaces();
        self.layout_dirty = false;
    }

    fn alpha_bounds(buf: &[u8], width: u32, height: u32) -> Option<RectI32> {
        if width == 0 || height == 0 {
            return None;
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|v| v.checked_mul(4))?;
        if buf.len() != expected {
            return None;
        }

        let mut min_x = width;
        let mut min_y = height;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut any = false;
        for y in 0..height {
            for x in 0..width {
                let alpha = buf[((y * width + x) * 4 + 3) as usize];
                if alpha == 0 {
                    continue;
                }
                any = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + 1);
                max_y = max_y.max(y + 1);
            }
        }
        if !any {
            return None;
        }
        // Keep one transparent physical pixel around the visible glyphs when available.
        // Graph textures use linear filtering with clamp to edge, so cropping directly to an
        // antialiased edge could smear that edge when the texture is transformed or resampled.
        let padded_min_x = min_x.saturating_sub(1);
        let padded_min_y = min_y.saturating_sub(1);
        let padded_max_x = max_x.saturating_add(1).min(width);
        let padded_max_y = max_y.saturating_add(1).min(height);
        Some(RectI32 {
            x: padded_min_x as i32,
            y: padded_min_y as i32,
            w: (padded_max_x - padded_min_x) as i32,
            h: (padded_max_y - padded_min_y) as i32,
        })
    }

    #[cfg_attr(not(feature = "psx"), allow(unused_mut))]
    fn crop_rgba(mut buf: Vec<u8>, width: u32, height: u32, rect: RectI32) -> Vec<u8> {
        if rect.x == 0 && rect.y == 0 && rect.w == width as i32 && rect.h == height as i32 {
            return buf;
        }
        let crop_w = rect.w.max(0) as u32;
        let crop_h = rect.h.max(0) as u32;
        #[cfg(feature = "psx")]
        {
            let src_stride = width as usize * 4;
            let dst_stride = crop_w as usize * 4;
            for row in 0..crop_h as usize {
                let start = (rect.y.max(0) as usize + row) * src_stride + rect.x.max(0) as usize * 4;
                buf.copy_within(start..start + dst_stride, row * dst_stride);
            }
            buf.truncate(dst_stride * crop_h as usize);
            buf.shrink_to_fit();
            return buf;
        }
        #[cfg(not(feature = "psx"))]
        {
            let mut out = vec![0; (crop_w as usize).saturating_mul(crop_h as usize).saturating_mul(4)];
            let src_stride = width as usize * 4;
            let dst_stride = crop_w as usize * 4;
            let x = rect.x.max(0) as usize;
            let y = rect.y.max(0) as usize;
            for row in 0..crop_h as usize {
                let src_start = (y + row) * src_stride + x * 4;
                let dst_start = row * dst_stride;
                out[dst_start..dst_start + dst_stride]
                    .copy_from_slice(&buf[src_start..src_start + dst_stride]);
            }
            out
        }
    }

    fn is_suspend_chr(&self, ch: char) -> bool {
        self.line_head_forbidden_chars.contains(&ch)
    }

    fn is_line_start_prohibited(&self, ch: char) -> bool {
        self.is_suspend_chr(ch) || is_builtin_line_start_prohibited(ch)
    }

    fn wrap_limit_px(&self, ch: char) -> i32 {
        let w = self.w as i32;
        if w <= 0 {
            return 0;
        }
        if self.is_line_start_prohibited(ch) {
            w
        } else {
            (w - self.wrap_reserve_right as i32).max(0)
        }
    }

    #[inline]
    fn layout_extra_advance_px(outline: u8, distance: u8) -> i32 {
        ((2 * outline as i32) + distance as i32 + 3) / 4
    }

    #[inline]
    fn effective_gdi_font_size(size: f32, outline: u8, distance: u8) -> f32 {
        let eff = 0.95f32 * (size - (outline as f32 * 0.5) - (distance as f32 * 0.25));
        eff.max(1.0)
    }

    #[inline]
    fn gdi_effect_units_to_pixels(value: u8) -> i32 {
        // The original engine builds outline/shadow on a 4x monochrome mask
        // and then downsamples 4x4 cells. TextOutline/TextShadowDist are thus
        // quarter-pixel mask units, not final framebuffer pixels.
        ((value as i32) + 3) / 4
    }

    #[inline]
    fn baseline_from_cell_top(
        fonts: &FontFallbackSet,
        size: f32,
        cell_top: i32,
        ch: char,
        outline: u8,
        shadow_dist: u8,
    ) -> i32 {
        // The original GDI path copies each glyph into a fixed-height character
        // cell whose top is TextObj::y (plus the ruby block for main text).
        // Our fallback renderer can select a different face per character, so the
        // baseline must come from the face that will actually rasterize this glyph.
        let eff_size = Self::effective_gdi_font_size(size, outline, shadow_dist);
        let font = fonts.for_char(ch);
        let ascent = font
            .horizontal_line_metrics(eff_size)
            .map(|m| m.ascent.ceil() as i32)
            .unwrap_or(eff_size.ceil() as i32);
        cell_top + ascent
    }

    fn measure_char_advance(
        &self,
        fonts: &FontFallbackSet,
        size: f32,
        _gaiji: &GaijiManager,
        _size_slot: u8,
        ch: char,
        outline: u8,
        distance: u8,
    ) -> i32 {
        let extra = Self::layout_extra_advance_px(outline, distance);
        let eff_size = Self::effective_gdi_font_size(size, outline, distance);
        let font = fonts.for_char(ch);
        // Metrics only: this path discards the bitmap. `rasterize` would run the
        // glyph coverage pass and allocate a Vec for every measurement.
        let metrics = font.metrics(ch, eff_size);
        metrics.advance_width.ceil() as i32 + extra
    }

    fn measure_string_unit_advance(
        &self,
        fonts: &FontFallbackSet,
        size: f32,
        gaiji: &GaijiManager,
        size_slot: u8,
        s: &str,
        outline: u8,
        distance: u8,
    ) -> i32 {
        let mut adv = 0i32;
        for ch in s.chars() {
            adv += self.measure_char_advance(fonts, size, gaiji, size_slot, ch, outline, distance);
        }
        adv
    }

    fn measure_special_unit_advance(
        &self,
        fonts: &FontFallbackSet,
        size: f32,
        gaiji: &GaijiManager,
        size_slot: u8,
        s: &str,
        outline: u8,
        distance: u8,
    ) -> i32 {
        if let Some(gb) = gaiji.get_texture(s, size_slot) {
            return gb.get_width() as i32;
        }
        self.measure_string_unit_advance(fonts, size, gaiji, size_slot, s, outline, distance)
    }

    fn measure_item_advance(
        &self,
        main_fonts: &FontFallbackSet,
        ruby_fonts: &FontFallbackSet,
        main_size: f32,
        ruby_size: f32,
        gaiji: &GaijiManager,
        main_slot: u8,
        ruby_slot: u8,
        item: &FontItem,
        gap: i32,
    ) -> i32 {
        match item {
            FontItem::Font(ch) => {
                self.measure_char_advance(
                    main_fonts,
                    main_size,
                    gaiji,
                    main_slot,
                    *ch,
                    self.outline_size1,
                    self.shadow_distance,
                ) + gap
            }
            FontItem::RubyFont(ruby, base) => {
                let mut base_adv = 0i32;
                for ch in base {
                    base_adv += self.measure_char_advance(
                        main_fonts,
                        main_size,
                        gaiji,
                        main_slot,
                        *ch,
                        self.outline_size1,
                        self.shadow_distance,
                    ) + gap;
                }
                if self.ruby_text_mode == 2 {
                    let mut ruby_adv = 0i32;
                    for ch in ruby {
                        ruby_adv += self.measure_char_advance(
                            ruby_fonts,
                            ruby_size,
                            gaiji,
                            ruby_slot,
                            *ch,
                            self.outline_size2,
                            self.shadow_distance,
                        ) + self.ruby_gap_x as i32;
                    }
                    base_adv.max(ruby_adv)
                } else {
                    base_adv
                }
            }
            FontItem::SpecialUnit(s) => {
                self.measure_special_unit_advance(
                    main_fonts,
                    main_size,
                    gaiji,
                    main_slot,
                    s,
                    self.outline_size1,
                    self.shadow_distance,
                ) + gap
            }
            FontItem::Wait(_) => 0,
        }
    }

    fn should_wrap_before_item(
        &self,
        pen_x: i32,
        line_has_any: bool,
        item_adv: i32,
        first_char: Option<char>,
    ) -> bool {
        if !line_has_any || item_adv <= 0 {
            return false;
        }
        let limit = first_char
            .map(|ch| self.wrap_limit_px(ch))
            .unwrap_or(self.w as i32);
        if limit <= 0 {
            return false;
        }
        pen_x + item_adv > limit
    }

    fn parse_content_text(&mut self, content_text: &str) {
        let items = tokenize_content_text(
            content_text,
            self.special_unit_mode,
            self.ruby_text_mode,
            self.wait_control_mode,
        );

        self.text_content = content_text.to_string();
        self.content_text = content_text.to_string();
        self.content_items = items;

        // Reverse-engineered reveal works on queued texture rectangles, not raw character counts.
        // We rebuild reveal budget and wait positions during rasterization using pixel reserves.
        self.total_chars = 0;
        self.wait_points.clear();
        self.next_wait_index = 0;
        self.pending_wait_ms = 0;
        self.pending_special_wait = false;
        self.reveal_carry = 0;
        self.release_surfaces();
        self.sync_wait_active = false;
        self.sync_wait_thread = None;

        if self.speed == 0 {
            self.visible_chars = self.total_chars;
        } else {
            self.visible_chars = 0;
        }
        self.elapsed = 0;
        self.mark_layout_dirty();
    }

    #[inline]
    fn normalize_reveal_speed_units(speed: i64) -> i64 {
        if (1..=10).contains(&speed) {
            return speed.saturating_mul(1000);
        }
        speed
    }

    fn effective_reveal_speed_units(&self, global_var0: i32) -> i64 {
        let mut eff_speed: i64 = self.speed as i64;
        if eff_speed < 0 {
            eff_speed = global_var0 as i64;
        }
        Self::normalize_reveal_speed_units(eff_speed)
    }

    fn reveal_is_complete(&self) -> bool {
        self.visible_chars >= self.total_chars
            && self.next_wait_index >= self.wait_points.len()
            && self.pending_wait_ms == 0
            && !self.pending_special_wait
    }

    fn should_use_sync_print_wait(&self, global_var0: i32, ctrl_down: bool, pulse: bool) -> bool {
        if self.skip_mode != 0 {
            return false;
        }
        if ctrl_down || pulse {
            return false;
        }
        self.effective_reveal_speed_units(global_var0) > 0
    }

    fn arm_sync_print_wait(&mut self, thread_id: u32) {
        self.sync_wait_thread = Some(thread_id);
        self.sync_wait_active = true;
    }

    fn clear_sync_print_wait(&mut self) {
        self.sync_wait_thread = None;
        self.sync_wait_active = false;
    }

    fn tick_reveal(&mut self, delta_ms: u32, global_var0: i32, release_special_wait: bool) {
        if !self.loaded || self.is_suspended {
            return;
        }
        if self.pending_special_wait {
            if release_special_wait {
                self.pending_special_wait = false;
                self.reveal_carry = 0;
                self.dirty = true;
            } else {
                return;
            }
        }
        if self.pending_wait_ms != 0 {
            if delta_ms >= self.pending_wait_ms {
                self.pending_wait_ms = 0;
                self.reveal_carry = 0;
            } else {
                self.pending_wait_ms -= delta_ms;
                return;
            }
        }

        let mut eff_speed: i64 = self.speed as i64;
        if eff_speed < 0 {
            eff_speed = global_var0 as i64;
        }
        eff_speed = Self::normalize_reveal_speed_units(eff_speed);
        if eff_speed <= 0 {
            let target = self.total_chars;
            if self.visible_chars != target {
                self.visible_chars = target;
                if !self.layout_dirty {
                    self.apply_reveal_delta_to_current_target();
                }
                self.dirty = true;
            }
            return;
        }

        self.elapsed = self.elapsed.saturating_add(delta_ms);
        self.reveal_carry = self
            .reveal_carry
            .saturating_add(1000i64.saturating_mul(delta_ms as i64));
        let step: i64 = self.reveal_carry / eff_speed;
        self.reveal_carry %= eff_speed;
        if step <= 0 {
            return;
        }

        let mut new_units = self
            .visible_chars
            .saturating_add(step as usize)
            .min(self.total_chars);
        if self.next_wait_index < self.wait_points.len() {
            let (wait_pos, wait_ms) = self.wait_points[self.next_wait_index];
            if self.visible_chars < wait_pos && new_units >= wait_pos {
                new_units = wait_pos;
                self.reveal_carry = 0;
                if wait_ms < 0 {
                    self.pending_special_wait = true;
                } else if wait_ms > 0 {
                    self.pending_wait_ms = wait_ms as u32;
                }
                self.next_wait_index += 1;
            }
        }

        if new_units != self.visible_chars {
            self.visible_chars = new_units;
            if !self.layout_dirty {
                self.apply_reveal_delta_to_current_target();
            }
            self.dirty = true;
        }
    }

    fn put_pixel_blend(buf: &mut [u8], w: u32, h: u32, x: i32, y: i32, rgba: (u8, u8, u8, u8)) {
        if x < 0 || y < 0 {
            return;
        }
        let x = x as u32;
        let y = y as u32;
        if x >= w || y >= h {
            return;
        }

        let idx = ((y * w + x) * 4) as usize;
        let (sr, sg, sb, sa) = rgba;
        if sa == 0 {
            return;
        }

        let dr = buf[idx] as u32;
        let dg = buf[idx + 1] as u32;
        let db = buf[idx + 2] as u32;
        let da = buf[idx + 3] as u32;

        let sa_u = sa as u32;
        let inv = 255u32 - sa_u;

        let out_a = sa_u + (da * inv + 127) / 255;
        if out_a == 0 {
            buf[idx] = 0;
            buf[idx + 1] = 0;
            buf[idx + 2] = 0;
            buf[idx + 3] = 0;
            return;
        }

        let tmp_r = (dr * da * inv + 127) / 255;
        let tmp_g = (dg * da * inv + 127) / 255;
        let tmp_b = (db * da * inv + 127) / 255;

        let num_r = (sr as u32) * sa_u + tmp_r;
        let num_g = (sg as u32) * sa_u + tmp_g;
        let num_b = (sb as u32) * sa_u + tmp_b;

        buf[idx] = ((num_r + out_a / 2) / out_a).min(255) as u8;
        buf[idx + 1] = ((num_g + out_a / 2) / out_a).min(255) as u8;
        buf[idx + 2] = ((num_b + out_a / 2) / out_a).min(255) as u8;
        buf[idx + 3] = out_a.min(255) as u8;
    }

    fn draw_glyph_mask(
        buf: &mut [u8],
        bw: u32,
        bh: u32,
        x0: i32,
        y0: i32,
        mask: &[u8],
        mw: usize,
        mh: usize,
        color: &ColorItem,
        clip_max_x: i32,
    ) {
        let cr = color.get_r();
        let cg = color.get_g();
        let cb = color.get_b();
        let ca = color.get_a();

        for my in 0..mh {
            for mx in 0..mw {
                let cov = mask[my * mw + mx];
                if cov == 0 {
                    continue;
                }
                let a = ((ca as u16 * cov as u16) / 255) as u8;
                let dx = x0 + mx as i32;
                if dx >= clip_max_x {
                    continue;
                }
                Self::put_pixel_blend(buf, bw, bh, dx, y0 + my as i32, (cr, cg, cb, a));
            }
        }
    }

    fn draw_char_advance_px(&self, raw_advance: i32, outline: u8, shadow_dist: u8) -> i32 {
        raw_advance + Self::layout_extra_advance_px(outline, shadow_dist)
    }

    fn glyph_bounds(x: i32, y: i32, w: i32, h: i32, outline: u8, shadow_dist: u8) -> RectI32 {
        if w <= 0 || h <= 0 {
            return RectI32::default();
        }
        let mut rect = RectI32 { x, y, w, h };
        let r = Self::gdi_effect_units_to_pixels(outline);
        if r > 0 {
            let r = r + 1;
            rect = RectI32 {
                x: rect.x - r,
                y: rect.y - r,
                w: rect.w + r * 2,
                h: rect.h + r * 2,
            };
        }
        // Include the two extra backing pixels of contrast rim in reveal bounds.
        let d = Self::gdi_effect_units_to_pixels(shadow_dist).max(if r > 0 { r + 2 } else { 0 });
        if d > 0 {
            rect = rect.union(RectI32 {
                x: x + d,
                y: y + d,
                w,
                h,
            });
        }
        rect
    }

    fn char_draw_bounds(
        &self,
        fonts: &FontFallbackSet,
        size: f32,
        x: i32,
        y: i32,
        ch: char,
        outline: u8,
        shadow_dist: u8,
    ) -> RectI32 {
        let eff_size = Self::effective_gdi_font_size(size, outline, shadow_dist);
        let font = fonts.for_char(ch);
        // Bounds only: no coverage bitmap is used here.
        let metrics = font.metrics(ch, eff_size);
        let gx = x + metrics.xmin;
        let gy = y - (metrics.ymin + metrics.height as i32);
        Self::glyph_bounds(
            gx,
            gy,
            metrics.width as i32,
            metrics.height as i32,
            outline,
            shadow_dist,
        )
    }

    fn gaiji_draw_bounds(
        &self,
        gb: &crate::subsystem::resources::graph_buff::GraphBuff,
        x: i32,
        y: i32,
        _outline: u8,
        _shadow_dist: u8,
    ) -> RectI32 {
        let Some((mw, mh, ox, oy, _mask)) = gb.export_alpha_mask() else {
            return RectI32::default();
        };
        let gx = x + ox as i32;
        let gy = y + oy as i32;
        RectI32 {
            x: gx,
            y: gy,
            w: mw as i32,
            h: mh as i32,
        }
    }

    fn gaiji_draw_bounds_scaled(
        &self,
        gb: &crate::subsystem::resources::graph_buff::GraphBuff,
        x: i32,
        y: i32,
        scale: f32,
    ) -> RectI32 {
        let Some((mw, mh, ox, oy, _mask)) = gb.export_alpha_mask() else {
            return RectI32::default();
        };
        let gx = x + Self::scale_pos_i32(ox as i32, scale);
        let gy = y + Self::scale_pos_i32(oy as i32, scale);
        RectI32 {
            x: gx,
            y: gy,
            w: Self::scale_len_i32(mw as i32, scale),
            h: Self::scale_len_i32(mh as i32, scale),
        }
    }

    fn draw_gaiji_unit_scaled(
        &self,
        buf: &mut [u8],
        bw: u32,
        bh: u32,
        gb: &crate::subsystem::resources::graph_buff::GraphBuff,
        x: i32,
        y: i32,
        color: &ColorItem,
        clip_max_x: i32,
        do_draw: bool,
        scale: f32,
    ) -> i32 {
        let Some((mw, mh, ox, oy, mask)) = gb.export_alpha_mask() else {
            return Self::scale_len_i32(gb.get_width() as i32, scale);
        };
        let gx = x + Self::scale_pos_i32(ox as i32, scale);
        let gy = y + Self::scale_pos_i32(oy as i32, scale);
        let adv = Self::scale_len_i32(gb.get_width() as i32, scale);
        if !do_draw {
            return adv;
        }
        for sy in 0..(mh as i32) {
            for sx in 0..(mw as i32) {
                let cov = mask[(sy as usize) * (mw as usize) + (sx as usize)];
                if cov == 0 {
                    continue;
                }
                let x0 = gx + ((sx as f32) * scale).floor() as i32;
                let x1 = gx + (((sx + 1) as f32) * scale).ceil() as i32;
                let y0 = gy + ((sy as f32) * scale).floor() as i32;
                let y1 = gy + (((sy + 1) as f32) * scale).ceil() as i32;
                let x1 = x1.max(x0 + 1);
                let y1 = y1.max(y0 + 1);
                for py in y0..y1 {
                    for px in x0..x1 {
                        if px >= clip_max_x {
                            continue;
                        }
                        let a = ((color.get_a() as u16 * cov as u16) / 255) as u8;
                        Self::put_pixel_blend(
                            buf,
                            bw,
                            bh,
                            px,
                            py,
                            (color.get_r(), color.get_g(), color.get_b(), a),
                        );
                    }
                }
            }
        }
        adv
    }

    fn draw_char(
        &self,
        buf: &mut [u8],
        bw: u32,
        bh: u32,
        fonts: &FontFallbackSet,
        size: f32,
        _gaiji: &GaijiManager,
        _size_slot: u8,
        x: i32,
        y: i32,
        ch: char,
        color: &ColorItem,
        outline: u8,
        outline_color: &ColorItem,
        shadow_dist: u8,
        shadow_color: &ColorItem,
        clip_max_x: i32,
        do_draw: bool,
    ) -> i32 {
        let eff_size = Self::effective_gdi_font_size(size, outline, shadow_dist);
        let font = fonts.for_char(ch);
        let (metrics, bitmap) = font.rasterize(ch, eff_size);
        let gx = x + metrics.xmin;
        let gy = y - (metrics.ymin + metrics.height as i32);

        let adv =
            self.draw_char_advance_px(metrics.advance_width.ceil() as i32, outline, shadow_dist);

        if !do_draw {
            return adv;
        }

        if clip_max_x <= gx {
            return adv;
        }

        // Place the dark rim behind the script's colored outline. A shadow
        // smaller than that outline would be completely hidden by it.
        let rim = Self::gdi_effect_units_to_pixels(outline);
        if (!self.dialogue() || reading().1 == 1) && rim > 0 && size >= 50.0 && color.get_r().min(color.get_g()).min(color.get_b()) >= 200 {
            let mut ink = ColorItem::black();
            let edge = rim + 1;
            let diag = (edge * 7 + 5) / 10;
            let d = rim + 2;
            // Half a logical pixel around light strokes, a full pixel on the
            // shadow side. Keep the script's original border on top.
            ink.set_a((color.get_a() as u16 * 7 / 10) as u8);
            for (dx, dy) in [(-edge, 0), (0, -edge), (-diag, -diag), (diag, -diag),
                             (-diag, diag), (d, 1), (1, d), (edge, edge)] {
                Self::draw_glyph_mask(buf, bw, bh, gx + dx, gy + dy,
                    &bitmap, metrics.width, metrics.height, &ink, clip_max_x);
            }
        }
        let shadow_px = Self::gdi_effect_units_to_pixels(shadow_dist);
        if shadow_px > 0 {
            Self::draw_glyph_mask(
                buf,
                bw,
                bh,
                gx + shadow_px,
                gy + shadow_px,
                &bitmap,
                metrics.width,
                metrics.height,
                shadow_color,
                clip_max_x,
            );
        }

        let outline_px = Self::gdi_effect_units_to_pixels(outline);
        if outline_px > 0 {
            for oy in -outline_px..=outline_px {
                for ox in -outline_px..=outline_px {
                    if ox == 0 && oy == 0 {
                        continue;
                    }
                    if (ox * ox + oy * oy) > (outline_px * outline_px) {
                        continue;
                    }
                    Self::draw_glyph_mask(
                        buf,
                        bw,
                        bh,
                        gx + ox,
                        gy + oy,
                        &bitmap,
                        metrics.width,
                        metrics.height,
                        outline_color,
                        clip_max_x,
                    );
                }
            }
        }

        Self::draw_glyph_mask(
            buf,
            bw,
            bh,
            gx,
            gy,
            &bitmap,
            metrics.width,
            metrics.height,
            color,
            clip_max_x,
        );

        adv
    }

    fn draw_gaiji_unit(
        &self,
        buf: &mut [u8],
        bw: u32,
        bh: u32,
        gb: &crate::subsystem::resources::graph_buff::GraphBuff,
        x: i32,
        y: i32,
        color: &ColorItem,
        _outline: u8,
        _outline_color: &ColorItem,
        _shadow_dist: u8,
        _shadow_color: &ColorItem,
        clip_max_x: i32,
        do_draw: bool,
    ) -> i32 {
        let Some((mw, mh, ox, oy, mask)) = gb.export_alpha_mask() else {
            return gb.get_width() as i32;
        };

        let gx = x + ox as i32;
        let gy = y + oy as i32;
        let mw_usize = mw as usize;
        let mh_usize = mh as usize;
        let adv = gb.get_width() as i32;

        if !do_draw {
            return adv;
        }

        Self::draw_glyph_mask(
            buf, bw, bh, gx, gy, &mask, mw_usize, mh_usize, color, clip_max_x,
        );
        adv
    }

    fn draw_string_unit(
        &self,
        buf: &mut [u8],
        bw: u32,
        bh: u32,
        fonts: &FontFallbackSet,
        size: f32,
        gaiji: &GaijiManager,
        size_slot: u8,
        x: i32,
        y: i32,
        s: &str,
        color: &ColorItem,
        outline: u8,
        outline_color: &ColorItem,
        shadow_dist: u8,
        shadow_color: &ColorItem,
        clip_max_x: i32,
        do_draw: bool,
    ) -> i32 {
        let mut pen_x = x;
        for ch in s.chars() {
            let adv = self.draw_char(
                buf,
                bw,
                bh,
                fonts,
                size,
                gaiji,
                size_slot,
                pen_x,
                y,
                ch,
                color,
                outline,
                outline_color,
                shadow_dist,
                shadow_color,
                clip_max_x,
                do_draw,
            );
            pen_x += adv;
        }
        pen_x - x
    }

    fn trim_reveal_rect_to_alpha(src: &[u8], bw: u32, bh: u32, rect: RectI32) -> RectI32 {
        let rect = rect.clamp_to_buffer(bw, bh);
        if rect.is_empty() {
            return rect;
        }

        let bw_usize = bw as usize;
        let x0 = rect.x as usize;
        let y0 = rect.y as usize;
        let w = rect.w as usize;
        let h = rect.h as usize;

        let mut left = None;
        let mut right = None;

        for col in 0..w {
            let mut any = false;
            for row in 0..h {
                let idx = (((y0 + row) * bw_usize + (x0 + col)) * 4 + 3) as usize;
                if src[idx] != 0 {
                    any = true;
                    break;
                }
            }
            if any {
                left = Some(col as i32);
                break;
            }
        }

        for col in (0..w).rev() {
            let mut any = false;
            for row in 0..h {
                let idx = (((y0 + row) * bw_usize + (x0 + col)) * 4 + 3) as usize;
                if src[idx] != 0 {
                    any = true;
                    break;
                }
            }
            if any {
                right = Some(col as i32);
                break;
            }
        }

        match (left, right) {
            (Some(l), Some(r)) if r >= l => RectI32 {
                x: rect.x + l,
                y: rect.y,
                w: r - l + 1,
                h: rect.h,
            },
            _ => RectI32::default(),
        }
    }

    fn copy_reveal_columns_range_scaled(
        dst: &mut [u8],
        src: &[u8],
        bw: u32,
        bh: u32,
        rect: RectI32,
        scale: f32,
        skip_logical_cols: i32,
        logical_cols: i32,
    ) {
        if rect.is_empty() || logical_cols <= 0 {
            return;
        }
        let rect = rect.clamp_to_buffer(bw, bh);
        if rect.is_empty() {
            return;
        }
        let logical_start = skip_logical_cols.max(0);
        let logical_end = logical_start.saturating_add(logical_cols.max(0));
        let actual_start = ((logical_start as f32) * scale).floor() as i32;
        let actual_end = ((logical_end as f32) * scale).ceil() as i32;
        let skip_cols = actual_start.max(0).min(rect.w);
        let copy_w = (actual_end - actual_start)
            .max(0)
            .min(rect.w - skip_cols)
            .max(0) as usize;
        if copy_w == 0 {
            return;
        }
        let bw_usize = bw as usize;
        let x = (rect.x + skip_cols) as usize;
        let y0 = rect.y as usize;
        let h = rect.h as usize;
        for row in 0..h {
            let yy = y0 + row;
            let start = ((yy * bw_usize + x) * 4) as usize;
            let len = copy_w * 4;
            let end = start + len;
            dst[start..end].copy_from_slice(&src[start..end]);
        }
    }

    fn clear_visible_surface(&mut self) {
        if !self.pixel_buffer.is_empty() {
            self.pixel_buffer.fill(0);
        }
        self.applied_visible_chars = 0;
    }

    fn apply_reveal_delta_to_current_target(&mut self) {
        if self.visible_chars <= self.applied_visible_chars {
            return;
        }
        if self.pixel_buffer.len() != self.full_buffer.len() {
            return;
        }
        #[cfg(not(feature = "psx"))]
        let (bw, bh) = self.raster_dimensions();
        #[cfg(feature = "psx")]
        let (bw, bh) = (self.surface_width_px, self.surface_height_px);
        let render_scale = self.effective_render_scale();
        let mut consumed_cols = 0usize;
        let old_visible = self.applied_visible_chars;
        let target_visible = self.visible_chars.min(self.total_chars);
        for item in &self.reveal_queue {
            let rect = item.rect;
            if rect.is_empty() {
                continue;
            }
            let item_cols = item.logical_cols.max(0) as usize;
            let item_start = consumed_cols;
            let item_end = consumed_cols.saturating_add(item_cols);
            if target_visible <= item_start {
                break;
            }
            if old_visible < item_end {
                let start_in_item = old_visible.saturating_sub(item_start).min(item_cols) as i32;
                let end_in_item = target_visible.saturating_sub(item_start).min(item_cols) as i32;
                if end_in_item > start_in_item {
                    Self::copy_reveal_columns_range_scaled(
                        &mut self.pixel_buffer,
                        &self.full_buffer,
                        bw,
                        bh,
                        rect,
                        render_scale,
                        start_in_item,
                        end_in_item - start_in_item,
                    );
                }
            }
            consumed_cols = item_end;
        }
        self.applied_visible_chars = target_visible;
    }

    fn rebuild_visible_surface_from_cache(&mut self) {
        self.clear_visible_surface();
        self.apply_reveal_delta_to_current_target();
    }

    // The sample is printed repeatedly. Measure advances before allocating
    // a surface so a wide face does not require several full raster passes.
    fn option_sample_size(&self, fonts: &FontEnumerator, gaiji: &GaijiManager) -> u8 {
        let faces = fonts.get_font_fallback_set(self.text_font_idx1);
        let ruby = fonts.get_font_fallback_set(self.text_font_idx2);
        let limit = self.text_size1.min(33);
        let mut fallback = limit.min(12);
        'sizes: for size in (fallback..=limit).rev() {
            let mut x = i32::from(self.x.max(self.line_start_x));
            let mut second = false;
            let mut has_text = false;
            let mut punctuation = false;
            for item in &self.content_items {
                let ch = match item {
                    FontItem::Font(ch) => Some(*ch),
                    FontItem::Wait(_) => continue,
                    _ => None,
                };
                let advance = self.measure_item_advance(
                    &faces, &ruby, f32::from(size), f32::from(self.text_size2),
                    gaiji, self.text_size1, self.text_size2, item, 0,
                );
                if ch == Some('\n') || self.should_wrap_before_item(x, has_text, advance, ch) {
                    if second { continue 'sizes; }
                    second = true;
                    x = i32::from(self.line_start_x);
                    if ch == Some('\n') {
                        has_text = false;
                        continue;
                    }
                    punctuation = ch.is_some_and(|c| self.is_line_start_prohibited(c));
                }
                x += advance;
                has_text = true;
            }
            if !punctuation { return size; }
            fallback = fallback.max(size);
        }
        fallback
    }

    fn rasterize_full(&mut self, fonts: &FontEnumerator, gaiji: &GaijiManager) -> Result<()> {
        // The font picker and name plates have separate spacing rules.
        let gap = match (self.w, self.h, self.text_size1, self.main_gap_x) {
            _ if self.option_preview() => 0,
            (851, 150, 33, -5) | (830, 360, 33, -5) | (800, 120, 30, -4) => 0,
            _ => i32::from(self.main_gap_x),
        };
        let size = if self.option_preview() {
            self.option_sample_size(fonts, gaiji)
        } else if self.dialogue() {
            ((self.text_size1 as u16 * reading().0 as u16 + 50)/100).min(255) as u8
        } else { self.text_size1 };
        let (old,seen,wait)=(self.total_chars,self.visible_chars,self.next_wait_index);
        let old_wait=self.wait_points.get(wait).map(|v|v.0);
        self.rasterize_page(fonts,gaiji,gap,size)?;
        if old>0 && self.speed!=0 {
            self.visible_chars = ((seen as u64*self.total_chars as u64)/old as u64) as usize;
            self.next_wait_index=wait.min(self.wait_points.len());
            if let Some(&(pos,_))=self.wait_points.get(wait) {
                if old_wait.is_some_and(|p| seen<=p) {self.visible_chars=self.visible_chars.min(pos);}
            }
            self.rebuild_visible_surface_from_cache();
        }
        Ok(())
    }

    fn rasterize_page(&mut self, fonts: &FontEnumerator, gaiji: &GaijiManager, gap: i32, size: u8) -> Result<()> {
        if !self.loaded {
            return Ok(());
        }

        let (bw, bh) = self.raster_dimensions();
        let expected = (bw as usize)
            .checked_mul(bh as usize)
            .and_then(|v| v.checked_mul(4))
            .ok_or_else(|| anyhow!("text raster size overflow: {}x{}", bw, bh))?;
        if expected == 0 {
            self.release_surfaces();
            self.layout_dirty = false;
            return Ok(());
        }

        let main_fonts = fonts.get_font_fallback_set(self.text_font_idx1);
        let ruby_fonts = fonts.get_font_fallback_set(self.text_font_idx2);

        let render_scale = self.effective_render_scale();

        let main_size = if size == 0 {
            16.0
        } else {
            size as f32
        };
        // Use the fitted size of this page, not the user's requested percentage.
        let ruby_size = if self.text_size2 == 0 {
            (main_size * 0.6).max(8.0)
        } else if self.dialogue() {
            (self.text_size2 as f32 * main_size / self.text_size1.max(1) as f32).round().max(8.0)
        } else {
            self.text_size2 as f32
        };
        // The PlayStation draws its font at the one size it has, without outline or shadow,
        // whatever the script asks for.
        #[cfg(feature = "psx")]
        let (main_size, ruby_size) = (crate::font::psx_cell() as f32, crate::font::psx_cell() as f32);
        // Only enlarge outlined dialogue at rasterization time. The logical
        // advances, wrap width, ruby, and small font-menu samples stay unchanged.
        let preview = self.option_preview();
        let boost = if !preview && (!self.dialogue() || reading().1 != 0) && render_scale >= 1.5 && main_size >= 26.0 && self.outline_size1 > 0 {
            (main_size * 0.09).min(3.0)
        } else {
            0.0
        };
        let main_draw_size = (main_size + boost) * render_scale;
        let inset = (boost * render_scale * 0.5).round() as i32;
        let ruby_draw_size = ruby_size * render_scale;
        let draw_outline1 = Self::scale_len_u8(self.outline_size1, render_scale);
        let draw_outline2 = Self::scale_len_u8(self.outline_size2, render_scale);
        let draw_shadow = Self::scale_len_u8(self.shadow_distance, render_scale);
        #[cfg(feature = "psx")]
        let (draw_outline1, draw_outline2, draw_shadow) = (0u8, 0u8, 0u8);
        let main_slot: u8 = if self.text_size1 == 0 {
            16
        } else {
            self.text_size1
        };
        let ruby_slot: u8 = if self.text_size2 == 0 {
            (main_slot as f32 * 0.6).round().clamp(8.0, 64.0) as u8
        } else {
            self.text_size2
        };

        // IDA sub_424550/sub_432AF0 use fixed character-cell coordinates:
        //   ruby cell top = TextObj::y
        //   main cell top = TextObj::y + ruby_size + ruby_extra_y (ruby mode 2)
        //   next line      = current y + ruby block + main_size + line_gap_y
        // Keep pen_y as the main cell top. The per-character baseline is derived
        // later from the actual fallback face used to rasterize that character.
        let ruby_block_h = if self.ruby_text_mode == 2 {
            ruby_size.round() as i32 + self.ruby_extra_y as i32
        } else {
            0
        };
        // The preview starts 13 pixels above the opening. Keep both rows
        // centered in it, even if the selected face needs a smaller size.
        let line_h = if preview { 37 } else {
            ruby_block_h + main_size.round() as i32 + self.line_gap_y as i32
        };

        let mut pen_x = (self.x as i32).max(self.line_start_x as i32);
        let mut pen_y = if preview { 14 + (35 - i32::from(size)) / 2 } else {
            self.y as i32 + ruby_block_h
        };

        let mut total_required_units: i64 = 0;
        let mut line_has_any = false;
        let mut full_buffer = vec![0u8; expected];
        let mut reveal_queue: Vec<RevealQueueItem> = Vec::new();

        self.wait_points.clear();
        self.next_wait_index = 0;

        let mut centers = Vec::new();
        let track = self.dialogue() && reading().1 == 2;
        let mut queue_reveal_rect = |baseline:i32, queue: &mut Vec<RevealQueueItem>,
                                 total_required_units: &mut i64,
                                 bounds: RectI32,
                                 src: &[u8]| {
            let rect = Self::trim_reveal_rect_to_alpha(src, bw, bh, bounds);
            if rect.is_empty() {
                return;
            }
            let logical_cols = Self::logical_cols_from_actual(rect.w, render_scale);
            *total_required_units += logical_cols as i64;
            if track {
                centers.push((baseline, rect.x as f32 + rect.w as f32*0.5, rect.y as f32 + rect.h as f32*0.5));
            }
            queue.push(RevealQueueItem { rect, logical_cols });
        };

        for item in self.content_items.clone() {
            match item {
                FontItem::Wait(ms) => {
                    self.wait_points
                        .push((total_required_units.max(0) as usize, ms));
                    continue;
                }
                FontItem::SpecialUnit(s) => {
                    let item_for_measure = FontItem::SpecialUnit(s.clone());
                    let item_adv = self.measure_item_advance(
                        &main_fonts,
                        &ruby_fonts,
                        main_size,
                        ruby_size,
                        gaiji,
                        main_slot,
                        ruby_slot,
                        &item_for_measure,
                        gap,
                    );
                    if self.should_wrap_before_item(pen_x, line_has_any, item_adv, None) {
                        pen_x = self.line_start_x as i32;
                        pen_y += line_h;
                    }

                    let mut item_bounds = RectI32::default();
                    if let Some(gb) = gaiji.get_texture(&s, main_slot) {
                        let draw_x = Self::scale_pos_i32(pen_x, render_scale);
                        let draw_y = Self::scale_pos_i32(pen_y, render_scale);
                        self.draw_gaiji_unit_scaled(
                            &mut full_buffer,
                            bw,
                            bh,
                            gb,
                            draw_x,
                            draw_y,
                            &self.color1,
                            i32::MAX,
                            true,
                            render_scale,
                        );
                        item_bounds =
                            self.gaiji_draw_bounds_scaled(gb, draw_x, draw_y, render_scale);
                        let adv = self.measure_special_unit_advance(
                            &main_fonts,
                            main_size,
                            gaiji,
                            main_slot,
                            &s,
                            self.outline_size1,
                            self.shadow_distance,
                        );
                        pen_x += adv + gap;
                    } else {
                        let mut unit_x = pen_x;
                        for ch in s.chars() {
                            let logical_adv = self.measure_char_advance(
                                &main_fonts,
                                main_size,
                                gaiji,
                                main_slot,
                                ch,
                                self.outline_size1,
                                self.shadow_distance,
                            );
                            let draw_x = Self::scale_pos_i32(unit_x, render_scale) - inset;
                            let draw_cell_top = Self::scale_pos_i32(pen_y, render_scale) - inset;
                            let draw_y = Self::baseline_from_cell_top(
                                &main_fonts,
                                main_draw_size,
                                draw_cell_top,
                                ch,
                                draw_outline1,
                                draw_shadow,
                            );
                            self.draw_char(
                                &mut full_buffer,
                                bw,
                                bh,
                                &main_fonts,
                                main_draw_size,
                                gaiji,
                                main_slot,
                                draw_x,
                                draw_y,
                                ch,
                                &self.color1,
                                draw_outline1,
                                &self.color2,
                                draw_shadow,
                                &self.color3,
                                i32::MAX,
                                true,
                            );
                            item_bounds = item_bounds.union(self.char_draw_bounds(
                                &main_fonts,
                                main_draw_size,
                                draw_x,
                                draw_y,
                                ch,
                                draw_outline1,
                                draw_shadow,
                            ));
                            unit_x += logical_adv;
                        }
                        pen_x = unit_x + gap;
                    }
                    queue_reveal_rect(pen_y,
                        &mut reveal_queue,
                        &mut total_required_units,
                        item_bounds,
                        &full_buffer,
                    );
                    line_has_any = true;
                }
                FontItem::Font(ch) => {
                    if ch == '\n' {
                        line_has_any = false;
                        pen_x = self.line_start_x as i32;
                        pen_y += line_h;
                        continue;
                    }

                    let item_for_measure = FontItem::Font(ch);
                    let item_adv = self.measure_item_advance(
                        &main_fonts,
                        &ruby_fonts,
                        main_size,
                        ruby_size,
                        gaiji,
                        main_slot,
                        ruby_slot,
                        &item_for_measure,
                        gap,
                    );
                    if self.should_wrap_before_item(pen_x, line_has_any, item_adv, Some(ch)) {
                        pen_x = self.line_start_x as i32;
                        pen_y += line_h;
                    }

                    // `item_adv` was computed above with the same font, size and
                    // effects and already includes `main_gap_x`; reuse it instead
                    // of measuring (and re-rasterizing) the glyph a second time.
                    let logical_adv = item_adv - gap;
                    let draw_x = Self::scale_pos_i32(pen_x, render_scale) - inset;
                    let draw_cell_top = Self::scale_pos_i32(pen_y, render_scale) - inset;
                    let draw_y = Self::baseline_from_cell_top(
                        &main_fonts,
                        main_draw_size,
                        draw_cell_top,
                        ch,
                        draw_outline1,
                        draw_shadow,
                    );
                    self.draw_char(
                        &mut full_buffer,
                        bw,
                        bh,
                        &main_fonts,
                        main_draw_size,
                        gaiji,
                        main_slot,
                        draw_x,
                        draw_y,
                        ch,
                        &self.color1,
                        draw_outline1,
                        &self.color2,
                        draw_shadow,
                        &self.color3,
                        i32::MAX,
                        true,
                    );
                    let bounds = self.char_draw_bounds(
                        &main_fonts,
                        main_draw_size,
                        draw_x,
                        draw_y,
                        ch,
                        draw_outline1,
                        draw_shadow,
                    );
                    pen_x += logical_adv + gap;
                    queue_reveal_rect(pen_y,
                        &mut reveal_queue,
                        &mut total_required_units,
                        bounds,
                        &full_buffer,
                    );
                    line_has_any = true;
                }
                FontItem::RubyFont(ruby, base) => {
                    let common = ruby_fonts.ruby_face(&ruby,&main_fonts);
                    let ruby_fonts = common.as_ref().unwrap_or(&ruby_fonts);
                    let item_for_measure = FontItem::RubyFont(ruby.clone(), base.clone());
                    let item_adv = self.measure_item_advance(
                        &main_fonts,
                        &ruby_fonts,
                        main_size,
                        ruby_size,
                        gaiji,
                        main_slot,
                        ruby_slot,
                        &item_for_measure,
                        gap,
                    );
                    if self.should_wrap_before_item(
                        pen_x,
                        line_has_any,
                        item_adv,
                        fontitem_first_char(&item_for_measure),
                    ) {
                        pen_x = self.line_start_x as i32;
                        pen_y += line_h;
                    }

                    let mut item_bounds = RectI32::default();
                    let base_start_x = pen_x;
                    let mut base_total_adv = 0i32;

                    for ch in base.iter() {
                        let logical_adv = self.measure_char_advance(
                            &main_fonts,
                            main_size,
                            gaiji,
                            main_slot,
                            *ch,
                            self.outline_size1,
                            self.shadow_distance,
                        );
                        let draw_x = Self::scale_pos_i32(pen_x, render_scale) - inset;
                        let draw_cell_top = Self::scale_pos_i32(pen_y, render_scale) - inset;
                        let draw_y = Self::baseline_from_cell_top(
                            &main_fonts,
                            main_draw_size,
                            draw_cell_top,
                            *ch,
                            draw_outline1,
                            draw_shadow,
                        );
                        self.draw_char(
                            &mut full_buffer,
                            bw,
                            bh,
                            &main_fonts,
                            main_draw_size,
                            gaiji,
                            main_slot,
                            draw_x,
                            draw_y,
                            *ch,
                            &self.color1,
                            draw_outline1,
                            &self.color2,
                            draw_shadow,
                            &self.color3,
                            i32::MAX,
                            true,
                        );
                        item_bounds = item_bounds.union(self.char_draw_bounds(
                            &main_fonts,
                            main_draw_size,
                            draw_x,
                            draw_y,
                            *ch,
                            draw_outline1,
                            draw_shadow,
                        ));
                        pen_x += logical_adv + gap;
                        base_total_adv += logical_adv + gap;
                    }

                    let ruby_cell_top = pen_y - ruby_block_h;
                    let mut ruby_width = 0i32;
                    for rch in ruby.iter() {
                        ruby_width += self.measure_char_advance(
                            &ruby_fonts,
                            ruby_size,
                            gaiji,
                            ruby_slot,
                            *rch,
                            self.outline_size2,
                            self.shadow_distance,
                        ) + self.ruby_gap_x as i32;
                    }
                    let mut ruby_x = (base_start_x + (base_total_adv - ruby_width) / 2)
                        .clamp(0, (self.w as i32 - ruby_width).max(0));
                    pen_x = pen_x.max(ruby_x + ruby_width);

                    for rch in ruby {
                        let logical_adv = self.measure_char_advance(
                            &ruby_fonts,
                            ruby_size,
                            gaiji,
                            ruby_slot,
                            rch,
                            self.outline_size2,
                            self.shadow_distance,
                        );
                        let draw_x = Self::scale_pos_i32(ruby_x, render_scale);
                        let draw_cell_top = Self::scale_pos_i32(ruby_cell_top, render_scale);
                        let draw_y = Self::baseline_from_cell_top(
                            &ruby_fonts,
                            ruby_draw_size,
                            draw_cell_top,
                            rch,
                            draw_outline2,
                            draw_shadow,
                        );
                        self.draw_char(
                            &mut full_buffer,
                            bw,
                            bh,
                            &ruby_fonts,
                            ruby_draw_size,
                            gaiji,
                            ruby_slot,
                            draw_x,
                            draw_y,
                            rch,
                            &self.color1,
                            draw_outline2,
                            &self.color2,
                            draw_shadow,
                            &self.color3,
                            i32::MAX,
                            true,
                        );
                        item_bounds = item_bounds.union(self.char_draw_bounds(
                            &ruby_fonts,
                            ruby_draw_size,
                            draw_x,
                            draw_y,
                            rch,
                            draw_outline2,
                            draw_shadow,
                        ));
                        ruby_x += logical_adv + self.ruby_gap_x as i32;
                    }

                    queue_reveal_rect(pen_y,
                        &mut reveal_queue,
                        &mut total_required_units,
                        item_bounds,
                        &full_buffer,
                    );
                    line_has_any = true;
                }
            }
        }

        // Retry locally before publishing the reveal queue. Preserve script
        // properties across pages, font changes and save/restore.
        let wrapped_name = self.speaker() && pen_y > self.y as i32 + ruby_block_h;
        let min_size = if self.w == 800 {22} else {21};
        if self.dialogue() && size > min_size && (wrapped_name || pen_y + i32::from(size) > i32::from(self.h)) {
            drop(full_buffer);
            return self.rasterize_page(fonts, gaiji, gap, (size - 2).max(min_size));
        }
        self.total_chars = total_required_units.max(0) as usize;
        if self.speed == 0 {
            self.visible_chars = self.total_chars;
        } else if self.visible_chars > self.total_chars {
            self.visible_chars = self.total_chars;
        }

        if self.speed == 0 {
            if let Some(mut bounds) = Self::alpha_bounds(&full_buffer, bw, bh) {
                if track {
                    // Static labels are tightly cropped. Leave transparent texels
                    // for the filter footprint instead of cutting off the halo.
                    let right=(bounds.x+bounds.w+3).min(bw as i32);
                    let bottom=(bounds.y+bounds.h+3).min(bh as i32);
                    bounds.x=(bounds.x-3).max(0);
                    bounds.y=(bounds.y-3).max(0);
                    bounds.w=right-bounds.x;
                    bounds.h=bottom-bounds.y;
                }
                self.surface_origin_x_px = bounds.x.max(0) as u32;
                self.surface_origin_y_px = bounds.y.max(0) as u32;
                self.surface_width_px = bounds.w.max(0) as u32;
                self.surface_height_px = bounds.h.max(0) as u32;
                self.pixel_buffer = Self::crop_rgba(full_buffer, bw, bh, bounds);
            } else {
                self.pixel_buffer = Vec::new();
                self.surface_origin_x_px = 0;
                self.surface_origin_y_px = 0;
                self.surface_width_px = 0;
                self.surface_height_px = 0;
            }
            self.full_buffer = Vec::new();
            self.reveal_queue.clear();
            self.applied_visible_chars = self.total_chars;
        } else {
            #[cfg(not(feature = "psx"))]
            {
                self.surface_origin_x_px = 0;
                self.surface_origin_y_px = 0;
                self.surface_width_px = bw;
                self.surface_height_px = bh;
                self.full_buffer = full_buffer;
                self.reveal_queue = reveal_queue;
                self.ensure_visible_buffer(bw, bh)?;
                self.apply_reveal_delta_to_current_target();
            }
            #[cfg(feature = "psx")]
            {
                // Retain the complete reveal, but omit transparent textbox margins.
                // Otherwise full/visible/GraphBuff copies of a 171x90 textbox
                // exhaust 2 MiB before its first line can be shown.
                if let Some(bounds) = Self::alpha_bounds(&full_buffer, bw, bh) {
                    self.surface_origin_x_px = bounds.x as u32;
                    self.surface_origin_y_px = bounds.y as u32;
                    self.surface_width_px = bounds.w as u32;
                    self.surface_height_px = bounds.h as u32;
                    for item in &mut reveal_queue {
                        item.rect.x -= bounds.x;
                        item.rect.y -= bounds.y;
                    }
                    self.full_buffer = Self::crop_rgba(full_buffer, bw, bh, bounds);
                    self.reveal_queue = reveal_queue;
                    self.ensure_visible_buffer(self.surface_width_px, self.surface_height_px)?;
                    self.apply_reveal_delta_to_current_target();
                } else {
                    self.release_surfaces();
                }
            }
        }
        self.glyph_cells.clear();
        // Partition each row at the midpoint of adjacent ink bounds. Shared edges
        // avoid overdraw, including when a dialogue texture is cropped.
        let (x0,y0)=(self.surface_origin_x_px as f32,self.surface_origin_y_px as f32);
        let (w,h)=(self.surface_width_px.max(1) as f32,self.surface_height_px.max(1) as f32);
        let mut top=0.0;
        let mut start=0;
        while start<centers.len() {
            let row=centers[start].0;
            let end=start+centers[start..].partition_point(|c| c.0==row);
            let bottom=if end==centers.len() {1.0} else {
                ((centers[end].0 as f32*render_scale-y0-0.5*(line_h-main_size as i32) as f32*render_scale)/h).clamp(top,1.0)
            };
            let mut left=0.0;
            for j in start..end {
                let (_,x,y)=centers[j];
                let right=if j+1==end {1.0} else {((0.5*(x+centers[j+1].1)-x0)/w).clamp(left,1.0)};
                self.glyph_cells.push([left,top,right,bottom,(x-x0)/w,(y-y0)/h]);
                left=right;
            }
            start=end;
            top=bottom;
        }
        self.layout_dirty = false;
        Ok(())
    }
}

impl Default for TextItem {
    fn default() -> Self {
        Self::new()
    }
}

/// Upper bound (in pixels, per axis) for HiDPI text backing surfaces.
const MAX_HIDPI_TEXT_SURFACE_DIM: f32 = 4096.0;

#[derive(Debug, Copy, Clone)]
pub struct TextSlotSurfaceInfo {
    pub width: u32,
    pub height: u32,
    pub display_width: u32,
    pub display_height: u32,
    pub origin_x_px: u32,
    pub origin_y_px: u32,
    pub raster_scale: f32,
    pub can_transfer: bool,
}

#[derive(Debug, Copy, Clone)]
pub enum TextSlotSurfaceUpdate {
    Clear,
    Pixels(TextSlotSurfaceInfo),
}

pub struct TextManager {
    pub items: Vec<TextItem>,
    /// Bitmap for script const-string offsets (< 0x800000). Each bit marks whether it has been seen.
    pub readed_text: Vec<u32>,
    device_render_scale: f32,
    render_scale: f32,
    hidpi_enabled: bool,
}

impl Default for TextManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TextManager {
    pub fn change_reading(&mut self,p:u8,m:u8) -> bool {
        set_reading(p,m);
        for item in &mut self.items {
            if item.loaded && item.dialogue() { item.mark_layout_dirty(); }
        }
        READING_FILE.get().is_some_and(|path|std::fs::write(path,format!("{} {}",p,m)).is_ok())
    }

    pub fn new() -> Self {
        Self {
            items: vec![TextItem::new(); 32],
            // The PlayStation keeps one bit per 8 bytes of script, grown as text is read: the
            // full map is 1 MiB, half its RAM.
            #[cfg(feature = "psx")]
            readed_text: Vec::new(),
            #[cfg(not(feature = "psx"))]
            readed_text: vec![0u32; 0x800000 / 32],
            device_render_scale: 1.0,
            render_scale: 1.0,
            hidpi_enabled: true,
        }
    }

    pub fn set_render_scale(&mut self, render_scale: f32) {
        let normalized = if render_scale.is_finite() && render_scale > 1.0 {
            render_scale
        } else {
            1.0
        };
        self.device_render_scale = normalized;
        self.apply_effective_render_scale();
    }

    pub fn set_hidpi_enabled(&mut self, enabled: bool) {
        if self.hidpi_enabled == enabled {
            return;
        }
        self.hidpi_enabled = enabled;
        self.apply_effective_render_scale();
    }

    pub fn hidpi_enabled(&self) -> bool {
        self.hidpi_enabled
    }

    fn apply_effective_render_scale(&mut self) {
        let effective = if self.hidpi_enabled {
            self.device_render_scale
        } else {
            1.0
        };
        if (self.render_scale - effective).abs() <= f32::EPSILON {
            return;
        }
        self.render_scale = effective;
        for item in self.items.iter_mut() {
            item.set_render_scale(effective);
        }
    }

    pub fn should_block_on_print(
        &self,
        id: i32,
        global_var0: i32,
        ctrl_down: bool,
        pulse: bool,
    ) -> bool {
        if !(0..32).contains(&id) {
            return false;
        }
        let t = &self.items[id as usize];
        if !t.loaded {
            return false;
        }
        t.should_use_sync_print_wait(global_var0, ctrl_down, pulse)
    }

    pub fn arm_sync_print_wait(&mut self, id: i32, thread_id: u32) {
        if !(0..32).contains(&id) {
            return;
        }
        self.items[id as usize].arm_sync_print_wait(thread_id);
    }

    pub(crate) fn cancel_sync_print_waits(&mut self, thread_id: u32) {
        for text in &mut self.items {
            if thread_id == 0 || text.sync_wait_thread == Some(thread_id) {
                text.clear_sync_print_wait();
            }
        }
    }

    pub fn collect_completed_sync_print_waiters(&mut self) -> Vec<u32> {
        let mut out = Vec::new();
        for t in self.items.iter_mut() {
            if t.sync_wait_active && t.reveal_is_complete() {
                if let Some(id) = t.sync_wait_thread.take() {
                    out.push(id);
                }
                t.sync_wait_active = false;
            }
        }
        out
    }

    /// Tick reveal-by-time for all text slots.
    pub fn tick(&mut self, delta_ms: u32, global_var0: i32, release_special_wait: bool) {
        for t in self.items.iter_mut() {
            t.tick_reveal(delta_ms, global_var0, release_special_wait);
        }
    }

    /// Force-reveal all characters for every loaded, non-suspended slot.
    ///
    /// This is used to implement the original engine's behavior where holding Ctrl
    /// (or issuing `ControlPulse`) makes the current line render immediately.
    ///
    /// Note: the original engine skips text updates entirely while a `TextPause`
    /// is active; we preserve that by ignoring suspended slots here.
    pub fn force_reveal_all_non_suspended(&mut self) {
        for t in self.items.iter_mut() {
            if !t.loaded {
                continue;
            }
            if t.is_suspended {
                continue;
            }
            let target = t.total_chars;
            if t.visible_chars != target || t.pending_wait_ms != 0 || t.pending_special_wait {
                t.visible_chars = target;
                t.pending_wait_ms = 0;
                t.pending_special_wait = false;
                t.reveal_carry = 0;
                t.next_wait_index = t.wait_points.len();
                if !t.layout_dirty {
                    t.apply_reveal_delta_to_current_target();
                }
                t.dirty = true;
            }
        }
    }

    /// Debug helper for HUD: one-line summary per text slot.
    pub fn debug_lines(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.items.len());
        for (i, t) in self.items.iter().enumerate() {
            if !t.loaded && !t.dirty && t.content_text.is_empty() && t.text_content.is_empty() {
                continue;
            }
            let mut preview = if !t.content_text.is_empty() {
                t.content_text.clone()
            } else {
                t.text_content.clone()
            };
            preview = preview.replace('\n', " ");
            if preview.len() > 120 {
                preview.truncate(120);
                preview.push_str("...");
            }
            out.push(format!(
                "slot={:02} loaded={} dirty={} suspended={} pos=({}, {}) size=({}x{}) font(name={}, text={}) speed={} reveal={}/{} text=\"{}\"",
                i,
                if t.loaded { 1 } else { 0 },
                if t.dirty { 1 } else { 0 },
                if t.is_suspended { 1 } else { 0 },
                t.x,
                t.y,
                t.w,
                t.h,
                t.text_font_idx1,
                t.text_font_idx2,
                t.speed,
                t.visible_chars,
                t.total_chars,
                preview,
            ));
        }
        out
    }

    pub fn mark_readed_text_first(&mut self, addr: u32) -> bool {
        if addr >= 0x800000 {
            return false;
        }
        #[cfg(feature = "psx")]
        let addr = addr >> 3;
        let idx = (addr / 32) as usize;
        let bit = addr % 32;
        let mask = 1u32 << bit;
        #[cfg(feature = "psx")]
        if idx >= self.readed_text.len() {
            self.readed_text.resize(idx + 1, 0);
        }
        let prev = self.readed_text[idx] & mask;
        self.readed_text[idx] |= mask;
        prev == 0
    }

    pub fn set_text_clear(&mut self, id: i32) {
        let text = &mut self.items[id as usize];
        if text.get_loaded() {
            text.clear_buffer();
            text.text_content.clear();
            text.content_text.clear();
            text.content_items.clear();
            text.total_chars = 0;
            text.visible_chars = 0;
            text.wait_points.clear();
            text.elapsed = 0;
            text.next_wait_index = 0;
            text.pending_wait_ms = 0;
            text.pending_special_wait = false;
            text.reveal_carry = 0;
            text.applied_visible_chars = 0;
            text.layout_dirty = false;
            text.clear_sync_print_wait();
            // TextClear marks the slot for GraphBuff/GPU release. Active fade-out motions defer
            // the release until their submitted glyph surface is no longer needed.
            text.dirty = true;
        }
    }

    pub fn set_text_buff(&mut self, id: i32, w: i32, h: i32) {
        let text = &mut self.items[id as usize];
        text.set_w(w.max(0) as u16);
        text.set_h(h.max(0) as u16);
        text.set_render_scale(self.render_scale);
        text.release_surfaces();
        text.loaded = true;
        text.elapsed = 0;

        // Reverse-engineered font_set_buff() reset state.
        text.text_content.clear();
        text.content_text.clear();
        text.content_items.clear();
        text.text_font_idx1 = -2;
        text.text_font_idx2 = -2;
        text.text_size1 = 16;
        text.text_size2 = 12;
        text.outline_size1 = 0;
        text.outline_size2 = 0;
        text.shadow_distance = 0;
        text.special_unit_mode = 0;
        text.ruby_text_mode = 0;
        text.wait_control_mode = 0;
        text.line_gap_y = 0;
        text.main_gap_x = 0;
        text.line_start_x = 0;
        text.wrap_reserve_right = 0;
        text.ruby_gap_x = 0;
        text.ruby_extra_y = 0;
        text.skip_mode = 0;
        text.is_suspended = false;
        text.x = 0;
        text.y = 0;
        text.speed = 0;
        text.total_chars = 0;
        text.visible_chars = 0;
        text.wait_points.clear();
        text.next_wait_index = 0;
        text.pending_wait_ms = 0;
        text.pending_special_wait = false;
        text.reveal_carry = 0;
        text.applied_visible_chars = 0;
        text.reveal_queue.clear();
        text.full_buffer = Vec::new();
        text.layout_dirty = true;
        text.line_head_forbidden_chars.clear();
        text.dirty = true;
    }

    pub fn set_text_color1(&mut self, id: i32, color: &ColorItem) {
        self.items[id as usize].set_color1(color);
    }

    pub fn set_text_color2(&mut self, id: i32, color: &ColorItem) {
        self.items[id as usize].set_color2(color);
    }

    pub fn set_text_color3(&mut self, id: i32, color: &ColorItem) {
        self.items[id as usize].set_color3(color);
    }

    pub fn set_text_font_idx1(&mut self, id: i32, font_id: i32) {
        self.items[id as usize].set_text_font_idx1(font_id);
    }

    pub fn set_text_font_idx2(&mut self, id: i32, font_id: i32) {
        self.items[id as usize].set_text_font_idx2(font_id);
    }

    pub fn set_text_size1(&mut self, id: i32, size: u8) {
        self.items[id as usize].set_text_size1(size);
    }

    pub fn set_text_size2(&mut self, id: i32, size: u8) {
        self.items[id as usize].set_text_size2(size);
    }

    pub fn set_text_outline1(&mut self, id: i32, outline: u8) {
        self.items[id as usize].set_outline_size1(outline);
    }

    pub fn set_text_outline2(&mut self, id: i32, outline: u8) {
        self.items[id as usize].set_outline_size2(outline);
    }

    pub fn set_text_shadow_dist(&mut self, id: i32, dist: u8) {
        self.items[id as usize].set_shadow_dist(dist);
    }

    pub fn set_text_horizon_space(&mut self, id: i32, space: i16) {
        self.items[id as usize].set_horizon_space(space);
    }

    pub fn set_text_vertical_space(&mut self, id: i32, space: i16) {
        self.items[id as usize].set_vertical_space(space);
    }

    #[cfg(all(windows, not(feature = "old_school")))]
    pub(crate) fn fit_font_label(
        &mut self,
        id: i32,
        label: &str,
        preferred_size: u8,
        fonts: &FontEnumerator,
        gaiji: &GaijiManager,
    ) {
        let item = &mut self.items[id as usize];
        let available = i32::from(item.w) - i32::from(item.wrap_reserve_right)
            - i32::from(item.x.max(item.line_start_x)) - 2;
        let glyph_count = label.chars().count() as i32;
        if available <= 0 || glyph_count == 0 {
            return;
        }

        let faces = fonts.get_font_fallback_set(item.text_font_idx1);
        for size in (8..=preferred_size).rev() {
            let width = item.measure_string_unit_advance(
                &faces, f32::from(size), gaiji, size, label,
                item.outline_size1, item.shadow_distance,
            );
            if width <= available || size == 8 {
                // Keep the original tracking where space permits. Use the same
                // advances as the line wrapper to keep the final glyph on screen.
                let spacing = ((available - width) / glyph_count).clamp(0, 5);
                item.set_text_size1(size);
                item.set_horizon_space(spacing as i16);
                return;
            }
        }
    }

    pub fn apply_text_format(
        &mut self,
        id: i32,
        line_gap_y: Option<i16>,
        main_gap_x: Option<i16>,
        wrap_reserve_right: Option<u16>,
        line_start_x: Option<u16>,
        ruby_gap_x: Option<i16>,
        ruby_extra_y: Option<i16>,
    ) {
        let t = &mut self.items[id as usize];
        if let Some(v) = line_gap_y {
            t.line_gap_y = v;
        }
        if let Some(v) = main_gap_x {
            t.main_gap_x = v;
        }
        if let Some(v) = wrap_reserve_right {
            t.wrap_reserve_right = v;
        }
        if let Some(v) = line_start_x {
            t.line_start_x = v;
            if t.x < v {
                t.x = v;
            }
        }
        if let Some(v) = ruby_gap_x {
            t.ruby_gap_x = v;
        }
        if let Some(v) = ruby_extra_y {
            t.ruby_extra_y = v;
        }
        t.dirty = true;
    }

    pub fn set_text_pos_x(&mut self, id: i32, x: u16) {
        self.items[id as usize].set_text_pos_x(x);
    }

    pub fn set_text_pos_y(&mut self, id: i32, y: u16) {
        self.items[id as usize].set_text_pos_y(y);
    }

    pub fn set_line_head_forbidden_chars(&mut self, id: i32, chrs: &str) {
        self.items[id as usize].set_line_head_forbidden_chars(chrs);
    }

    pub fn set_text_speed(&mut self, id: i32, speed: i32) {
        self.items[id as usize].set_speed(speed);
    }

    pub fn set_text_content(&mut self, id: i32, content_text: &str) {
        self.items[id as usize].parse_content_text(content_text);
    }

    pub fn set_text_special_unit_mode(&mut self, id: i32, func: u8) {
        let t = &mut self.items[id as usize];
        t.set_special_unit_mode(func);
        let content = t.content_text.clone();
        t.parse_content_text(&content);
    }

    pub fn set_text_ruby_mode(&mut self, id: i32, func: u8) {
        let t = &mut self.items[id as usize];
        t.set_ruby_text_mode(func);
        let content = t.content_text.clone();
        t.parse_content_text(&content);
    }

    pub fn set_text_wait_mode(&mut self, id: i32, func: u8) {
        let t = &mut self.items[id as usize];
        t.set_wait_control_mode(func);
        let content = t.content_text.clone();
        t.parse_content_text(&content);
    }

    pub fn set_text_suspend(&mut self, id: i32, suspend: bool) {
        self.items[id as usize].set_suspend(suspend);
    }
    pub fn set_text_suspend_chr(&mut self, id: i32, chrs: &str) {
        self.items[id as usize].set_line_head_forbidden_chars(chrs);
    }

    pub fn get_text_suspend(&self, id: i32) -> bool {
        self.items[id as usize].get_suspend()
    }

    pub fn set_text_skip(&mut self, id: i32, skip: u8) {
        self.items[id as usize].set_text_skip(skip);
    }

    pub fn set_text_line_gap_y(&mut self, id: i32, space: i16) {
        self.items[id as usize].set_vertical_space(space);
    }

    pub fn set_text_main_gap_x(&mut self, id: i32, space: i16) {
        self.items[id as usize].set_horizon_space(space);
    }

    /// Render a slot when needed and return the surface update required by GraphBuff.
    pub fn rasterize_slot_if_needed(
        &mut self,
        id: i32,
        fonts: &FontEnumerator,
        gaiji: &GaijiManager,
        force: bool,
    ) -> Result<Option<TextSlotSurfaceUpdate>> {
        if !(0..32).contains(&id) {
            return Ok(None);
        }
        let t = &mut self.items[id as usize];
        if !t.loaded {
            return Ok(None);
        }

        let needs_update = force || t.dirty || t.layout_dirty;
        if !needs_update {
            return Ok(None);
        }

        if t.content_items.is_empty() && t.content_text.is_empty() {
            t.release_surfaces();
            t.layout_dirty = false;
            t.dirty = false;
            return Ok(Some(TextSlotSurfaceUpdate::Clear));
        }

        if t.layout_dirty || t.pixel_buffer.is_empty() {
            t.rasterize_full(fonts, gaiji)?;
        }

        if t.pixel_buffer.is_empty() || t.surface_width_px == 0 || t.surface_height_px == 0 {
            t.dirty = false;
            return Ok(Some(TextSlotSurfaceUpdate::Clear));
        }

        let expected = (t.surface_width_px as usize)
            .checked_mul(t.surface_height_px as usize)
            .and_then(|v| v.checked_mul(4))
            .ok_or_else(|| anyhow!("rasterize_slot_if_needed: size overflow"))?;
        if t.pixel_buffer.len() != expected {
            bail!(
                "rasterize_slot_if_needed: invalid buffer length: got {}, expected {}",
                t.pixel_buffer.len(),
                expected
            );
        }

        let info = TextSlotSurfaceInfo {
            width: t.surface_width_px,
            height: t.surface_height_px,
            display_width: t.w as u32,
            display_height: t.h as u32,
            origin_x_px: t.surface_origin_x_px,
            origin_y_px: t.surface_origin_y_px,
            raster_scale: t.effective_render_scale(),
            can_transfer: t.speed == 0 || t.reveal_is_complete(),
        };
        t.dirty = false;
        Ok(Some(TextSlotSurfaceUpdate::Pixels(info)))
    }

    pub fn slot_rgba_bytes(&self, id: i32) -> Option<&[u8]> {
        if !(0..32).contains(&id) {
            return None;
        }
        let t = &self.items[id as usize];
        if !t.loaded || t.pixel_buffer.is_empty() {
            return None;
        }
        Some(&t.pixel_buffer)
    }

    pub fn take_slot_rgba(&mut self, id: i32) -> Option<Vec<u8>> {
        if !(0..32).contains(&id) {
            return None;
        }
        let t = &mut self.items[id as usize];
        if !t.loaded || t.pixel_buffer.is_empty() {
            return None;
        }
        let pixels = core::mem::take(&mut t.pixel_buffer);
        if t.reveal_is_complete() {
            t.full_buffer = Vec::new();
            t.reveal_queue.clear();
            t.applied_visible_chars = t.visible_chars.min(t.total_chars);
        }
        Some(pixels)
    }
}

// ----------------------------
// Save/Load snapshots
// ----------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextItemSnapshotV1 {
    pub offset_x: u16,
    pub offset_y: u16,
    pub line_head_forbidden_chars: Vec<char>,

    pub text_content: String,
    pub content_text: String,

    pub text_font_idx1: i32,
    pub text_font_idx2: i32,
    pub text_size1: u8,
    pub text_size2: u8,
    pub outline_size1: u8,
    pub outline_size2: u8,
    pub shadow_distance: u8,
    pub color1: ColorItem,
    pub color2: ColorItem,
    pub color3: ColorItem,
    pub special_unit_mode: u8,
    pub ruby_text_mode: u8,
    pub wait_control_mode: u8,
    pub line_gap_y: i16,
    pub main_gap_x: i16,
    pub line_start_x: u16,
    pub wrap_reserve_right: u16,
    pub ruby_extra_y: i16,
    pub ruby_gap_x: i16,

    pub skip_mode: u8,
    pub is_suspended: bool,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub speed: i32,
    pub loaded: bool,
    pub pixel_buffer: Vec<u8>,
    pub dirty: bool,
    pub elapsed: u32,
    pub total_chars: usize,
    pub visible_chars: usize,
    pub wait_points: Vec<(usize, i32)>,
    pub next_wait_index: usize,
    pub pending_wait_ms: u32,
    pub pending_special_wait: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextManagerSnapshotV1 {
    pub items: Vec<TextItemSnapshotV1>,
    pub readed_text: Vec<u32>,
}

impl TextItem {
    fn capture_snapshot_v1(&self) -> TextItemSnapshotV1 {
        TextItemSnapshotV1 {
            offset_x: self.offset_x,
            offset_y: self.offset_y,
            line_head_forbidden_chars: self.line_head_forbidden_chars.clone(),
            text_content: self.text_content.clone(),
            content_text: self.content_text.clone(),
            text_font_idx1: self.text_font_idx1,
            text_font_idx2: self.text_font_idx2,
            text_size1: self.text_size1,
            text_size2: self.text_size2,
            outline_size1: self.outline_size1,
            outline_size2: self.outline_size2,
            shadow_distance: self.shadow_distance,
            color1: self.color1.clone(),
            color2: self.color2.clone(),
            color3: self.color3.clone(),
            special_unit_mode: self.special_unit_mode,
            ruby_text_mode: self.ruby_text_mode,
            wait_control_mode: self.wait_control_mode,
            line_gap_y: self.line_gap_y,
            main_gap_x: self.main_gap_x,
            line_start_x: self.line_start_x,
            wrap_reserve_right: self.wrap_reserve_right,
            ruby_extra_y: self.ruby_extra_y,
            ruby_gap_x: self.ruby_gap_x,
            skip_mode: self.skip_mode,
            is_suspended: self.is_suspended,
            x: self.x,
            y: self.y,
            w: self.w,
            h: self.h,
            speed: self.speed,
            loaded: self.loaded,
            pixel_buffer: Vec::new(),
            dirty: self.dirty,
            elapsed: self.elapsed,
            total_chars: self.total_chars,
            visible_chars: self.visible_chars,
            wait_points: self.wait_points.clone(),
            next_wait_index: self.next_wait_index,
            pending_wait_ms: self.pending_wait_ms,
            pending_special_wait: self.pending_special_wait,
        }
    }

    fn apply_snapshot_v1(&mut self, snap: &TextItemSnapshotV1) {
        self.offset_x = snap.offset_x;
        self.offset_y = snap.offset_y;
        self.line_head_forbidden_chars = snap.line_head_forbidden_chars.clone();

        self.text_content = snap.text_content.clone();
        self.content_text = snap.content_text.clone();

        self.text_font_idx1 = snap.text_font_idx1;
        self.text_font_idx2 = snap.text_font_idx2;
        self.text_size1 = snap.text_size1;
        self.text_size2 = snap.text_size2;
        self.outline_size1 = snap.outline_size1;
        self.outline_size2 = snap.outline_size2;
        self.shadow_distance = snap.shadow_distance;
        self.color1 = snap.color1.clone();
        self.color2 = snap.color2.clone();
        self.color3 = snap.color3.clone();
        self.special_unit_mode = snap.special_unit_mode;
        self.ruby_text_mode = snap.ruby_text_mode;
        self.wait_control_mode = snap.wait_control_mode;
        self.line_gap_y = snap.line_gap_y;
        self.main_gap_x = snap.main_gap_x;
        self.line_start_x = snap.line_start_x;
        self.wrap_reserve_right = snap.wrap_reserve_right;
        self.ruby_extra_y = snap.ruby_extra_y;
        self.ruby_gap_x = snap.ruby_gap_x;

        self.skip_mode = snap.skip_mode;
        self.is_suspended = snap.is_suspended;
        self.x = snap.x;
        self.y = snap.y;
        self.w = snap.w;
        self.h = snap.h;
        self.speed = snap.speed;
        self.render_scale = 1.0;
        self.loaded = snap.loaded;
        self.release_surfaces();
        self.dirty = snap.dirty;
        self.elapsed = snap.elapsed;
        self.total_chars = snap.total_chars;
        self.visible_chars = snap.visible_chars;
        self.wait_points = snap.wait_points.clone();
        self.next_wait_index = snap.next_wait_index;
        self.pending_wait_ms = snap.pending_wait_ms;
        self.pending_special_wait = snap.pending_special_wait;
        self.reveal_carry = 0;
        self.applied_visible_chars = 0;
        self.layout_dirty = true;

        // Rebuild derived token list to keep future incremental rendering functional.
        self.content_items = tokenize_content_text(
            &self.content_text,
            self.special_unit_mode,
            self.ruby_text_mode,
            self.wait_control_mode,
        );
        if self.total_chars > 0 && self.visible_chars > self.total_chars {
            self.visible_chars = self.total_chars;
        }

        // Pixel surfaces are rebuilt lazily at the current platform render scale.
        self.dirty = true;
    }
}

impl TextManager {
    pub fn capture_snapshot_v1(&self) -> TextManagerSnapshotV1 {
        TextManagerSnapshotV1 {
            items: self.items.iter().map(|t| t.capture_snapshot_v1()).collect(),
            readed_text: self.readed_text.clone(),
        }
    }

    pub fn apply_snapshot_v1(&mut self, snap: &TextManagerSnapshotV1) {
        // Resize if needed, but keep at least 32.
        if self.items.len() != snap.items.len() {
            self.items = vec![TextItem::new(); snap.items.len().max(32)];
        }

        let n = self.items.len().min(snap.items.len());
        for i in 0..n {
            self.items[i].apply_snapshot_v1(&snap.items[i]);
            self.items[i].set_render_scale(self.render_scale);
        }

        self.readed_text = snap.readed_text.clone();
    }
}

#[cfg(test)]
mod hidpi_surface_tests {
    use super::*;

    #[test]
    fn option_sample_fits_both_static_and_animated_rows() {
        let mut fonts = FontEnumerator::new();
        let gaiji = GaijiManager::new();
        let mut faces = vec![None];
        if let Some(dir) = std::env::var_os("WINDIR") {
            for name in ["msyh.ttc", "simkai.ttf"] {
                if let Some(id) = fonts.add_font_file(&Path::new(&dir).join("Fonts").join(name)) {
                    faces.push(Some(id));
                }
            }
        }
        for (run, face) in faces.into_iter().enumerate() {
            fonts.set_forced_font(face);
            for (index, text) in [
                "有一片不知从何处飞来的小小花瓣，从车窗的缝隙飞入了车厢——",
                "そのほんの少しの隙間から、どこからか小さな春色が舞い込んで――",
            ].into_iter().enumerate() {
                let mut item = TextItem::new();
                item.loaded = true;
                item.w = 383;
                item.h = 100;
                item.text_size1 = 33;
                item.text_size2 = 16;
                item.outline_size1 = 5;
                item.shadow_distance = 5;
                item.color1 = ColorItem::white();
                item.color2 = ColorItem::black();
                item.color3 = ColorItem::black();
                item.ruby_text_mode = 2;
                item.ruby_extra_y = -2;
                item.main_gap_x = -5;
                item.line_gap_y = -5;
                item.line_start_x = 5;
                item.wrap_reserve_right = 6;
                item.speed = 1;
                item.set_render_scale(2.0);
                item.parse_content_text(text);
                item.rasterize_full(&fonts, &gaiji).unwrap();
                assert_eq!(item.reveal_queue.len(), text.chars().count());
                let next = item.reveal_queue.iter().position(|g| g.rect.y >= 92).unwrap();
                assert!(!item.is_line_start_prohibited(text.chars().nth(next).unwrap()));
                let bounds = TextItem::alpha_bounds(&item.full_buffer, 766, 200).unwrap();
                if let Some(dir) = std::env::var_os("SAKURA_OPTION_PREVIEW") {
                    image::save_buffer(Path::new(&dir).join(format!("sample-{run}-{index}.png")),
                        &item.full_buffer, 766, 200, image::ColorType::Rgba8).unwrap();
                }
                assert!(bounds.y >= 26 && bounds.bottom() <= 172, "{bounds:?}");
                item.speed = 0;
                item.rasterize_full(&fonts, &gaiji).unwrap();
                assert_eq!(item.surface_height_px, bounds.h as u32);
                assert_eq!((item.text_size1, item.main_gap_x), (33, -5));
            }
        }
    }

    #[test]
    fn hidpi_scale_is_capped_for_large_text_buffs() {
        let mut manager = TextManager::new();
        manager.set_render_scale(3.0);
        manager.set_text_buff(0, 1280, 720);
        assert_eq!(manager.items[0].raster_dimensions(), (3840, 2160));

        manager.set_text_buff(1, 1280, 4000);
        let (w, h) = manager.items[1].raster_dimensions();
        assert!(h <= MAX_HIDPI_TEXT_SURFACE_DIM as u32 && w < 3840);

        // Logical sizes above the cap are never downscaled below 1:1.
        manager.set_text_buff(2, 640, 5000);
        assert_eq!(manager.items[2].raster_dimensions(), (640, 5000));
    }

    #[test]
    fn text_buff_does_not_allocate_hidpi_surfaces_before_print() {
        let mut manager = TextManager::new();
        manager.set_render_scale(3.5);
        manager.set_text_buff(20, 810, 120);

        let item = &manager.items[20];
        assert!(item.loaded);
        assert_eq!(item.raster_dimensions(), (2835, 420));
        assert!(item.pixel_buffer.is_empty());
        assert!(item.full_buffer.is_empty());
        assert_eq!(item.pixel_buffer.capacity(), 0);
        assert_eq!(item.full_buffer.capacity(), 0);
    }

    #[test]
    fn force_reveal_preserves_sync_waiter_until_collected() {
        let mut manager = TextManager::new();
        manager.set_text_buff(0, 100, 40);
        {
            let item = &mut manager.items[0];
            item.total_chars = 10;
            item.visible_chars = 3;
            item.wait_points.clear();
            item.next_wait_index = 0;
            item.pending_wait_ms = 0;
            item.pending_special_wait = false;
        }

        manager.arm_sync_print_wait(0, 42);
        manager.force_reveal_all_non_suspended();

        assert_eq!(manager.collect_completed_sync_print_waiters(), vec![42]);
        assert!(manager.collect_completed_sync_print_waiters().is_empty());
    }

    #[test]
    fn text_clear_releases_retained_surfaces() {
        let mut manager = TextManager::new();
        manager.set_text_buff(20, 810, 120);
        {
            let item = &mut manager.items[20];
            item.pixel_buffer = vec![1; 1024];
            item.full_buffer = vec![2; 2048];
            item.surface_width_px = 16;
            item.surface_height_px = 16;
        }

        manager.set_text_clear(20);
        let item = &manager.items[20];
        assert!(item.pixel_buffer.is_empty());
        assert!(item.full_buffer.is_empty());
        assert_eq!(item.pixel_buffer.capacity(), 0);
        assert_eq!(item.full_buffer.capacity(), 0);
        assert!(item.dirty);
        assert!(item.loaded);
    }

    #[test]
    fn alpha_crop_keeps_only_nontransparent_pixels() {
        let width = 6;
        let height = 4;
        let mut pixels = vec![0u8; width * height * 4];
        for y in 1..3 {
            for x in 2..5 {
                let idx = (y * width + x) * 4;
                pixels[idx] = 10;
                pixels[idx + 3] = 255;
            }
        }

        let bounds = TextItem::alpha_bounds(&pixels, width as u32, height as u32).unwrap();
        assert_eq!((bounds.x, bounds.y, bounds.w, bounds.h), (1, 0, 5, 4));
        let cropped = TextItem::crop_rgba(pixels, width as u32, height as u32, bounds);
        assert_eq!(cropped.len(), 5 * 4 * 4);
        assert_eq!(cropped.chunks_exact(4).filter(|px| px[3] != 0).count(), 3 * 2);
    }

    #[test]
    fn text_hidpi_toggle_releases_surfaces_for_rerasterization() {
        let mut manager = TextManager::new();
        manager.set_render_scale(3.5);
        manager.set_text_buff(20, 810, 120);
        {
            let item = &mut manager.items[20];
            item.pixel_buffer = vec![1; 1024];
            item.full_buffer = vec![2; 2048];
            item.layout_dirty = false;
        }

        manager.set_hidpi_enabled(false);
        let item = &manager.items[20];
        assert!(item.pixel_buffer.is_empty());
        assert!(item.full_buffer.is_empty());
        assert!(item.layout_dirty);
        assert!(item.dirty);
    }

    #[test]
    fn text_hidpi_toggle_preserves_device_scale_for_reenable() {
        let mut manager = TextManager::new();
        manager.set_render_scale(3.5);
        manager.set_text_buff(20, 810, 120);
        assert_eq!(manager.items[20].raster_dimensions(), (2835, 420));

        manager.set_hidpi_enabled(false);
        assert!(!manager.hidpi_enabled());
        assert_eq!(manager.items[20].raster_dimensions(), (810, 120));

        manager.set_render_scale(2.0);
        assert_eq!(manager.items[20].raster_dimensions(), (810, 120));

        manager.set_hidpi_enabled(true);
        assert!(manager.hidpi_enabled());
        assert_eq!(manager.items[20].raster_dimensions(), (1620, 240));
    }
}

#[cfg(all(test, not(feature = "no_std")))]
mod font_enumerator_tests {
    use super::*;

    #[test]
    fn add_font_file_returns_id_and_force_normalizes() {
        let dir = std::env::temp_dir().join("rfvp_font_force_test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("MSGOTHIC.TTF");
        std::fs::write(&path, include_bytes!("./fonts/MSGOTHIC.TTF")).unwrap();

        let mut fonts = FontEnumerator::new();
        assert_eq!(fonts.get_font_count(), 0);

        let id = fonts.add_font_file(&path).expect("font should load");
        assert_eq!(id, 0);
        assert_eq!(fonts.get_font_count(), 1);

        fonts.set_forced_font(Some(0));
        assert_eq!(fonts.forced_font_id(), Some(0));
        assert!(fonts.is_font_forced());

        // Invalid ids normalize to "no forced font".
        fonts.set_forced_font(Some(99));
        assert_eq!(fonts.forced_font_id(), None);
        fonts.set_forced_font(Some(-1));
        assert_eq!(fonts.forced_font_id(), None);

        // Re-scanning clears the forced id to avoid dangling indices.
        fonts.set_forced_font(Some(0));
        let _ = fonts.init_fontface();
        assert_eq!(fonts.forced_font_id(), None);

        assert_eq!(fonts.add_font_file(&dir.join("missing.ttf")), None);
    }
}

#[cfg(all(test, windows))]
#[test]
fn sakura_text_spacing() {
    let Ok(dir) = std::env::var("SAKURA_LAYOUT_SAVE") else { return };
    let mut fonts = FontEnumerator::new();
    if let Ok(path) = std::env::var("SAKURA_LAYOUT_FONT") {
        let id = fonts.add_font_file(Path::new(&path)).unwrap();
        fonts.set_forced_font(Some(id));
    }
    let gaiji = GaijiManager::new();
    let mut count = 0;
    for file in std::fs::read_dir(dir).unwrap().flatten() {
        if !file.file_name().to_string_lossy().starts_with("rfvp_s") { continue; }
        let bytes = std::fs::read(file.path()).unwrap();
        let Ok(Some(state)) = crate::subsystem::save_state::try_decode_state_chunk_v1(&bytes) else { continue };
        for t in &state.motion.text_manager.items {
            if !matches!((t.w,t.h,t.text_size1,t.main_gap_x), (851,150,33,-5)|(830,360,33,-5)|(800,120,30,-4)) { continue; }
            if count > 0 && t.content_text.is_empty() && t.w != 800 { continue; }
            let mut item = TextItem::new();
            item.apply_snapshot_v1(t);
            item.loaded = true;
            item.speed = 1;
            item.set_render_scale(2.0);
            let text = "春".repeat(if t.w == 800 { 50 } else { 80 });
            for sample in ["春春春春春", &text] {
                item.parse_content_text(sample);
                item.rasterize_full(&fonts, &gaiji).unwrap();
                assert_eq!(item.reveal_queue.len(), sample.chars().count(), "width {}",t.w);
                assert!(item.reveal_queue.iter().all(|q| q.rect.bottom() < item.surface_height_px as i32), "bottom {}",t.w);
                if sample.len() == 15 {
                    let pitch = item.reveal_queue[4].rect.x - item.reveal_queue[0].rect.x;
                    item.rasterize_page(&fonts, &gaiji, t.main_gap_x.into(),t.text_size1).unwrap();
                    assert!(pitch > item.reveal_queue[4].rect.x - item.reveal_queue[0].rect.x);
                }
            }
            if !t.content_text.is_empty() {
                item.parse_content_text(&t.content_text);
                item.rasterize_full(&fonts, &gaiji).unwrap();
                assert!(!item.reveal_queue.is_empty());
            }
            count += 1;
        }
    }
    println!("tested {count} layouts");
    assert!(count > 0);
}

#[cfg(all(test,windows))]
#[test]
fn adaptive_sakura_layout() {
    let Ok(dir)=std::env::var("SAKURA_LAYOUT_SAVE") else {return};
    let mut fonts=FontEnumerator::new();
    let font=std::env::var("SAKURA_LAYOUT_FONT").unwrap();
    let id=fonts.add_font_file(Path::new(&font)).unwrap();
    fonts.set_forced_font(Some(id));
    let gaiji=GaijiManager::new();
    let mut seen=std::collections::HashSet::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        if !entry.file_name().to_string_lossy().starts_with("rfvp_s") {continue;}
        let bytes=std::fs::read(entry.path()).unwrap();
        let Ok(Some(st))=crate::subsystem::save_state::try_decode_state_chunk_v1(&bytes) else {continue};
        for row in &st.motion.text_manager.items {
            let mut item=TextItem::new();
            item.apply_snapshot_v1(row);
            if !item.dialogue() || !seen.insert(row.w) {continue;}
            item.loaded=true;
            item.speed=if item.speaker(){0}else{1};
            item.set_render_scale(2.0);
            if row.w==851 {
                let mut probe=item.clone();
                probe.ruby_text_mode=2;
                let mut prev_height=0;
                for p in [60,100,150] {
                    set_reading(p,2);
                    probe.parse_content_text("让热忱而寂寞的[呐喊|枪声]在心中响彻……");
                    probe.rasterize_full(&fonts,&gaiji).unwrap();
                    let block=probe.reveal_queue[7].rect;
                    println!("ruby {}% script={} height={}",p,row.text_size2,block.h);
                    assert!(block.h>prev_height);
                    assert!(block.h>probe.reveal_queue[6].rect.h);
                    prev_height=block.h;
                }
            }
            let mut prev=0;
            for p in [60,80,100,120,140,150] {
                set_reading(p,2);
                item.parse_content_text("春春春");
                item.rasterize_full(&fonts,&gaiji).unwrap();
                assert_eq!(item.glyph_cells.len(),3);
                let width=if item.speaker(){item.surface_width_px as i32}else{item.reveal_queue[2].rect.x-item.reveal_queue[0].rect.x};
                println!("slot {} {}% width {}",item.w,p,width);
                assert!(width>prev);
                prev=width;
            }
            for m in [0,1,2] {
                set_reading(150,m);
                let n=match row.w {330=>10,800=>50,_=>80};
                item.parse_content_text(&"春".repeat(n));
                item.rasterize_full(&fonts,&gaiji).unwrap();
                assert_eq!(item.glyph_cells.len(),if m==2 {n}else{0});
                if item.speaker(){assert!(item.glyph_cells.iter().all(|c|c[1]==0.0));}
                else {assert_eq!(item.reveal_queue.len(),n);}
            }
        }
    }
    println!("tested {:?}",seen);
    assert!(seen.contains(&330) && seen.contains(&851) && seen.contains(&800));
    set_reading(100,2);
}

#[cfg(all(test, windows))]
#[test]
fn adaptive_ruby_fallback() {
    let mut fonts=FontEnumerator::new();
    let jp=fonts.add_font_file(Path::new("C:/Windows/Fonts/msgothic.ttc")).unwrap();
    let cn=fonts.add_font_file(Path::new("C:/Windows/Fonts/msyh.ttc")).unwrap();
    let ruby=FontFallbackSet::new(fonts.get_font(jp),Vec::new(),Vec::new());
    let body=FontFallbackSet::new(fonts.get_font(cn),Vec::new(),Vec::new());
    let chars=['呐','喊'];
    let common=ruby.ruby_face(&chars,&body);
    let group=common.as_ref().unwrap_or(&ruby);
    assert!(chars.iter().all(|&c|group.primary.has_glyph(c)));
    assert!(std::ptr::eq(group.for_char(chars[0]),group.for_char(chars[1])));
}
