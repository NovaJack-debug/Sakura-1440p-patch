
//! Per-edition store for manual, quick and auto histories. Indexes are replaced atomically;
//! immutable blocks are identified by the SHA-256 of their compressed bytes.
use super::{History, Point, BUDGET};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use anyhow::Context;
use std::{collections::{HashMap, HashSet}, fs, io::Write, os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf}, sync::Arc, time::{Duration, SystemTime, UNIX_EPOCH}};

type Hash = [u8; 32];
const LIMIT: u64 = 256 * 1024 * 1024;
const INDEX_LIMIT: u64 = 32 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
struct Row { index: u32, label: String, blocks: Vec<u32> }
#[derive(Serialize, Deserialize)]
struct Index { version: u8, save: Hash, time: u128, pending: bool, dictionary: Vec<Hash>, rows: Vec<Row> }

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptHashCertificate2(algorithm: *const u16, flags: u32, reserved: *mut std::ffi::c_void,
        input: *const u8, len: u32, output: *mut u8, size: *mut u32) -> i32;
}
pub(crate) fn digest(bytes: &[u8]) -> Result<Hash> {
    const SHA256: &[u16] = &[83, 72, 65, 50, 53, 54, 0];
    let mut hash = [0; 32];
    let mut size = 32;
    let len = bytes.len().try_into().context("hash input exceeds 4 GiB")?;
    // The Windows API writes at most size bytes and retains no pointers.
    let ok = unsafe { CryptHashCertificate2(SHA256.as_ptr(), 0, std::ptr::null_mut(),
        bytes.as_ptr(), len, hash.as_mut_ptr(), &mut size) };
    if ok == 0 { return Err(std::io::Error::last_os_error().into()); }
    ensure!(size == 32, "invalid SHA-256 result");
    Ok(hash)
}
fn block_name(hash: &Hash) -> String {
    use std::fmt::Write;
    let mut name = String::with_capacity(68);
    for b in hash { write!(name, "{b:02x}").unwrap(); }
    name.push_str(".blk");
    name
}
fn index_path(dir: &Path, slot: u32) -> PathBuf { dir.join(format!("{slot:03}.idx")) }
fn lock(dir: &Path) -> Result<fs::File> {
    fs::create_dir_all(dir)?;
    let path = dir.join("store.lock");
    for attempt in 0..100 {
        match fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(0).open(&path) {
            Ok(file) => return Ok(file),
            Err(e) if e.raw_os_error() == Some(32) && attempt < 99 => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.into()),
        }
    }
    unreachable!()
}
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let temp = path.with_extension("tmp");
    let mut file = fs::File::create(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temp, path)?;
    Ok(())
}
fn index_read(path: &Path) -> Result<Index> {
    ensure!(fs::metadata(path)?.len() <= INDEX_LIMIT, "oversized history index");
    let index: Index = crate::subsystem::snapshot_codec::decode(&fs::read(path)?)?;
    ensure!(index.version == 1, "unsupported history index");
    Ok(index)
}
fn collect(dir: &Path, limit: u64) -> Result<()> {
    let mut indexes = Vec::new();
    let mut blocks = HashMap::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".idx") && name.len()==7 && name.as_bytes()[..3].iter().all(u8::is_ascii_digit) {
            let index = index_read(&path)?;
            let refs: HashSet<_> = index.dictionary.into_iter().collect();
            indexes.push((index.time, path, entry.metadata()?.len(), refs));
        } else if name.len()==68 && name.ends_with(".blk") && name.as_bytes()[..64].iter().all(u8::is_ascii_hexdigit) {
            blocks.insert(name, entry.metadata()?.len());
        }
    }
    indexes.sort_by_key(|i| i.0);
    let mut refs = HashMap::<String, usize>::new();
    for (_, _, _, hashes) in &indexes {
        for hash in hashes { *refs.entry(block_name(hash)).or_default() += 1; }
    }
    let mut used: u64 = indexes.iter().map(|i| i.2).sum();
    for (name, size) in &blocks {
        if refs.contains_key(name) { used += size; }
        else { fs::remove_file(dir.join(name))?; }
    }
    for (_, path, size, hashes) in indexes {
        if used <= limit { break; }
        fs::remove_file(path)?;
        used -= size;
        for hash in hashes {
            let name = block_name(&hash);
            let count = refs.get_mut(&name).unwrap();
            *count -= 1;
            if *count == 0 {
                if let Some(size) = blocks.get(&name) {
                    fs::remove_file(dir.join(name))?;
                    used -= size;
                }
            }
        }
    }
    Ok(())
}

