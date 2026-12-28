//! Sakura's OPTION atlas is addressed in 720p pixels by the VM. Only the
//! uploaded image changes. The original image remains the source for hits.
use crate::subsystem::{
    resources::{
        text_manager::{FontFallbackSet, FONTFACE_CURRENT},
        texture::NvsgTexture,
    },
    world::GameData,
};
use image::{DynamicImage, Rgba, RgbaImage};

#[path = "sakura_dialog.rs"]
mod dialog;
#[path = "sakura_fixed.rs"]
mod fixed;
#[path = "sakura_option_help.rs"]
mod help;
#[path = "sakura_option_labels.rs"]
mod labels;
#[path = "sakura_menu_cache.rs"]
mod menu_cache;
#[path = "sakura_menus.rs"]
mod menus;
use labels::Language;
pub(super) use menu_cache::MenuCache;
#[path = "sakura_function.rs"]
mod function;
#[path = "sakura_interface.rs"]
mod interface;
#[path = "sakura_symbols.rs"]
mod symbols;
#[path = "sakura_title.rs"]
mod title;
use interface::{Settings, Tab};

fn load_picture(game: &GameData, path: &str) -> Option<RgbaImage> {
    let mut nvsg = NvsgTexture::new(path);
    nvsg.read_texture(&game.vfs.read_file(path).ok()?, |_| true)
        .ok()?;
    Some(nvsg.get_texture(0).ok()?.into_rgba8())
}
pub(super) fn affected(path: &str) -> bool {
    asset(path).is_some()
        || title::Page::identify(path).is_some()
        || dialog::Sprite::identify(path).is_some()
        || menus::Menu::identify(path).is_some()
}

#[derive(Default)]
pub(super) struct Options {
    font: Option<(i32, String, FontFallbackSet)>,
    background: Option<RgbaImage>,
    lang: Option<Language>,
    fixed: Option<FontFallbackSet>,
    fixed_name: String,
    title: Option<RgbaImage>,
    gallery: Option<std::sync::Arc<fixed::Gallery>>,
    applied: Settings,
    pub(super) tab: Tab,
}

pub(super) fn asset(path: &str) -> Option<&str> {
    let name = path.rsplit(['/', '\\']).next()?;
    name.get(..4)?.eq_ignore_ascii_case("opt_").then_some(name)
}

fn checksum(image: &RgbaImage) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(image.as_raw());
    crc.sum()
}

impl Options {
    pub(super) fn sync(&mut self, game: &GameData) -> bool {
        let fonts = &game.fontface_manager;
        if self.font.is_none() {
            self.tab.init(game);
            let bg = load_picture(game, "graph/opt_sheet3")
                .filter(|img| img.dimensions() == (1280, 720));
            self.lang = bg.as_ref().and_then(|img| labels::sheet(3, checksum(img)));
            self.background = bg.filter(|_| self.lang.is_some());
            if self.lang.is_some() {
                self.title = load_picture(game, "graph/title_continue");
                self.gallery = fixed::Gallery::load(game).map(std::sync::Arc::new);
            }
            let fixed_id = if self.lang == Some(Language::Japanese) {
                None
            } else {
                (0..fonts.get_font_count()).find(|&id| {
                    fonts.get_font_name(id).is_some_and(|n| {
                        ["Microsoft YaHei", "微软雅黑", "msyh.ttc"]
                            .iter()
                            .any(|s| n.eq_ignore_ascii_case(s))
                    })
                })
            };
            self.fixed_name = fixed_id
                .and_then(|id| fonts.get_font_name(id))
                .unwrap_or_else(|| "MS Gothic".to_string());
            self.fixed = Some(fonts.get_font_fallback_set(
                fixed_id.unwrap_or(crate::subsystem::resources::text_manager::FONTFACE_MS_GOTHIC),
            ));
        }
        if self.tab.open() {
            self.tab
                .prepare_page(game, self.background.as_ref(), self.lang);
        }
        // The overlay previews the draft. Rebuild loaded script atlases only
        // on return, even after a series of clicks on the scale buttons.
        let next = self.tab.settings.effective();
        let refresh = !self.tab.open() && self.applied != next;
        if refresh {
            self.applied = next;
        }
        let name = fonts.get_current_font_name();
        let id = fonts.get_system_fontface_id();
        if self
            .font
            .as_ref()
            .is_some_and(|(prev, old, _)| *prev == id && old == name)
        {
            return refresh;
        }
        self.tab.invalidate();
        self.font = Some((
            id,
            name.to_owned(),
            fonts.get_font_fallback_set(FONTFACE_CURRENT),
        ));
        true
    }

    fn faces(&self, settings: Settings) -> Option<&FontFallbackSet> {
        if settings.follow_font {
            Some(&self.font.as_ref()?.2)
        } else {
            self.fixed.as_ref()
        }
    }

