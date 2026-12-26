//! Optional history chunk before RFJ2 and RFVS. Older launchers read the same
//! thumbnail and final scene chunks; copying a slot copies its rewind points.
use super::{History, Point, BUDGET};
use crate::subsystem::snapshot_codec::{self, find_chunk, FOOTER_LEN};
use anyhow::{ensure, Context, Result};
use std::io::Read;
use std::sync::Arc;

const MAGIC: [u8; 4] = *b"RWH2";
const MAX_ARCHIVE: usize = BUDGET + 1024 * 1024;
const MAX_INDEX: usize = 65535;

fn history_end(save: &[u8]) -> Result<Option<usize>> {
    let Some(vm) = find_chunk(save, snapshot_codec::STATE_MAGIC, 64 << 20)? else {
        return Ok(None);
    };
    let end = save.len() - vm.len() - FOOTER_LEN;
    let Some(scene) = find_chunk(&save[..end], *b"RFJ2", 1 << 20)? else {
        return Ok(None);
    };
    Ok(Some(end - scene.len() - FOOTER_LEN))
}

fn number(input: &mut &[u8]) -> Result<usize> {
    let mut value = [0; 4];
    input.read_exact(&mut value)?;
    Ok(u32::from_le_bytes(value) as usize)
}

fn take<'a>(input: &mut &'a [u8], length: usize) -> Result<&'a [u8]> {
    let (field, rest) = input
        .split_at_checked(length)
        .context("truncated rewind archive")?;
    *input = rest;
    Ok(field)
}

impl History {
    pub(crate) fn strip_archive(save: &[u8]) -> Result<Option<Vec<u8>>> {
        let Some(end) = history_end(save)? else {
            return Ok(None);
        };
        let Some(old) = find_chunk(&save[..end], MAGIC, MAX_ARCHIVE)?.or(find_chunk(
            &save[..end],
            *b"RWH1",
            MAX_ARCHIVE,
        )?) else {
            return Ok(None);
        };
        Ok(Some(
            [&save[..end - old.len() - FOOTER_LEN], &save[end..]].concat(),
        ))
    }

    pub(crate) fn attach_to(&self, save: &[u8]) -> Result<Option<Vec<u8>>> {
        let Some(end) = history_end(save)? else {
            return Ok(None);
        };
        let old = find_chunk(&save[..end], MAGIC, MAX_ARCHIVE)?.or(find_chunk(
            &save[..end],
            *b"RWH1",
            MAX_ARCHIVE,
        )?);
        let start = old.map_or(end, |data| end - data.len() - FOOTER_LEN);
        let mut data = vec![self.pending as u8];
        let mut ids = std::collections::HashMap::<_, u32>::new();
        let ready = self.settled()?;
        for (index, point) in std::iter::once(&ready.current)
            .chain(&ready.rows)
            .enumerate()
            .take(MAX_INDEX + 1)
        {
            let Some(point) = point else { continue };
            let start_entry = data.len();
            let blocks = point.compress(None)?;
            for n in [index, point.label.len(), blocks.len()] {
                data.extend_from_slice(&(n as u32).to_le_bytes());
            }
            data.extend_from_slice(point.label.as_bytes());
            for block in blocks {
                let next = ids.len() as u32;
                match ids.entry(Arc::as_ptr(block)) {
                    std::collections::hash_map::Entry::Occupied(e) => {
                        data.extend_from_slice(&(0x80000000 | *e.get()).to_le_bytes());
                    }
                    std::collections::hash_map::Entry::Vacant(e) => {
                        e.insert(next);
                        data.extend_from_slice(&(block.len() as u32).to_le_bytes());
                        data.extend_from_slice(block);
                    }
                }
            }
            if data.len() + 4 > MAX_ARCHIVE {
                data.truncate(start_entry);
                break;
            }
        }
        if data == [0] && old.is_none() {
            return Ok(None);
        }
        let mut checksum = flate2::Crc::new();
        checksum.update(&data);
        data.extend_from_slice(&checksum.sum().to_le_bytes());
        let mut result = Vec::with_capacity(start + data.len() + FOOTER_LEN + save.len() - end);
        result.extend_from_slice(&save[..start]);
        snapshot_codec::append_chunk(&mut result, &data, MAGIC, MAX_ARCHIVE)?;
        result.extend_from_slice(&save[end..]);
        Ok(Some(result))
    }

