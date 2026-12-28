//! Fixed artwork uses the original atlas coordinate system, independent of
//! game font, fallback and scale. Only the 2x GPU copy is written here.
use super::*;
use image::{imageops, Pixel};

#[path = "sakura_log.rs"]
mod backlog;

type Cell = (u32, u32, u32, u32);

// Integer 2x nearest expansion needs neither floating-point filtering nor
// an intermediate image. In particular, preserve RGB under transparent pixels.
pub(super) fn double(src: &RgbaImage) -> RgbaImage {
    let (w, h) = src.dimensions();
    let mut out = RgbaImage::new(2 * w, 2 * h);
    if w == 0 {
        return out;
    }
    let stride = w as usize * 4;
    for (source, pair) in src
        .as_raw()
        .chunks_exact(stride)
        .zip(out.as_mut().chunks_exact_mut(4 * stride))
    {
        let (top, bottom) = pair.split_at_mut(2 * stride);
        for (p, two) in source.chunks_exact(4).zip(top.chunks_exact_mut(8)) {
            two[..4].copy_from_slice(p);
            two[4..].copy_from_slice(p);
        }
        bottom.copy_from_slice(top);
    }
    out
}

// Half-pixel centered cubic interpolation. Work in premultiplied RGBA so
// transparent texels cannot introduce white or black fringes. The steeper
// negative lobes compensate for the blur already present in thumbnails;
// limit overshoot at high-contrast edges and clamp taps to this sprite.
fn cubic(p: [[f32; 4]; 4], odd: bool) -> [f32; 4] {
    let [a, b, c, d] = p;
    let (b, c) = if odd { (b, c) } else { (c, b) };
    let (a, d) = if odd { (a, d) } else { (d, a) };
    std::array::from_fn(|i| {
        let v = (59. * b[i] + 18. * c[i] - 8. * a[i] - 5. * d[i]) / 64.;
        v.clamp(b[i].min(c[i]) - 6., b[i].max(c[i]) + 6.)
    })
}

fn sample_axis(i: u32, limit: u32) -> [u32; 4] {
    let start = (i / 2) as i32 + (i % 2) as i32 - 2;
    std::array::from_fn(|t| (start + t as i32).clamp(0, limit as i32 - 1) as u32)
}

pub(super) fn picture(src: &RgbaImage, out: &mut RgbaImage, (x, y, w, h): Cell) {
    let mut rows = Vec::with_capacity((w * 2 * h) as usize);
    let taps: Vec<_> = (0..2 * w).map(|i| sample_axis(i, w)).collect();
    for j in y..y + h {
        for (i, tap) in taps.iter().enumerate() {
            let p = tap.map(|u| {
                let [r, g, b, a] = src[(x + u, j)].0.map(f32::from);
                [r * a / 255., g * a / 255., b * a / 255., a]
            });
            rows.push(cubic(p, i % 2 == 1));
        }
    }
    for j in 0..2 * h {
        let tap = sample_axis(j, h);
        for i in 0..2 * w {
            let [r, g, b, a] = cubic(tap.map(|v| rows[(v * 2 * w + i) as usize]), j % 2 == 1);
            let alpha = a.clamp(0., 255.);
            let color = if alpha < 0.5 {
                [0; 4]
            } else {
                let k = 255. / alpha;
                [r * k, g * k, b * k, alpha].map(|v| v.round() as u8)
            };
            out[(x * 2 + i, y * 2 + j)] = Rgba(color);
        }
    }
}

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use std::sync::OnceLock;

#[derive(Clone, Copy)]
enum Face {
    Gothic,
    Mincho,
}

impl Face {
    fn font(self) -> &'static FontRef<'static> {
        static SANS: OnceLock<FontRef<'static>> = OnceLock::new();
        static SERIF: OnceLock<FontRef<'static>> = OnceLock::new();
        let (font, bytes): (_, &[u8]) = match self {
            Face::Gothic => (
                &SANS,
                include_bytes!("../subsystem/resources/fonts/MS-PGothic.ttf"),
            ),
            Face::Mincho => (
                &SERIF,
                crate::subsystem::resources::text_manager::PMINCHO_BYTES,
            ),
        };
        font.get_or_init(|| FontRef::try_from_slice(bytes).expect("built-in UI font"))
    }
}

// Render from outlines at final resolution. Width and height refer to ink,
// not line spacing. A common baseline keeps letters and punctuation aligned.
fn lettering(out: &mut RgbaImage, text: &str, (x, y, w, h): Cell, ink: Rgba<u8>, face: Face) {
    let font = face.font();
    let scaled = font.as_scaled(512.);
    let mut pen = 0.;
    let (mut l, mut t, mut r, mut b) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    let mut glyphs = Vec::new();
    for ch in text.chars() {
        let id = font.glyph_id(ch);
        if let Some(g) = font.outline_glyph(id.with_scale(512.)) {
            let rect = g.px_bounds();
            l = l.min(pen + rect.min.x);
            r = r.max(pen + rect.max.x);
            t = t.min(rect.min.y);
            b = b.max(rect.max.y);
            glyphs.push((id, pen));
        }
        pen += scaled.h_advance(id);
    }
    if glyphs.is_empty() {
        return;
    }
    let sx = (2 * w) as f32 / (r - l);
    let sy = (2 * h) as f32 / (b - t);
    let scale = PxScale {
        x: 512. * sx,
        y: 512. * sy,
    };
    for (id, pos) in glyphs {
        let at = point((pos - l) * sx, -t * sy);
        let Some(g) = font.outline_glyph(id.with_scale_and_position(scale, at)) else {
            continue;
        };
        let bounds = g.px_bounds();
        g.draw(|i, j, a| {
            let u = i.wrapping_add_signed(bounds.min.x as i32);
            let v = j.wrapping_add_signed(bounds.min.y as i32);
            if u < 2 * w && v < 2 * h {
                let mut p = ink;
                // The list has fine Mincho hairlines over a patterned,
                // translucent surface. Match the small bitmap's ink weight.
                let a = if matches!(face, Face::Mincho) && h < 18 {
                    a.sqrt()
                } else {
                    a
                };
                p[3] = (a * ink[3] as f32).round() as u8;
                out[(x * 2 + u, y * 2 + v)].blend(&p);
            }
        });
    }
}

