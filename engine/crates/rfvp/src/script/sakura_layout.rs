//! Instruction-based bindings for the Sakura family. All addresses are native
//! PCs in the verified, ordinary HCB, before any of our additions at the end.
//! A string or metadata record that looks like code is never a candidate.
use anyhow::{ensure, Context, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Log {
    pub hits: [usize; 5],
    pub sheet: usize,
    pub speaker: usize,
    pub input: usize,
    pub offsets: u16,
    pub click: usize,
    pub join: usize,
    pub selected: u16,
    pub slots: u16,
    pub ages: u16,
    pub voices: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Rewind {
    pub rows: [usize; 2],
    pub commit: usize,
    pub clear: usize,
    pub held: usize,
    pub input: usize,
    pub wait: usize,
    pub cleanup: usize,
    pub flags: [u16; 3],
    pub log: Option<Log>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Camera {
    pub steps: [usize; 4],
    pub resets: [usize; 2],
    pub auto: usize,
    pub move_fn: usize,
    pub previous_fn: usize,
    pub depth: u16,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Layout {
    pub rewind: Option<Rewind>,
    pub checkpoint: Option<[usize; 2]>,
    pub font: Option<[usize; 3]>,
    pub camera: Option<Camera>,
}

pub(crate) fn next(b: &[u8], pc: usize) -> Option<usize> {
    let operands = match *b.get(pc)? {
        2 | 6 | 7 | 10 | 13 => 4,
        1 | 3 | 11 | 15 | 17 | 21 | 23 => 2,
        12 | 16 | 18 | 22 | 24 => 1,
        14 => 1 + *b.get(pc + 1)? as usize,
        0..=39 => 0,
        _ => return None,
    };
    let end = pc + 1 + operands;
    (end <= b.len()).then_some(end)
}

pub(crate) fn word(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
pub(crate) fn target(b: &[u8], pc: usize) -> usize {
    u32::from_le_bytes(b[pc + 1..pc + 5].try_into().unwrap()) as usize
}

// Only need a small bounded set of candidates. Keep ambiguity distinct
// from absence so a later match cannot resurrect a discarded binding.
#[derive(Default)]
struct Sites {
    rows: Vec<usize>,
    clear: Vec<usize>,
    held: Vec<usize>,
    wait: Vec<usize>,
    cleanup: Vec<usize>,
    hits: Vec<usize>,
    clicks: Vec<usize>,
    save: Vec<usize>,
    current: Vec<usize>,
    choices: Vec<usize>,
    steps: Vec<usize>,
    resets: Vec<usize>,
    auto: Vec<usize>,
}

impl Sites {
    fn collect(&mut self, b: &[u8], pc: usize) {
        let a = &b[pc..];
        let (list, site) = match a {
            // HistorySet(name), HistorySet(text), HistorySet(voice), TextTest.
            [12, 0, 15, _, _, 3, 26, 0, 12, 1, 15, _, _, 3, 26, 0, 12, 2, 15, _, _, 3, 26, 0, 15, _, _, 3, 131, 0, 20, 21, _, _, ..] => {
                (&mut self.rows, pc + 16)
            }
            [12, 0, 3, 111, 0, 8, 8, 3, 26, 0, 8, 21, _, _, 8, 21, _, _, 9, 21, _, _, 4, 4, ..] => {
                (&mut self.clear, pc)
            }
            // InputGetState & Ctrl, skip flag, local 17, jump to the input loop.
            [3, 34, 0, 20, 12, 1, 31, 15, _, _, 12, 1, 34, 33, 7, _, _, _, _, 9, 22, 17, 2, _, _, _, _, 6, _, _, _, _, 8, 22, 17, 8, 2, ..] => {
                (&mut self.held, pc + 27)
            }
            [8, 22, 15, 15, _, _, 9, 34, 7, _, _, _, _, 15, _, _, 8, 34, 15, _, _, 12, 0, 34, 33, 7, ..] => {
                (&mut self.wait, pc)
            }
            [12, 0, 21, _, _, 6, _, _, _, _, 8, 21, _, _, 2, _, _, _, _, 8, 21, _, _, 9, 21, _, _, 4, 4, 1, 0, 0, ..] => {
                (&mut self.cleanup, pc + 14)
            }
            [11, _, _, 9, 3, 76, 0, 20, 9, 34, 7, _, _, _, _, 12, 0..=4, 17, _, _, 17, _, _, 8, 35, 7, _, _, _, _, 12, _, 21, _, _, 6, _, _, _, _, ..] => {
                (&mut self.hits, pc + 7)
            }
            [3, 31, 0, 20, 12, 2, 31, 3, 31, 0, 20, 12, 0, 31, 33, 7, _, _, _, _, 15, _, _, 12, 1, 27, 17, _, _, 17, _, _, 22, 0, 16, 0, 15, _, _, 12, 1, 27, 17, _, _, 17, _, _, 2, _, _, _, _, ..] => {
                (&mut self.clicks, pc + 20)
            }
            [12, 3, 8, 3, 93, 0, 20, 22, 0, 3, 133, 0, 20, 22, 0, 16, 0, 9, 34, 7, _, _, _, _, 2, _, _, _, _, 4, 4, ..] => {
                (&mut self.save, pc + 6)
            }
            // TextFontGet → TextFontName → TextPrint, or a name saved
            // in local 1 while the script selects its own preview font.
            [3, 115, 0, 20, 3, 116, 0, 20, 3, 123, 0, ..] => (&mut self.current, pc + 8),
            [16, 254, 3, 116, 0, 20, 22, 1, 16, 0, 16, 254, 8, 3, 113, 0, 16, 0, 16, 1, 3, 123, 0, 4, 4, ..] => {
                (&mut self.choices, pc + 20)
            }
            // Two pairs of zoom buttons, one reset per viewer, and the
            // previous-image switch inside the common camera routine.
            [16, 252, 12, 1, 25, 11, 150, 0, 12, 1, 12, 0, 12, 1, 25, 12, 1, 8, 8, 8, 8, 2, _, _, _, _, 8, 21, _, _, 16, 6, 12, 1, 26 | 27, 22, 6, ..] => {
                (&mut self.steps, pc + 21)
            }
            [15, _, _, 15, _, _, 16, 0, 12, 3, 12, 1, 25, 12, 1, 25, 12, 1, 8, 8, 8, 2, _, _, _, _, 15, _, _, 21, _, _, 15, _, _, 21, _, _, 9, 21, ..] => {
                (&mut self.resets, pc + 21)
            }
            [3, 9, 0, 16, 254, 12, 1, 34, 7, _, _, _, _, 12, 1, 8, 2, _, _, _, _, 6, _, _, _, _, 12, 0, 8, 2, _, _, _, _, 15, _, _, 12, 1, 34, ..] => {
                (&mut self.auto, pc + 16)
            }
            _ => return,
        };
        if list.len() < 8 {
            list.push(site);
        }
    }

    fn log(&self, b: &[u8], globals: usize, boundary: &[bool]) -> Option<Log> {
        let hits: [usize; 5] = self.hits.as_slice().try_into().ok()?;
        let &[click] = self.clicks.as_slice() else {
            return None;
        };
        let first = hits[0];
        let join = target(b, click - 5);
        let selected = word(b, click + 1);
        let slots = word(b, click + 7);
        let voices = word(b, click + 10);
        let ages = word(b, first + 14);
        // Two separate, stack-balanced highlight blocks precede the shared
        // click test. Follow the sheet routine to its row -> Y table.
        let input = click.checked_sub(20)?;
        let sheet = input.checked_sub(116)?;
        let speaker = sheet + 21;
        let code = &b[sheet..input];
        if !boundary[sheet]
            || !boundary[speaker]
            || !boundary[input]
            || code[..4] != [11, 212, 9, 15]
            || code[6..14] != [12, 1, 27, 26, 11, 213, 9, 15]
            || code[16] != 2
            || code[21..25] != [11, 206, 9, 15]
            || code[27..31] != [12, 1, 27, 17]
            || code[33..38] != [26, 11, 207, 9, 15]
            || code[40..44] != [12, 1, 27, 17]
            || code[46] != 17
            || word(code, 47) != voices
            || code[49] != 2
            || [4, 14, 25, 38].iter().any(|&i| word(code, i) != selected)
            || [31, 44].iter().any(|&i| word(code, i) != slots)
            || code[102] != 2
            || code[107..] != [20, 11, 140, 0, 26, 8, 3, 88, 0]
        {
            return None;
        }
        let place = target(code, 16);
        if !boundary.get(place).copied().unwrap_or(false)
            || b.get(place + 20..place + 30)? != [16, 252, 12, 0, 16, 254, 12, 1, 27, 17]
            || b.get(place + 32..place + 35)? != [3, 90, 0]
        {
            return None;
        }
        let offsets = word(b, place + 30);
        if !valid_globals(&[selected, slots, ages, voices, offsets], globals)
            || hits[4] + 33 > sheet
            || join < click + 33
            || join + 10 > b.len()
            || !boundary[join]
            || b[join] != 6
            || !boundary.get(target(b, join)).copied().unwrap_or(false)
            || b[join + 5] != 15
            || word(b, join + 6) != selected
            || b[join + 8..join + 10] != [12, 10]
            || word(b, click + 17) != selected
            || word(b, click + 23) != slots
        {
            return None;
        }
        let end = target(b, first + 28);
        if end <= hits[4] || end >= click || !boundary[end] {
            return None;
        }
        for (i, pc) in hits.into_iter().enumerate() {
            // The slot table is independent of the screen row and the
            // age table. Do not derive either global from the selected ID.
            if word(b, pc - 6) as usize != 2516 + i
                || b[pc + 9] as usize != i
                || b[pc + 24] as usize != i + 1
                || word(b, pc + 11) != slots
                || word(b, pc + 14) != ages
                || word(b, pc + 26) != selected
                || target(b, pc + 28) != end
                || [target(b, pc + 3), target(b, pc + 18)]
                    .iter()
                    .any(|&x| x <= pc || x > end || !boundary[x])
            {
                return None;
            }
        }
        Some(Log {
            hits,
            sheet,
            speaker,
            input,
            offsets,
            click,
            join,
            selected,
            slots,
            ages,
            voices,
        })
    }

    fn rewind(&self, b: &[u8], globals: usize, boundary: &[bool]) -> Option<Rewind> {
        let (&[r1, r2], &[clear], &[held], &[wait], &[cleanup]) = (
            self.rows.as_slice(),
            self.clear.as_slice(),
            self.held.as_slice(),
            self.wait.as_slice(),
            self.cleanup.as_slice(),
        ) else {
            return None;
        };
        let input = target(b, held);
        if !(r1 < r2
            && r2 < clear
            && clear < held
            && held + 8 == input
            && input < wait
            && wait < cleanup)
            || cleanup - input > 8192
            || target(b, held - 13) != held + 5
            || b[r1..r1 + 18] != b[r2..r2 + 18]
            || word(b, r1 + 3) != word(b, wait + 14)
            || target(b, cleanup) != cleanup + 15
            || !boundary
                .get(target(b, cleanup - 9))
                .copied()
                .unwrap_or(false)
        {
            return None;
        }
        let mut skip = (input..wait)
            .filter(|&pc| boundary[pc] && b[pc] == 15 && b[pc + 3..pc + 7] == [9, 35, 32, 7]);
        let flags = [
            word(b, cleanup - 11),
            word(b, skip.next()? + 1),
            word(b, held - 19),
        ];
        if skip.next().is_some() || !valid_globals(&flags, globals) {
            return None;
        }
        let log = self
            .log(b, globals, boundary)
            .filter(|log| log.hits[0] > cleanup);
        Some(Rewind {
            rows: [r1, r2],
            commit: clear + 5,
            clear,
            held,
            input,
            wait,
            cleanup,
            flags,
            log,
        })
    }

    fn camera(&self, b: &[u8], globals: usize, boundary: &[bool]) -> Option<Camera> {
        let steps: [usize; 4] = self.steps.as_slice().try_into().ok()?;
        let resets: [usize; 2] = self.resets.as_slice().try_into().ok()?;
        let &[auto] = self.auto.as_slice() else {
            return None;
        };
        let move_fn = target(b, steps[0]);
        let reset_fn = target(b, resets[0]);
        let previous_fn = target(b, auto);
        let depth = word(b, resets[0] + 9);
        let function = |pc: usize, arity: u8| {
            boundary.get(pc) == Some(&true) && b.get(pc..pc + 2) == Some(&[1, arity])
        };
        if !function(move_fn, 13)
            || !function(reset_fn, 12)
            || !function(previous_fn, 2)
            || !(steps[0] < steps[1]
                && steps[1] < resets[0]
                && resets[0] < steps[2]
                && steps[2] < steps[3]
                && steps[3] < resets[1]
                && resets[1] < move_fn
                && move_fn < auto
                && auto < reset_fn)
            || steps
                .iter()
                .enumerate()
                .any(|(i, &pc)| target(b, pc) != move_fn || b[pc + 13] != 26 + (i % 2) as u8)
            || resets.iter().any(|&pc| {
                target(b, pc) != reset_fn
                    || word(b, pc + 9) != depth
                    || word(b, pc - 20) != word(b, pc + 6)
                    || word(b, pc - 17) != word(b, pc + 12)
            })
            || !valid_globals(&[depth], globals)
            || b.get(reset_fn + 27..reset_fn + 29) != Some(&[8, 2])
            || reset_fn + 35 > b.len()
            || target(b, reset_fn + 28) != move_fn
            || b[reset_fn + 33..reset_fn + 35] != [4, 4]
            || target(b, auto - 8) != auto + 10
            || target(b, auto + 5) != auto + 18
            || target(b, auto + 13) != previous_fn
        {
            return None;
        }
        Some(Camera {
            steps,
            resets,
            auto,
            move_fn,
            previous_fn,
            depth,
        })
    }
}

fn valid_globals(ids: &[u16], count: usize) -> bool {
    ids.iter()
        .enumerate()
        .all(|(i, &v)| v != 0 && (v as usize) < count && !ids[..i].contains(&v))
}

pub(crate) fn resolve(b: &[u8]) -> Result<Layout> {
    ensure!(b.len() >= 16, "HCB header is truncated");
    let end = u32::from_le_bytes(b[..4].try_into()?) as usize;
    ensure!(
        (4..=b.len() - 12).contains(&end),
        "invalid HCB metadata offset"
    );
    let globals = word(b, end + 4) as usize + word(b, end + 6) as usize;
    let b = &b[..end];
    let mut boundary = vec![false; end];
    let mut sites = Sites::default();
    let mut pc = 4;
    while pc < end {
        boundary[pc] = true;
        sites.collect(b, pc);
        pc = next(b, pc).context("invalid HCB instruction")?;
    }
    let font = match (sites.current.as_slice(), sites.choices.as_slice()) {
        (&[a, b], &[c]) if a < b && b < c => Some([a, b, c]),
        _ => None,
    };
    let checkpoint = match sites.save.as_slice() {
        &[pc] if target(b, pc + 13) == pc + 23 => Some([pc, pc + 6]),
        _ => None,
    };
    Ok(Layout {
        font,
        checkpoint,
        rewind: sites.rewind(b, globals, &boundary),
        camera: sites.camera(b, globals, &boundary),
    })
}

#[cfg(test)]
pub(crate) const REFERENCE: Rewind = Rewind {
    rows: [0x4d06d, 0x4d1fe],
    commit: 0x4d5a4,
    clear: 0x4d59f,
    held: 0x4d7cc,
    input: 0x4d7d4,
    wait: 0x4d8a8,
    cleanup: 0x4de7d,
    flags: [123, 126, 1964],
    log: Some(Log {
        hits: [0x8af07, 0x8af2f, 0x8af57, 0x8af7f, 0x8afa7],
        sheet: 0x8b1a9,
        speaker: 0x8b1be,
        input: 0x8b21d,
        offsets: 1322,
        click: 0x8b231,
        join: 0x8b252,
        selected: 1316,
        slots: 1327,
        ages: 1324,
        voices: 1325,
    }),
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sakura_rejects_truncated_and_inert_instructions() {
        assert!(resolve(&[0; 3]).is_err());
        assert_eq!(next(&[14, 5, 0], 0), None);
        assert_eq!(next(&[6, 0, 0], 0), None);
        let mut image = vec![0; 4];
        for _ in 0..2 {
            image.extend([14, 12, 3, 115, 0, 20, 3, 116, 0, 20, 3, 123, 0, 0]);
        }
        image.extend([
            16, 254, 3, 116, 0, 20, 22, 1, 16, 0, 16, 254, 8, 3, 113, 0, 16, 0, 16, 1, 3, 123, 0,
            4, 4,
        ]);
        let end = image.len() as u32;
        image[..4].copy_from_slice(&end.to_le_bytes());
        image.extend([0; 12]);
        let l = resolve(&image).unwrap();
        assert!(l.font.is_none() && l.rewind.is_none() && l.camera.is_none());
    }

    #[test]
    fn sakura_bindings_across_editions_and_relocation() {
        let Some(roots) = std::env::var_os("SAKURA_SCRIPT_ROOTS") else {
            return;
        };
        for root in std::env::split_paths(&roots) {
            let mut b = std::fs::read(root.join("Sakura.hcb")).unwrap();
            let layout = resolve(&b).unwrap();
            eprintln!("{} {layout:x?}", b.len());
            let g = layout.rewind.unwrap();
            let log = g.log.as_ref().unwrap();
            let cam = layout.camera.unwrap();
            let [first, _, last] = layout.font.unwrap();
            let save = layout.checkpoint.unwrap();
            if b.len() >= 5_000_000 {
                assert_eq!(g, REFERENCE);
                assert_eq!(save, [0x37aaf, 0x37ab5]);
                assert_eq!(cam.steps, [0x48dd9, 0x48e81, 0x4e536, 0x4e5d6]);
                assert_eq!([first, last], [0x923c2, 0x9543e]);
            }
            // Shift all executable instructions without changing any operands
            // other than branch destinations and the metadata boundary.
            let end = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
            let mut pc = 4;
            while pc < end {
                if matches!(b[pc], 2 | 6 | 7) {
                    let dest = target(&b, pc) as u32 + 7;
                    b[pc + 1..pc + 5].copy_from_slice(&dest.to_le_bytes());
                }
                pc = next(&b, pc).unwrap();
            }
            b.splice(4..4, [0; 7]);
            b[..4].copy_from_slice(&((end + 7) as u32).to_le_bytes());
            let shifted = resolve(&b).unwrap();
            assert_eq!(shifted.checkpoint.unwrap()[0], save[0] + 7);
            assert_eq!(shifted.font.unwrap()[2], last + 7);
            assert_eq!(shifted.camera.unwrap().auto, cam.auto + 7);
            let h = shifted.rewind.unwrap();
            assert_eq!(h.wait, g.wait + 7);
            assert_eq!(h.log.unwrap().click, log.click + 7);
            // If a LOG global disagrees, F7 can still use verified captures.
            b[log.hits[3] + 7 + 26] ^= 1;
            assert!(resolve(&b).unwrap().rewind.unwrap().log.is_none());
            b[g.commit + 7] = 9;
            assert!(resolve(&b).unwrap().rewind.is_none());
        }
    }
}
