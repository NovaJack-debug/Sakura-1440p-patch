//! The message window's function palette and the VM's confirmation sprites.
//! The VM still owns their offsets, hit masks, states and animations.
use super::*;
use image::{imageops, GrayImage, Luma, Pixel};

pub(super) enum Sprite {
    Button(&'static str, bool),
    Lock(&'static str, u32, u32),
    Tip(&'static str, &'static str),
    Question(&'static str, &'static str),
    Answer(bool, bool),
    Panel,
}

impl Sprite {
    pub(super) fn identify(path: &str) -> Option<Self> {
        let name = path.rsplit(['/', '\\']).next()?;
        if name.get(..3)?.eq_ignore_ascii_case("fc_") {
            let name = name[3..].to_ascii_lowercase();
            let (key, state) = name.rsplit_once('_')?;
            let (caption, cn, jp) = match key {
                "qsave" => ("快存", "快速存档", "クイックセーブ"),
                "qload" => ("快读", "快速读档", "クイックロード"),
                "voice" => ("语音", "重播语音", "ボイス再生"),
                "back" => ("历史", "查看历史记录", "バックログ"),
                "play" => ("自动", "自动播放", "オートプレイ"),
                "skip" => ("快进", "快进", "スキップ"),
                "save" => ("存档", "保存游戏", "セーブ"),
                "load" => ("读档", "读取存档", "ロード"),
                "system" => ("菜单", "打开菜单", "メニューの展開"),
                "lock" => ("", "锁定功能栏", "ファンクションの固定"),
                "wincls" => ("", "隐藏对话框", "ウィンドウの非表示"),
                _ => return None,
            };
            return match (key, state) {
                (_, "help") => Some(Self::Tip(cn, jp)),
                ("lock", "1") => Some(Self::Lock("功能栏", 34, 98)),
                ("lock", "2" | "3") => Some(Self::Lock("锁定", 49, 83)),
                ("lock", "4") => Some(Self::Lock("解锁", 39, 90)),
                ("play" | "skip", "3") => Some(Self::Button(caption, true)),
                (_, "1" | "2") if !caption.is_empty() => Some(Self::Button(caption, state == "2")),
                _ => None,
            };
        }
        if !name.get(..5)?.eq_ignore_ascii_case("menu_") {
            return None;
        }
        Some(match name[5..].to_ascii_lowercase().as_str() {
            "bg" => Self::Panel,
            "yes_1" => Self::Answer(true, false),
            "yes_2" => Self::Answer(true, true),
            "no_1" => Self::Answer(false, false),
            "no_2" => Self::Answer(false, true),
            "exit_mes" => Self::Question("要退出游戏吗？", "ゲームを終了しますか？"),
            "title_mes" => Self::Question("要返回标题画面吗？", "タイトルに戻りますか？"),
            "del_mes" => Self::Question("要删除存档吗？", "削除しますか？"),
            "init_mes" => Self::Question("要恢复默认设置吗？", "設定を初期化しますか？"),
            "ow_mes" => Self::Question("要覆盖存档吗？", "上書きしますか？"),
            "qload_mes" => Self::Question("要快速读档吗？", "クイックロードしますか？"),
            "undo_mes" => Self::Question("要返回上一场景吗？", "直前のシーンに戻りますか？"),
            _ => return None,
        })
    }

    pub(super) fn render(
        &self,
        src: &RgbaImage,
        lang: Language,
        fonts: &FontFallbackSet,
        style: Settings,
    ) -> Option<RgbaImage> {
        let jp = lang == Language::Japanese;
        let (w, h) = src.dimensions();
        let blank = || RgbaImage::new(2 * w, 2 * h);
        let mut out;
        let expand =
            |img: &RgbaImage| imageops::resize(img, w * 2, h * 2, imageops::FilterType::Nearest);
        match *self {
            Self::Button(text, active) if (w, h) == (40, 35) => {
                out = expand(src);
                let ink = if active { DARK } else { WHITE };
                function::button(src, &mut out, ink)?;
                if jp {
                    // The English captions are part of the original JP sprites.
                    return Some(out);
                }
                // Clear only the caption, preserving both rounded corners.
                for y in 50..70 {
                    for x in 8..72 {
                        out[(x, y)] = src[(3, y / 2)];
                    }
                }
                Label::new(text, 2, 30, 36, 8, ink, true)
                    .within_height(9)
                    .draw(fonts, &mut out, style, text, 4.);
            }
            Self::Lock(text, left, right) if !jp && (w, h) == (132, 12) => {
                out = expand(src);
                let width = (right - left) as i32;
                let mut label = RgbaImage::new(width as u32 * 2, 24);
                Label::new(text, 2, 6, width - 4, 9, WHITE, true)
                    .within_height(10)
                    .draw(fonts, &mut label, style, text, 4.);
                shadow(&mut label, DARK, 1.4, 3);
                imageops::replace(&mut out, &label, i64::from(left * 2), 0);
            }
            Self::Tip(cn, japanese) if (230..=234).contains(&w) && (18..=21).contains(&h) => {
                out = blank();
                let text = if jp { japanese } else { cn };
                // Measure the rule at the clear ends, away from the old glyphs.
                let rule = (h - 3..h).max_by_key(|&y| src[(15, y)][3])?;
                let cy = (rule / 2) as i32;
                Label::new(text, 4, cy, w as i32 - 8, 14, WHITE, true)
                    .within_height(cy * 2 - 1)
                    .draw(fonts, &mut out, style, text, if jp { 1. } else { 6. });
                shadow(&mut out, DARK, 1.8, 4);
                underline(&mut out, rule, 52);
            }
            Self::Question(cn, japanese) if (198..=368).contains(&w) && (31..=34).contains(&h) => {
                out = blank();
                // Never truncate the action being confirmed, even when
                // automatic button fitting is disabled.
                // Steam's question sprites are centered at x=624 while the
                // frame and the answer pair are centered at x=640.
                let inset = if lang == Language::Steam { 32 } else { 0 };
                Label::new(
                    if jp { japanese } else { cn },
                    3 + inset,
                    h as i32 / 2,
                    w as i32 - 6 - inset,
                    22,
                    WHITE,
                    true,
                )
                .within_height(h as i32 - 2)
                .paint(fonts, &mut out, Settings { fit: true, ..style });
            }
            Self::Answer(yes, hot)
                if matches!((w, h), (145..=146, 35) | (151..=153, 25 | 34 | 36)) =>
            {
                out = blank();
                draw_answer(&mut out, yes, hot, lang, fonts, style);
            }
            Self::Panel if matches!((w, h), (420, 122) | (419, 120)) => {
                let (base, y) = clean_panel(src, false)?;
                out = fixed::panel(&base);
                let text = if jp {
                    "確認ダイアログを表示する"
                } else {
                    "下次仍显示确认窗口"
                };
                Label::new(text, 126, y, 214, 12, WHITE, false)
                    .within_height(18)
                    .paint(fonts, &mut out, style);
            }
            _ => return None,
        }
        Some(out)
    }
}

pub(super) fn draw_answer(
    out: &mut RgbaImage,
    yes: bool,
    hot: bool,
    lang: Language,
    fonts: &FontFallbackSet,
    style: Settings,
) {
    let (w, h) = (out.width() / 2, out.height() / 2);
    let jp = lang == Language::Japanese;
    let text = match (jp, yes) {
        (true, true) => "はい",
        (true, false) => "いいえ",
        (false, true) => "是",
        _ => "否",
    };
    // Steam crops 9/11 rows from the top of the idle sprite.
    // Its bottom edge is fixed across all four states.
    let steam = w >= 151;
    let cy = if steam { h as i32 - 16 } else { 16 };
    Label::new(
        text,
        4,
        cy,
        w as i32 - 8,
        if steam { 17 } else { 21 },
        WHITE,
        true,
    )
    .within_height(if steam { 18 } else { 26 })
    .draw(fonts, out, style, text, if jp { 12. } else { 0. });
    if hot {
        shadow(out, Rgba([255, 225, 0, 255]), 4., 2);
    }
    underline(out, h - 5, 32);
}

// The independent reset prompt has no "show next time" checkbox.
pub(super) fn clean_panel(src: &RgbaImage, remove_box: bool) -> Option<(RgbaImage, i32)> {
    if !matches!(src.dimensions(), (420, 122) | (419, 120)) {
        return None;
    }
    let mut base = src.clone();
    let (y, end) = match checksum(src) {
        0xe056a666 => (106, 273),
        0xfd0e84af => (106, 298),
        0xbeba1ed0 => (104, 214),
        _ => return None,
    };
    // Only the caption is baked into menu_bg. Native dialogs keep the checkbox
    // at x=109..121. The separate menu_chk checkmark is redrawn at upload.
    let paper = src[(125, 91)];
    let petal = src[(300, 99)];
    // Native left/right contours of the petal under the text.
    let edge = [
        (257, 323),
        (256, 322),
        (255, 321),
        (254, 320),
        (253, 319),
        (254, 319),
        (256, 317),
        (258, 315),
        (260, 313),
        (262, 310),
        (265, 308),
        (269, 304),
        (274, 301),
        (280, 294),
    ];
    for row in 96..115 {
        for x in (if remove_box { 105 } else { 124 })..end {
            // The two original 420px panels share a blossom.
            // Avoid straight seams in the unlettered rows.
            if x >= 240 && !(98..112).contains(&row) {
                continue;
            }
            let flower = (98..112).contains(&row) && {
                let (l, r) = edge[(row - 98) as usize];
                (l..r).contains(&x)
            };
            base[(x, row)] = if flower { petal } else { paper };
        }
    }

    // The native 70% backing lets white controls underneath compete with
    // the dialog. Keep the feathered ends and blossom, but make the body
    // opaque. The VM still animates the whole panel's opacity.
    for p in base.pixels_mut() {
        p[3] = ((u16::from(p[3]) * 255 + 89) / 179).min(255) as u8;
    }
    Some((base, y))
}

// The baked-in lettering can overlap the original rule. Draw a fresh
// one-pixel line with the same feathered ends below the new lettering.
fn underline(img: &mut RgbaImage, row: u32, fade: u32) {
    let width = img.width();
    for x in 0..width {
        let t = (x.min(width - 1 - x) as f32 / (2 * fade) as f32).min(1.);
        let pixel = Rgba([255, 255, 255, (255. * t * t * (3. - 2. * t)) as u8]);
        for y in row * 2..row * 2 + 2 {
            img.get_pixel_mut(x, y).blend(&pixel);
        }
    }
}

pub(super) fn shadow(img: &mut RgbaImage, ink: Rgba<u8>, radius: f32, intensity: u8) {
    let mask = GrayImage::from_fn(img.width(), img.height(), |x, y| Luma([img[(x, y)][3]]));
    let blur = imageops::blur(&mask, radius);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let mut bg = ink;
        bg[3] = blur[(x, y)][0].saturating_mul(intensity);
        bg.blend(p);
        *p = bg;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn exact_assets_only() {
        for path in [
            "graph/fc_wincls_1",
            "graph/fc_skip_4",
            "graph/menu_chk",
            "graph/menu_byebye",
            "graph/menu_no_3",
            "graph/fc_other_help",
            "graph/menu_undo_mes2",
        ] {
            assert!(!affected(path), "{path}");
        }
        assert!(matches!(
            Sprite::identify("GRAPH\\FC_QSAVE_HELP"),
            Some(Sprite::Tip("快速存档", _))
        ));
        assert!(matches!(
            Sprite::identify("graph/menu_yes_2"),
            Some(Sprite::Answer(true, true))
        ));
        let mut opts = Options::default();
        opts.sync(&GameData::default());
        opts.lang = Some(Language::Meng);
        assert!(opts
            .render("graph/menu_bg", &DynamicImage::new_rgba8(420, 122))
            .is_none());
        assert!(opts
            .render("graph/fc_back_1", &DynamicImage::new_rgba8(39, 35))
            .is_none());
    }

    // Unmodified fc_*.art and menu_*.art entries, alongside opt_sheet3.nvsg.
    #[test]
    #[ignore = "requires local dialog fixtures"]
    fn function_and_confirmation_assets() {
        let root = PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap());
        let mut game = GameData::default();
        let windir = PathBuf::from(std::env::var_os("WINDIR").unwrap());
        let ids = ["msyh.ttc", "simkai.ttf"].map(|file| {
            game.fontface_manager
                .add_font_file(&windir.join("Fonts").join(file))
                .unwrap()
        });
        let mut tested = 0;
        for dir in std::fs::read_dir(root).unwrap().flatten() {
            let folder = dir.path();
            if !folder.join("menu_bg.art").exists() {
                continue;
            }
            game.vfs.add_loose_file(
                "graph/opt_sheet3",
                std::fs::read(folder.join("opt_sheet3.nvsg")).unwrap(),
            );
            let mut opts = Options::default();
            let mut samples = std::collections::HashMap::new();
            for (run, (font, percent)) in
                [(ids[0], 100), (ids[1], 100), (ids[0], 70), (ids[0], 150)]
                    .into_iter()
                    .enumerate()
            {
                let name = game.fontface_manager.get_font_name(font).unwrap();
                game.fontface_manager.set_system_fontface_id(font);
                game.fontface_manager.set_current_font_name(&name);
                opts.sync(&game);
                opts.applied.percent = percent;
                let jp = opts.lang == Some(Language::Japanese);
                let mut preview = RgbaImage::from_pixel(1340, 380, Rgba([85, 67, 62, 255]));
                let mut entries = std::fs::read_dir(&folder)
                    .unwrap()
                    .flatten()
                    .map(|e| e.path())
                    .collect::<Vec<_>>();
                entries.sort();
                let mut count = 0;
                let mut answer_rows = [None, None];
                for path in entries {
                    if path.extension().and_then(|s| s.to_str()) != Some("art") {
                        continue;
                    }
                    let key = path.file_stem().unwrap().to_str().unwrap();
                    let Some(sprite) = Sprite::identify(key) else {
                        continue;
                    };
                    let mut texture = NvsgTexture::new(key);
                    texture
                        .read_texture(&std::fs::read(&path).unwrap(), |_| true)
                        .unwrap();
                    let img = texture.get_texture(0).unwrap();
                    let src = img.as_rgba8().unwrap();
                    let graph = format!("graph/{key}");
                    assert!(affected(&graph));
                    let result = opts.render(&graph, &img);
                    let native = jp && matches!(sprite, Sprite::Lock(..));
                    let out = if native {
                        assert!(result.is_none());
                        imageops::resize(
                            src,
                            src.width() * 2,
                            src.height() * 2,
                            imageops::FilterType::Nearest,
                        )
                    } else {
                        let out = result.unwrap_or_else(|| panic!("{path:?}")).into_rgba8();
                        assert_eq!(out.dimensions(), (src.width() * 2, src.height() * 2));
                        if run == 0 {
                            samples.insert(key.to_owned(), checksum(&out));
                        } else if jp && matches!(sprite, Sprite::Button(..)) {
                            assert_eq!(samples[key], checksum(&out), "{path:?}");
                        } else if run == 1 {
                            assert_ne!(samples[key], checksum(&out), "{path:?}");
                        }
                        match sprite {
                            Sprite::Button(..) => {
                                let icon = imageops::crop_imm(&out, 0, 0, 80, 50).to_image();
                                let id = format!("{key}-icon");
                                if run == 0 {
                                    samples.insert(id, checksum(&icon));
                                } else {
                                    assert_eq!(samples[&id], checksum(&icon), "{path:?}");
                                }
                                assert!(icon.rows().any(|row| row
                                    .enumerate()
                                    .any(|(x, p)| x > 12 && x < 68 && p[3] > 200)));
                                if jp {
                                    for y in 25..35 {
                                        for x in 0..40 {
                                            assert_eq!(out[(x * 2, y * 2)], src[(x, y)]);
                                        }
                                    }
                                }
                            }
                            Sprite::Panel => {
                                assert_eq!(out[(420, 80)][3], 255);
                                for (x, y, p) in src.enumerate_pixels() {
                                    if (x < 124 || y < 94 || y > 115) && p[0] > 125 {
                                        let actual = out[(x * 2, y * 2)];
                                        assert_eq!(&actual.0[..3], &p.0[..3]);
                                        assert!(actual[3] >= p[3]);
                                    }
                                }
                            }
                            Sprite::Question(..) => {
                                let xs = out
                                    .enumerate_pixels()
                                    .filter(|(_, _, p)| p[3] > 150)
                                    .map(|(x, _, _)| x + u32::from(texture.get_offset_x()) * 2);
                                let (l, r) =
                                    xs.fold((u32::MAX, 0), |(l, r), x| (l.min(x), r.max(x)));
                                assert!(l < r);
                                let center = (l + r) / 2;
                                assert!(center.abs_diff(1280) < 10, "{path:?}: {center}");
                            }
                            Sprite::Answer(yes, _) => {
                                // Compare the bright glyph, excluding the glow and rule.
                                let rows = out
                                    .enumerate_pixels()
                                    .filter(|(_, y, p)| {
                                        *y < out.height() - 10 && p[2] > 215 && p[3] > 210
                                    })
                                    .map(|(_, y, _)| y + u32::from(texture.get_offset_y()) * 2);
                                let bounds =
                                    rows.fold((u32::MAX, 0), |(lo, hi), y| (lo.min(y), hi.max(y)));
                                assert!(bounds.0 < bounds.1);
                                let (top, bottom) =
                                    *answer_rows[yes as usize].get_or_insert(bounds);
                                assert!(
                                    top.abs_diff(bounds.0) <= 1 && bottom.abs_diff(bounds.1) <= 1,
                                    "{path:?}"
                                );
                            }
                            _ => {}
                        }
                        out
                    };
                    count += 1;
                    let x = i64::from(texture.get_offset_x());
                    let y = i64::from(texture.get_offset_y());
                    let show = match sprite {
                        Sprite::Button(..) => {
                            key == "fc_qsave_2"
                                || (!key.starts_with("fc_qsave") && key.ends_with("_1"))
                        }
                        Sprite::Tip(..) => key == "fc_qsave_help",
                        Sprite::Lock(..) => key == "fc_lock_1",
                        _ => matches!(
                            key,
                            "menu_bg" | "menu_yes_2" | "menu_no_1" | "menu_undo_mes"
                        ),
                    };
                    if show {
                        let (dx, dy) = if key.starts_with("fc_") {
                            ((x - 1040) * 2, (y - 530) * 2)
                        } else {
                            (480 + (x - 430) * 2, 60 + (y - 299) * 2)
                        };
                        imageops::overlay(&mut preview, &out, dx, dy);
                    }
                }
                assert_eq!(count, 47);
                if let Some(output) = std::env::var_os("SAKURA_OPTION_PREVIEW") {
                    preview
                        .save(PathBuf::from(output).join(format!(
                            "dialog-{}-{run}.png",
                            dir.file_name().to_string_lossy()
                        )))
                        .unwrap();
                }
            }
            tested += 1;
        }
        assert!(tested > 0);
    }
}
