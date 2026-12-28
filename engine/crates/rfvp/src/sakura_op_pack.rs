//! Materialize optional OP differences once, before the game window opens.
//! The original movie is read-only. Both editions use the same block format
//! as tools/build_op.py. A failed installation must never block game startup.
use super::startup;
use crate::vm_runner::sakura_rewind::digest;
use anyhow::{ensure, Context, Result};
use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::path::Path;

const BLOCK: usize = 4 * 1024 * 1024;
const MAX_BYTES: u64 = 512 * 1024 * 1024;

fn reconstruct(original: &mut File, diff: &mut File, mut output: impl Write) -> Result<()> {
    let mut header = [0; 24];
    diff.read_exact(&mut header)?;
    ensure!(&header[..8] == b"SKOPD001", "invalid OP patch");
    let source_len = u64::from_le_bytes(header[8..16].try_into()?);
    let size = u64::from_le_bytes(header[16..24].try_into()?);
    ensure!(
        (1..=MAX_BYTES).contains(&source_len) && original.metadata()?.len() == source_len,
        "original WMV size mismatch"
    );
    ensure!((source_len..=MAX_BYTES).contains(&size), "invalid OP length");
    let mut base = vec![0; BLOCK];
    let mut block = vec![0; BLOCK];
    let mut left = size;
    let mut available = source_len;
    while left > 0 {
        if available == 0 {
            original.rewind()?;
            available = source_len;
        }
        let len = available.min(left).min(BLOCK as u64) as usize;
        let mut before = [0; 32];
        let mut after = [0; 32];
        diff.read_exact(&mut before)?;
        diff.read_exact(&mut after)?;
        original.read_exact(&mut base[..len])?;
        ensure!(digest(&base[..len])? == before, "original WMV mismatch");
        diff.read_exact(&mut block[..len])?;
        for (byte, old) in block[..len].iter_mut().zip(&base) {
            *byte = byte.wrapping_add(*old);
        }
        ensure!(digest(&block[..len])? == after, "damaged OP patch");
        output.write_all(&block[..len])?;
        left -= len as u64;
        available -= len as u64;
    }
    ensure!(diff.read(&mut [0])? == 0, "unexpected trailing OP data");
    Ok(())
}

fn install(wmv: &Path, diff: &Path, dest: &Path, check: bool) -> Result<()> {
    let mut original = File::open(wmv).context("open original WMV")?;
    let mut patch = File::open(diff)?;
    if check {
        return reconstruct(&mut original, &mut patch, std::io::sink());
    }
    let tmp = dest.with_extension(format!("{}.part", std::process::id()));
    let mut file = File::create_new(&tmp)?;
    let result = reconstruct(&mut original, &mut patch, &mut file).and_then(|_| Ok(file.sync_all()?));
    drop(file);
    let result = result.and_then(|_| {
        ensure!(!dest.try_exists()?, "OP already installed");
        Ok(fs::rename(&tmp, dest)?)
    });
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub(super) fn prepare(dir: &Path, game: &Path, steam: bool, check: bool) {
    let folder = dir.join(if steam { "OP-1440p60-Steam" } else { "OP-1440p60" });
    for id in ["01", "02"] {
        let diff = folder.join(format!("{id}.opdiff"));
        let dest = diff.with_extension("mp4");
        if !diff.is_file() || (!check && dest.exists()) {
            continue;
        }
        let wmv = game.join("movie").join(format!("{id}.wmv"));
        match install(&wmv, &diff, &dest, check) {
            Ok(()) => startup::note(&format!("OP{id} patch {}", if check { "verified" } else { "installed" })),
            Err(e) => startup::note(&format!("warning OP{id} patch unavailable: {e:#}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn op_patch_checks_both_sides_and_preserves_files() {
        let dir = std::env::temp_dir().join(format!("sakura-op-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let src = dir.join("01.wmv");
        let diff = dir.join("01.opdiff");
        let dest = dir.join("01.mp4");
        let original = [250, 1, 9];
        let target = [1, 50, 0, 40, 1];
        let mut data = b"SKOPD001".to_vec();
        data.extend(3u64.to_le_bytes());
        data.extend(5u64.to_le_bytes());
        for chunk in target.chunks(3) {
            data.extend(digest(&original[..chunk.len()]).unwrap());
            data.extend(digest(chunk).unwrap());
            data.extend(chunk.iter().zip(original).map(|(a, b)| a.wrapping_sub(b)));
        }
        fs::write(&diff, &data).unwrap();
        fs::write(&src, [0; 3]).unwrap();
        assert!(install(&src, &diff, &dest, false).is_err());
        fs::write(&src, original).unwrap();
        install(&src, &diff, &dest, true).unwrap();
        assert!(!dest.exists());
        let end = data.len() - 1;
        data[end] ^= 1;
        fs::write(&diff, &data).unwrap();
        assert!(install(&src, &diff, &dest, false).is_err());
        assert!(!dest.exists());
        data[end] ^= 1;
        fs::write(&diff, &data).unwrap();
        install(&src, &diff, &dest, false).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), target);
        assert!(install(&src, &diff, &dest, false).is_err());
        assert_eq!(fs::read(&src).unwrap(), original);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        for path in [src, diff, dest] {
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    #[ignore = "requires a fresh unpacked optional pack and the matching local game"]
    fn op_patch_from_local_pack() {
        let dir = std::env::current_exe().unwrap();
        let dir = dir.parent().unwrap();
        let steam = dir.join("OP-1440p60-Steam").is_dir();
        let game = std::env::var_os("FVP_BASE_PATH").unwrap();
        prepare(dir, Path::new(&game), steam, false);
        for id in ["01", "02"] {
            let folder = if steam { "OP-1440p60-Steam" } else { "OP-1440p60" };
            assert!(dir.join(folder).join(format!("{id}.mp4")).is_file());
        }
    }
}