// Recover the white display type directly from the original coverage.
// These are custom letterforms (especially the tapered strokes on Mode).
// Keep the original spacing, aspect and baseline instead of substituting
// a system font. Rasterize the smoothed 50% contour on the new grid.
fn white_ink(src: &RgbaImage, out: &mut RgbaImage, (x, y, w, h): Cell) {
    let mut mask = image::GrayImage::from_fn(w, h, |i, j| {
        let p = src[(x + i, y + j)];
        let bg = out[((x + i) * 2, (y + j) * 2)];
        let a = if bg[3] == 0 {
            p[3]
        } else if bg[2] >= 240 {
            0
        } else {
            (255 * u32::from(p[2].saturating_sub(bg[2])) / u32::from(255 - bg[2])) as u8
        };
        image::Luma([a])
    });
    // Keep background details outside the one-pixel fringe of a stroke.
    // Include fractional edge samples when reconstructing the contour.
    for (i, j, a) in mask.enumerate_pixels_mut() {
        if out[(2 * (x + i), 2 * (y + j))][3] == 0 {
            continue;
        }
        let near = (j.saturating_sub(1)..=(j + 1).min(h - 1)).any(|v| {
            (i.saturating_sub(1)..=(i + 1).min(w - 1)).any(|u| src[(x + u, y + v)][2] > 185)
        });
        if !near {
            fill(out, (x + i, y + j, 1, 1), src[(x + i, y + j)]);
            a[0] = 0;
        }
    }
    let hi = imageops::resize(&mask, w * 2, h * 2, imageops::FilterType::CatmullRom);
    for (i, j, p) in hi.enumerate_pixels() {
        let mut ink = WHITE;
        ink[3] = (2.1 * (p[0] as f32 - 124.) + 128.).round() as u8;
        let dst = &mut out[(2 * x + i, 2 * y + j)];
        if ink[3] != 0 {
            dst.blend(&ink);
        }
    }
}

// Reconstruct the paper immediately underneath the glyphs, retaining the
// original vertical frame and the artwork on either side of each strip.
fn strip(src: &RgbaImage, out: &mut RgbaImage, cell: Cell, vertical: bool) {
    let (x, y, w, h) = cell;
    for j in y..y + h {
        for i in x..x + w {
            let (a, b, t, n) = if vertical {
                (src[(x - 1, j)], src[(x + w, j)], i - x + 1, w + 1)
            } else {
                (src[(i, y - 1)], src[(i, y + h)], j - y + 1, h + 1)
            };
            let paper = Rgba(std::array::from_fn(|k| {
                ((u32::from(a[k]) * (n - t) + u32::from(b[k]) * t) / n) as u8
            }));
            for v in 0..2 {
                for u in 0..2 {
                    out[(2 * i + u, 2 * j + v)] = paper;
                }
            }
        }
    }
    white_ink(src, out, cell);
}

pub(super) fn side(src: &RgbaImage, out: &mut RgbaImage, end: u32) {
    if src.width() == 1262 {
        // Bustshot uses a transparent strip and a separate rule at x=2.
        let cell = (3, 10, 36, end - 10);
        fill(out, cell, Rgba([255, 255, 255, 0]));
        white_ink(src, out, cell);
    } else {
        // The left edge of the letters rests on the white rule.
        for y in 10..end {
            for x in 11..47 {
                let a = src[(7, y)];
                let b = src[(47, y)];
                let p = Rgba(std::array::from_fn(|k| {
                    ((u32::from(a[k]) * (47 - x) + u32::from(b[k]) * (x - 7)) / 40) as u8
                }));
                fill(out, (x, y, 1, 1), p);
            }
        }
        white_ink(src, out, (11, 10, 36, end - 10));
    }
}

pub(super) fn file_page(src: &RgbaImage, out: &mut RgbaImage, save: bool) {
    side(src, out, 220);
    strip(src, out, (68, 19, 125, 20), false);
    strip(src, out, (69, 63, 103, 16), false);
    for x in [190, 725] {
        for j in 0..4 {
            strip(src, out, (x + 3, 75 + 125 * j, 19, 60), true);
            picture(src, out, (x + 25, 75 + 125 * j, 150, 85));
        }
        if !save {
            strip(src, out, (x + 2, 592, 21, 106), true);
            picture(src, out, (x + 25, 595, 150, 85));
        }
    }
    if !save {
        strip(src, out, (166, 586, 21, 119), true);
        strip(src, out, (697, 586, 23, 119), true);
    }
}

pub(super) fn options(src: &RgbaImage, out: &mut RgbaImage, rgb: bool) {
    side(src, out, 185);
    for (start, end) in [(90, 96), (559, 571)] {
        for y in start..end {
            for x in 74..1256 {
                let p = src[(
                    x,
                    if y < (start + end) / 2 {
                        start - 1
                    } else {
                        end
                    },
                )];
                fill(out, (x, y, 1, 1), p);
            }
        }
    }
    for x in (75..1255).step_by(7) {
        for y in [91, 560, 566] {
            fill(out, (x, y, 4, 4), WHITE);
        }
    }
    if rgb {
        for i in 0..3 {
            strip(src, out, (77, 484 + i * 20, 16, 16), true);
        }
    }
}

fn fill(out: &mut RgbaImage, (x, y, w, h): Cell, p: Rgba<u8>) {
    for j in 2 * y..2 * (y + h) {
        for i in 2 * x..2 * (x + w) {
            out[(i, j)] = p;
        }
    }
}

// The bottom 12 pixels contain a caption and two rounded rules. Localized
// glyphs can be wider than the new text. Rebuild the whole interior from
// clean columns on either side, retaining each state's original end caps.
pub(super) fn portrait_strip(out: &mut RgbaImage, x: u32, y: u32, half: u32) {
    let left = 2 * (x + 8);
    let right = 2 * (x + 135 - 8);
    for j in 2 * y..2 * (y + 12) {
        let a = out[(left - 1, j)];
        let b = out[(right, j)];
        for i in left..right {
            out[(i, j)] = if i < 2 * (x + 67 - half) {
                a
            } else if i >= 2 * (x + 68 + half) {
                b
            } else {
                Rgba([0; 4])
            };
        }
    }
}

pub(super) fn anonymous_caption(out: &mut RgbaImage, x: u32, y: u32, ink: Rgba<u8>) {
    portrait_strip(out, x, y, 17);
    for dx in [54, 64, 74] {
        lettering(out, "?", (x + dx, y + 2, 7, 10), ink, Face::Gothic);
    }
}