    pub(super) fn render(&self, path: &str, src: &DynamicImage) -> Option<DynamicImage> {
        if path
            .rsplit(['/', '\\'])
            .next()?
            .eq_ignore_ascii_case("a_top_s1")
        {
            return self
                .gallery
                .as_ref()?
                .render(src.as_rgba8()?)
                .map(DynamicImage::ImageRgba8);
        }
        if let Some(image) = src.as_rgba8().and_then(|src| fixed::artwork(path, src)) {
            return Some(DynamicImage::ImageRgba8(image));
        }
        let fonts = self.faces(self.applied)?;
        if let Some(page) = title::Page::identify(path) {
            return page
                .render(src.as_rgba8()?, self.lang?, fonts, self.applied)
                .map(DynamicImage::ImageRgba8);
        }
        if let Some(sprite) = dialog::Sprite::identify(path) {
            return sprite
                .render(src.as_rgba8()?, self.lang?, fonts, self.applied)
                .map(DynamicImage::ImageRgba8);
        }
        if let Some(menu) = menus::Menu::identify(path) {
            return menu
                .render(src.as_rgba8()?, self.lang?, fonts, self.applied)
                .map(DynamicImage::ImageRgba8);
        }
        let name = asset(path)?.to_ascii_lowercase();
        let src = src.as_rgba8()?;
        let crc = checksum(src);
        let mut items = Vec::new();
        let mut meters = Vec::new();
        let mut subtitle = None;
        let base = match src.dimensions() {
            (1280, 720) if name.starts_with("opt_sheet") => {
                let page = name.strip_prefix("opt_sheet")?.parse::<usize>().ok()?;
                let lang = labels::sheet(page, crc)?;
                let mut img = src.clone();
                let markers = sheet(&mut img, self.background.as_ref(), page, lang, &mut items);
                meter_labels(&mut img, self.background.as_ref(), page, &mut meters);
                subtitle = Some((lang, markers));
                img
            }
            (1230, 744) if name == "opt_parts" => {
                let lang = labels::buttons(crc)?;
                let mut img = src.clone();
                buttons(&mut img, lang, &mut items);
                img
            }
            (1080, 660) => {
                let sheet = labels::portraits(&name, crc)?;
                let mut out = fixed::double(src);
                portraits(src, &mut out, sheet, fonts, self.applied);
                return Some(DynamicImage::ImageRgba8(out));
            }
            (w, h) => {
                help::layout(&name, crc, w, h, self.lang, &mut items)?;
                RgbaImage::new(w, h)
            }
        };
        // A 2x atlas keeps the script's normalized UVs. Isolate adjacent
        // controls when expanding the original art, then rasterize at 2x.
        let mut out = fixed::double(&base);
        if subtitle.is_some() {
            fixed::options(src, &mut out, name == "opt_sheet3");
        }
        if name == "opt_parts" {
            symbols::paint_header(&mut out, false);
            symbols::speakers(&mut out);
            fixed::checks(&mut out);
            fixed::font_scroll(&mut out);
            // The VM assembles every percentage and speed from ten
            // individual 11x15 digit sprites. Never cross a cell boundary.
            for y in 1128..1158 {
                for x in 994..1214 {
                    out[(x, y)] = Rgba([0; 4]);
                }
            }
            for (i, digit) in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
                .into_iter()
                .enumerate()
            {
                meters.push(
                    Label::new(digit, 497 + i as i32 * 11, 571, 11, 12, WHITE, true)
                        .within_height(12),
                );
            }
        }
        // Keep the scale markings legible and the same height as the
        // numeric strip, even for oversized or condensed interface fonts.
        let meter_style = Settings {
            percent: 100,
            fit: true,
            ..self.applied
        };
        for meter in meters {
            meter.paint(fonts, &mut out, meter_style);
        }
        for item in items {
            item.paint(fonts, &mut out, self.applied);
        }
        if let Some((lang, markers)) = subtitle {
            for (x, y) in markers {
                symbols::blossom(&mut out, x, y);
            }
            paint_subtitle(&mut out, lang, fonts, self.applied);
        }
        Some(DynamicImage::ImageRgba8(out))
    }
}

fn paint_subtitle(out: &mut RgbaImage, lang: Language, fonts: &FontFallbackSet, style: Settings) {
    let text = if lang == Language::Japanese {
        "- 環境設定 -"
    } else {
        "- 环境设置 -"
    };
    let mut strip = RgbaImage::new(332, 52);
    Label::new(text, 0, 13, 166, 24, WHITE, true)
        .within_height(26)
        .paint(fonts, &mut strip, style);
    image::imageops::overlay(out, &image::imageops::rotate90(&strip), 22, 390);
}

const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);
const DARK: Rgba<u8> = Rgba([48, 31, 25, 255]);
const PEACH: Rgba<u8> = Rgba([236, 204, 172, 255]);

struct Label {
    text: &'static str,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    max_height: i32,
    color: Rgba<u8>,
    center: bool,
}

impl Label {
    // y is the middle of the allocation, not the font baseline.
    fn new(
        text: &'static str,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        color: Rgba<u8>,
        center: bool,
    ) -> Self {
        Self {
            text,
            x,
            y,
            width,
            height,
            max_height: height,
            color,
            center,
        }
    }

    // Base size and actual free space differ, e.g. 16px text on a
    // 30px button versus an 11px name inside a 12px portrait strip.
    fn within_height(mut self, pixels: i32) -> Self {
        self.max_height = pixels;
        self
    }

    fn paint(&self, fonts: &FontFallbackSet, image: &mut RgbaImage, style: Settings) {
        self.styled(fonts, image, style, self.text);
    }

    fn styled(&self, fonts: &FontFallbackSet, image: &mut RgbaImage, style: Settings, text: &str) {
        self.draw(fonts, image, style, text, 0.);
    }

