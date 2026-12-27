//! Title menu sprites are cropped differently per release and animation frame.
//! Work on the upload copy only, in the same coordinate space as OPTION.
use super::*;
use image::{imageops, GrayImage, Luma, Pixel};

#[path = "sakura_lettering.rs"]
mod lettering;

const KEYS: [&str; 5] = ["start", "continue", "album", "option", "end"];
const CN: [&str; 5] = ["开始游戏", "继续游戏", "鉴赏模式", "游戏设置", "退出"];

fn main_id(name: &str) -> Option<(usize, u8)> {
    if !name.get(..6)?.eq_ignore_ascii_case("title_") {
        return None;
    }
    let key = &name[6..];
    let base = key.trim_end_matches(|c: char| c.is_ascii_digit());
    let frame = &key[base.len()..];
    if !frame.is_empty() && (frame.starts_with('0') || !matches!(frame.parse::<u8>(), Ok(1..=15))) {
        return None;
    }
    Some((
        KEYS.iter().position(|s| s.eq_ignore_ascii_case(base))?,
        frame.parse().unwrap_or(0),
    ))
}

fn main_button(
    (index, frame): (usize, u8),
    src: &RgbaImage,
    lang: Language,
    fonts: &FontFallbackSet,
    style: Settings,
) -> Option<RgbaImage> {
    // Normal dimensions, hover dimensions, horizontal inset of normal art
    // in hover frames, rows from the horizontal rule to the bottom edge.
    // The blossom rotates, changing the top crop by up to two native rows.
    let steam = lang == Language::Steam;
    let hot = frame != 0;
    let cx = if steam {
        [85, 92, 88, 84, 91][index]
    } else {
        [88, 94, 91, 86, 93][index]
    };
    let (width, height, hover_w, hover_h, inset, below) = if steam {
        [
            (204, 56, 337, 60, 95, 22),
            (199, 56, 337, 57, 99, 23),
            (133, 56, 264, 57, 95, 23),
            (149, 55, 274, 57, 88, 22),
            (94, 56, 224, 57, 96, 23),
        ][index]
    } else {
        [
            (204, 54, 338, 56, 97, 20),
            (203, 54, 338, 56, 98, 21),
            (133, 52, 267, 54, 97, 19),
            (153, 53, 277, 55, 87, 20),
            (93, 53, 227, 56, 97, 20 + u32::from(hot)),
        ][index]
    };
    let (w, h) = src.dimensions();
    let left = if hot {
        let min_h = if steam { hover_h } else { hover_h - 2 };
        if w != hover_w || !(min_h..=hover_h).contains(&h) {
            return None;
        }
        inset
    } else {
        if (w, h) != (width, height) {
            return None;
        }
        0
    };
    let rule = h - below;
    let jp = lang == Language::Japanese;
    if !style.keep_art {
        // Keep the moving blossom. Anchor to the *normal* button so the
        // label doesn't move as the top and left crop change on hover.
        let mut out = RgbaImage::new(w * 2, h * 2);
        if hot {
            symbols::hover(&mut out, cx, rule, frame, false, steam);
        }
        let text = if jp {
            ["はじめから", "続きから", "鑑賞", "環境設定", "終了"][index]
        } else {
            CN[index]
        };
        let ink = if hot {
            Rgba([255, 222, 228, 255])
        } else {
            WHITE
        };
        for (offset, color) in [(1, DARK), (0, ink)] {
            Label::new(
                text,
                left as i32 + 12 + offset,
                rule as i32 - 7 + offset,
                width as i32 - 24,
                26,
                color,
                true,
            )
            .within_height(46)
            .paint(fonts, &mut out, style);
        }
        return Some(out);
    }

    // The retail buttons already have Japanese captions in BOTH states.
    // Steam has shorter Chinese captions occupying a slightly taller band.
    let caption = if jp {
        ["はじめから", "つづきから", "アルバム", "設定変更", "終了"][index]
    } else {
        CN[index]
    };
    let mut clean = src.clone();
    clear_caption(
        &mut clean,
        left..left + width,
        rule,
        h,
        hot.then_some(w - 12),
    );
    let mut out = imageops::resize(&clean, w * 2, h * 2, imageops::FilterType::Nearest);
    if hot {
        symbols::hover(&mut out, cx, rule, frame, true, steam);
    }
    lettering::main(&mut out, src, index, left..left + width, rule, steam);
    // Extra tracking follows the widely spaced original subtitle, in 2x pixels.
    let gap = if jp {
        38.
    } else {
        [52., 52., 30., 34., 44.][index]
    };
    let strip = caption_strip(caption, width, gap, hot, steam, fonts, style);
    imageops::overlay(
        &mut out,
        &strip,
        i64::from(left * 2),
        i64::from((rule + 1) * 2),
    );
    Some(out)
}

