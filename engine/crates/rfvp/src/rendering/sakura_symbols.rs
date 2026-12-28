//! Redraw the small OPTION pictograms in 1440p. Coordinates are the native
//! 20-pixel-high button cells. No VM rectangles or hit masks are changed.
use super::{RgbaImage, DARK, WHITE};
use image::Pixel;

#[derive(Clone, Copy)]
pub(super) enum Icon {
    System,
    Message,
    Voice,
    Save,
    Load,
    Exit,
}
use Icon::*;

// Left, top, state stride, end of icon cell, symbol. The UI page replaces
// only the first three tabs; SAVE / LOAD / EXIT stay in the script atlas.
pub(super) const HEADER: [(u32, u32, u32, u32, Icon); 6] = [
    (0, 0, 205, 43, System),
    (615, 0, 205, 34, Message),
    (0, 20, 205, 23, Voice),
    (615, 20, 150, 61, Save),
    (0, 40, 150, 63, Load),
    (450, 40, 150, 64, Exit),
];

pub(super) fn ellipse(x: f32, y: f32, w: f32, h: f32) -> bool {
    (x / w).powi(2) + (y / h).powi(2) <= 1.
}

pub(super) fn gear(x: f32, y: f32, r: f32) -> bool {
    let d = x * x + y * y;
    if d < (0.34 * r).powi(2) || d > r * r {
        return false;
    }
    // Rotate into one of eight identical teeth without trigonometry.
    let (x, y) = (x.abs(), y.abs());
    d < (0.79 * r).powi(2) || x.min(y) < 0.19 * r || (x - y).abs() < 0.27 * r
}

pub(super) fn line(x: f32, y: f32, a: (f32, f32), b: (f32, f32), radius: f32) -> bool {
    let (u, v) = (b.0 - a.0, b.1 - a.1);
    let (x, y) = (x - a.0, y - a.1);
    let t = ((x * u + y * v) / (u * u + v * v)).clamp(0., 1.);
    (x - t * u).powi(2) + (y - t * v).powi(2) <= radius * radius
}

impl Icon {
    pub(super) fn contains(self, x: f32, y: f32) -> bool {
        match self {
            System => gear(x - 28.4, y - 11.5, 5.45) || gear(x - 37.55, y - 7.7, 4.72),
            Message => {
                let large = ellipse(x - 21.95, y - 8.47, 6.94, 5.42)
                    || (y > 11. && y < 15.8 && (x - 18.65).abs() < (15.8 - y) * 0.85);
                let small = ellipse(x - 27.25, y - 12., 4.8, 3.7)
                    || (y > 13. && y < 17. && (x - 29.15).abs() < (17. - y) * 0.82);
                (large && !ellipse(x - 27.25, y - 12., 5.85, 4.75)) || small
            }
            Voice => {
                ((10.2..14.1).contains(&x) && (y - 10.).abs() < 3.45)
                    || ((14.85..21.85).contains(&x) && (y - 10.).abs() < 3.35 + (x - 14.85) * 0.52)
            }
            Save | Load => {
                let u = x - 51.;
                let d = (u.abs() - 5.6).max(0.).powi(2) + (y - 12.75).powi(2);
                let v = if matches!(self, Save) { y } else { 11. - y };
                (2.08f32.powi(2)..3.48f32.powi(2)).contains(&d)
                    || ((2.4..8.6).contains(&v) && u.abs() < 1.12)
                    || ((5.25..9.).contains(&v) && u.abs() < 0.95 * (9. - v))
                    || ellipse(u - 3., y - 12.75, 0.8, 0.8)
                    || ellipse(u - 5.7, y - 12.75, 0.8, 0.8)
            }
            Exit => {
                let x = x - 46.;
                ((1.2..2.65).contains(&x) && (3.6..16.4).contains(&y))
                    || ((1.2..8.4).contains(&x)
                        && ((y - 4.).abs() < 0.66 || (y - 16.).abs() < 0.66))
                    || ((2.5..4.85).contains(&x)
                        && y > 4. + (x - 2.5) * 0.82
                        && y < 16. + (x - 2.5) * 0.82)
                    || ellipse(x - 9.85, y - 5.95, 1.52, 1.52)
                    || line(x, y, (10.3, 8.9), (7., 8.), 0.79)
                    || line(x, y, (10.3, 8.9), (14.15, 9.65), 0.73)
                    || line(x, y, (10.5, 8.8), (11.7, 12.15), 1.17)
                    || line(x, y, (11.3, 11.9), (8., 13.65), 0.9)
                    || line(x, y, (11.6, 12.), (15.1, 15.9), 0.89)
            }
        }
    }
}