    fn draw(
        &self,
        fonts: &FontFallbackSet,
        image: &mut RgbaImage,
        style: Settings,
        text: &str,
        gap: f32,
    ) {
        use image::Pixel;
        // Work at atlas resolution so adjacent 5% steps remain distinct.
        let height = ((self.height * 2) as f32 * style.percent as f32 / 100.)
            .round()
            .clamp(1., (self.max_height * 2) as f32) as i32;
        let mut size = height as f32 * 1.2;
        let caption_face = if style.fallback && gap > 0. {
            fonts.caption_face(text)
        } else {
            None
        };
        let glyphs: Vec<_> = text
            .chars()
            .map(|c| {
                (
                    if style.fallback {
                        caption_face.unwrap_or_else(|| fonts.for_char(c))
                    } else {
                        fonts.primary()
                    },
                    c,
                )
            })
            .collect();
        if glyphs.is_empty() {
            return;
        }
        // Use ink bounds, not just advances: italic faces can overhang both ends.
        let measure = |size| {
            let mut pen = 0.0f32;
            let (mut l, mut t, mut r, mut b) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
            for &(font, ch) in &glyphs {
                let m = font.metrics(ch, size);
                if m.width > 0 && m.height > 0 {
                    let a = pen.round() as i32 + m.xmin;
                    l = l.min(a);
                    r = r.max(a + m.width as i32);
                    t = t.min(-m.ymin - m.height as i32);
                    b = b.max(-m.ymin);
                }
                pen += m.advance_width + gap;
            }
            (l, t, r, b)
        };
        let mut bounds = measure(size);
        for pass in 0..8 {
            let (l, t, r, b) = bounds;
            if l >= r || t >= b {
                return;
            }
            let mut ratio = height as f32 / (b - t) as f32;
            if style.fit {
                ratio = ratio.min(2.0 * self.width as f32 / (r - l) as f32);
            }
            // Allow one enlargement for fonts with small ink bounds. After
            // that only shrink: rounded advances can otherwise oscillate
            // between a clipped last glyph and a slightly narrower fit.
            if ratio >= 1. && (pass > 0 || ratio <= 1.03) {
                break;
            }
            let correction = if ratio < 1. { 0.25 } else { 0. };
            size = (size * ratio - correction).clamp(0.5, height as f32 * 2.);
            bounds = measure(size);
        }
        let (l, t, r, b) = bounds;
        if l >= r || t >= b {
            return;
        }
        let start = 2 * self.x - l
            + if self.center {
                (2 * self.width - r + l) / 2
            } else {
                0
            };
        let top = 2 * self.y - height / 2;
        let baseline = top + (height - (b - t)) / 2 - t;
        let mut pen = 0.0f32;
        for (font, ch) in glyphs {
            let (m, alpha) = font.rasterize(ch, size);
            let x = start + pen.round() as i32 + m.xmin;
            let y = baseline - m.ymin - m.height as i32;
            for (i, a) in alpha.into_iter().enumerate() {
                if a == 0 {
                    continue;
                }
                let px = x + (i % m.width) as i32;
                let py = y + (i / m.width) as i32;
                if (self.x * 2..(self.x + self.width) * 2).contains(&px)
                    && (top..top + height).contains(&py)
                    && py >= 0
                    && py < image.height() as i32
                    && px >= 0
                    && px < image.width() as i32
                {
                    let mut ink = self.color;
                    ink[3] = a;
                    image.get_pixel_mut(px as u32, py as u32).blend(&ink);
                }
            }
            pen += m.advance_width + gap;
        }
    }
}

// Where every page has text at the same location, repair only bright
// strokes and their antialiased fringe using the background above and below.
fn clear(img: &mut RgbaImage, donor: Option<&RgbaImage>, x: u32, y: u32, w: u32, h: u32) {
    let before = image::imageops::crop_imm(img, x - 2, y - h - 2, w + 4, 2 * h + 5).to_image();
    for i in x..x + w {
        let top = img[(i, y - h - 1)];
        let bottom = img[(i, y + h + 1)];
        for j in y - h..=y + h {
            if let Some(bg) = donor {
                img[(i, j)] = bg[(i, j)];
            } else if (i - x..=i - x + 4)
                .any(|u| (j + h - y..=j + h - y + 4).any(|v| before[(u, v)][2] > 160))
            {
                let offset = j + h - y + 1;
                let span = 2 * h + 2;
                img[(i, j)] = Rgba(std::array::from_fn(|c| {
                    ((top[c] as u32 * (span - offset) + bottom[c] as u32 * offset) / span) as u8
                }));
            }
        }
    }
}

