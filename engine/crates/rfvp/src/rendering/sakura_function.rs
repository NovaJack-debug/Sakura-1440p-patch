//! Fixed artwork in the message window. The script still sets the frame,
//! opacity, offset and hit mask. All dimensions below are in script pixels.
use super::{
    checksum,
    symbols::{coverage, gear, line},
    Rgba, RgbaImage, DARK, WHITE,
};
use image::Pixel;

#[derive(Clone, Copy)]
enum Glyph {
    QuickSave,
    QuickLoad,
    Voice,
    History,
    Play,
    Repeat,
    Skip,
    Advance,
    Save,
    Load,
    Settings,
}

// Work in the diagonal coordinates of the paper clip. The save symbol
// has a fine outside contour, while load has an open, heavy stroke.
fn clip(x: f32, y: f32, save: bool) -> bool {
    let u = (x - y) * std::f32::consts::FRAC_1_SQRT_2;
    let v = (x + y) * std::f32::consts::FRAC_1_SQRT_2;
    let arc = |x: f32, y: f32, r: f32, width: f32| (x.hypot(y) - r).abs() <= width;
    if save {
        (u > 5. && arc(u - 5., v + 0.7, 5.25, 0.6))
            || (u < -4. && arc(u + 4., v + 0.1, 5.85, 0.68))
            || line(u, v, (-4., -5.95), (5., -5.95), 0.68)
            || line(u, v, (-4., 5.75), (4., 5.75), 0.68)
            || line(u, v, (4., 5.75), (4., 2.9), 0.68)
            || line(u, v, (-4., -2.8), (5., -2.8), 1.12)
            || line(u, v, (-4., 2.8), (4., 2.8), 1.12)
            || (u < -4. && arc(u + 4., v, 2.8, 1.12))
            || (u > 5. && arc(u - 5., v + 1.4, 1.4, 1.12))
            || line(u, v, (5., 0.), (-3., 0.), 1.12)
    } else {
        line(u, v, (-4., -4.4), (5., -4.4), 1.12)
            || (u > 5. && arc(u - 5., v + 1.5, 2.9, 1.12))
            || line(u, v, (5., 1.4), (-4., 1.4), 1.12)
            || (u < -4. && arc(u + 4., v + 0.1, 1.5, 1.12))
            || line(u, v, (-4., -1.6), (3., -1.6), 1.12)
            || (u < -4. && arc(u + 4., v, 4.4, 1.12))
            || line(u, v, (-4., 4.4), (5., 4.4), 1.12)
    }
}

fn inside(glyph: Glyph, x: f32, y: f32) -> bool {
    use Glyph::*;
    let (x, y) = (x - 20., y - 13.5);
    match glyph {
        QuickSave | QuickLoad => clip(x, y, matches!(glyph, QuickSave)),
        Voice => {
            let d = x.hypot(y);
            (x < -0.6 && y.abs() < (x + 12.) * 0.85)
                || (x > 0.8 && [3.1, 6.3, 9.5].iter().any(|r| (d - r).abs() < 0.78))
        }
        History => {
            let border = (x - 1.6).abs();
            y.abs() <= 8.7
                && ((x + 7.35).abs() < 0.76
                    || (border <= 6.1
                        && (border > 4.8
                            || (y.abs() - 2.).abs() < 0.66
                            || (y.abs() - 6.).abs() < 0.66
                            || y.abs() > 7.45)))
        }
        Play => x >= -7.5 && y.abs() < (8. - x) * 0.61,
        Skip => [-10., 0.]
            .iter()
            .any(|start| x >= *start && y.abs() < (start + 11. - x) * 0.84),
        Repeat => {
            let (x, y) = if x < 0. { (-x, -y) } else { (x, y) };
            ((x - 7.75).abs() < (3. - y) * 0.71 && (-1.6..3.).contains(&y))
                || ((-8.9..0.).contains(&y) && (x.hypot(y) - 7.7).abs() < 1.27)
                || (y > 5. && x < 6.3 && (x.hypot(y) - 7.7).abs() < 1.27)
        }
        Advance => {
            (x > 2.5 && y.abs() < (11.7 - x) * 1.04)
                || (x <= 2.55
                    && (x - 2.55).hypot(y - 8.5) < 13.
                    && (x - 0.5).hypot(y - 12.) > 7.5
                    && y < 9.5)
        }
        Save | Load => {
            let a = if matches!(glyph, Save) {
                y + 5.5
            } else {
                -y - 5.5
            };
            let dx = (x.abs() - 7.65).max(0.);
            let d = dx.hypot((y - 6.35).abs().max(1.) - 1.);
            let light = [3.5, 6.9].iter().any(|u| (x - u).hypot(y - 6.35) < 0.91);
            (a >= -4. && a < 0. && x.abs() < 2.6)
                || (a >= -0.5 && x.abs() < 4.4 - a * 1.25)
                || (d <= 3. && (d >= 1.55 || y < 4.85 || light))
                || ((-0.6..4.).contains(&y) && x.abs() < 6. + y)
        }
        Settings => gear(x + 4.8, y + 4.5, 5.15) || gear(x - 4.1, y - 3.7, 6.4),
    }
}