    pub(crate) fn from_save(save: &[u8]) -> Result<Self> {
        let mut history = Self::default();
        let Some(end) = history_end(save)? else {
            return Ok(history);
        };
        let latest = find_chunk(&save[..end], MAGIC, MAX_ARCHIVE)?;
        let Some(data) = latest.or(find_chunk(&save[..end], *b"RWH1", MAX_ARCHIVE)?) else {
            return Ok(history);
        };
        let mut dictionary: Vec<Arc<Vec<u8>>> = Vec::new();
        ensure!(data.len() >= 5, "truncated rewind archive");
        let (mut input, expected) = data.split_at(data.len() - 4);
        let mut checksum = flate2::Crc::new();
        checksum.update(input);
        ensure!(
            checksum.sum().to_le_bytes() == expected,
            "rewind checksum mismatch"
        );
        history.pending = take(&mut input, 1)? == [1];
        let mut previous = None;
        while !input.is_empty() {
            let index = number(&mut input)?;
            let label_len = number(&mut input)?;
            let size = number(&mut input)?;
            ensure!(
                index <= MAX_INDEX
                    && previous.is_none_or(|i| i < index)
                    && label_len <= 352
                    && size <= BUDGET,
                "invalid rewind entry"
            );
            let label = std::str::from_utf8(take(&mut input, label_len)?)?.to_owned();
            let mut blocks = Vec::new();
            if latest.is_some() {
                ensure!(size <= 65536, "too many snapshot blocks");
                for _ in 0..size {
                    let tag = number(&mut input)?;
                    if tag & 0x80000000 == 0 {
                        let block = Arc::new(take(&mut input, tag)?.to_vec());
                        dictionary.push(block.clone());
                        blocks.push(block);
                    } else {
                        blocks.push(
                            dictionary
                                .get(tag & 0x7fffffff)
                                .context("invalid rewind block reference")?
                                .clone(),
                        );
                    }
                }
            } else {
                blocks.push(Arc::new(take(&mut input, size)?.to_vec()));
            }
            let point = Some(Arc::new(Point::loaded(blocks, label)));
            if index == 0 {
                history.current = point;
            } else {
                history.rows.resize(index, None);
                history.rows[index - 1] = point;
            }
            previous = Some(index);
        }
        Ok(history)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene() -> Vec<u8> {
        let mut save = b"header".to_vec();
        snapshot_codec::append_chunk(&mut save, b"camera", *b"RFJ2", 100).unwrap();
        snapshot_codec::append_chunk(&mut save, b"vm", snapshot_codec::STATE_MAGIC, 100).unwrap();
        save
    }
    #[test]
    fn overwriting_replaces_history_and_legacy_slots_start_empty() {
        let original = scene();
        assert!(History::from_save(&original).unwrap().current.is_none());
        let mut history = History::default();
        let mut previous = original.clone();
        for label in ["first", "other"] {
            history.current = Some(Arc::new(Point::loaded(
                vec![Arc::new(vec![5; 8])],
                label.into(),
            )));
            let saved = history.attach_to(&original).unwrap().unwrap();
            let replaced = history.attach_to(&previous).unwrap().unwrap();
            assert_eq!(saved, replaced);
            let fresh = History::from_save(&replaced).unwrap();
            assert_eq!(fresh.current.unwrap().label, label);
            previous = replaced;
            let mut bad = saved;
            bad[6] ^= 1;
            assert!(History::from_save(&bad).is_err());
        }
    }
    #[test]
    fn fresh_process_restores_the_saved_dialogue() {
        use crate::host_api::std_fs::StdDir;
        use crate::script::parser::Nls;
        use crate::subsystem::{
            resources::thread_manager::ThreadManager, save_state::*, world::GameData,
        };
        const CHILD: &str = "SAKURA_REWIND_ARCHIVE_TEST_CHILD";
        let child = std::env::var_os(CHILD);
        let path = child
            .as_ref()
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::env::temp_dir().join(format!("sakura-rewind-test-{}", std::process::id()))
            });
        use crate::script::parser::sakura::REFERENCE;
        let cases = [
            (1, "manual"),
            (361, "first automatic"),
            (368, "last automatic"),
            (902, "quick"),
            (905, "exit automatic"),
        ];
        let mut game = GameData::default();
        game.save_manager.sakura_text_jump = true;
        game.save_manager.history_dir = Some(path.join("rewind-history"));
        game.save_manager
            .set_storage(Some(Arc::new(StdDir::new(&path))));
        let mut tm = ThreadManager::new();
        if child.is_some() {
            let (slot, label) = cases
                .into_iter()
                .find(|(slot, _)| Some(slot.to_string()) == std::env::var("SAKURA_TEST_SLOT").ok())
                .unwrap();
            let mut runner = crate::vm_runner::VmRunner::new(tm);
            let mut parser = crate::script::parser::Parser::default();
            parser.sakura.rewind = Some(REFERENCE);
            parser.sys_desc_offset = 0x50000;
            parser.buffer = Arc::new(vec![0; parser.sys_desc_offset as usize]);
            game.save_manager.request_load(slot);
            runner.tick(&mut game, &mut parser, 16).unwrap();
            assert_eq!(game.save_manager.rewind_menu, vec![(1, label.into())]);
            // SaveWrite can precede the next SaveCreate, including after a
            // quick/auto load. The saved scene and its history must be a pair.
            game.save_manager.asynchronously_save(2);
            assert!(game
                .save_manager
                .try_commit_local_savedata(Nls::ShiftJIS)
                .unwrap());
            game.save_manager.consume_save_write_result();
            let original = std::fs::read(path.join(format!("save/rfvp_s{slot:03}.bin"))).unwrap();
            assert_eq!(
                std::fs::read(path.join("save/rfvp_s002.bin")).unwrap(),
                original
            );
            game.save_manager.copy_savedata(2, 3).unwrap();
            game.save_manager.delete_savedata(2);
            let dir = path.join("rewind-history");
            assert!(!dir.join("002.idx").exists());
            let saved = History::shared_load(&dir, 3, &original).unwrap().unwrap();
            assert_eq!(saved.rows[0].as_ref().unwrap().label, label);
            assert!(History::shared_load(&dir, 3, b"other save")
                .unwrap()
                .is_none());
            game.save_manager.delete_savedata(3);
            game.save_manager.rewind_choice = Some((game.save_manager.rewind_revision, 1));
            runner.tick(&mut game, &mut parser, 16).unwrap();
            assert_eq!(game.history_manager.current_content(), Some(label));
            return;
        }
        std::fs::create_dir(&path).unwrap();
        for (slot, label) in cases {
            let mut hist = History::default();
            game.history_manager.set_content(label.into());
            for pc in [0x4d06d, 0x4d8a8, 0x4d5a4] {
                tm.thread_start(0, pc);
                hist.before_opcode(0, &mut game, &mut tm, &REFERENCE)
                    .unwrap();
            }
            game.history_manager.push();
            game.save_manager.prepared_rewind = hist;
            let state = SaveStateSnapshotV1::capture_with_vm(&mut game, tm.capture_snapshot_v1());
            game.save_manager
                .prepare_sakura_state(SakuraStateRef {
                    camera: game.motion_manager.camera_snapshot(),
                    history: &game.history_manager,
                    fades: game.motion_manager.capture_active_fades(),
                })
                .unwrap();
            game.save_manager.asynchronously_save(slot);
            game.save_manager
                .finalize_save_write(Nls::ShiftJIS, 1, 1, &[0; 4], Some(&state))
                .unwrap();
            game.save_manager.consume_save_write_result();
        }
        for (slot, _) in cases {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "vm_runner::sakura_rewind::archive::tests::fresh_process_restores_the_saved_dialogue"])
                .env(CHILD, &path).env("SAKURA_TEST_SLOT", slot.to_string()).status().unwrap();
            assert!(status.success());
            std::fs::remove_file(path.join(format!("save/rfvp_s{slot:03}.bin"))).unwrap();
            History::forget(&path.join("rewind-history"), slot).unwrap();
        }
        std::fs::remove_dir(path.join("save")).unwrap();
        std::fs::remove_file(path.join("rewind-history/store.lock")).unwrap();
        std::fs::remove_dir(path.join("rewind-history")).unwrap();
        std::fs::remove_dir(path).unwrap();
    }
}