fn clear_caption(
    clean: &mut RgbaImage,
    columns: std::ops::Range<u32>,
    rule: u32,
    end: u32,
    sample: Option<u32>,
) {
    for x in columns {
        // Taper the English glow and retain the line itself. Sample the
        // line's halo beyond the label, clear of the baked-in strokes.
        let edge = clean[(x, rule - 1)];
        for y in rule + u32::from(sample.is_some())..end {
            let mut p = edge;
            let fade = 10u32.saturating_sub(y - rule + 1);
            p[3] = (edge[3] as u32 * fade * fade / 100) as u8;
            if let Some(col) = sample {
                let halo = clean[(col, y)];
                if halo[3] > p[3] {
                    p = halo;
                }
            }
            clean[(x, y)] = p;
        }
    }
}

fn caption_strip(
    caption: &'static str,
    width: u32,
    gap: f32,
    hot: bool,
    steam: bool,
    fonts: &FontFallbackSet,
    style: Settings,
) -> RgbaImage {
    let mut strip = RgbaImage::new(width * 2, 36);
    Label::new(caption, 4, 9, width as i32 - 8, 13, WHITE, true)
        .within_height(16)
        .draw(fonts, &mut strip, style, caption, gap);
    let mask = GrayImage::from_fn(strip.width(), strip.height(), |x, y| {
        Luma([strip[(x, y)][3]])
    });
    let glow = imageops::blur(&mask, 3.2);
    for (x, y, p) in strip.enumerate_pixels_mut() {
        // A fraction of a pixel of extra ink protects the thinnest strokes
        // when the 1440p image is presented in a smaller game window.
        if x > 0 && y > 0 && x + 1 < mask.width() && y + 1 < mask.height() {
            let edge = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
                .into_iter()
                .map(|at| mask[at][0])
                .max()
                .unwrap_or(0);
            *p = Rgba([255, 255, 255, p[3] + edge.saturating_sub(p[3]) / 5]);
        }
        let a = (u16::from(glow[(x, y)][0]) * if hot { 15 } else { 10 } / 10).min(180) as u8;
        let mut halo = if steam {
            Rgba([186, 63, 145, a])
        } else {
            Rgba([248, 112, 199, a])
        };
        halo.blend(p);
        *p = halo;
    }
    strip
}

pub(super) fn gallery_labels(lang: Language) -> [&'static str; 6] {
    if lang == Language::Japanese {
        [
            "ＣＧモード",
            "回想モード",
            "ムービーモード",
            "サウンドモード",
            "バストショットモード",
            "戻る",
        ]
    } else {
        [
            "CG鉴赏",
            "场景回忆",
            "影片鉴赏",
            "音乐鉴赏",
            "立绘鉴赏",
            "返回标题",
        ]
    }
}