pub(super) fn speaker(x: f32, y: f32) -> bool {
    inside(Glyph::Voice, x, y)
}

pub(super) fn button(src: &RgbaImage, out: &mut RgbaImage, ink: Rgba<u8>) -> Option<()> {
    use Glyph::*;
    let glyph = match checksum(src) {
        0xb45a92d6 | 0x436510b4 => QuickSave,
        0x21661d70 | 0x787b3e96 => QuickLoad,
        0x3bcd9edf | 0x0f384d59 => Voice,
        0x4d4e0e36 | 0x15c7ab8f => History,
        0xdfc3d736 | 0x9fcd3306 => Play,
        0xf8a0e419 => Repeat,
        0xdddf8622 | 0xb83966f4 => Skip,
        0x8da7387c => Advance,
        0xba22a59a | 0x6c08a223 => Save,
        0x56de3345 | 0xf077b45f => Load,
        0xcaaa87f1 | 0xf2cfcb8c => Settings,
        _ => return None,
    };
    for j in 0..50 {
        for i in 8..72 {
            let mut p = src[(3, j / 2)];
            let mut color = ink;
            color[3] = coverage(i, j, |x, y| inside(glyph, x, y));
            p.blend(&color);
            out[(i, j)] = p;
        }
    }
    Some(())
}