fn sheet(
    img: &mut RgbaImage,
    bg: Option<&RgbaImage>,
    page: usize,
    lang: Language,
    items: &mut Vec<Label>,
) -> Vec<(u32, u32)> {
    // The overhead wires run diagonally behind the heading. Sample along
    // that direction, staying clear of the dotted rule on scanline 90.
    for j in 59..89 {
        let t = j - 58;
        for i in 474..806 {
            let a = img[(i - (t * 3 + 2) / 4, 58)];
            let b = img[(i + ((31 - t) * 3 + 2) / 4, 89)];
            img[(i, j)] = Rgba(std::array::from_fn(|c| {
                ((a[c] as u32 * (31 - t) + b[c] as u32 * t) / 31) as u8
            }));
        }
    }
    items.push(Label::new(lang.title(page), 455, 74, 370, 23, WHITE, true).within_height(28));
    // Mirror the strip next to the old vertical subtitle. Keep the
    // white frame on x=10 and avoid sampling the divider at x=60.
    for j in 190..365 {
        for i in 11..37 {
            img[(i, j)] = img[(37 + (36 - i) * 21 / 25, j)];
        }
    }
    for j in 577..603 {
        for i in 77..133 {
            img[(i, j)] = WHITE;
        }
    }
    items.push(Label::new("HELP", 78, 590, 54, 13, DARK, true).within_height(22));
    let mut markers = Vec::new();
    let mut caption =
        |text, x: i32, y: i32, w: i32, size: i32| {
            let donor = if page != 3 && y < 445 { bg } else { None };
            // The voice sheet starts the first label one pixel farther left.
            // Its marker is aligned with the other sheets, at x=85.
            if size == 17 {
                let cx = (x as u32 - 9).max(85);
                clear(img, donor, cx - 9, y as u32, 18, 8);
                markers.push((cx, y as u32));
            }
            clear(
                img,
                donor,
                x as u32,
                y as u32,
                w as u32,
                if size == 15 { 10 } else { 11 },
            );
            items.push(
                Label::new(text, x + 1, y, w - 3, size, WHITE, false)
                    .within_height(if size == 15 { 18 } else { 20 }),
            );
        };
    if page == 3 {
        let [left, right] = lang.voice();
        caption(left, 93, 470, 362, 17);
        caption(right, 884, 470, 366, 17);
    } else {
        for (i, &s) in lang.rows(page).iter().enumerate() {
            if s.is_empty() {
                continue;
            }
            let x = [94, 489, 884][i / 6];
            caption(s, x, 115 + 75 * (i % 6) as i32, 366, 17);
        }
        if page == 1 {
            for (i, &s) in lang.confirms().iter().enumerate() {
                caption(s, 918, 366 + 29 * i as i32, 247, 15);
            }
        }
    }
    markers
}

// The tiny legends and units live on the static sheets, separate from the
// moving bars, speaker states and digit strip. y is the last tick row.
fn meter_labels(img: &mut RgbaImage, bg: Option<&RgbaImage>, page: usize, items: &mut Vec<Label>) {
    let mut row = |x: u32, y: u32, speed: bool| {
        let donor = if y < 445 { bg } else { None };
        let (low, high) = if speed {
            ("SLOW", "FAST")
        } else {
            ("MUTE", "MAX")
        };
        for (text, offset) in [(low, 0), (high, 309)] {
            let left = x + offset;
            clear(img, donor, left - 1, y + 7, 34, 5);
            items.push(
                Label::new(text, left as i32, y as i32 + 7, 31, 8, WHITE, true).within_height(9),
            );
        }
        let (text, left, width, h) = if speed {
            ("spd", x + 360, 29, 9)
        } else {
            ("%", x + 373, 16, 7)
        };
        clear(img, donor, left, y - 5, width, h);
        items.push(
            Label::new(
                text,
                left as i32,
                y as i32 - 5,
                width as i32,
                12,
                WHITE,
                true,
            )
            .within_height(13),
        );
    };
    match page {
        2 => {
            for i in 0..6 {
                row(76, 164 + 75 * i, false);
                if i < 3 {
                    row(471, 164 + 75 * i, true);
                }
            }
        }
        3 => row(866, 529, false),
        _ => {}
    }
}