// The panel ends fade to transparency, independently of the two large
// flowers. Derive only the petal contour from the original two ink levels.
// This keeps the crop, notch angle and edge fade of each localized edition.
pub(super) fn panel(src: &RgbaImage) -> RgbaImage {
    let (w, h) = src.dimensions();
    let mut out = imageops::resize(src, 2 * w, 2 * h, imageops::FilterType::Nearest);
    let mask = image::GrayImage::from_fn(w, h, |i, j| {
        image::Luma([((src[(i, j)][0] as f32 - 41.) * (255. / 65.)).round() as u8])
    });
    // Smooth the discrete contour under the former checkbox caption
    // before thresholding, keeping its tapered petal tip.
    let mask = imageops::blur(&mask, 0.85);
    let hi = imageops::resize(&mask, w * 2, h * 2, imageops::FilterType::CatmullRom);
    for (x, y, p) in out.enumerate_pixels_mut() {
        if p[3] == 0 || p[0] > 125 || (208..248).contains(&x) && y >= 188 {
            continue;
        }
        let a = ((hi[(x, y)][0] as f32 - 127.5) * 3.9 + 127.5).clamp(0., 255.) / 255.;
        *p = Rgba([
            (41. + 65. * a).round() as u8,
            (24. + 70. * a).round() as u8,
            (16. + 72. * a).round() as u8,
            p[3],
        ]);
    }
    out
}

use symbols::{coverage, ellipse, line, Icon};
fn mark(
    out: &mut RgbaImage,
    (x, y, w, h): Cell,
    mut ink: Rgba<u8>,
    shape: impl Fn(f32, f32) -> bool,
) {
    let opacity = ink[3] as u16;
    for j in 0..2 * h {
        for i in 0..2 * w {
            ink[3] = ((opacity * coverage(i, j, &shape) as u16 + 127) / 255) as u8;
            if ink[3] > 0 {
                out[(2 * x + i, 2 * y + j)].blend(&ink);
            }
        }
    }
}

fn check(out: &mut RgbaImage, cell: Cell, outlined: bool) {
    // A rounded downstroke, a tapered joint and a long rising stroke.
    // Draw the hover keyline first, using the same contour as the ink.
    let paint = |out: &mut RgbaImage, ink, extra: f32| {
        mark(out, cell, ink, |x, y| {
            let (x, y) = if cell.2 == 20 {
                ((x - 2.6) / 0.72, (y - 1.7) / 0.72)
            } else {
                (x, y)
            };
            line(x, y, (5.8, 10.8), (7.4, 17.), 3.05 + extra)
                || line(x, y, (7.6, 17.4), (21.2, 4.3), 2.15 + extra)
                || ellipse(x - 6.1, y - 10.6, 1.96 + extra, 2.95 + extra)
        });
    };
    if outlined {
        paint(out, WHITE, 1.82);
    }
    paint(
        out,
        if outlined {
            Rgba([41, 24, 16, 255])
        } else {
            WHITE
        },
        0.,
    );
}

pub(super) fn checks(out: &mut RgbaImage) {
    for (x, outlined) in [(359, false), (385, true)] {
        let cell = (x, 624, 26, 24);
        fill(out, cell, Rgba([0; 4]));
        check(out, cell, outlined);
    }
}

pub(super) fn font_scroll(out: &mut RgbaImage) {
    // Leave the thumb's end rules and transparent gaps intact. Both
    // triangles belong to one draggable sprite, with inverted hover ink.
    for (x, hover) in [(367, false), (387, true)] {
        let cell = (x, 566, 20, 28);
        fill(out, cell, Rgba([41, 24, 16, 153]));
        if !hover {
            mark(out, cell, Rgba([255, 255, 255, 52]), |u, v| {
                symbols::petals((u - 17.) / 2.3, (v - 23.) / 2.3)
            });
        }
        mark(out, cell, WHITE, |u, v| {
            let t = v.min(28. - v);
            let triangle = t < 13. && (u - 10.).abs() < (t - 1.) * 7. / 12.;
            triangle != hover
        });
    }
}

// Two document outlines and an arrow for each save editing mode.
fn document(x: f32, y: f32, written: bool) -> bool {
    let frame = (0.5..10.).contains(&x)
        && (3.2..16.6).contains(&y)
        && x + y >= 6.9
        && (x < 1.5 || x >= 9. || y < 4.2 || y >= 15.6 || (x <= 4. && y <= 6.9));
    frame || written && (3.0..7.9).contains(&x) && (8.0..14.).contains(&y) && (y - 8.) % 2.2 < 1.
}

pub(super) fn file_controls(src: &RgbaImage, out: &mut RgbaImage) {
    for row in 0..3 {
        let y = 612 + 20 * row;
        for state in 0..4 {
            let x = 175 * state;
            let paper = src[(x + 5, y + 10)];
            let ink = match state {
                0 | 2 => WHITE,
                1 => DARK,
                _ => [
                    Rgba([208, 0, 0, 255]),
                    Rgba([45, 145, 0, 255]),
                    Rgba([170, 140, 0, 255]),
                ][row as usize],
            };
            let left = x + [10, 16, 17][row as usize];
            fill(out, (left - 2, y + 1, 42, 18), paper);
            mark(out, (left, y, 39, 20), ink, |u, v| {
                let offset = if row == 0 { 25. } else { 28. };
                let a = u - offset / 2. - 5.;
                document(u, v, row != 1)
                    || document(u - offset, v, row != 0)
                    || (a.abs() < 4. && (v - 10.).abs() < 1.05)
                    || ((0.3..4.5).contains(&a) && (v - 10.).abs() < (4.5 - a) * 0.77)
            });
        }
    }
    for (left, y, from, end, shift, kind) in [
        (0, 672, 31, 55, 10., Icon::System),
        (0, 692, 45, 63, 0., Icon::Exit),
        (450, 672, 40, 62, 0., Icon::Load),
        (450, 692, 40, 63, 0., Icon::Save),
    ] {
        for s in 0..3 {
            let x = left + s * 150;
            fill(out, (x + from, y + 1, end - from, 18), src[(x + 5, y + 10)]);
            mark(
                out,
                (x + from, y, end - from, 20),
                if s == 0 { WHITE } else { DARK },
                |u, v| kind.contains(u + from as f32 - shift, v),
            );
        }
    }
    // Bank buttons have two rows per state. Leave the three AUTO cells
    // and their localized captions to file_actions.
    for s in 0..3 {
        for n in 0..45 {
            let x = (n % 24) * 30;
            let y = 432 + s * 50 + (n / 24) * 25;
            let width = if n == 0 {
                5
            } else if n < 9 {
                8
            } else {
                17
            };
            fill(out, (x + 2, y + 2, 26, 21), src[(x + 3, y + 3)]);
            lettering(
                out,
                &(n + 1).to_string(),
                (x + 15 - width / 2, y + 7, width, 11),
                if s == 0 { WHITE } else { DARK },
                Face::Gothic,
            );
        }
    }
    fill(out, (0, 582, 157, 15), Rgba([255, 255, 255, 0]));
    fill(out, (0, 597, 180, 15), Rgba([255, 255, 255, 0]));
    for n in 0..10 {
        let text = n.to_string();
        let width = if n == 1 { 5 } else { 8 };
        lettering(
            out,
            &text,
            (n * 12 + 6 - width / 2, 584, width, 11),
            WHITE,
            Face::Gothic,
        );
        let mut num = RgbaImage::new(30, 36);
        let w = if n == 1 { 6 } else { 11 };
        lettering(&mut num, &text, (8 - w / 2, 2, w, 14), WHITE, Face::Gothic);
        imageops::replace(out, &imageops::rotate90(&num), 36 * n as i64, 1194);
    }
    mark(out, (120, 582, 37, 15), WHITE, |x, y| {
        ((1.5..14.).contains(&y) && (x + y * 0.35 - 9.).abs() < 0.82)
            || ((x - 17.8).abs() < 1.05 && ((y - 5.).abs() < 1.35 || (y - 10.8).abs() < 1.35))
            || ((26.0..34.8).contains(&x) && (y - 8.).abs() < 0.87)
    });
    fill(out, (159, 583, 41, 13), Rgba([255, 0, 0, 255]));
    lettering(out, "NEW", (163, 585, 33, 9), WHITE, Face::Gothic);
}