// Four by four coverage per output pixel in the original coordinate system.
pub(super) fn coverage(i: u32, j: u32, contains: impl Fn(f32, f32) -> bool) -> u8 {
    let mut covered = 0u32;
    for sy in 0..4 {
        for sx in 0..4 {
            let x = i as f32 * 0.5 + (sx as f32 + 0.5) / 8.;
            let y = j as f32 * 0.5 + (sy as f32 + 0.5) / 8.;
            covered += u32::from(contains(x, y));
        }
    }
    ((covered * 255 + 8) / 16) as u8
}

pub(super) fn petals(x: f32, y: f32) -> bool {
    const AXES: [(f32, f32); 5] = [
        (0., -1.),
        (0.9511, -0.309),
        (-0.9511, -0.309),
        (0.5878, 0.809),
        (-0.5878, 0.809),
    ];
    AXES.iter().any(|&(u, v)| {
        let along = x * u + y * v;
        let across = x * v - y * u;
        ellipse(along - 3.4, across, 4.1, 2.25) && along < 6.2 + 1.6 * across.abs()
    })
}

// Five petals around each option heading. Keep the paper's alpha intact.
pub(super) fn blossom(out: &mut RgbaImage, cx: u32, cy: u32) {
    for j in 0..32 {
        for i in 0..32 {
            let a = coverage(i, j, |x, y| petals(x - 8., y - 8.5)) as u16;
            let p = &mut out[(cx * 2 + i - 16, cy * 2 + j - 16)];
            for c in 0..3 {
                p[c] += ((a * (255 - p[c] as u16) + 127) / 255) as u8;
            }
        }
    }
}

// The native hover sequence rotates a five-petal flower by one petal.
// Rebuild the whole cell from a clean column, including the rows under the
// rule: a rotating tip there would otherwise be copied into the caption glow.
pub(super) fn hover(out: &mut RgbaImage, cx: u32, rule: u32, frame: u8, art: bool, steam: bool) {
    let angle = std::f32::consts::TAU * f32::from(frame - 1) / 75.;
    let (sin, cos) = angle.sin_cos();
    let top = 2 * (rule - 30);
    let left = 2 * (cx - 16);
    for j in 0..80 {
        if art && (60..62).contains(&j) {
            continue;
        }
        let background = if art {
            out[(left - 18, top + j)]
        } else {
            image::Rgba([0; 4])
        };
        for i in 0..60 {
            let (x, y) = (i as f32 * 0.5 - 15.75, j as f32 * 0.5 - 15.75);
            let mut pixel = background;
            // Only sample outside the complete sweep of the old petals.
            // The right guard column is between the blossom and first letter.
            let edge = i.min(59 - i).min(j);
            if art && j < 60 && edge < 12 {
                let source = if j == edge {
                    out[(left + i, top - 1)]
                } else if i < 30 {
                    out[(left - 1, top + j)]
                } else {
                    out[(left + 59, top + j)]
                };
                let t = edge as f32 / 12.;
                pixel = image::Rgba(std::array::from_fn(|k| {
                    (source[k] as f32 * (1. - t) + background[k] as f32 * t).round() as u8
                }));
            }
            let d = (x * x + y * y).sqrt();
            if j < 60 && d < 16. {
                let mut glow = if steam {
                    image::Rgba([195, 68, 156, 0])
                } else {
                    image::Rgba([253, 111, 202, 0])
                };
                let fade = if art { (edge as f32 / 6.).min(1.) } else { 1. };
                glow[3] = (155. * ((16. - d) / 7.).clamp(0., 1.) * fade) as u8;
                pixel.blend(&glow);
                let mut white = WHITE;
                white[3] = coverage(i, j, |u, v| {
                    let (u, v) = ((u - 16.) * 0.62, (v - 16.) * 0.62);
                    petals(u * cos + v * sin, v * cos - u * sin)
                });
                pixel.blend(&white);
            }
            out[(left + i, top + j)] = pixel;
        }
    }
}

// Compute once for all three states; keep the original game's state colours
// and translucent background.
pub(super) fn paint_header(out: &mut RgbaImage, tabs_only: bool) {
    for (left, top, stride, right, icon) in HEADER.into_iter().take(if tabs_only { 3 } else { 6 }) {
        for j in 2..38 {
            for i in 2 * (right - 23).max(8)..2 * right {
                let alpha = coverage(i, j, |x, y| icon.contains(x, y));
                let y = top * 2 + j;
                for state in 0..3 {
                    let x = (left + stride * state) * 2;
                    let mut bg = out[(x + 12, y)];
                    let mut ink = if state == 0 { WHITE } else { DARK };
                    ink[3] = alpha;
                    bg.blend(&ink);
                    out[(x + i, y)] = bg;
                }
            }
        }
    }
}