// Two atlases, three columns each. Row 0 is idle, rows 1..15 animate
// the blossom. The final row is locked artwork and must remain intact.
fn gallery(
    src: &RgbaImage,
    second: bool,
    lang: Language,
    fonts: &FontFallbackSet,
    style: Settings,
) -> Option<RgbaImage> {
    let steam = match (second, src.dimensions(), checksum(src)) {
        (false, (1036, 976), 0x35ca1d5c) | (true, (1017, 976), 0xa011fd6c) => false,
        (false, (1026, 972), 0xdf741dc0) | (true, (1007, 973), 0x90edade2) => true,
        _ => return None,
    };
    let texts = gallery_labels(lang);
    // Heading span and a clean sample of the rule beyond each heading.
    let spans = [
        (100, 170, 300),
        (365, 268, 655),
        (748, 230, 1000),
        (68, 244, 330),
        (429, 294, 750),
        (882, 78, 978),
    ];
    let rule = if steam { 33 + u32::from(second) } else { 37 };
    let mut base = src.clone();
    if !style.keep_art {
        // Keep the locked row, but remove the entire old underline.
        for p in base.pixels_mut().take(src.width() as usize * 16 * 57) {
            *p = Rgba([0; 4]);
        }
    }
    let mut labels = Vec::new();
    let first = if second { 3 } else { 0 };
    for i in first..first + 3 {
        let (x, width, sample) = spans[i];
        let text = texts[i];
        // Leave room for the Japanese long form, including at 150%.
        let gap = if lang == Language::Japanese {
            [32., 36., 28., 28., 24., 32.][i]
        } else {
            [48., 60., 56., 56., 66., 8.][i]
        };
        let pair = [false, true].map(|hot| {
            if style.keep_art {
                return caption_strip(text, width, gap, hot, steam, fonts, style);
            }
            let mut label = RgbaImage::new(2 * width, 114);
            let ink = if hot {
                Rgba([255, 222, 228, 255])
            } else {
                WHITE
            };
            for (offset, color) in [(1, DARK), (0, ink)] {
                Label::new(
                    text,
                    2 + offset,
                    28 + offset,
                    width as i32 - 4,
                    26,
                    color,
                    true,
                )
                .within_height(46)
                .paint(fonts, &mut label, style);
            }
            label
        });
        for frame in 0..16 {
            let row = frame * 57;
            if style.keep_art {
                // The first kana of BUSTSHOT overhangs the heading on the
                // left. Clear its antialiasing and glow on both sides too.
                clear_caption(
                    &mut base,
                    x - 8..x + width + 8,
                    row + rule,
                    row + 57,
                    (frame > 0).then_some(sample),
                );
            }
        }
        labels.push((x, pair));
    }
    let mut out = imageops::resize(
        &base,
        src.width() * 2,
        src.height() * 2,
        imageops::FilterType::Nearest,
    );
    for (offset, (x, pair)) in labels.into_iter().enumerate() {
        if style.keep_art {
            let index = first + offset;
            lettering::album(&mut out, src, index, x..x + spans[index].1, rule, steam);
        }
        for frame in 0..16 {
            if frame > 0 {
                let cx = [84, 349, 733, 53, 415, 868][first + offset];
                symbols::hover(
                    &mut out,
                    cx,
                    frame * 57 + rule,
                    frame as u8,
                    style.keep_art,
                    steam,
                );
            }
            let y = frame * 57 + if style.keep_art { rule + 1 } else { 0 };
            imageops::overlay(
                &mut out,
                &pair[usize::from(frame > 0)],
                i64::from(x * 2),
                i64::from(y * 2),
            );
        }
    }
    Some(out)
}

pub(super) fn clear_margin(base: &mut RgbaImage, start: u32, end: u32) {
    // The old glyphs sometimes cross the vertical rule at x=10. Repair
    // both sides using the nearby paper colour and keep the line itself.
    for y in start..end {
        let a = base[(7, y)];
        let b = base[(38, y)];
        for x in 8..38 {
            if x == 10 {
                continue;
            }
            base[(x, y)] = Rgba(std::array::from_fn(|c| {
                ((a[c] as u32 * (38 - x) + b[c] as u32 * (x - 7)) / 31) as u8
            }));
        }
    }
}