// prompt1..12 are clock hands. The remaining ring frames flash, expand
// and fade. prompt23/24 are unrelated sprites.
pub(super) fn indicator(name: &str, src: &RgbaImage) -> Option<RgbaImage> {
    let name = name.to_ascii_lowercase();
    if src.dimensions() == (15, 15) {
        let hot = match (name.as_str(), checksum(src)) {
            ("fc_wincls_1", 0x278f9e2d) => false,
            ("fc_wincls_2", 0x521128d9) => true,
            _ => return None,
        };
        return Some(RgbaImage::from_fn(30, 30, |i, j| {
            let edge = |x: f32, y: f32| {
                ((x - 7.5).abs() - 5.)
                    .max(0.)
                    .hypot(((y - 7.5).abs() - 5.).max(0.))
            };
            let mut p = if hot { WHITE } else { src[(2, 7)] };
            p[3] = ((coverage(i, j, |x, y| edge(x, y) < 2.5) as u16 * p[3] as u16) / 255) as u8;
            if !hot {
                let mut border = WHITE;
                border[3] = coverage(i, j, |x, y| (1.5..2.5).contains(&edge(x, y)));
                p.blend(&border);
            }
            let mut cross = if hot { DARK } else { WHITE };
            cross[3] = coverage(i, j, |x, y| {
                line(x, y, (4., 4.), (11., 11.), 0.94) || line(x, y, (4., 11.), (11., 4.), 0.94)
            });
            p.blend(&cross);
            p
        }));
    }
    let frame = name
        .strip_prefix("prompt")?
        .parse::<usize>()
        .ok()?
        .checked_sub(1)?;
    let hashes = [
        0xe609a48e, 0xd3be56e4, 0x485ad082, 0x9364caf3, 0xd2655fdf, 0x7fb26239, 0xa9132f87,
        0xa4656613, 0x048e079a, 0x1977a642, 0xad8df008, 0xcf2d69a6, 0x653ea81c, 0x823cf972,
        0x561bbd4e, 0xe0f6e1b9, 0x23e4eed3, 0xdcb59e0a, 0x22d2e057, 0xa45c6806, 0x22d2e057,
        0xa45c6806,
    ];
    if *hashes.get(frame)? != checksum(src) {
        return None;
    }
    let (w, h) = src.dimensions();
    let mut out = RgbaImage::new(w * 2, h * 2);
    let scale = if frame == 12 { 1.2 } else { 1. };
    let peak = src.pixels().map(|p| p[3]).max()? as u16;
    for n in 0..12 {
        let (sin, cos) = (n as f32 * std::f32::consts::FRAC_PI_6).sin_cos();
        let cx = w as f32 * 0.5;
        let cy = h as f32 * 0.5;
        let alpha = if frame < 12 && n != frame { 102 } else { peak };
        for (i, j, p) in out.enumerate_pixels_mut() {
            let dx = i as f32 * 0.5 - cx;
            let dy = j as f32 * 0.5 - cy;
            if n != frame
                && ((dx - 10.6 * scale * sin).abs() > 3.5 || (dy + 10.45 * scale * cos).abs() > 3.5)
            {
                continue;
            }
            let a = coverage(i, j, |x, y| {
                let (x, y) = ((x - cx) / scale, (y - cy) / scale);
                let dot = (x - 10.6 * sin).hypot(y + 10.45 * cos) < 2.02;
                let along = x * sin - y * cos;
                dot || (n == frame
                    && (x.hypot(y) < 1.92
                        || (along > 0. && (x * cos + y * sin).abs() < 1.92 - 0.255 * along)))
            });
            p[3] = p[3].max(((a as u16 * alpha + 127) / 255) as u8);
            p.0[..3].fill(255);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use std::path::PathBuf;

    #[test]
    #[ignore = "requires original prompt and fc NVSG entries"]
    fn clock_and_buttons() {
        let root = PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap()).join("0");
        let mut preview = RgbaImage::from_pixel(600, 452, Rgba([98, 77, 70, 255]));
        let mut opts = Options::default();
        let mut game = GameData::default();
        let font = PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts/msyh.ttc");
        let id = game.fontface_manager.add_font_file(&font).unwrap();
        game.fontface_manager.set_system_fontface_id(id);
        opts.sync(&game);
        opts.lang = Some(Language::Meng);
        let draw = |name: &str| {
            let mut tex = NvsgTexture::new(name);
            tex.read_texture(
                &std::fs::read(root.join(format!("{name}.art"))).unwrap(),
                |_| true,
            )
            .unwrap();
            let src = tex.get_texture(0).unwrap();
            opts.render(name, &src).map(|d| d.into_rgba8())
        };
        for n in 0..22 {
            let frame =
                draw(&format!("prompt{}", n + 1)).unwrap_or_else(|| panic!("prompt{}", n + 1));
            let (w, h) = frame.dimensions();
            assert_eq!((w, h), if n == 12 { (60, 60) } else { (52, 50) });
            assert_eq!(frame[(w / 2, h / 2)][3] == 255, n < 12);
            for i in 0..12 {
                let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_6).sin_cos();
                let x = (w as f32 * (0.5 + 0.408 * s)) as u32;
                let y = (h as f32 * (0.5 - 0.418 * c)) as u32;
                let a = frame[(x, y)][3];
                assert!(a > 0);
                if n < 12 {
                    assert_eq!(a, if i == n { 255 } else { 102 });
                }
            }
            image::imageops::overlay(&mut preview, &frame, 10 + 64 * (n % 9), 10 + 64 * (n / 9));
        }
        for n in [23, 24] {
            assert!(draw(&format!("prompt{n}")).is_none());
        }
        for (i, key) in [
            "qsave", "qload", "voice", "back", "play", "skip", "save", "load", "system", "wincls",
        ]
        .iter()
        .enumerate()
        {
            for state in 1..=if matches!(*key, "play" | "skip") {
                3
            } else {
                2
            } {
                let name = format!("fc_{key}_{state}");
                let img = draw(&name).unwrap_or_else(|| panic!("{name}"));
                let (x, y) = if state == 3 {
                    (308 + 90 * (i as i64 - 4), 136)
                } else if i == 9 {
                    (520, 138 + (state - 1) * 34)
                } else {
                    (
                        10 + (i % 3) as i64 * 90 + (state - 1) * 300,
                        217 + (i / 3) as i64 * 78,
                    )
                };
                image::imageops::overlay(&mut preview, &img, x, y);
            }
        }
        if let Some(dir) = std::env::var_os("SAKURA_OPTION_PREVIEW") {
            preview
                .save(PathBuf::from(dir).join("function.png"))
                .unwrap();
        }
    }
}