fn category(row: u32, x: f32, y: f32) -> bool {
    let in_box = |l, r, t, b| (l..r).contains(&x) && (t..b).contains(&y);
    match row {
        0 => {
            in_box(1., 17., 3., 17.)
                && (!in_box(2., 16., 4., 16.)
                    || (in_box(3., 15., 5., 15.)
                        && (!in_box(3.55, 14.45, 5.55, 14.45)
                            || ellipse(x - 11.9, y - 7.8, 1.2, 1.2)
                            || (y < 13.2
                                && (y > 9. + (x - 7.).abs() * 1.25
                                    || y > 10.6 + (x - 11.).abs())))))
        }
        1 | 2 => {
            let w = if row == 1 { 16. } else { 19. };
            let holes =
                (x < 2.7 || x > w - 2.7) && (3.5..16.6).contains(&y) && (y - 3.5) % 3.6 < 2.1;
            in_box(0., w, 2., 18.)
                && !holes
                && (if row == 1 {
                    x < 3.4 || x > w - 3.4 || y < 3. || y > 17. || (y - 10.).abs() < 0.6
                } else {
                    !in_box(7.2, 12.8, 6., 14.) || (y - 10.).abs() > (12.8 - x) * 0.7
                })
        }
        3 => {
            in_box(13., 15.4, 2.8, 14.)
                || ellipse(x - 11.55, y - 14.4, 3.8, 2.8)
                || (in_box(0., 11.6, 6., 16.5) && (y - 6.) % 4.15 < 1.65 && (y < 13. || x < 6.3))
        }
        4 => {
            ellipse(x - 6., 6.1 - y, 4.2, 4.2)
                || (y > 10.
                    && ellipse(x - 6., y - 14., 5.8, 4.1)
                    && !ellipse(x - 6., y - 6.1, 5.2, 5.2))
        }
        _ => Icon::Exit.contains(x + 46., y),
    }
}

pub(super) fn album(src: &RgbaImage, out: &mut RgbaImage) {
    for (row, (left, width)) in [(37, 20), (14, 18), (22, 21), (22, 17), (9, 13), (46, 17)]
        .into_iter()
        .enumerate()
    {
        for s in 0..3 {
            let y = row as u32 * 20;
            let x = s * if row == 5 { 150 } else { 175 };
            fill(
                out,
                (x + left - 1, y + 1, width + 1, 18),
                src[(x + 5, y + 10)],
            );
            mark(
                out,
                (x + left, y, width, 20),
                if s == 0 { WHITE } else { DARK },
                |u, v| category(row as u32, u, v),
            );
        }
    }
    for row in 0..4 {
        for col in 0..8 {
            picture(src, out, (col * 150, 120 + row * 68, 150, 68));
        }
    }
    for row in 0..3 {
        for kind in 0..if row == 2 { 1 } else { 4 } {
            for state in 0..4 {
                let (x, y) = (kind * 160 + state * 40, 392 + 40 * row);
                let cell = (x + 2, y + 2, 36, 36);
                let paper = src[(x + 3, y + 3)];
                fill(out, cell, paper);
                let ink = match (row, kind, state) {
                    (0, 0 | 2 | 3, 3) => Rgba([255, 255, 255, 128]),
                    (_, _, 0 | 2) => WHITE,
                    (_, _, 1) => DARK,
                    _ => PEACH,
                };
                mark(out, cell, ink, |u, v| {
                    transport(row * 4 + kind, u - 18., v - 18.)
                });
                if row == 1 && kind == 0 {
                    lettering(
                        out,
                        "1",
                        (x + 26, y + 21, 3, 8),
                        Rgba([paper[0], paper[1], paper[2], 255]),
                        Face::Gothic,
                    );
                }
            }
        }
    }
    complete(out);
}

fn transport(kind: u32, x: f32, y: f32) -> bool {
    let arrow = |u: f32| (-9.3..9.3).contains(&u) && y.abs() < (9.3 - u) * 0.72;
    match kind {
        0 | 3 => {
            let x = if kind == 0 { -x } else { x };
            [x - 5.7, x + 5.7]
                .iter()
                .any(|&u| u >= -6.6 && y.abs() < (6.5 - u))
        }
        1 => arrow(x - 1.5),
        2 => (x.abs() - 8.).max(0.).powi(2) + (y.abs() - 8.).max(0.).powi(2) <= 4.,
        4 | 5 => {
            let circle = if kind == 4 {
                ellipse(x - 8.8, y - 5.1, 7.8, 7.8)
            } else {
                false
            };
            let (x, y) = if x > 0. { (-x, -y) } else { (x, y) };
            circle
                || (x < -5. && ellipse(x + 5., y, 9.6, 9.) && !ellipse(x + 5., y, 6.2, 5.8))
                || (x >= -5. && (y - 7.4).abs() < 1.6)
                || ((-3.5..3.).contains(&x) && (y - 7.4).abs() < (3. - x) * 0.65)
                || ((-3.0..0.).contains(&x) && (y + 7.4).abs() < (x + 3.) * 0.65)
        }
        6 => {
            let d = 7. * (x / 8.).clamp(-1., 1.);
            (x.abs() < 10. && ((d + y).abs() < 2. || ((d - y).abs() < 2. && (d + y).abs() > 3.5)))
                || (x > 7. && (y.abs() - 7.).abs() < (13. - x) * 0.74)
                || (x >= -13. && x < -8. && (y.abs() - 7.).abs() < 1.6)
        }
        7 => arrow(-x - 1.5),
        _ => {
            line(x, y, (-11., -11.), (11., 11.), 1.85) || line(x, y, (-11., 11.), (11., -11.), 1.85)
        }
    }
}

