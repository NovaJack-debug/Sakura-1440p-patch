//! Re-ink the white capitals on known title sprites at display resolution.
//! Both releases have their own tracking, offsets and animated pink halo.
use super::*;
use ab_glyph::{Font, FontRef, PxScale};
use std::ops::Range;

const MAIN: [&str; 5] = ["NEWGAME", "CONTINUE", "ALBUM", "OPTION", "EXIT"];
const ALBUM: [&str; 6] = [
    "CGMODE",
    "MEMORYMODE",
    "MOVIEMODE",
    "SOUNDMODE",
    "BUSTSHOTMODE",
    "EXIT",
];

pub(super) fn main(
    out: &mut RgbaImage,
    src: &RgbaImage,
    index: usize,
    area: Range<u32>,
    rule: u32,
    steam: bool,
) {
    render(out, src, MAIN[index], area, 0..rule, steam);
}

pub(super) fn album(
    out: &mut RgbaImage,
    src: &RgbaImage,
    index: usize,
    area: Range<u32>,
    rule: u32,
    steam: bool,
) {
    for row in 0..16 {
        let top = row * 57;
        render(out, src, ALBUM[index], area.clone(), top..top + rule, steam);
    }
}

fn render(
    out: &mut RgbaImage,
    src: &RgbaImage,
    text: &str,
    area: Range<u32>,
    rows: Range<u32>,
    steam: bool,
) -> Option<()> {
    // White strokes are composited over pink. Green separates the two
    // even on the bright hover frames. R and Y nearly touch in MEMORY.
    // Three Steam buttons use a darker magenta. NEW GAME and OPTION
    // retain the light pink, especially on the highlighted frames.
    let pink = if steam && matches!(text, "CONTINUE" | "ALBUM" | "EXIT") {
        63u32
    } else {
        111
    };
    let threshold = if text == "MEMORYMODE" { 140 } else { 64 };
    let ink = |x, y| {
        let p = src[(x, y)];
        (p[1] as u32).saturating_sub(pink) * p[3] as u32 > threshold * (255 - pink)
    };
    // Walk from the right to exclude petals that enter the left margin.
    let mut end = area.end;
    let mut boxes = Vec::with_capacity(text.len());
    let mut first = rows.end;
    let mut last = rows.start;
    let occupied = |x| rows.clone().any(|y| ink(x, y));
    for ch in text.chars().rev() {
        while end > area.start && !occupied(end - 1) {
            end -= 1;
        }
        let mut left = end;
        while left > area.start && occupied(left - 1) {
            left -= 1;
        }
        if !(4..=34).contains(&(end - left)) {
            return None;
        }
        for x in left..end {
            for y in rows.clone() {
                if ink(x, y) {
                    first = first.min(y);
                    last = last.max(y);
                }
            }
        }
        boxes.push((ch, left, end));
        end = left;
    }
    if !(19..=25).contains(&last.saturating_sub(first)) {
        return None;
    }
    let font =
        FontRef::try_from_slice(crate::subsystem::resources::text_manager::PMINCHO_BYTES).ok()?;
    let mut glyphs = Vec::with_capacity(text.len());
    for &(ch, left, right) in &boxes {
        let id = font.glyph_id(ch);
        let reference = font.outline_glyph(id.with_scale(512.))?.px_bounds();
        let height = if "COGSU".contains(ch) { 44.0 } else { 42.0 };
        let scale = PxScale {
            x: 512. * (2 * (right - left)) as f32 / reference.width(),
            y: 512. * height / reference.height(),
        };
        let shape = font.outline_glyph(id.with_scale(scale))?;
        let bounds = shape.px_bounds();
        let x = (left + right).saturating_sub(bounds.width() as u32 / 2);
        let y = (first + last + 1).saturating_sub(bounds.height() as u32 / 2);
        glyphs.push((shape, x, y));
    }
    // Only repair pixels containing the original white ink. Sample nearby
    // halo pixels rather than flattening its varying intensity on hover.
    let start = boxes.last()?.1.saturating_sub(1);
    let stop = (boxes.first()?.2 + 1).min(src.width());
    for x in start..stop {
        for y in rows.clone() {
            if src[(x, y)][1] as u32 <= pink + 5 {
                continue;
            }
            let mut sum = [0u32; 4];
            let mut count = 0;
            for (dx, dy) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (1, -1),
                (-1, 1),
                (-1, -1),
            ] {
                for step in 1..=6 {
                    let u = x.wrapping_add_signed(dx * step);
                    let v = y.wrapping_add_signed(dy * step);
                    if u >= src.width() || !rows.contains(&v) {
                        break;
                    }
                    let p = src[(u, v)];
                    if p[1] as u32 <= pink + 5 {
                        for i in 0..4 {
                            sum[i] += p[i] as u32;
                        }
                        count += 1;
                        break;
                    }
                }
            }
            if count != 0 {
                let halo = Rgba(sum.map(|v| (v / count) as u8));
                for j in 0..2 {
                    for i in 0..2 {
                        out[(2 * x + i, 2 * y + j)] = halo;
                    }
                }
            }
        }
    }
    for (shape, x, y) in glyphs {
        shape.draw(|i, j, a| {
            if (2 * rows.start..2 * rows.end).contains(&(y + j)) && x + i < out.width() {
                let mut fg = WHITE;
                fg[3] = (a * 255.).round() as u8;
                out[(x + i, y + j)].blend(&fg);
            }
        });
    }
    Some(())
}