fn buttons(img: &mut RgbaImage, lang: Language, items: &mut Vec<Label>) {
    // Rows of three states: inactive, hover, selected. Labels share the
    // sheet with glyphs, icons, meter bars and the font picker frame.
    // A short caption leaves the complete flower to its right. Reuse this
    // clean tile for the different button widths instead of erasing strokes
    // from the pattern (the original letters also change the alpha channel).
    let flower = image::imageops::crop_imm(img, 106, 149, 80, 28).to_image();
    let mut group = |x: u32, y: u32, w: u32, h: u32, icon: u32, label: &'static str| {
        if label.is_empty() {
            return;
        }
        for state in 0..3 {
            let x = x + w * state;
            let left = x + icon.max(2);
            let right = x + w - 2;
            let color = if state == 0 { WHITE } else { DARK };
            for j in y + 1..y + h - 1 {
                let fill = if state == 0 && h == 28 {
                    img[(x + 2, y + 2)]
                } else {
                    img[(x + w - 4, j)]
                };
                for i in left..right {
                    let dx = i - x
                        + match w {
                            93 => 74,
                            125 => 50,
                            150 => 20,
                            _ => 0,
                        };
                    let pixel = if state == 0 && h == 28 && (111..186).contains(&dx) {
                        let mut petal = flower[(dx - 106, j - y)];
                        if petal[3] > flower[(79, 10)][3] {
                            petal = fill;
                        }
                        petal[3] = fill[3];
                        petal
                    } else {
                        fill
                    };
                    img[(i, j)] = pixel;
                }
            }
            let pad = if icon > 0 { 0 } else { 3 };
            items.push(
                Label::new(
                    label,
                    (left + pad) as i32,
                    (y + h / 2) as i32,
                    (right - left - 2 * pad) as i32,
                    if h == 20 { 14 } else { 16 },
                    color,
                    true,
                )
                .within_height(h as i32 - 4),
            );
        }
    };
    let tabs = lang.tabs();
    for ((x, y, width, icon, _), label) in symbols::HEADER
        .into_iter()
        .zip([tabs[0], tabs[1], tabs[2], "SAVE", "LOAD", "EXIT"])
    {
        group(x, y, width, 20, icon, label);
    }
    group(0, 60, 150, 28, 0, lang.reset());
    let rows = lang.controls();
    let mut n = 0;
    for (row, width) in [
        125, 190, 190, 93, 125, 190, 125, 93, 125, 190, 190, 190, 190,
    ]
    .into_iter()
    .enumerate()
    {
        for col in 0..(380 / width) {
            group(col * 3 * width, 89 + row as u32 * 30, width, 28, 0, rows[n]);
            n += 1;
        }
    }
    for y in 505..534 {
        for x in 344..667 {
            img[(x, y)] = Rgba([0; 4]);
        }
    }
    items.push(
        Label::new("The volume cannot be set", 346, 520, 320, 19, WHITE, true).within_height(26),
    );
    // The inactive picker's other states are separated by a name field.
    let inactive = img[(286, 540)];
    // The idle picker has its own lighter blossom. Use the clean donor's
    // coverage and the picker's palette to recover areas below old glyphs.
    let petal = img[(330, 539)];
    let floor = flower[(4, 10)][0] as f32;
    let range = (flower[(22, 10)][0] as f32 - floor).max(1.);
    for (x, fill, ink) in [
        (285, inactive, WHITE),
        (670, PEACH, DARK),
        (770, WHITE, DARK),
    ] {
        // Match the other idle options' full-width rules, with a clean
        // solid fill for hover/selection. Do not touch the name field.
        for y in 534..564 {
            for i in x..x + 100 {
                let dx = i - x;
                img[(i, y)] = if x == 285 && matches!(y, 534 | 563) {
                    WHITE
                } else if x == 285 && (27..100).contains(&dx) {
                    let sample = flower[(dx - 27, (y - 534).saturating_sub(2).min(27))];
                    let t = ((sample[0] as f32 - floor) / range).clamp(0., 1.);
                    let mut pixel = fill;
                    for k in 0..3 {
                        pixel[k] = (fill[k] as f32 * (1. - t) + petal[k] as f32 * t).round() as u8;
                    }
                    pixel
                } else {
                    fill
                };
            }
        }
        items.push(
            Label::new(lang.picker(), x as i32 + 2, 549, 96, 15, ink, true).within_height(24),
        );
    }
}