fn complete(out: &mut RgbaImage) {
    // Preserve the pink fill and white outline within the standalone badge.
    let mut mask = RgbaImage::new(140, 30);
    lettering(&mut mask, "COMPLETE", (2, 3, 65, 9), WHITE, Face::Gothic);
    fill(out, (640, 392, 70, 15), Rgba([255, 255, 255, 0]));
    for (x, y, p) in mask.enumerate_pixels() {
        let mut edge = 0;
        for v in y.saturating_sub(4)..=(y + 4).min(29) {
            for u in x.saturating_sub(4)..=(x + 4).min(139) {
                if u.abs_diff(x).pow(2) + v.abs_diff(y).pow(2) <= 16 {
                    edge = edge.max(mask[(u, v)][3]);
                }
            }
        }
        let mut dst = Rgba([255, 255, 255, edge]);
        dst.blend(&Rgba([255, 90, 173, p[3]]));
        out[(1280 + x, 784 + y)] = dst;
    }
}

// Standalone textures need no selected font or font-cache invalidation.
// Keep each edition's lettering, including the small Latin inscription.
// Reconstruct coverage across the strongest local edge in premultiplied
// color space. This follows both the ink/white and white/transparent
// contours without treating the soft pink glow as part of the stroke.
fn wordmark(src: &RgbaImage) -> RgbaImage {
    use glam::Vec4;
    let (w, h) = src.dimensions();
    let mut out = RgbaImage::new(w * 2, h * 2);
    picture(src, &mut out, (0, 0, w, h));
    let sample = |x, y| {
        let [r, g, b, a] = src[(x, y)].0.map(f32::from);
        Vec4::new(r * a / 255., g * a / 255., b * a / 255., a)
    };
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let center = sample(x, y);
            let mut edge = Vec4::ZERO;
            let mut start = center;
            let mut strength = 0.;
            for (dx, dy) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
                let a = sample(x.wrapping_add_signed(dx), y.wrapping_add_signed(dy));
                let b = sample(x.wrapping_add_signed(-dx), y.wrapping_add_signed(-dy));
                let d = (b - a).length_squared();
                if d > strength {
                    strength = d;
                    start = a;
                    edge = b - a;
                }
            }
            if strength < 90. * 90. {
                continue;
            }
            let contrast = ((strength.sqrt() - 90.) / 120.).min(1.);
            // The taller, older logos have stepped, nearly binary outlines.
            // Estimate their coverage at each quarter-texel position first.
            let stepped = w == 673 && (start.max(start + edge).y > 200.);
            for j in y * 2..y * 2 + 2 {
                for i in x * 2..x * 2 + 2 {
                    let [r, g, b, a] = out[(i, j)].0.map(f32::from);
                    let p = Vec4::new(r * a / 255., g * a / 255., b * a / 255., a);
                    let (guide, slope) = if stepped {
                        let dx = if i % 2 == 0 { -1 } else { 1 };
                        let dy = if j % 2 == 0 { -1 } else { 1 };
                        let row = |v| {
                            sample(x.wrapping_add_signed(dx), v) * 0.36
                                + sample(x, v) * 0.53
                                + sample(x.wrapping_add_signed(-dx), v) * 0.11
                        };
                        (
                            row(y.wrapping_add_signed(dy)) * 0.36
                                + row(y) * 0.53
                                + row(y.wrapping_add_signed(-dy)) * 0.11,
                            1.76,
                        )
                    } else {
                        (p, 1.15)
                    };
                    let t = ((guide - start).dot(edge) / strength).clamp(0., 1.);
                    let coverage = ((t - 0.5) * slope + 0.5).clamp(0., 1.);
                    let target = coverage * coverage * (3. - 2. * coverage);
                    // Correct only along the edge normal in color space, so
                    // gradients along the stroke retain their original hue.
                    let proj = (p - start).dot(edge) / strength;
                    let [r, g, b, a] =
                        (p + edge * ((target - proj.clamp(0., 1.)) * contrast * 0.85)).to_array();
                    let alpha = a.clamp(0., 255.);
                    out[(i, j)] = if alpha < 0.5 {
                        Rgba([0; 4])
                    } else {
                        let k = 255. / alpha;
                        Rgba([r * k, g * k, b * k, alpha].map(|v| v.round() as u8))
                    };
                }
            }
        }
    }
    out
}

// ALBUM bakes the logo into a separate 720p background. Keep compressed
// donors only and decode them when that particular sheet is uploaded.
pub(super) struct Gallery {
    sky: Vec<u8>,
    logo: Vec<u8>,
}

impl Gallery {
    pub(super) fn load(game: &GameData) -> Option<Self> {
        Some(Self {
            sky: game.vfs.read_file("graph/title_bg1_A").ok()?,
            logo: game.vfs.read_file("graph/title_logo1").ok()?,
        })
    }

    pub(super) fn render(&self, src: &RgbaImage) -> Option<RgbaImage> {
        if src.dimensions() != (1280, 720) {
            return None;
        }
        let (expected, x, y) = match checksum(src) {
            0x00371c74 => (0xdca6a3fd, 134, 108),
            0xc2c293b7 => (0xd8012ba7, 134, 108),
            0x97b1cd1d => (0x81054782, 53, 161),
            _ => return None,
        };
        let mut logo = NvsgTexture::new("title_logo1");
        logo.read_texture(&self.logo, |_| true).ok()?;
        let logo = logo.get_texture(0).ok()?.into_rgba8();
        let mut sky = NvsgTexture::new("title_bg1_A");
        sky.read_texture(&self.sky, |_| true).ok()?;
        let sky = sky.get_texture(0).ok()?.into_rgba8();
        if sky.dimensions() != (1280, 720)
            || checksum(&sky) != 0x0ad4a85d
            || checksum(&logo) != expected
        {
            return None;
        }
        let mut clean = src.clone();
        let patch = imageops::crop_imm(&sky, x, y, logo.width(), logo.height());
        imageops::replace(&mut clean, &*patch, x as i64, y as i64);
        let mut out = RgbaImage::new(2560, 1440);
        picture(&clean, &mut out, (0, 0, 1280, 720));
        imageops::overlay(&mut out, &wordmark(&logo), 2 * x as i64, 2 * y as i64);
        Some(out)
    }
}

