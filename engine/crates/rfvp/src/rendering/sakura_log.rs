//! Backlog sprites retain their original NVSG offsets, hover state and hit mask.
use super::*;

pub(super) fn render(name: &str, src: &RgbaImage) -> Option<RgbaImage> {
    let (w, h) = src.dimensions();
    match (name, w, h, checksum(src)) {
        ("bl_mask", 1280, 720, 0x00a0bf1a | 0x8d8cec9f | 0xc14b4c03) => {
            let mut out = double(src);
            side(src, &mut out, 700);
            return Some(out);
        }
        ("bl_char", 1120, 650, 0x669fb6dd | 0x88c8fc49 | 0xb9e9094c) => {
            // Sample portraits separately so the neighbouring pose never bleeds in.
            let mut out = RgbaImage::new(w * 2, h * 2);
            for y in (0..h).step_by(130) {
                for x in (0..w).step_by(140) {
                    picture(src, &mut out, (x, y, 140, 130));
                }
            }
            return Some(out);
        }
        ("bl_bar", 40, 440, 0x554ca5fb)
        | ("bl_sheet", 955, 130, 0xf64761ee)
        | ("bl_sheet2", 955, 130, 0x5a7e5fec) => {
            let mut out = RgbaImage::new(w * 2, h * 2);
            picture(src, &mut out, (0, 0, w, h));
            return Some(out);
        }
        ("bl_megaphon", 41, 40, 0x470d52b2)
        | ("bl_megaphon2", 41, 40, 0x7b63b19b)
        | ("bl_exit", 40, 40, 0xf28a5e12)
        | ("bl_exit2", 40, 40, 0xbfba733f)
        | ("bl_mesback", 40, 40, 0x4818fa13)
        | ("bl_mesback2", 40, 40, 0xa2cf2e99)
        | ("bl_mesfront", 40, 40, 0xf13f66e9)
        | ("bl_mesfront2", 40, 40, 0x932254ca)
        | ("bl_pageback", 40, 40, 0xf78e2147)
        | ("bl_pageback2", 40, 40, 0xb9f071ec)
        | ("bl_pagefront", 40, 40, 0xa429c2e2)
        | ("bl_pagefront2", 40, 40, 0xafd224d7)
        | ("bl_sam", 30, 45, 0xa35e8116)
        | ("bl_sam2", 30, 45, 0xa3276c51) => {}
        _ => return None,
    }
    let hover = name.ends_with('2');
    let key = name.trim_end_matches('2');
    let scroll = key == "bl_sam";
    let brown = Rgba([41, 24, 16, 255]);
    let ink = if hover { brown } else { WHITE };
    let paper = if hover { WHITE } else { Rgba([41, 24, 16, 89]) };
    let mut out = RgbaImage::new(w * 2, h * 2);
    let cell = (0, 0, w, h);
    mark(&mut out, cell, paper, |x, y| {
        let r = if scroll { 1.5 } else { 4. };
        let dx = (r - x.min(w as f32 - x)).max(0.);
        let dy = (r - y.min(h as f32 - y)).max(0.);
        dx * dx + dy * dy <= r * r
    });
    let (text, bounds) = match key {
        "bl_megaphon" => {
            mark(&mut out, cell, ink, |x, y| {
                function::speaker(x - 1., y - 2.)
            });
            ("VOICE", (9, 29, 23, 6))
        }
        "bl_exit" => {
            mark(&mut out, cell, ink, |x, y| {
                (x - 20.).abs() + (y - 16.).abs() <= 18.
                    && ((x - 20.).abs() - (y - 16.).abs()).abs() <= 4.
            });
            ("CLOSE", (7, 31, 26, 6))
        }
        "bl_sam" => {
            mark(&mut out, cell, ink, |x, y| {
                let t = y.min(45. - y);
                t < 3. || (t < 18. && (x - 15.).abs() < (t - 5.) * 0.58)
            });
            ("SCROLL", (4, 20, 22, 5))
        }
        _ => {
            let up = key.ends_with("back");
            let page = key.starts_with("bl_page");
            mark(&mut out, cell, ink, |x, y| {
                let x = (x - 20.).abs();
                let y = if up { y } else { 32. - y };
                if page {
                    [5., 14.]
                        .iter()
                        .any(|&top| y < top + 14. && x < (y - top) * 0.8)
                } else {
                    x < (y - 6.) * 0.44 && y < 24. + x * 0.4
                }
            });
            match (page, up) {
                (true, true) => ("PAGE UP", (5, 31, 30, 6)),
                (true, false) => ("PAGE DOWN", (3, 31, 34, 6)),
                (false, true) => ("UP", (15, 31, 10, 6)),
                (false, false) => ("DOWN", (8, 31, 24, 6)),
            }
        }
    };
    lettering(&mut out, text, bounds, ink, Face::Gothic);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local LOG fixtures"]
    fn backlog_controls() {
        let root = std::path::PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap());
        for dir in 0..5 {
            let mut game = GameData::default();
            let mut count = 0;
            for file in std::fs::read_dir(root.join(dir.to_string())).unwrap() {
                let path = file.unwrap().path();
                let name = path.file_stem().unwrap().to_str().unwrap();
                if !name.starts_with("bl_") {
                    continue;
                }
                let key = format!("graph/{name}");
                game.vfs.add_loose_file(&key, std::fs::read(&path).unwrap());
                let mut src = load_picture(&game, &key).unwrap();
                let out = artwork(&key, &src).unwrap_or_else(|| panic!("{dir}/{name}"));
                assert_eq!(out.dimensions(), (src.width() * 2, src.height() * 2));
                assert_ne!(out, double(&src));
                if dir == 0 && src.width() < 50 {
                    if let Some(folder) = std::env::var_os("SAKURA_LOG_PREVIEW") {
                        out.save(std::path::PathBuf::from(folder).join(format!("{name}.png")))
                            .unwrap();
                    }
                }
                src[(0, 0)][0] ^= 1;
                assert!(artwork(&key, &src).is_none());
                count += 1;
            }
            assert_eq!(count, 19);
        }
    }
}