// Two 45x15 speaker buttons and a 30x15 muted indicator. Keep the
// original background for every state, including the red disabled cell.
pub(super) fn speakers(out: &mut RgbaImage) {
    for (left, top, width, muted, color) in [
        (407, 564, 45, false, WHITE),
        (452, 564, 45, false, DARK),
        (416, 594, 30, true, WHITE),
    ] {
        for j in 0..30 {
            let y = top * 2 + j;
            let background = out[(left * 2 + 6, y)];
            for i in 0..36 {
                let mut ink = color;
                ink[3] = coverage(i, j, |x, y| {
                    let x = x - 9.;
                    let y = y - 7.5;
                    if (-8. ..-0.45).contains(&x) && y.abs() < (x + 8.) * 0.84 {
                        return true;
                    }
                    if muted {
                        line(x, y, (1.5, -3.4), (7.6, 3.4), 0.87)
                            || line(x, y, (1.5, 3.4), (7.6, -3.4), 0.87)
                    } else {
                        let d = x.hypot(y);
                        x > 0.65 && [1.7, 4.15, 6.65].iter().any(|r| (d - r).abs() < 0.59)
                    }
                });
                let mut pixel = background;
                pixel.blend(&ink);
                out[(left * 2 + width - 18 + i, y)] = pixel;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn hover_replaces_every_previous_angle_and_preserves_the_rule() {
        let mut clean = RgbaImage::new(200, 110);
        for x in 0..200 {
            clean[(x, 70)] = WHITE;
            clean[(x, 71)] = WHITE;
        }
        let mut previous = clean.clone();
        for frame in 1..=15 {
            let mut current = clean.clone();
            hover(&mut current, 50, 35, frame, true, false);
            assert_ne!(current, previous);
            hover(&mut previous, 50, 35, frame, true, false);
            assert_eq!(current, previous);
            for x in 0..200 {
                assert_eq!(current[(x, 70)], WHITE);
                assert_eq!(current[(x, 71)], WHITE);
                assert_eq!(current[(x, 72)][3], 0);
            }
        }
    }

    #[test]
    fn speaker_cells_keep_their_own_background() {
        let paper = Rgba([47, 32, 26, 125]);
        let mut page = RgbaImage::from_pixel(1000, 1220, paper);
        speakers(&mut page);
        for (x, y, color) in [(859, 1143, WHITE), (949, 1143, DARK), (862, 1203, WHITE)] {
            assert_eq!(page[(x - 6, y)], color);
            assert_eq!(page[(x - 19, y)], paper);
            assert_eq!(page[(x + 19, y)], paper);
        }
    }

    #[test]
    fn blossom_preserves_paper_alpha_and_neighboring_text() {
        let paper = Rgba([61, 55, 51, 168]);
        let mut img = RgbaImage::from_pixel(48, 48, paper);
        blossom(&mut img, 12, 12);
        assert_eq!(img[(24, 24)][0], 255);
        for (x, y, p) in img.enumerate_pixels() {
            assert_eq!(p[3], paper[3]);
            if !(8..40).contains(&x) || !(8..40).contains(&y) {
                assert_eq!(*p, paper);
            }
        }
    }

    #[test]
    fn header_preserves_button_bounds_and_covers_each_state() {
        let paper = Rgba([100, 90, 80, 120]);
        let mut tabs = RgbaImage::from_pixel(2460, 80, paper);
        let mut all = RgbaImage::from_pixel(2460, 120, paper);
        paint_header(&mut tabs, true);
        paint_header(&mut all, false);
        for (idx, (left, top, stride, right, _)) in HEADER.into_iter().enumerate() {
            for state in 0..3 {
                let x = (left + state * stride) * 2;
                let y = top * 2;
                let mut edges = 0;
                for j in 0..40 {
                    for i in 0..stride * 2 {
                        let pixel = all[(x + i, y + j)];
                        if i >= right * 2 || i < 16 || !(2..38).contains(&j) {
                            assert_eq!(pixel, paper);
                        }
                        if idx < 3 {
                            assert_eq!(pixel, tabs[(x + i, y + j)]);
                        } else if y < tabs.height() {
                            assert_eq!(tabs[(x + i, y + j)], paper);
                        }
                        if i % 2 == 0 && pixel != all[(x + i + 1, y + j)] {
                            edges += 1;
                        }
                    }
                }
                assert!(edges > 12, "icon {idx}, state {state}");
            }
        }
    }
}