// Only replace known atlases, never a mod with the same name.
pub(super) fn artwork(path: &str, src: &RgbaImage) -> Option<RgbaImage> {
    let name = path.rsplit(['/', '\\']).next()?;
    if name.get(..3)?.eq_ignore_ascii_case("bl_") {
        return backlog::render(&name.to_ascii_lowercase(), src);
    }
    if matches!(src.dimensions(), (26, 25) | (30, 30) | (15, 15)) {
        return super::function::indicator(name, src);
    }
    if name.eq_ignore_ascii_case("title_logo1") {
        return match (src.dimensions(), checksum(src)) {
            ((673, 458), 0xdca6a3fd | 0xd8012ba7) | ((870, 321), 0x81054782) => Some(wordmark(src)),
            _ => None,
        };
    }
    if name.eq_ignore_ascii_case("menu_chk")
        && src.dimensions() == (20, 20)
        && checksum(src) == 0xa766765e
    {
        let mut out = RgbaImage::new(40, 40);
        check(&mut out, (0, 0, 20, 20), false);
        return Some(out);
    }
    if !name.get(..2)?.eq_ignore_ascii_case("a_") {
        return None;
    }
    let name = name.to_ascii_lowercase();
    match src.dimensions() {
        (950, 535) => {
            let page = name
                .strip_prefix("a_cg_cp")?
                .parse::<usize>()
                .ok()?
                .checked_sub(1)?;
            let known = [
                [0xda66f7e9, 0x380e9bd5],
                [0x0485e9b3; 2],
                [0xb35f1cce, 0xa9c4ce51],
                [0xedf616db, 0xa2ea368b],
                [0x672343db, 0x63010093],
                [0xb9462914, 0x3565374a],
                [0x3a7418f5, 0x5d3c90a8],
                [0xc834e82f, 0xe96afb06],
            ];
            if !known.get(page)?.contains(&checksum(src)) {
                return None;
            }
            let mut out = RgbaImage::new(1900, 1070);
            for y in 0..5 {
                for x in 0..5 {
                    picture(src, &mut out, (x * 190, y * 107, 190, 107));
                }
            }
            Some(out)
        }
        (1120, 700 | 325) if name.starts_with("a_snd_cp") => {
            let offset = match (name.as_str(), checksum(src)) {
                ("a_snd_cp1", 0x42ea7900) => 0,
                ("a_snd_cp2", 0xbe2044f1) => 28,
                ("a_snd_cp3", 0x285d599c) => 56,
                _ => return None,
            };
            Some(playlist(src, offset))
        }
        (591, 41) => {
            let n = name.strip_prefix("a_sndt_")?.parse::<u8>().ok()?;
            let (_, crc, title) = TRACKS.iter().find(|t| t.0 == n)?;
            if *crc != checksum(src) {
                return None;
            }
            let mut out = RgbaImage::new(1182, 82);
            let cell = ink_bounds(src, (2, 1, 587, 39), 100)?;
            lettering(&mut out, title, cell, WHITE, Face::Mincho);
            Some(out)
        }
        _ => None,
    }
}

fn ink_bounds(src: &RgbaImage, (x, y, w, h): Cell, threshold: u8) -> Option<Cell> {
    let (mut left, mut top, mut right, mut bottom) = (x + w, y + h, x, y);
    for j in y..y + h {
        for i in x..x + w {
            if src[(i, j)][3] > threshold {
                left = left.min(i);
                right = right.max(i + 1);
                top = top.min(j);
                bottom = bottom.max(j + 1);
            }
        }
    }
    if right <= left || bottom <= top {
        return None;
    }
    Some((left, top, right - left, bottom - top))
}

// The playlist puts the three bonus arrangements after track 47. Its
// instrumental versions appear in reverse order from the now-playing IDs.
const PLAY_ORDER: [u8; 69] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 66, 65, 67,
    48, 49, 50, 51, 52, 53, 54, 55, 60, 61, 62, 63, 64, 81, 80, 71, 72, 73, 74,
];
const TRACKS: [(u8, u32, &str); 69] = [
    (1, 0xa71f25da, "さくら、Reincarnation"),
    (2, 0x85a9ba14, "さくら、もゆ。 -title arrange-"),
    (3, 0x32d7b5bc, "桜並木の満開の下に"),
    (4, 0xd43cf9bc, "咲き誇る日々"),
    (5, 0x7234c7c5, "Friendship"),
    (6, 0x5738931e, "時計台の下で"),
    (7, 0xbdc7c01f, "あかねいろの情景"),
    (8, 0x17ab01eb, "桜月夜"),
    (9, 0x4c6d586e, "麗らかな生活"),
    (10, 0x471227ee, "さくらいろのせかい"),
    (11, 0xa60ca6d6, "プリティーリズム"),
    (12, 0x8155fd60, "なちゅらるガール"),
    (13, 0x7796db02, "DING! DONG!"),
    (14, 0xd59241af, "春はみじかし恋せよ乙女"),
    (15, 0x8d32d4c3, "不思議パンタシア"),
    (16, 0x71d09856, "はるのあしあと"),
    (17, 0xd3ace556, "リトルガール"),
    (18, 0x5ede82c8, "Shrine maiden"),
    (19, 0x5cb89997, "満月の夜会"),
    (20, 0x5d3286dd, "久遠アリア"),
    (21, 0xf550ed25, "抑えきれない想い"),
    (22, 0x4b632b38, "三日月の小夜曲-クレセントムーンセレナーデ-"),
    (23, 0xf5b4b466, "くすりゆびのぬくもり"),
    (24, 0x2e882304, "世界でいちばん優しい時間"),
    (25, 0xd0beadac, "忘れたいはずのなにか"),
    (26, 0xd1b7f5af, "愁い"),
    (27, 0x52cb438d, "忍び寄る運命"),
    (28, 0xb5fe4da5, "periculum."),
    (29, 0xe2da4a26, "桜雨"),
    (30, 0xdb2204e9, "シュレーディンガーの夢"),
    (31, 0xac1db869, "失われた刻をもとめて"),
    (32, 0x6df3bf5c, "遥か彼方/Re:frain"),
    (33, 0x8c6e35ff, "終わりなきナガレの果てに"),
    (34, 0xec6d150f, "春と修羅"),
    (35, 0x45fdeea9, "モーメンタリィー・ハザード"),
    (36, 0x0e7ef7f9, "Annihilation World's"),
    (37, 0x444bbdfe, "さあ、咲き誇れ！"),
    (38, 0x2c597b55, "朧月夜-spring night with a hazy moon-"),
    (39, 0x1eccc038, "夜会(カコ)の記憶"),
    (40, 0xf7aa5f57, "聖夜をめぐるまほう"),
    (41, 0x4cc62421, "神様からの手紙"),
    (42, 0xae023045, "Reincarnation Ⅰ"),
    (43, 0x4fa67c5b, "Reincarnation Ⅱ"),
    (44, 0xf82ece98, "Reincarnation Ⅲ"),
    (45, 0x2d34dad8, "Never land -よるのくに-"),
    (46, 0x712fb47e, "少女たちの夜会Ⅰ"),
    (47, 0x3a348ca0, "少女たちの夜会Ⅱ"),
    (48, 0xecc3ae7d, "地上の、ひとひら"),
    (49, 0x5f1e02a7, "さよならを言う前に"),
    (50, 0xfe059f6b, "この美しい世界"),
    (51, 0xdfe8c4ac, "光ある場所へ"),
    (52, 0x8b88bf57, "ほしめぐるまほう"),
    (53, 0x7d13ced0, "ホーリーナイト"),
    (54, 0x8d085998, "わたしの想い"),
    (55, 0xa336aaf8, "桜流"),
    (60, 0x374dbc28, "さくら、Reincarnation -Arrange-"),
    (61, 0x28972d3c, "輪廻 -Arrange-"),
    (62, 0x457a3e26, "さくら、もゆ。 -orgel Arrange-"),
    (63, 0x28a71506, "終わらない物語 -Arrange-"),
    (64, 0x5ded8edd, "花あかりの時 -Arrange-"),
    (65, 0xc1d9bc45, "満月の夜会 -Arrange-"),
    (66, 0xc58fa76f, "少女たちの夜会Ⅱ ver2"),
    (67, 0xf214cf8f, "はるのあしあと -Arrange-"),
    (71, 0xdd60293a, "輪廻"),
    (72, 0x417d84d0, "さくら、もゆ。"),
    (73, 0xc30b182d, "終わらない物語"),
    (74, 0xf31248e1, "花あかりの時"),
    (80, 0x866ac3c3, "さくら、もゆ。 -Instrumental-"),
    (81, 0xd629d5a2, "さくら、もゆ。 -Instrumental feat.HARU-"),
];