fn file_heading(
    src: &RgbaImage,
    save: bool,
    lang: Language,
    fonts: &FontFallbackSet,
    style: Settings,
) -> Option<RgbaImage> {
    if src.dimensions() != (1280, 720) {
        return None;
    }
    // The later Meng translation uses the original Japanese background.
    // Detect the bitmap separately from the language of the running game.
    let end = match (save, checksum(src)) {
        (false, 0x9108a525) | (true, 0x5b2a0b53) => 381,
        (false, 0x2bd923fc) | (true, 0xbad0b2bd) => 389,
        (false, 0xcd917d6c) | (true, 0xbdd9c46d) => 450,
        _ => return None,
    };
    let text = match (lang, save) {
        (Language::Japanese, false) => "- データロード -",
        (Language::Japanese, true) => "- データセーブ -",
        (_, false) => "- 存档读取 -",
        (_, true) => "- 存档保存 -",
    };
    let mut base = src.clone();
    clear_margin(&mut base, 224, end);
    let mut out = imageops::resize(&base, 2560, 1440, imageops::FilterType::Nearest);
    fixed::file_page(src, &mut out, save);
    let mut strip = RgbaImage::new(480, 68);
    Label::new(text, 0, 17, 240, 26, WHITE, false)
        .within_height(34)
        .paint(fonts, &mut strip, style);
    imageops::overlay(&mut out, &imageops::rotate90(&strip), 22, 456);
    Some(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    Main(usize, u8),
    Gallery(bool),
    File(bool),
}

impl Page {
    pub(super) fn identify(path: &str) -> Option<Self> {
        let name = path.rsplit(['/', '\\']).next()?;
        if let Some((id, frame)) = main_id(name) {
            Some(Self::Main(id, frame))
        } else if name.eq_ignore_ascii_case("a_top_p1") {
            Some(Self::Gallery(false))
        } else if name.eq_ignore_ascii_case("a_top_p2") {
            Some(Self::Gallery(true))
        } else if name.eq_ignore_ascii_case("slf_load_bg") {
            Some(Self::File(false))
        } else if name.eq_ignore_ascii_case("slf_save_bg") {
            Some(Self::File(true))
        } else {
            None
        }
    }

    pub(super) fn render(
        self,
        src: &RgbaImage,
        lang: Language,
        fonts: &FontFallbackSet,
        style: Settings,
    ) -> Option<RgbaImage> {
        match self {
            Self::Main(id, frame) => main_button((id, frame), src, lang, fonts, style),
            Self::Gallery(second) => gallery(src, second, lang, fonts, style),
            Self::File(save) => file_heading(src, save, lang, fonts, style),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    // A nearest-neighbour enlargement has identical left/right pixels
    // in every source cell, even if the source was already antialiased.
    fn assert_native_edges(
        img: &RgbaImage,
        cols: std::ops::Range<u32>,
        rows: std::ops::Range<u32>,
        name: &str,
    ) {
        let mut edges = 0;
        for y in rows {
            for x in cols.clone() {
                if img[(x * 2, y * 2)] != img[(x * 2 + 1, y * 2)] {
                    edges += 1;
                }
            }
        }
        assert!(edges > 45, "low-resolution heading {name}: {edges}");
    }

    // Supply unmodified title_*.art NVSG entries alongside opt_sheet3.nvsg.
    #[test]
    #[ignore = "requires local title menu fixtures"]
    fn title_frames() {
        let root = PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap());
        let mut game = GameData::default();
        let windir = PathBuf::from(std::env::var_os("WINDIR").unwrap());
        let fonts = ["msyh.ttc", "simkai.ttf"].map(|font| {
            let id = game
                .fontface_manager
                .add_font_file(&windir.join("Fonts").join(font))
                .unwrap();
            game.fontface_manager.get_font_fallback_set(id)
        });
        let mut tested = 0;
        for entry in std::fs::read_dir(root).unwrap().flatten() {
            let dir = entry.path();
            if !dir.join("title_start.art").exists() {
                continue;
            }
            game.vfs.add_loose_file(
                "graph/opt_sheet3",
                std::fs::read(dir.join("opt_sheet3.nvsg")).unwrap(),
            );
            let mut opts = Options::default();
            opts.sync(&game);
            let lang = opts.lang.unwrap();
            let mut preview = RgbaImage::from_pixel(1360, 860, Rgba([47, 34, 56, 255]));
            let style = Settings::default();
            for (index, key) in KEYS.iter().enumerate() {
                let mut first = None;
                let mut first_heading = None;
                let mut heading_start = 0;
                for n in 0..=15 {
                    let name = if n == 0 {
                        format!("title_{key}")
                    } else {
                        format!("title_{key}{n}")
                    };
                    let mut texture = NvsgTexture::new(&name);
                    texture
                        .read_texture(
                            &std::fs::read(dir.join(format!("{name}.art"))).unwrap(),
                            |_| true,
                        )
                        .unwrap();
                    let img = texture.get_texture(0).unwrap();
                    let src = img.as_rgba8().unwrap();
                    let x = u32::from(texture.get_offset_x());
                    let y = u32::from(texture.get_offset_y());
                    let rule = 128 + index as u32 * 100 - y;
                    let id = Page::identify(&name).unwrap();
                    let out = id.render(src, lang, &fonts[0], style).unwrap();
                    assert_eq!(out.dimensions(), (2 * src.width(), 2 * src.height()));
                    assert_native_edges(&out, 0..src.width(), 0..rule, &name);
                    // Keep the rule intact and all rotating petals above it.
                    if n > 0 {
                        for (i, j, p) in src.enumerate_pixels() {
                            if j == rule {
                                assert_eq!(out[(2 * i, 2 * j)], *p, "{name}");
                            }
                        }
                        assert_native_edges(&out, 65..98, rule - 29..rule, &name);
                        for j in 2 * rule + 2..2 * rule + 16 {
                            assert!(
                                (145..196).all(|i| out[(i, j)][3] < 170 || out[(i, j)][1] < 160),
                                "{name}"
                            );
                        }
                    }
                    // Compare full-coverage strokes, ignoring the moving
                    // blossom and the changing crop of the sprite.
                    let heading: Vec<_> = out
                        .enumerate_pixels()
                        .filter(|(i, j, p)| {
                            2 * x + *i >= heading_start && *j < 2 * rule && **p == WHITE
                        })
                        .map(|(i, j, _)| (x * 2 + i, y * 2 + j))
                        .collect();
                    if n == 0 {
                        heading_start = heading.iter().map(|(i, _)| *i).min().unwrap();
                    }
                    assert!(
                        first_heading.get_or_insert_with(|| heading.clone()) == &heading,
                        "unstable heading {name} in {dir:?}"
                    );
                    let label =
                        imageops::crop_imm(&out, 0, (rule + 1) * 2, out.width(), 36).to_image();
                    // Only compare solid glyphs. The pink halo around the
                    // animated blossom changes even below the underline.
                    let ink: Vec<_> = label
                        .enumerate_pixels()
                        .filter(|(_, _, p)| p[1] == 255 && p[3] == 255)
                        .map(|(col, row, _)| (2 * x + col, row))
                        .collect();
                    assert!(!ink.is_empty(), "{name}");
                    assert_eq!(first.get_or_insert_with(|| ink.clone()), &ink, "{name}");
                    if n == 0 || n == 8 {
                        let alt = id.render(src, lang, &fonts[1], style).unwrap();
                        assert_ne!(checksum(&alt), checksum(&out));
                        let large = id
                            .render(
                                src,
                                lang,
                                &fonts[0],
                                Settings {
                                    percent: 150,
                                    ..style
                                },
                            )
                            .unwrap();
                        assert_ne!(checksum(&large), checksum(&out));
                        let plain = id
                            .render(
                                src,
                                lang,
                                &fonts[0],
                                Settings {
                                    keep_art: false,
                                    ..style
                                },
                            )
                            .unwrap();
                        assert_ne!(checksum(&plain), checksum(&out));
                        let shown = if n == 0 { &out } else { &alt };
                        imageops::overlay(
                            &mut preview,
                            shown,
                            i64::from((x - 940) * 2) + if n == 0 { 0 } else { 680 },
                            i64::from((y - 80 - index as u32 * 14) * 2),
                        );
                    }
                    tested += 1;
                }
            }
            if let Some(output) = std::env::var_os("SAKURA_OPTION_PREVIEW") {
                preview
                    .save(PathBuf::from(output).join(format!(
                        "titles-{}.png",
                        entry.file_name().to_string_lossy()
                    )))
                    .unwrap();
            }
        }
        assert!(tested >= 80);
    }
    #[test]
    #[ignore = "requires local title menu fixtures"]
    fn secondary_pages() {
        let root = PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap());
        let mut game = GameData::default();
        let windir = PathBuf::from(std::env::var_os("WINDIR").unwrap());
        let mut count = 0;
        for entry in std::fs::read_dir(root).unwrap().flatten() {
            let dir = entry.path();
            if !dir.join("slf_load_bg.art").exists() {
                continue;
            }
            game.vfs.add_loose_file(
                "graph/opt_sheet3",
                std::fs::read(dir.join("opt_sheet3.nvsg")).unwrap(),
            );
            let mut opts = Options::default();
            let has_gallery = dir.join("a_top_p1.art").exists();
            let mut preview = RgbaImage::from_pixel(
                if has_gallery { 2000 } else { 280 },
                1000,
                Rgba([47, 34, 56, 255]),
            );
            let mut sums = [0; 4];
            for (run, font) in ["msyh.ttc", "simkai.ttf"].iter().enumerate() {
                let id = game
                    .fontface_manager
                    .add_font_file(&windir.join("Fonts").join(font))
                    .unwrap();
                let name = game.fontface_manager.get_font_name(id).unwrap();
                game.fontface_manager.set_system_fontface_id(id);
                game.fontface_manager.set_current_font_name(&name);
                opts.sync(&game);
                for (i, key) in ["slf_load_bg", "slf_save_bg", "a_top_p1", "a_top_p2"]
                    .iter()
                    .enumerate()
                {
                    let path = dir.join(format!("{key}.art"));
                    if i >= 2 && !path.exists() {
                        continue;
                    }
                    let mut texture = NvsgTexture::new(key);
                    texture
                        .read_texture(&std::fs::read(path).unwrap(), |_| true)
                        .unwrap();
                    let img = texture.get_texture(0).unwrap();
                    let src = img.as_rgba8().unwrap();
                    let name = format!("graph/{key}");
                    assert!(affected(&name));
                    let out = opts
                        .render(&name, &img)
                        .unwrap_or_else(|| panic!("{dir:?} {key}"))
                        .into_rgba8();
                    assert_eq!(out.dimensions(), (src.width() * 2, src.height() * 2));
                    let sum = checksum(&out);
                    if run == 1 {
                        assert_ne!(sum, sums[i]);
                    }
                    sums[i] = sum;
                    if i < 2 {
                        for (x, y, p) in src.enumerate_pixels() {
                            let footer = i == 0
                                && (586..705).contains(&y)
                                && ((166..365).contains(&x) || (697..900).contains(&x));
                            let edit = (63..80).contains(&y) && (69..172).contains(&x)
                                || (19..39).contains(&y) && (68..193).contains(&x);
                            let slots = (75..535).contains(&y)
                                && ((193..365).contains(&x) || (728..900).contains(&x));
                            if !footer
                                && !edit
                                && !slots
                                && (x == 10 || x >= 47 || !(10..468).contains(&y))
                            {
                                assert_eq!(*p, out[(2 * x, 2 * y)]);
                            }
                        }
                        if run == i {
                            let side = imageops::crop_imm(&out, 0, 0, 120, 1000);
                            imageops::replace(&mut preview, &*side, 10 + i as i64 * 140, 0);
                        }
                    } else {
                        let rule = if opts.lang == Some(Language::Steam) {
                            33 + i as u32 - 2
                        } else {
                            37
                        };
                        for (x, y, p) in src.enumerate_pixels() {
                            if y >= 912 || (y >= 57 && y % 57 == rule) {
                                assert_eq!(*p, out[(2 * x, 2 * y)]);
                            }
                        }
                        if i == 3 && opts.lang != Some(Language::Steam) {
                            // No remnant of バ to the left of the new caption.
                            assert!(out[(428 * 2, 46 * 2)][3] < 10);
                        }
                        if run == 0 {
                            let plain = Page::identify(&name)
                                .unwrap()
                                .render(
                                    src,
                                    opts.lang.unwrap(),
                                    opts.faces(opts.applied).unwrap(),
                                    Settings {
                                        keep_art: false,
                                        ..opts.applied
                                    },
                                )
                                .unwrap();
                            assert_ne!(sum, checksum(&plain));
                            assert_eq!(
                                &plain.as_raw()[912 * 2 * plain.width() as usize * 4..],
                                &out.as_raw()[912 * 2 * out.width() as usize * 4..]
                            );
                        }
                        let edges: [u32; 4] = if i == 2 {
                            [0, 322, 685, src.width().min(1028)]
                        } else {
                            [0, 362, 774, src.width().min(1009)]
                        };
                        for j in 0..3 {
                            let right = edges[j + 1];
                            let left = edges[j];
                            for row in 0..16 {
                                let top = row * 57;
                                assert_native_edges(&out, left..right, top..top + rule, key);
                            }
                            let width = 2 * (right - left);
                            let y = ((i - 2) * 3 + j) as i64 * 160 + 24;
                            let art =
                                imageops::crop_imm(&out, left * 2, 114 * run as u32, width, 114);
                            imageops::overlay(
                                &mut preview,
                                &*art,
                                1120 - width as i64 + 860 * run as i64,
                                y,
                            );
                        }
                    }
                    count += 1;
                }
            }
            if let Some(output) = std::env::var_os("SAKURA_OPTION_PREVIEW") {
                preview
                    .save(PathBuf::from(output).join(format!(
                        "secondary-{}.png",
                        entry.file_name().to_string_lossy()
                    )))
                    .unwrap();
            }
        }
        assert!(count > 0);
    }
}
