//! Save/load actions and album controls share sheets with slot glyphs, icons,
//! portraits and locked states. Redraw only known cells of verified atlases.
use super::*;
use image::imageops;

const HEADINGS: [&str; 5] = ["a_cg_s1", "a_mem_s1", "a_mov_s1", "a_snd_s1", "a_bus_s1"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Menu {
    Files,
    Album,
    Costumes,
    Page(usize),
    Hint,
}

impl Menu {
    pub(super) fn identify(path: &str) -> Option<Self> {
        let name = path.rsplit(['/', '\\']).next()?;
        if name.eq_ignore_ascii_case("slf_prt_sheet") {
            Some(Self::Files)
        } else if name.eq_ignore_ascii_case("a_mas_p1") {
            Some(Self::Album)
        } else if name.eq_ignore_ascii_case("a_bu_cp1") {
            Some(Self::Costumes)
        } else if name.eq_ignore_ascii_case("a_cg_p3") {
            Some(Self::Hint)
        } else {
            HEADINGS
                .iter()
                .position(|n| n.eq_ignore_ascii_case(name))
                .map(Self::Page)
        }
    }

    pub(super) fn render(
        self,
        src: &RgbaImage,
        lang: Language,
        fonts: &FontFallbackSet,
        style: Settings,
    ) -> Option<RgbaImage> {
        let (w, h) = src.dimensions();
        let jp = lang == Language::Japanese;
        let mut items = Vec::new();
        let mut base;
        match (self, (w, h), checksum(src)) {
            (Self::Files, (900, 712), 0x61dbebe0) => {
                base = src.clone();
                file_actions(&mut base, jp, &mut items);
            }
            (Self::Album, (1200, 512), 0x04b27dc1) => {
                base = src.clone();
                let mut names = title::gallery_labels(lang);
                if !jp {
                    names[5] = "返回";
                }
                for (row, (name, icon)) in
                    names.into_iter().zip([57, 32, 44, 40, 23, 63]).enumerate()
                {
                    button(
                        &mut base,
                        &mut items,
                        (0, 20 * row as u32, if row == 5 { 150 } else { 175 }, 20),
                        icon,
                        name,
                        &[WHITE, DARK, DARK],
                    );
                }
            }
            (Self::Costumes, (1170, 501), 0x6f480221 | 0x1b127d7c | 0xc0503c21) => {
                base = src.clone();
                let names = match lang {
                    Language::Japanese => [
                        "制服",
                        "私服",
                        "魔法少女",
                        "パジャマ",
                        "フード",
                        "メイド",
                        "巫女",
                        "制服＋",
                        "私服＋",
                        "メイド＋",
                    ],
                    Language::Steam => [
                        "制服",
                        "私服",
                        "魔法少女",
                        "睡衣",
                        "卫衣",
                        "女仆装",
                        "巫女服",
                        "制服＋",
                        "私服＋",
                        "女仆装＋",
                    ],
                    _ => [
                        "制服",
                        "私服",
                        "魔法少女",
                        "睡衣",
                        "兜帽",
                        "女仆",
                        "巫女",
                        "制服＋",
                        "私服＋",
                        "女仆＋",
                    ],
                };
                for (i, name) in names.into_iter().enumerate() {
                    let x = 130 * (i as u32 % 6);
                    let y = 150 + 50 * (i as u32 / 6);
                    for j in y + 3..y + 47 {
                        let fill = src[(x + 3, j)];
                        for k in x + 4..x + 126 {
                            base[(k, j)] = fill;
                        }
                    }
                    items.push(
                        Label::new(name, x as i32 + 5, y as i32 + 25, 120, 21, WHITE, true)
                            .within_height(38),
                    );
                }
            }
            (Self::Page(0), (1280, 720), 0xc8f5182c | 0x00a0e217 | 0xaa72b824)
            | (Self::Page(1), (1280, 720), 0xc1073952 | 0x00644727 | 0xb75e84c5)
            | (Self::Page(2), (1280, 720), 0x98b41c20 | 0x45a9555d | 0x14f5bae6)
            | (Self::Page(3), (1280, 720), 0x9b74b466 | 0x6dadf9b7 | 0x76e0cc00)
            | (Self::Page(4), (1262, 720), 0x87f5a4c7 | 0x8b115d16 | 0x99aee322) => {
                base = src.clone();
                if self == Self::Page(4) {
                    categories(&mut base, jp, &mut items);
                }
                if let Self::Page(index) = self {
                    clear_heading(&mut base, index);
                }
            }
            (Self::Hint, (561, 50), 0x736c7c5f | 0x98f6b7c2)
            | (Self::Hint, (435, 49), 0x1b3a2c5f) => return Some(hint(w, h, jp, fonts, style)),
            _ => return None,
        }
        let mut out = imageops::resize(&base, 2 * w, 2 * h, imageops::FilterType::Nearest);
        match self {
            Self::Page(i) => fixed::side(src, &mut out, START[i]),
            Self::Album => fixed::album(src, &mut out),
            Self::Files => fixed::file_controls(src, &mut out),
            Self::Costumes => {
                for y in [0, 50, 300, 350, 400, 450] {
                    for x in (0..1170).step_by(130) {
                        fixed::picture(src, &mut out, (x, y, 130, 50));
                    }
                }
            }
            Self::Hint => unreachable!(),
        }
        for item in items {
            item.paint(fonts, &mut out, style);
        }
        if let Self::Page(index) = self {
            heading(index, lang, &mut out, fonts, style);
        }
        Some(out)
    }
}

// The first column is translucent, the next two are white. Edit actions have
// separate red/green/yellow modes. Reserve the icon column for the fixed pass.
fn button(
    img: &mut RgbaImage,
    items: &mut Vec<Label>,
    (x, y, w, h): (u32, u32, u32, u32),
    icon: u32,
    text: &'static str,
    inks: &[Rgba<u8>],
) {
    for (state, &ink) in inks.iter().enumerate() {
        let start = x + w * state as u32;
        let left = start + icon;
        let right = start + w - 3;
        for j in y + 1..y + h - 1 {
            let plain = img[(right, j)];
            for i in left..right {
                img[(i, j)] = plain;
            }
        }
        items.push(
            Label::new(
                text,
                left as i32 + 1,
                (y + h / 2) as i32,
                (right - left - 2) as i32,
                14,
                ink,
                true,
            )
            .within_height(h as i32 - 4),
        );
    }
}

fn file_actions(img: &mut RgbaImage, jp: bool, items: &mut Vec<Label>) {
    let [delete, move_, copy, option, exit, load, save, auto] = if jp {
        [
            "削除",
            "移動",
            "コピー",
            "設定",
            "戻る",
            "ロード",
            "セーブ",
            "オートセーブ",
        ]
    } else {
        [
            "删除存档",
            "移动存档",
            "复制存档",
            "设置",
            "返回",
            "读档",
            "存档",
            "自动存档",
        ]
    };
    for (y, icon, text, color) in [
        (612, 48, delete, [208, 0, 0, 255]),
        (632, 57, move_, [45, 145, 0, 255]),
        (652, 58, copy, [170, 140, 0, 255]),
    ] {
        button(
            img,
            items,
            (0, y, 175, 20),
            icon,
            text,
            &[WHITE, DARK, WHITE, Rgba(color)],
        );
    }
    for (x, y, icon, text) in [
        (0, 672, 55, option),
        (0, 692, 63, exit),
        (450, 672, 62, load),
        (450, 692, 63, save),
    ] {
        button(
            img,
            items,
            (x, y, 150, 20),
            icon,
            text,
            &[WHITE, DARK, DARK],
        );
    }
    // The page-number rows are interleaved by state, not stored horizontally.
    for (y, ink) in [(457, WHITE), (507, DARK), (557, DARK)] {
        button(img, items, (630, y, 100, 25), 3, auto, &[ink]);
    }
}

fn categories(img: &mut RgbaImage, jp: bool, items: &mut Vec<Label>) {
    let labels = if jp {
        ["キャラクター", "衣装", "表情", "背景", "時間帯"]
    } else {
        ["选择角色", "选择服装", "选择表情", "选择背景", "选择时段"]
    };
    // The same translucent petal lies behind five different English labels.
    // Recover it from the least bright sample at each position.
    for y in 141..159 {
        for x in 1023..1211 {
            let mut p = img[(1026, y)];
            if x >= 1120 {
                p = (0..5)
                    .map(|i| img[(x, y + 90 * i)])
                    .min_by_key(|c| c[0])
                    .unwrap();
                if p[0] > 127 {
                    p = img[(x - 1, y)];
                }
            }
            for i in 0..5 {
                img[(x, y + 90 * i)] = p;
            }
        }
    }
    for (i, text) in labels.into_iter().enumerate() {
        items.push(
            Label::new(text, 1025, 150 + i as i32 * 90, 184, 13, WHITE, true).within_height(16),
        );
    }
}

// y immediately below the original English heading. The translated captions
// vary in length even between two editions of the same game.
const START: [u32; 5] = [224, 326, 286, 290, 356];

fn clear_heading(img: &mut RgbaImage, index: usize) {
    let top = START[index];
    if index == 4 {
        // The bustshot page is transparent. Its rule is at x=2 (8px crop).
        for y in top..img.height() {
            for x in 0..31 {
                if x != 2 {
                    img[(x, y)] = Rgba([255, 255, 255, 0]);
                }
            }
        }
    } else if index == 1 {
        // The last dash on MEMORY overlaps the dark illustration. Replacing
        // entire rows down to its end would flatten the silhouette below it.
        title::clear_margin(img, top, 531);
        for y in 531..573 {
            for x in 8..37 {
                if x == 10 || img[(x, y)][2] <= 107 {
                    continue;
                }
                img[(x, y)] = if y >= 560 { img[(18, y)] } else { img[(7, y)] };
            }
        }
    } else {
        title::clear_margin(img, top, [495, 0, 514, 460][index]);
    }
}

fn heading(
    index: usize,
    lang: Language,
    out: &mut RgbaImage,
    fonts: &FontFallbackSet,
    style: Settings,
) {
    let texts = match lang {
        Language::Japanese => [
            "- イベントCG鑑賞 -",
            "- Hシーン鑑賞 -",
            "- ムービー鑑賞 -",
            "- BGM鑑賞 -",
            "- 立ちキャラクター鑑賞 -",
        ],
        Language::Steam => [
            "- 事件CG鉴赏 -",
            "- 场景回忆 -",
            "- 动画鉴赏 -",
            "- 音乐鉴赏 -",
            "- 角色立绘鉴赏 -",
        ],
        _ => [
            "- CG鉴赏 -",
            "- 场景回忆 -",
            "- 影片鉴赏 -",
            "- BGM鉴赏 -",
            "- 角色立绘鉴赏 -",
        ],
    };
    let y = START[index] + 4;
    let length = if index == 4 {
        716 - y
    } else {
        (680 - y).min(310)
    };
    let mut strip = RgbaImage::new(length * 2, 68);
    Label::new(texts[index], 0, 17, length as i32, 26, WHITE, false)
        .within_height(34)
        .paint(fonts, &mut strip, style);
    imageops::overlay(
        out,
        &imageops::rotate90(&strip),
        if index == 4 { 6 } else { 22 },
        i64::from(y * 2),
    );
}

fn hint(w: u32, h: u32, jp: bool, fonts: &FontFallbackSet, style: Settings) -> RgbaImage {
    let [back, next] = if jp {
        ["Esc：キャンセル", "Enter・等倍時に右クリック・Ctrl：次へ"]
    } else {
        ["Esc：退出", "Enter、等倍时右键或 Ctrl：下一张"]
    };
    let mut out = RgbaImage::new(2 * w, 2 * h);
    let style = Settings { fit: true, ..style };
    for (text, y, width) in [(back, 12, 174), (next, h as i32 - 12, w as i32 - 6)] {
        Label::new(text, w as i32 - 3 - width, y, width, 18, DARK, true)
            .within_height(19)
            .paint(fonts, &mut out, style);
    }
    dialog::shadow(&mut out, WHITE, 2.6, 9);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_control_sheets() {
        assert_eq!(Menu::identify(r"graph\A_CG_S1"), Some(Menu::Page(0)));
        for name in [
            "sys_load_1",
            "sys_config_m",
            "slf_prt_mask",
            "slf_prt_sheet2",
            "a_cg_cp1",
            "a_mov_thum",
            "a_bus_s1.old",
            "a_mem_cp1",
        ] {
            assert!(!affected(name), "{name}");
        }
        let game = GameData::default();
        let fonts = game
            .fontface_manager
            .get_font_fallback_set(FONTFACE_CURRENT);
        for (k, w, h) in [
            (Menu::Page(0), 1280, 720),
            (Menu::Files, 900, 712),
            (Menu::Album, 1200, 512),
            (Menu::Costumes, 1170, 501),
            (Menu::Hint, 435, 49),
        ] {
            assert!(k
                .render(
                    &RgbaImage::new(w, h),
                    Language::Meng,
                    &fonts,
                    Settings::default()
                )
                .is_none());
        }
    }

    #[test]
    #[ignore = "requires local save and album NVSG fixtures"]
    fn menu_sheets() {
        use std::{fs, path::PathBuf};
        let root = PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap());
        let mut game = GameData::default();
        let windir = PathBuf::from(std::env::var_os("WINDIR").unwrap());
        let ids = ["msyh.ttc", "simkai.ttf"].map(|file| {
            game.fontface_manager
                .add_font_file(&windir.join("Fonts").join(file))
                .unwrap()
        });
        let mut tested = 0;
        for entry in fs::read_dir(root).unwrap().flatten() {
            let dir = entry.path();
            if !dir.join("slf_prt_sheet.art").exists() {
                continue;
            }
            game.vfs.add_loose_file(
                "graph/opt_sheet3",
                fs::read(dir.join("opt_sheet3.nvsg")).unwrap(),
            );
            let mut opts = Options::default();
            let mut samples = std::collections::HashMap::new();
            for (run, (id, pct)) in [(ids[0], 100), (ids[1], 100), (ids[0], 70), (ids[0], 150)]
                .into_iter()
                .enumerate()
            {
                let name = game.fontface_manager.get_font_name(id).unwrap();
                game.fontface_manager.set_system_fontface_id(id);
                game.fontface_manager.set_current_font_name(&name);
                opts.sync(&game);
                opts.applied.percent = pct;
                let mut preview = RgbaImage::from_pixel(1500, 720, Rgba([89, 71, 64, 255]));
                for file in fs::read_dir(&dir).unwrap().flatten() {
                    let path = file.path();
                    let key = path.file_stem().unwrap().to_str().unwrap();
                    let Some(menu) = Menu::identify(key) else {
                        continue;
                    };
                    assert!(affected(key));
                    let mut tex = NvsgTexture::new(key);
                    tex.read_texture(&fs::read(&path).unwrap(), |_| true)
                        .unwrap();
                    let img = tex.get_texture(0).unwrap();
                    let src = img.as_rgba8().unwrap();
                    let out = opts
                        .render(key, &img)
                        .unwrap_or_else(|| panic!("{path:?}"))
                        .into_rgba8();
                    assert_eq!(out.dimensions(), (src.width() * 2, src.height() * 2));
                    if run == 0 {
                        samples.insert(key.to_owned(), checksum(&out));
                    } else {
                        assert_ne!(samples[key], checksum(&out), "{path:?} run {run}");
                    }
                    for (x, y, p) in src.enumerate_pixels() {
                        let protected = match menu {
                            Menu::Album => {
                                (y < 120 && (x >= 525 || (y >= 100 && x >= 450)))
                                    || (y >= 392 && x >= 710)
                            }
                            Menu::Files => {
                                y < 432
                                    || (y < 582 && x >= 730)
                                    || ((582..612).contains(&y) && x >= 202)
                            }
                            Menu::Costumes => {
                                (100..150).contains(&y)
                                    || (250..300).contains(&y)
                                    || ((150..250).contains(&y)
                                        && (x >= 780 || (y >= 200 && x >= 520)))
                            }
                            Menu::Page(i) => {
                                y < 10 && (i != 4 || x < 1022)
                                    || x == if i == 4 { 2 } else { 10 }
                                    || (x >= 47 && (i != 4 || x < 1022))
                            }
                            Menu::Hint => false,
                        };
                        if protected {
                            assert_eq!(*p, out[(2 * x, 2 * y)], "{path:?} {x},{y}");
                        }
                    }
                    let mut put = |x: u32, y: u32, w: u32, h: u32, dx: i64, dy: i64| {
                        let tile = imageops::crop_imm(&out, 2 * x, 2 * y, 2 * w, 2 * h);
                        let tile = imageops::resize(&*tile, w, h, imageops::FilterType::Triangle);
                        imageops::overlay(&mut preview, &tile, dx, dy);
                    };
                    match menu {
                        Menu::Page(i) => {
                            put(0, 0, 55, 720, 60 * i as i64, 0);
                            if i == 4 {
                                put(1022, 139, 190, 382, 1260, 30);
                            }
                        }
                        Menu::Album => put(0, 0, 700, 120, 315, 5),
                        Menu::Costumes => put(0, 150, 780, 100, 315, 135),
                        Menu::Hint => put(0, 0, src.width(), src.height(), 315, 245),
                        Menu::Files => put(0, 432, 900, 280, 315, 320),
                    }
                    tested += 1;
                }
                if let Some(out) = std::env::var_os("SAKURA_OPTION_PREVIEW") {
                    let name = format!("menus_{}_{run}.png", entry.file_name().to_string_lossy());
                    preview.save(PathBuf::from(out).join(name)).unwrap();
                }
            }
        }
        assert!(tested >= 36, "expected at least one full album");
    }
}