fn portraits(
    src: &RgbaImage,
    out: &mut RgbaImage,
    sheet: labels::Portraits,
    fonts: &FontFallbackSet,
    style: Settings,
) {
    for row in 0..4 {
        for col in 0..8 {
            let Some(name) = sheet.caption(row, col) else {
                continue;
            };
            let x = (col * 135) as u32;
            let y = (row * 165 + 153) as u32;
            fixed::picture(src, out, (x, y - 153, 135, 153));
            let color = if row % 2 == 0 && col % 2 == 1 {
                PEACH
            } else {
                WHITE
            };
            if name == "???" {
                fixed::anonymous_caption(out, x, y, color);
                continue;
            }
            let extra = if sheet.lang == Some(Language::Meng) {
                1
            } else {
                4
            };
            let half = (name.chars().count() as u32 * 7 + extra).clamp(22, 57);
            fixed::portrait_strip(out, x, y, half);
            Label::new(
                name,
                (x + 68 - half) as i32,
                (y + 6) as i32,
                half as i32 * 2 - 1,
                11,
                color,
                true,
            )
            .within_height(12)
            .paint(fonts, out, style);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subsystem::resources::text_manager::FONTFACE_MS_MINCHO;

    #[test]
    fn portrait_names_respect_locked_and_anonymous_states() {
        for (name, crc) in [
            ("opt_m_pts1", 0x2a3e957d),
            ("opt_m_pts1", 0xb8018d64),
            ("opt_m_pts1", 0xbc828023),
            ("opt_s_pts2", 0x83ab34da),
            ("opt_s_pts2", 0x6db794fb),
            ("opt_s_pts2", 0x08f60583),
        ] {
            let sheet = labels::portraits(name, crc).unwrap();
            for row in 0..4 {
                for col in 0..8 {
                    let text = sheet.caption(row, col);
                    if name == "opt_s_pts2" && row >= 2 && col >= 2 {
                        assert_eq!(text, None);
                    } else {
                        assert_eq!(text.unwrap() == "???", row % 2 == 1 && col % 2 == 1);
                    }
                }
            }
        }
        let anon = labels::portraits("opt_o_pts2", 0x11554510).unwrap();
        assert_eq!(anon.caption(0, 0), Some("???"));
        assert_eq!(anon.caption(2, 2), Some("其他男性"));
        assert_eq!(anon.caption(2, 4), Some("其他女性"));
        assert_eq!(anon.caption(3, 5), Some("???"));
        assert_eq!(anon.caption(3, 6), None);
        assert!(labels::portraits("opt_m_pts2", 0).is_none());
    }

    #[test]
    fn portrait_strip_removes_wide_original_ink_but_keeps_the_rules() {
        let mut out = RgbaImage::new(270, 24);
        for y in 0..24 {
            for x in 60..210 {
                out[(x, y)] = WHITE;
            }
            if y >= 10 {
                out[(15, y)] = PEACH;
                out[(254, y)] = PEACH;
            }
        }
        fixed::portrait_strip(&mut out, 0, 0, 32);
        for y in 0..24 {
            for x in 16..254 {
                let rule = y >= 10 && !(70..200).contains(&x);
                assert_eq!(out[(x, y)], if rule { PEACH } else { Rgba([0; 4]) });
            }
        }
    }

    #[test]
    fn meter_labels_stay_clear_of_ticks_and_neighbors() {
        for (page, count) in [(1, 0), (2, 27), (3, 3)] {
            let mut sheet = RgbaImage::from_pixel(1280, 720, WHITE);
            let bg = RgbaImage::new(1280, 720);
            let mut items = vec![];
            meter_labels(&mut sheet, Some(&bg), page, &mut items);
            assert_eq!(items.len(), count);
            for item in &items {
                assert!(item.x >= 0 && item.x + item.width <= 1280);
            }
            for i in 0..6 {
                for x in 76..415 {
                    assert_eq!(sheet[(x, 164 + 75 * i)], WHITE);
                }
            }
        }
    }

    #[test]
    fn follows_selection_and_ignores_unrecognized_art() {
        let mut game = GameData::default();
        let mut opt = Options::default();
        assert!(opt.sync(&game));
        assert!(!opt.sync(&game));
        let mut img = RgbaImage::new(480, 60);
        let label = Label::new("メッセージの設定", 1, 15, 230, 18, WHITE, false);
        label.paint(&opt.font.as_ref().unwrap().2, &mut img, Settings::default());
        assert!(img.pixels().any(|p| p[3] != 0));
        game.fontface_manager
            .set_system_fontface_id(FONTFACE_MS_MINCHO);
        game.fontface_manager.set_current_font_name("MS Mincho");
        assert!(opt.sync(&game));
        let mut other = RgbaImage::new(480, 60);
        label.paint(
            &opt.font.as_ref().unwrap().2,
            &mut other,
            Settings::default(),
        );
        assert_ne!(checksum(&img), checksum(&other));
        assert!(opt
            .render("graph/opt_sheet1", &DynamicImage::new_rgba8(1280, 720))
            .is_none());
        assert!(opt
            .render("graph/title", &DynamicImage::new_rgba8(1280, 720))
            .is_none());
    }

    #[test]
    fn fit_shrinks_long_labels_and_never_paints_into_the_next_button() {
        let game = GameData::default();
        let faces = game
            .fontface_manager
            .get_font_fallback_set(FONTFACE_CURRENT);
        let paint = |fit| {
            let mut img = RgbaImage::new(240, 80);
            let style = Settings {
                fit,
                percent: 150,
                ..Settings::default()
            };
            Label::new("Automatic settings", 10, 20, 90, 16, WHITE, true)
                .within_height(24)
                .paint(&faces, &mut img, style);
            let mut min_y = 80;
            let mut max_y = 0;
            for (x, y, p) in img.enumerate_pixels() {
                if p[3] == 0 {
                    continue;
                }
                assert!((20..200).contains(&x) && (16..64).contains(&y));
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
            assert!(max_y > min_y);
            max_y - min_y + 1
        };
        assert!(paint(true) < paint(false));
    }

    #[test]
    fn preview_uses_full_scale_while_short_buttons_stop_at_their_edges() {
        let game = GameData::default();
        let faces = game
            .fontface_manager
            .get_font_fallback_set(FONTFACE_CURRENT);
        let height = |percent, limit| {
            let mut img = RgbaImage::new(400, 100);
            Label::new("Aa", 0, 25, 200, 22, WHITE, true)
                .within_height(limit)
                .paint(
                    &faces,
                    &mut img,
                    Settings {
                        percent,
                        ..Settings::default()
                    },
                );
            let rows: Vec<_> = img
                .rows()
                .enumerate()
                .filter_map(|(y, mut row)| row.any(|p| p[3] != 0).then_some(y))
                .collect();
            rows.last().unwrap() - rows.first().unwrap() + 1
        };
        assert!(height(70, 48) < height(100, 48));
        assert!(height(125, 48) < height(150, 48));
        assert!(height(150, 24) <= 48);
    }

    #[test]
    #[ignore = "requires Windows Arial and Microsoft YaHei"]
    fn fallback_fills_only_missing_glyphs() {
        let mut game = GameData::default();
        let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts");
        game.fontface_manager
            .add_font_file(&dir.join("msyh.ttc"))
            .unwrap();
        let latin = game
            .fontface_manager
            .add_font_file(&dir.join("arial.ttf"))
            .unwrap();
        let faces = game.fontface_manager.get_font_fallback_set(latin);
        assert!(!faces.primary().has_glyph('樱'));
        assert!(faces.for_char('樱').has_glyph('樱'));
        let render = |text, fallback| {
            let mut img = RgbaImage::new(420, 60);
            let style = Settings {
                fallback,
                ..Settings::default()
            };
            Label::new(text, 1, 15, 208, 18, WHITE, true).paint(&faces, &mut img, style);
            checksum(&img)
        };
        assert_eq!(render("Aa 123", true), render("Aa 123", false));
        assert_ne!(render("樱花", true), render("樱花", false));
    }

    #[test]
    fn picker_draws_both_rules_without_touching_the_name_field() {
        let mut img = RgbaImage::from_pixel(1230, 744, WHITE);
        let paper = Rgba([41, 24, 16, 77]);
        img[(286, 540)] = paper;
        img[(110, 159)] = paper;
        img[(128, 159)] = WHITE;
        img[(330, 539)] = Rgba([255, 255, 255, 77]);
        buttons(&mut img, Language::Meng, &mut Vec::new());
        for y in 534..564 {
            if matches!(y, 534 | 563) {
                assert!((285..385).all(|x| img[(x, y)] == WHITE));
            } else {
                assert!((285..385).all(|x| img[(x, y)][3] == paper[3]));
                assert_eq!(img[(286, y)], paper);
            }
            assert_eq!(img[(670, y)], PEACH);
            assert_eq!(img[(770, y)], WHITE);
            assert_eq!(img[(284, y)], WHITE);
            assert_eq!(img[(385, y)], WHITE);
        }
        assert_eq!(img[(334, 546)], Rgba([255, 255, 255, 77]));
    }

    #[test]
    #[ignore = "requires local OPTION fixtures"]
    fn font_picker_only_hits_the_thumb() {
        use crate::subsystem::resources::prim::PrimType;
        let root = std::path::PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap());
        let mut game = GameData::default();
        let motion = &mut game.motion_manager;
        let pm = &mut motion.prim_manager;
        pm.prim_init_with_type(0, PrimType::PrimTypeGroup);
        pm.prim_set_draw(0, 1);
        pm.prim_init_with_type(1, PrimType::PrimTypeSprt);
        pm.set_prim_group_in(0, 1);
        pm.prim_set_texture_id(1, 1);
        pm.prim_set_pos(1, 0, 0);
        pm.prim_add_attr(1, 1);
        let mut checked = false;
        for dir in std::fs::read_dir(root).unwrap().flatten() {
            let path = dir.path().join("opt_parts.nvsg");
            if !path.is_file() {
                continue;
            }
            motion
                .load_graph(1, "graph/opt_parts", std::fs::read(path).unwrap())
                .unwrap();
            checked = true;
            for (u, v, w, h, enabled) in [
                (307, 564, 30, 30, false),
                (337, 564, 30, 30, false),
                (307, 594, 30, 30, false),
                (337, 594, 30, 30, false),
                (367, 564, 20, 32, true),
                (387, 564, 20, 32, true),
                (285, 534, 100, 30, true),
            ] {
                motion.prim_manager.prim_set_uv(1, u, v);
                motion.prim_manager.prim_set_size(1, w, h);
                assert_eq!(
                    motion.prim_hit(1, true, true, w / 2, h / 2),
                    enabled,
                    "{u},{v}"
                );
            }
        }
        assert!(checked, "missing opt_parts.nvsg");
    }

    #[test]
    fn all_button_states_fit_and_absent_controls_stay_absent() {
        for lang in [
            Language::Meng,
            Language::Japanese,
            Language::Steam,
            Language::Official,
        ] {
            let mut img = RgbaImage::new(1230, 744);
            let mut labels = vec![];
            buttons(&mut img, lang, &mut labels);
            assert_eq!(
                labels.len(),
                if lang == Language::Steam { 124 } else { 127 }
            );
            for label in labels {
                assert!(label.x >= 0 && label.x + label.width <= 1230);
                assert!(label.y * 2 >= label.max_height && label.y * 2 + label.max_height <= 1488);
            }
        }
    }

    // SAKURA_OPTION_FIXTURES contains subdirectories of unmodified NVSG
    // entries, named opt_sheet1.nvsg etc. Put a full set in subdirectory 0.
    // SAKURA_OPTION_PREVIEW optionally names a separate output directory.
    #[test]
    #[ignore = "requires local OPTION fixtures and GPU"]
    fn options_gpu_eviction_and_refresh() {
        let root =
            std::path::PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap()).join("0");
        let mut game = GameData::default();
        let mut files = vec!["opt_sheet1.nvsg", "opt_parts.nvsg", "opt_sheet3.nvsg"];
        files.extend(
            [
                "fc_qsave_1.art",
                "prompt2.art",
                "fc_wincls_1.art",
                "fc_qsave_help.art",
                "fc_lock_1.art",
                "menu_bg.art",
                "menu_undo_mes.art",
                "menu_yes_2.art",
                "title_continue.art",
                "a_top_p1.art",
                "a_top_p2.art",
                "a_top_s1.art",
                "slf_load_bg.art",
                "slf_save_bg.art",
                "slf_prt_sheet.art",
                "a_mas_p1.art",
                "a_cg_s1.art",
                "a_mem_s1.art",
                "a_mov_s1.art",
                "a_snd_s1.art",
                "a_bus_s1.art",
                "a_bu_cp1.art",
                "a_cg_p3.art",
                "a_cg_cp1.art",
                "a_snd_cp1.art",
                "a_sndt_002.art",
                "bl_megaphon.art",
                "bl_megaphon2.art",
                "bl_mask.art",
                "bl_char.art",
                "bl_sam.art",
                "opt_o_pts1.nvsg",
            ]
            .into_iter()
            .filter(|f| root.join(f).exists()),
        );
        for (slot, file) in files.iter().enumerate() {
            let name = file.split_once('.').unwrap().0;
            let path = format!("graph/{name}");
            let bytes = std::fs::read(root.join(file)).unwrap();
            game.vfs.add_loose_file(&path, bytes.clone());
            game.motion_manager
                .load_graph(slot as u16, &path, bytes)
                .unwrap();
        }
        for name in ["title_bg1_a", "title_logo1"] {
            game.vfs.add_loose_file(
                &format!("graph/{name}"),
                std::fs::read(root.join(format!("{name}.art"))).unwrap(),
            );
        }
        let dims = (1280, 720);
        let res = super::super::offscreen_resources((2560, 1440));
        let mut renderer = super::super::GpuPrimRenderer::new(res.clone(), dims);
        renderer.sync_options_font(&game);
        assert!(renderer.options.background.is_some());
        for run in 0..2 {
            game.motion_manager
                .restore_evicted_cpu_pixels(&game.vfs, |id, gen| {
                    renderer.is_graph_uploaded(id, gen)
                });
            for id in 0..files.len() {
                let g = &game.motion_manager.graphs()[id];
                renderer.upload_graph_if_needed(&res, id as u16, g);
                let size = renderer.graph_cache[&(id as u16)].texture.size();
                assert_eq!(size, (g.get_width() as u32 * 2, g.get_height() as u32 * 2));
            }
            game.motion_manager
                .evict_uploaded_cpu_pixels(|id, gen| renderer.is_graph_uploaded(id, gen));
            let g = &game.motion_manager.graphs()[0];
            assert!(g.is_cpu_evicted());
            assert_eq!(renderer.graph_pixel_size(0, g), dims);
            renderer.sync_options_font(&game);
            assert_eq!(renderer.graph_cache.len(), files.len());
            game.fontface_manager.set_current_font_name("MS Mincho");
            game.fontface_manager
                .set_system_fontface_id(FONTFACE_MS_MINCHO);
            renderer.sync_options_font(&game);
            if run == 0 {
                // Fixed artwork remains resident across a font change.
                for (slot, file) in files.iter().enumerate() {
                    let fixed = file == &"a_top_s1.art"
                        || file.starts_with("bl_")
                        || file == &"prompt2.art"
                        || file == &"fc_wincls_1.art"
                        || file.starts_with("a_sndt_")
                        || file.starts_with("a_snd_cp")
                        || file.starts_with("a_cg_cp");
                    assert_eq!(
                        renderer.graph_cache.contains_key(&(slot as u16)),
                        fixed,
                        "{file}"
                    );
                }
            }
        }
        res.device.poll(wgpu::Maintain::Wait);
    }

    // Optional local regression with unmodified NVSG entries. No game art in the repo.
    #[test]
    #[ignore = "requires local OPTION fixtures"]
    fn render_settings_assets() {
        let root = std::path::PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap());
        let mut game = GameData::default();
        let mut opt = Options::default();
        let mut previous = std::collections::HashMap::new();
        for (run, font) in ["msyh.ttc", "simkai.ttf"].into_iter().enumerate() {
            let path = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap())
                .join("Fonts")
                .join(font);
            let id = game.fontface_manager.add_font_file(&path).unwrap();
            let name = game.fontface_manager.get_font_name(id).unwrap();
            game.fontface_manager.set_system_fontface_id(id);
            game.fontface_manager.set_current_font_name(&name);
            assert!(opt.sync(&game));
            for dir in std::fs::read_dir(&root)
                .unwrap()
                .flatten()
                .filter(|e| e.path().is_dir())
            {
                let read = |path: &std::path::Path| {
                    let mut nvsg = NvsgTexture::new("");
                    nvsg.read_texture(&std::fs::read(path).unwrap(), |_| true)
                        .unwrap();
                    nvsg.get_texture(0).unwrap()
                };
                let donor = dir.path().join("opt_sheet3.nvsg");
                opt.background = donor.exists().then(|| read(&donor).into_rgba8());
                opt.lang = opt
                    .background
                    .as_ref()
                    .and_then(|img| labels::sheet(3, checksum(img)));
                for entry in std::fs::read_dir(dir.path()).unwrap().flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("nvsg") {
                        continue;
                    }
                    let name = path.file_stem().unwrap().to_str().unwrap();
                    if name == "opt_parts_W" {
                        continue;
                    }
                    let img = read(&path);
                    let out = opt
                        .render(&format!("graph/{name}"), &img)
                        .unwrap_or_else(|| panic!("{path:?}"));
                    assert_eq!(
                        (out.width(), out.height()),
                        (img.width() * 2, img.height() * 2)
                    );
                    let sum = checksum(out.as_rgba8().unwrap());
                    if run == 0 {
                        previous.insert(path.clone(), sum);
                    } else {
                        if matches!(name, "opt_o_pts1" | "opt_v_pts1" | "opt_v_pts2") {
                            assert_eq!(sum, previous[&path], "{path:?}");
                        } else {
                            assert_ne!(sum, previous[&path], "{path:?}");
                        }
                    }
                    if let Some(output) = std::env::var_os("SAKURA_OPTION_PREVIEW") {
                        out.save(std::path::PathBuf::from(output).join(format!(
                            "{}-{run}-{name}.png",
                            dir.file_name().to_string_lossy()
                        )))
                        .unwrap();
                    }
                }
            }
            assert!(!previous.is_empty());
        }
    }
}