impl History {
    pub(crate) fn for_slot(dir: Option<&Path>, slot: u32, save: &[u8]) -> Result<Self> {
        if let Some(dir) = dir {
            if let Some(history) = Self::shared_load(dir, slot, save)? { return Ok(history); }
        }
        Self::from_save(save)
    }
    pub(crate) fn persist(&self, dir: &Path, slot: u32, save: &[u8]) -> Result<()> {
        let ready = self.settled()?;
        let _guard = lock(dir)?;
        ready.persist_locked(dir, slot, save, LIMIT)
    }
    fn persist_locked(&self, dir: &Path, slot: u32, save: &[u8], limit: u64) -> Result<()> {
        let mut rows = Vec::new();
        let mut dictionary = Vec::new();
        let mut ids = HashMap::new();
        let mut known = HashMap::new();
        for (index, entry) in std::iter::once(&self.current).chain(&self.rows).enumerate() {
            let Some(point) = entry else { continue };
            let blocks = point.compress(None)?;
            let mut hashes = Vec::with_capacity(blocks.len());
            for block in blocks {
                let id = match known.get(&Arc::as_ptr(block)) {
                    Some(hash) => *hash,
                    None => {
                        let hash = digest(block)?;
                        let path = dir.join(block_name(&hash));
                        if !path.is_file() { atomic_write(&path, block)?; }
                        let id = *ids.entry(hash).or_insert_with(|| {
                            dictionary.push(hash);
                            (dictionary.len() - 1) as u32
                        });
                        known.insert(Arc::as_ptr(block), id);
                        id
                    }
                };
                hashes.push(id);
            }
            rows.push(Row { index: index.try_into()?, label: point.label.clone(), blocks: hashes });
        }
        let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let index = Index { version: 1, save: digest(save)?, time, pending: self.pending, dictionary, rows };
        let data = crate::subsystem::snapshot_codec::encode(&index)?;
        ensure!(data.len() as u64 <= INDEX_LIMIT, "oversized history index");
        atomic_write(&index_path(dir, slot), &data)?;
        collect(dir, limit)
    }
    pub(crate) fn shared_load(dir: &Path, slot: u32, save: &[u8]) -> Result<Option<Self>> {
        if !dir.is_dir() { return Ok(None); }
        let _guard = lock(dir)?;
        let path = index_path(dir, slot);
        if !path.is_file() { return Ok(None); }
        let index = index_read(&path)?;
        if index.save != digest(save)? { return Ok(None); }
        let mut history = Self { pending: index.pending, ..Self::default() };
        let mut cache = HashMap::new();
        let mut used = 0;
        for row in index.rows {
            ensure!(row.index <= 65535, "invalid history row");
            let mut blocks = Vec::new();
            for id in row.blocks {
                let hash = *index.dictionary.get(id as usize).context("invalid block reference")?;
                let block = match cache.get(&hash) {
                    Some(block) => Arc::clone(block),
                    None => {
                        let path = dir.join(block_name(&hash));
                        used += fs::metadata(&path)?.len();
                        ensure!(used <= BUDGET as u64, "oversized history");
                        let bytes = fs::read(path)?;
                        ensure!(digest(&bytes)? == hash, "invalid history block");
                        let block = Arc::new(bytes);
                        cache.insert(hash, block.clone());
                        block
                    }
                };
                blocks.push(block);
            }
            let point = Some(Arc::new(Point::loaded(blocks, row.label)));
            if row.index == 0 { history.current = point; }
            else {
                ensure!(row.index as usize > history.rows.len(), "unordered history rows");
                history.rows.resize(row.index as usize, None);
                history.rows[row.index as usize - 1] = point;
            }
        }
        Ok(Some(history))
    }
    pub(crate) fn forget(dir: &Path, slot: u32) -> Result<()> {
        if !dir.is_dir() { return Ok(()); }
        let _guard = lock(dir)?;
        let path = index_path(dir, slot);
        if path.is_file() { fs::remove_file(path)?; }
        collect(dir, LIMIT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slots_share_blocks_and_eviction_preserves_regular_saves() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("sakura-shared-store-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let first = dir.join("rfvp_s001.bin");
        let second = dir.join("rfvp_s002.bin");
        fs::write(&first, b"one")?;
        fs::write(&second, b"two")?;
        let mut history = History::default();
        history.record(vec![42; 4096], "first".into())?;
        history.persist(&dir, 1, b"one")?;
        history.persist(&dir, 2, b"two")?;
        let block_count = || -> usize { fs::read_dir(&dir).unwrap().flatten()
            .filter(|f| f.path().extension().is_some_and(|e| e == "blk")).count() };
        assert_eq!(block_count(), 1);
        assert!(History::shared_load(&dir, 1, b"different")?.is_none());
        let budget = fs::metadata(index_path(&dir, 2))?.len()
            + fs::metadata(dir.join(block_name(&digest(&history.current.as_ref().unwrap().compress(None)?[0])?)))?.len();
        collect(&dir, budget)?;
        assert!(History::shared_load(&dir, 1, b"one")?.is_none());
        assert_eq!(History::shared_load(&dir, 2, b"two")?.unwrap().current.unwrap().label, "first");
        history.record(vec![25; 4096], "replacement".into())?;
        history.persist(&dir, 2, b"two")?;
        assert_eq!(block_count(), 1);
        History::forget(&dir, 2)?;
        assert_eq!(block_count(), 0);
        assert_eq!(fs::read(&first)?, b"one");
        assert_eq!(fs::read(&second)?, b"two");
        fs::remove_file(first)?;
        fs::remove_file(second)?;
        fs::remove_file(dir.join("store.lock"))?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