fn playlist(src: &RgbaImage, offset: usize) -> RgbaImage {
    // The locked column has the whole blossom, with the question marks
    // confined to the gap between its two flowers.
    let mask = image::GrayImage::from_fn(280, 23, |x, y| {
        let a = if (90..190).contains(&x) {
            0
        } else {
            ((src[(840 + x, y + 1)][0] as f32 - 41.) * 255. / 86.).round() as u8
        };
        image::Luma([a])
    });
    let petals = imageops::resize(&mask, 560, 46, imageops::FilterType::CatmullRom);
    let mut tile = RgbaImage::new(2240, 50);
    for (state, paper, flower) in [
        (0, Rgba([41u8, 24, 16, 153]), Rgba([127u8, 116, 112, 153])),
        (1, Rgba([236, 204, 172, 255]), Rgba([197, 168, 141, 255])),
        (2, WHITE, Rgba([212, 209, 207, 255])),
        (3, Rgba([41, 24, 16, 153]), Rgba([127, 116, 112, 153])),
    ] {
        for (x, y, p) in petals.enumerate_pixels() {
            let a = ((p[0] as f32 - 127.5) * 2. + 127.5).clamp(0., 255.) / 255.;
            tile[(state * 560 + x, y + 2)] = Rgba(std::array::from_fn(|k| {
                (paper[k] as f32 * (1. - a) + flower[k] as f32 * a).round() as u8
            }));
        }
        for j in [0, 24] {
            for i in 0..280 {
                fill(
                    &mut tile,
                    (state * 280 + i, j, 1, 1),
                    src[(state * 280 + i, j)],
                );
            }
        }
    }
    lettering(&mut tile, "?  ?  ?", (956, 7, 49, 11), WHITE, Face::Mincho);
    let mut out = RgbaImage::new(2240, src.height() * 2);
    for row in 0..src.height() / 25 {
        let y = row * 25;
        imageops::replace(&mut out, &tile, 0, (y * 2) as i64);
        let id = PLAY_ORDER[offset + row as usize];
        let title = TRACKS.iter().find(|t| t.0 == id).unwrap().2;
        let (x, t, w, h) = ink_bounds(src, (0, y + 2, 280, 21), 190).unwrap();
        for (state, ink) in [WHITE, DARK, DARK].into_iter().enumerate() {
            lettering(
                &mut out,
                title,
                (x + 280 * state as u32, t, w, h),
                ink,
                Face::Mincho,
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires local ALBUM and title sheets"]
    fn gallery_reuses_title_logo_without_a_font() {
        use std::{fs, path::PathBuf};
        let root = PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap());
        let sky = fs::read(root.join("0/title_bg1_a.art")).unwrap();
        for i in [0, 1, 2, 4] {
            let dir = root.join(i.to_string());
            let mut game = GameData::default();
            game.vfs.add_loose_file("graph/title_bg1_A", sky.clone());
            for name in ["title_logo1", "a_top_s1"] {
                game.vfs.add_loose_file(
                    &format!("graph/{name}"),
                    fs::read(dir.join(format!("{name}.art"))).unwrap(),
                );
            }
            let mut opts = Options::default();
            opts.gallery = Gallery::load(&game).map(std::sync::Arc::new);
            let bg = load_picture(&game, "graph/a_top_s1").unwrap();
            let mut source = DynamicImage::ImageRgba8(bg);
            let img = opts.render("patch/A_TOP_S1", &source).unwrap().into_rgba8();
            assert_eq!(img.dimensions(), (2560, 1440));
            let logo = artwork(
                "title_logo1",
                &load_picture(&game, "graph/title_logo1").unwrap(),
            )
            .unwrap();
            let (x, y) = if i == 4 { (106, 322) } else { (268, 216) };
            for (u, v, pixel) in logo
                .enumerate_pixels()
                .filter(|(_, _, p)| p[3] == 255)
                .step_by(97)
            {
                assert_eq!(img[(x + u, y + v)], *pixel);
            }
            if let Some(dir) = std::env::var_os("SAKURA_OPTION_PREVIEW") {
                img.save(PathBuf::from(dir).join(format!("gallery-{i}.png")))
                    .unwrap();
            }
            source.as_mut_rgba8().unwrap()[(0, 0)][0] ^= 1;
            assert!(opts.render("graph/a_top_s1", &source).is_none());
        }
    }
    #[test]
    fn exact_atlas_expansion() {
        let src = RgbaImage::from_fn(17, 19, |x, y| Rgba([x as u8, y as u8, 130, (x * y) as u8]));
        let out = double(&src);
        for (x, y, p) in out.enumerate_pixels() {
            assert_eq!(p, &src[(x / 2, y / 2)]);
        }
    }

    #[test]
    fn both_checkmarks_keep_their_cell_and_transparency() {
        let mut img = RgbaImage::from_pixel(824, 1296, PEACH);
        checks(&mut img);
        for x in [718, 770] {
            assert_eq!(img[(x, 1248)][3], 0);
            assert_eq!(img[(x + 14, 1280)][3], 255);
            assert!((0..52).any(|i| (0..48).any(|j| matches!(img[(x + i, 1248 + j)][3], 1..=254))));
        }
        assert_eq!(img[(717, 1270)], PEACH);
        assert_eq!(img[(822, 1270)], PEACH);
    }
    #[test]
    fn font_picker_thumb_preserves_rules_and_states() {
        let mut img = RgbaImage::from_pixel(815, 1192, PEACH);
        font_scroll(&mut img);
        for (x, hover) in [(734, false), (774, true)] {
            for y in [1128, 1131, 1188, 1191] {
                assert!((x..x + 40).all(|i| img[(i, y)] == PEACH));
            }
            for y in [1148, 1171] {
                assert_eq!(img[(x + 20, y)] == WHITE, !hover);
                assert_eq!(img[(x + 1, y)] == WHITE, hover);
                assert!((x..x + 20).any(|i| (154..255).contains(&img[(i, y)][3])));
            }
            assert_eq!(img[(x + 20, 1160)] == WHITE, hover);
        }
        assert_eq!(img[(733, 1160)], PEACH);
        assert_eq!(img[(814, 1160)], PEACH);
    }

    #[test]
    fn playlist_has_one_label_for_every_track() {
        let mut ids = PLAY_ORDER;
        ids.sort_unstable();
        assert_eq!(ids, TRACKS.map(|t| t.0));
        let font = Face::Mincho.font();
        for (_, _, title) in TRACKS {
            for c in title.chars() {
                assert_ne!(font.glyph_id(c).0, 0, "{title}: {c}");
            }
        }
        for (k, w, h) in [
            ("a_snd_cp3", 1120, 325),
            ("a_sndt_001", 591, 41),
            ("a_cg_cp1", 950, 535),
        ] {
            assert!(artwork(k, &RgbaImage::new(w, h)).is_none());
        }
    }

    #[test]
    fn transparent_and_neighboring_cells_cannot_tint_the_preview() {
        let mut src = RgbaImage::from_pixel(8, 2, Rgba([255, 0, 0, 255]));
        for y in 0..2 {
            for x in 0..4 {
                src[(x, y)] = if x < 2 {
                    Rgba([255, 255, 255, 0])
                } else {
                    Rgba([0, 0, 240, 255])
                };
            }
        }
        let mut out = RgbaImage::new(16, 4);
        picture(&src, &mut out, (0, 0, 4, 2));
        for (x, _, p) in out.enumerate_pixels() {
            assert_eq!((p[0], p[1]), (0, 0));
            if x >= 8 {
                assert_eq!(p[3], 0);
            }
        }
    }

    #[test]
    #[ignore = "requires the local release UI atlases"]
    fn fixed_art_is_independent_of_font_and_scale() {
        use std::{collections::HashMap, fs, path::PathBuf};
        let root = PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap());
        let windir = PathBuf::from(std::env::var_os("WINDIR").unwrap());
        let mut game = GameData::default();
        let ids = ["msyh.ttc", "simkai.ttf"].map(|file| {
            game.fontface_manager
                .add_font_file(&windir.join("Fonts").join(file))
                .unwrap()
        });
        let mut total = 0;
        for entry in fs::read_dir(root).unwrap().flatten() {
            let dir = entry.path();
            if !dir.join("opt_sheet3.nvsg").exists() {
                continue;
            }
            game.vfs.add_loose_file(
                "graph/opt_sheet3",
                fs::read(dir.join("opt_sheet3.nvsg")).unwrap(),
            );
            let mut opts = Options::default();
            let mut reference = HashMap::new();
            for (run, id) in ids.into_iter().enumerate() {
                let name = game.fontface_manager.get_font_name(id).unwrap();
                game.fontface_manager.set_system_fontface_id(id);
                game.fontface_manager.set_current_font_name(&name);
                opts.sync(&game);
                opts.applied.percent = if run == 0 { 70 } else { 150 };
                let mut songs = 0;
                for file in fs::read_dir(&dir).unwrap().flatten() {
                    let path = file.path();
                    let key = path.file_stem().unwrap().to_str().unwrap();
                    let region = match key {
                        "title_logo1" => None,
                        "slf_prt_sheet" => Some((0, 432, 630, 180)),
                        "slf_load_bg" | "slf_save_bg" => Some((0, 0, 1280, 220)),
                        "a_mas_p1" => Some((0, 120, 1200, 392)),
                        "a_bu_cp1" => Some((0, 0, 1170, 100)),
                        "a_bus_s1" | "a_mem_s1" | "a_cg_s1" | "a_mov_s1" | "a_snd_s1" => {
                            Some((0, 0, 46, 220))
                        }
                        "opt_sheet1" | "opt_sheet2" | "opt_sheet3" => Some((0, 0, 48, 185)),
                        "menu_bg" => Some((0, 0, 419, 90)),
                        _ if key.starts_with("a_sndt_") => {
                            songs += 1;
                            None
                        }
                        _ if ["a_snd_cp", "a_cg_cp", "opt_o_pts", "opt_v_pts"]
                            .iter()
                            .any(|prefix| key.starts_with(prefix)) =>
                        {
                            None
                        }
                        _ => continue,
                    };
                    let mut tex = NvsgTexture::new(key);
                    tex.read_texture(&fs::read(&path).unwrap(), |_| true)
                        .unwrap();
                    let src = tex.get_texture(0).unwrap();
                    let image = opts
                        .render(key, &src)
                        .unwrap_or_else(|| panic!("{path:?}"))
                        .into_rgba8();
                    assert_eq!(image.dimensions(), (src.width() * 2, src.height() * 2));
                    let sum = if let Some((x, y, w, h)) = region {
                        checksum(&imageops::crop_imm(&image, 2 * x, 2 * y, 2 * w, 2 * h).to_image())
                    } else {
                        checksum(&image)
                    };
                    if run == 0 {
                        reference.insert(key.to_owned(), sum);
                    } else {
                        assert_eq!(reference[key], sum, "{path:?}");
                    }
                    if key == "a_mas_p1" {
                        for row in 0..2 {
                            for col in 0..16 {
                                let (x, y) = (80 * col, 784 + 80 * row);
                                let bg = image[(x + 6, y + 6)];
                                assert!(
                                    (8..72).any(|i| (8..72).any(|j| image[(x + i, y + j)] != bg)),
                                    "invisible symbol {row} {col}"
                                );
                            }
                        }
                    }
                    total += 1;
                }
                if dir.join("a_snd_cp1.art").exists() {
                    assert_eq!(songs, 69);
                }
            }
        }
        assert!(total > 0);
    }
}
