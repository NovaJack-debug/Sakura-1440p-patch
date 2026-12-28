//! Sakura LOG row bindings. RFVP history index zero is the newest completed row.
use crate::script::{
    global::GLOBAL,
    parser::sakura::{Log, Rewind},
    Variant,
};
use crate::subsystem::{
    resources::thread_manager::ThreadManager, save_state::*, snapshot_codec, world::GameData,
};
use anyhow::Result;
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};

use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc, Arc, Mutex, OnceLock, Weak,
};

const BUDGET: usize = 32 * 1024 * 1024;
type Blocks = Vec<Arc<Vec<u8>>>;
const QUEUE_LIMIT: usize = 40 * 1024 * 1024;
static QUEUED: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug)]
struct Raw {
    bytes: Vec<u8>,
    reserved: usize,
}

impl Drop for Raw {
    fn drop(&mut self) {
        QUEUED.fetch_sub(self.reserved, Ordering::Relaxed);
    }
}

// Only the compressor keeps this one-line cache. Its raw buffer remains
// charged to QUEUED. A prefix is just a lookup hint, never proof of equality.
#[derive(Default)]
struct RecentChunks {
    raw: Option<Arc<Raw>>,
    chunks: HashMap<[u8; 64], (std::ops::Range<usize>, Arc<Vec<u8>>)>,
}

impl RecentChunks {
    fn find(&self, rest: &[u8]) -> Option<(usize, Arc<Vec<u8>>)> {
        let raw = self.raw.as_ref()?;
        let (range, block) = self.chunks.get(rest.get(..64)?)?;
        let bytes = &raw.bytes[range.clone()];
        rest.starts_with(bytes)
            .then(|| (bytes.len(), block.clone()))
    }
}

#[derive(Debug)]
struct Point {
    label: String,
    blocks: OnceLock<Result<Blocks, String>>,
    raw: Mutex<Option<Arc<Raw>>>,
}

impl Point {
    fn loaded(blocks: Blocks, label: String) -> Self {
        Self {
            label,
            blocks: OnceLock::from(Ok(blocks)),
            raw: Mutex::new(None),
        }
    }

    fn raw(&self) -> Option<Arc<Raw>> {
        self.raw.lock().unwrap().clone()
    }

    fn compress(&self, previous: Option<&Point>) -> Result<&Blocks> {
        self.compress_with(previous, None)
    }

    fn compress_with(
        &self,
        previous: Option<&Point>,
        cache: Option<&mut RecentChunks>,
    ) -> Result<&Blocks> {
        let result = self.blocks.get_or_init(|| {
            let raw = self.raw().expect("unpacked rewind point");
            let prev = previous
                .and_then(|p| p.blocks.get())
                .and_then(|b| b.as_ref().ok());
            Self::encode(&raw, prev, cache).map_err(|e| e.to_string())
        });
        // Publish the blocks before releasing the raw buffer. A concurrent
        // restore can always read one of the two without waiting for zlib.
        if result.is_ok() {
            self.raw.lock().unwrap().take();
        }
        result.as_ref().map_err(|e| anyhow::anyhow!("{e}"))
    }

    fn encode(
        raw: &Arc<Raw>,
        previous: Option<&Blocks>,
        cache: Option<&mut RecentChunks>,
    ) -> Result<Blocks> {
        let bytes = &raw.bytes;
        let mut next = RecentChunks::default();
        if cache.is_some() && raw.reserved > 0 && raw.reserved <= QUEUE_LIMIT / 4 {
            next.raw = Some(raw.clone());
        }
        let mut pool: HashSet<Arc<Vec<u8>>> = previous.into_iter().flatten().cloned().collect();
        let mut blocks = Vec::new();
        let mut start = 0;
        while start < bytes.len() {
            let rest = &bytes[start..];
            let (len, block) = if let Some(hit) = cache.as_ref().and_then(|c| c.find(rest)) {
                hit
            } else {
                let len = Self::chunk_len(rest);
                let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
                encoder.write_all(&rest[..len])?;
                let compressed = encoder.finish()?;
                let block = pool.get(&compressed).cloned().unwrap_or_else(|| {
                    let block = Arc::new(compressed);
                    pool.insert(block.clone());
                    block
                });
                (len, block)
            };
            // The final chunk may be short solely because of EOF. Reusing
            // that boundary on a longer snapshot would change the split.
            if next.raw.is_some() && len < rest.len() {
                next.chunks.insert(
                    rest[..64].try_into().unwrap(),
                    (start..start + len, block.clone()),
                );
            }
            blocks.push(block);
            start += len;
        }
        if let Some(cache) = cache {
            *cache = next;
        }
        Ok(blocks)
    }

    // Content-defined boundaries resynchronize after variable-length text or VM stacks.
    fn chunk_len(bytes: &[u8]) -> usize {
        let mut hash = 0u32;
        for (i, &byte) in bytes.iter().take(32768).enumerate() {
            hash = hash
                .wrapping_shl(1)
                .wrapping_add((byte as u32 + 1).wrapping_mul(0x9e3779b1));
            if i + 1 >= 4096 && hash & 8191 == 0 {
                return i + 1;
            }
        }
        bytes.len().min(32768)
    }
}

struct Job {
    point: Weak<Point>,
    previous: Weak<Point>,
    changed: Arc<AtomicBool>,
}

fn worker() -> Option<&'static mpsc::SyncSender<Job>> {
    static WORKER: OnceLock<Option<mpsc::SyncSender<Job>>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<Job>(128);
            std::thread::Builder::new()
                .name("rewind-zlib".into())
                .spawn(move || {
                    // Release the last raw buffer while idle, then sleep until the next line.
                    while let Ok(first) = rx.recv() {
                        let mut cache = RecentChunks::default();
                        let burst = std::iter::from_fn(|| {
                            rx.recv_timeout(std::time::Duration::from_secs(1)).ok()
                        });
                        for job in std::iter::once(first).chain(burst) {
                            if let Some(point) = job.point.upgrade() {
                                if let Err(e) = point.compress_with(
                                    job.previous.upgrade().as_deref(),
                                    Some(&mut cache),
                                ) {
                                    log::warn!("compress rewind: {e}");
                                }
                                job.changed.store(true, Ordering::Release);
                            }
                        }
                    }
                })
                .ok()
                .map(|_| tx)
        })
        .as_ref()
}

#[derive(Debug, Default, Clone)]
pub(crate) struct History {
    // The most recently completed row can seed compression of the next point.
    rows: VecDeque<Option<Arc<Point>>>,
    current: Option<Arc<Point>>,
    pending: bool,
    changed: Arc<AtomicBool>,
}

#[path = "sakura_rewind_archive.rs"]
mod archive;
#[path = "sakura_rewind_store.rs"]
mod store;
pub(crate) use store::digest;

// A voice may outlive its line. Only replay it when it belongs to the
// target row. Sakura scripts pad numeric voice filenames to different widths.
fn stale_voice(path: &str, target: Option<i32>) -> bool {
    let Some((dir, file)) = path.split_once(['/', '\\']) else {
        return false;
    };
    if !["voice", "voice2", "voice_sv"]
        .iter()
        .any(|d| dir.eq_ignore_ascii_case(d))
    {
        return false;
    }
    let stem = file.split('.').next().unwrap_or_default();
    target.is_none() || stem.parse::<i32>().ok() != target
}

fn table_value(globals: &crate::script::global::Global, table: u16, key: u32) -> Option<i32> {
    match globals.get(table)? {
        Variant::Table(t) => t.get(key)?.as_int(),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LogTarget {
    Text(u32),
    Replay(u32),
}

// Script rows run from the bottom up, and the slots rotate on scroll.
// Match the actual row Y before looking up a slot. All bounds here are
// original bl_char, bl_megaphon and bl_sheet coordinates, before HD scaling.
fn log_target(game: &GameData, log: &Log) -> Option<LogTarget> {
    let input = &game.inputs_manager;
    if !input.get_cursor_in() {
        return None;
    }
    let (top, height, replay) = match input.get_cursor_x() {
        60..200 => (15, 130, true),
        207..248 => (60, 40, true),
        256..1211 => (15, 130, false),
        _ => return None,
    };
    let y = input.get_cursor_y().checked_sub(top)?;
    let globals = GLOBAL.lock().unwrap();
    let row = (0..5).find(|&i| {
        table_value(&globals, log.offsets, i)
            .and_then(|offset| y.checked_sub(offset))
            .is_some_and(|dy| (0..height).contains(&dy))
    })?;
    if !replay {
        return Some(LogTarget::Text(row));
    }
    let slot = u32::try_from(table_value(&globals, log.slots, row)?).ok()?;
    (slot < 5 && table_value(&globals, log.voices, slot)? != 0).then_some(LogTarget::Replay(row))
}

fn dialogue_age(row: u32, log: &Log) -> Option<usize> {
    let globals = GLOBAL.lock().unwrap();
    let slot = u32::try_from(table_value(&globals, log.slots, row)?).ok()?;
    usize::try_from(table_value(&globals, log.ages, slot)?).ok()
}
impl History {
    fn record(&mut self, bytes: Vec<u8>, label: String) -> Result<()> {
        let previous = self.rows.iter().flatten().next();
        let len = bytes.capacity();
        let reserved = QUEUED
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
                v.checked_add(len).filter(|&sum| sum <= QUEUE_LIMIT)
            })
            .is_ok();
        let raw = Raw {
            bytes,
            reserved: if reserved { len } else { 0 },
        };
        let point = Arc::new(Point {
            label,
            blocks: OnceLock::new(),
            raw: Mutex::new(Some(Arc::new(raw))),
        });
        let job = Job {
            point: Arc::downgrade(&point),
            previous: previous.map(Arc::downgrade).unwrap_or_default(),
            changed: self.changed.clone(),
        };
        // Overload or thread creation failure: keep the line, apply backpressure.
        if !reserved || !worker().is_some_and(|tx| tx.try_send(job).is_ok()) {
            point.compress(previous.map(Arc::as_ref))?;
            self.changed.store(true, Ordering::Release);
        }
        self.current = Some(point);
        Ok(())
    }

    // Freeze the exact save generation. Finish pending work oldest first so
    // adjacent points can reuse blocks even when saving immediately after skip.
    fn settled(&self) -> Result<Self> {
        let mut copy = self.clone();
        let mut previous = None;
        for point in copy
            .rows
            .iter()
            .rev()
            .chain(std::iter::once(&copy.current))
            .flatten()
        {
            point.compress(previous)?;
            previous = Some(point.as_ref());
        }
        copy.trim();
        Ok(copy)
    }

    pub(super) fn poll_compression(&mut self, game: &mut GameData) {
        if self.changed.swap(false, Ordering::AcqRel) && self.trim() {
            self.refresh_menu(game);
        }
    }

    fn trim(&mut self) -> bool {
        let mut removed = false;
        let mut retained = 0;
        let mut seen = HashSet::new();
        for entry in std::iter::once(&mut self.current).chain(&mut self.rows) {
            let Some(point) = entry else { continue };
            let Some(Ok(blocks)) = point.blocks.get() else {
                continue;
            };
            retained += point.label.len() + blocks.len() * std::mem::size_of::<Arc<Vec<u8>>>();
            for block in blocks {
                if seen.insert(Arc::as_ptr(block)) {
                    retained += block.len();
                }
            }
            if retained > BUDGET {
                *entry = None;
                removed = true;
            }
        }
        while matches!(self.rows.back(), Some(None)) {
            self.rows.pop_back();
        }
        removed
    }
    pub(super) fn refresh_menu(&self, game: &mut GameData) {
        let save = &mut game.save_manager;
        save.rewind_revision = save.rewind_revision.wrapping_add(1);
        save.rewind_menu.clear();
        if let Some(point) = &self.current {
            let label = point.label.clone();
            save.rewind_menu.push((0, label));
        }
        for (index, point) in self.rows.iter().enumerate() {
            if let Some(point) = point {
                let text = point.label.clone();
                save.rewind_menu.push((index + 1, text));
            }
        }
    }

    pub(super) fn before_opcode(
        &mut self,
        tid: u32,
        game: &mut GameData,
        tm: &mut ThreadManager,
        sites: &Rewind,
    ) -> Result<bool> {
        let pc = tm.contexts[tid as usize].get_pc();
        match pc {
            _ if pc == sites.commit => {
                self.rows.push_front(self.current.take());
                while matches!(self.rows.back(), Some(None)) {
                    self.rows.pop_back();
                }
            }
            _ if sites.rows.contains(&pc) => {
                self.pending = true;
                self.current = None;
            }
            _ if self.pending
                && [
                    sites.held,
                    sites.input,
                    sites.wait,
                    sites.cleanup,
                    sites.clear,
                ]
                .contains(&pc) =>
            {
                self.pending = false;
                let mut state =
                    SaveStateSnapshotV1::capture_with_vm(game, tm.capture_snapshot_v1());
                // Resume at the normal input loop even if skip captured the line at cleanup.
                let context = &mut state.vm.contexts[tid as usize];
                if pc == sites.cleanup {
                    context.cursor = sites.wait;
                }
                if let Some(flag) = context
                    .stack
                    .get_mut(context.cur_stack_base + 17)
                    .filter(|_| pc != sites.clear)
                {
                    *flag = Variant::Nil;
                }
                state.remove_unused_stack_space();
                let extension = snapshot_codec::encode(&SakuraStateRef {
                    camera: game.motion_manager.camera_snapshot(),
                    history: &game.history_manager,
                    fades: game.motion_manager.capture_active_fades(),
                })?;
                let mut bytes = Vec::new();
                append_sakura_state(&mut bytes, &extension)?;
                append_state_chunk_v1(&mut bytes, &state)?;
                let text = game
                    .history_manager
                    .current_content()
                    .unwrap_or(game.save_manager.get_current_script_content());
                self.record(bytes, text.chars().take(88).collect())?;
            }
            _ => {
                let Some(log) = &sites.log else {
                    return Ok(false);
                };
                if !(log.hits[0]..=log.click).contains(&pc) {
                    return Ok(false);
                }
                if let Some(i) = log.hits.iter().position(|&at| at == pc) {
                    let hit = matches!(log_target(game, log),
                        Some(LogTarget::Text(row) | LogTarget::Replay(row)) if row as usize == i);
                    tm.contexts[tid as usize].set_sakura_row_hit(hit);
                } else if pc == log.sheet || pc == log.speaker {
                    // Native keyboard navigation can select a different row from
                    // the pointer. Only split the highlights on a matching hover.
                    let target = log_target(game, log);
                    let selected = GLOBAL
                        .lock()
                        .unwrap()
                        .get(log.selected)
                        .and_then(Variant::as_int);
                    let ctx = &mut tm.contexts[tid as usize];
                    match target {
                        Some(LogTarget::Replay(row))
                            if pc == log.sheet && selected == Some(row as i32 + 1) =>
                        {
                            ctx.skip_sakura_log_block(log.speaker);
                        }
                        Some(LogTarget::Text(row))
                            if pc == log.speaker && selected == Some(row as i32 + 1) =>
                        {
                            ctx.skip_sakura_log_block(log.input);
                        }
                        _ => {}
                    }
                } else if pc == log.click && game.inputs_manager.get_input_down() & 16 != 0 {
                    let target = log_target(game, log);
                    if let Some(LogTarget::Replay(row)) = target {
                        GLOBAL
                            .lock()
                            .unwrap()
                            .set(log.selected, Variant::Int(row as i32 + 1));
                        return Ok(false);
                    }
                    // A missing voice or stale highlight must never consume a snapshot.
                    let selected = GLOBAL
                        .lock()
                        .unwrap()
                        .get(log.selected)
                        .and_then(Variant::as_int);
                    let age = match target {
                        Some(LogTarget::Text(row)) if selected == Some(row as i32 + 1) => {
                            dialogue_age(row, log)
                        }
                        _ => None,
                    };
                    if let Some(age) = age {
                        if self.restore(age + 1, game, tm, sites)? {
                            return Ok(true);
                        }
                    }
                    tm.contexts[tid as usize].skip_sakura_log_block(log.join);
                }
                return Ok(false);
            }
        }
        self.refresh_menu(game);
        Ok(false)
    }

    pub(super) fn restore(
        &mut self,
        index: usize,
        game: &mut GameData,
        tm: &mut ThreadManager,
        sites: &Rewind,
    ) -> Result<bool> {
        let point = if index == 0 {
            self.current.as_ref()
        } else {
            self.rows.get(index - 1).and_then(Option::as_ref)
        };
        let Some(point) = point else { return Ok(false) };
        const MAX_RAW: u64 = 66 * 1024 * 1024;
        let raw = point.raw();
        let mut decoded = Vec::new();
        let bytes = if let Some(raw) = &raw {
            raw.bytes.as_slice()
        } else {
            for block in point.compress(None)? {
                ZlibDecoder::new(block.as_slice())
                    .take(MAX_RAW + 1 - decoded.len() as u64)
                    .read_to_end(&mut decoded)?;
            }
            decoded.as_slice()
        };
        anyhow::ensure!(bytes.len() as u64 <= MAX_RAW, "oversized rewind snapshot");
        let Some(mut state) = try_decode_state_chunk_v1(bytes)? else {
            return Ok(false);
        };
        let Some((camera, extra)) = read_sakura_state(bytes)? else {
            return Ok(false);
        };
        // Filter before apply starts the audio backend, including for legacy points.
        {
            let target = extra.history.current_voice();
            let stale = |path: &str| stale_voice(path, target);
            for slot in &mut state.audio.bgm.slots {
                if slot.path.as_deref().is_some_and(stale) {
                    slot.playing = false;
                }
            }
            for slot in &mut state.audio.se.slots {
                if slot.path.as_deref().is_some_and(stale) {
                    slot.playing = false;
                }
            }
        }
        state.apply(game, tm)?;
        {
            let mut globals = GLOBAL.lock().unwrap();
            for id in sites.flags {
                globals.set(id, Variant::Nil);
            }
        }
        if let Some(camera) = camera {
            game.motion_manager.restore_camera(camera);
        }
        game.motion_manager.restore_active_fades(extra.fades);
        game.history_manager = extra.history;
        if index > 0 {
            self.rows.drain(..index - 1);
            self.current = self.rows.pop_front().flatten();
        }
        self.pending = false;
        game.inputs_manager.set_flash();
        game.save_manager.request_prepare_local_savedata();
        self.refresh_menu(game);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::{parser::sakura::REFERENCE, Table};

    #[test]
    fn stale_voice_matches_only_the_target_line() {
        for path in ["voice/0600330", "voice2/000600330", "VOICE_SV\\600330.ogg"] {
            assert!(stale_voice(path, None));
            assert!(stale_voice(path, Some(600320)));
            assert!(!stale_voice(path, Some(600330)));
        }
        for path in ["BGM2/27", "se_env/012", "se_sys/001"] {
            assert!(!stale_voice(path, None));
        }
    }

    #[test]
    #[ignore = "requires local Sakura scripts"]
    fn log_speaker_dispatches_the_scrolled_voice_to_the_native_player() {
        use crate::script::parser::{sakura, Nls, Parser};
        use crate::subsystem::resources::input_manager::KeyCode;
        let roots = std::env::var_os("SAKURA_SCRIPT_ROOTS").unwrap();
        for root in std::env::split_paths(&roots) {
            let bytes = std::fs::read(root.join("Sakura.hcb")).unwrap();
            let sites = sakura::resolve(&bytes).unwrap().rewind.unwrap();
            let log = sites.log.as_ref().unwrap();
            // Execute the original five Y assignments instead of constructing
            // a test table based on the pointer code's assumptions.
            let init = bytes
                .windows(7)
                .position(|b| b[..5] == [12, 4, 12, 0, 23] && sakura::word(b, 5) == log.offsets)
                .unwrap();
            let mut parser = Parser::from_bytes(bytes, Nls::ShiftJIS).unwrap();
            // Match AppBuilder before executing the script's Y assignments.
            // Without declared global slots the VM discards those table writes.
            GLOBAL.lock().unwrap().init_with(
                parser.get_non_volatile_global_count(),
                parser.get_volatile_global_count(),
            );
            let mut game = GameData::default();
            let mut tm = ThreadManager::new();
            let mut history = History::default();
            tm.thread_start(0, init as u32);
            for _ in 0..15 {
                tm.context_dispatch_opcode(0, &mut game, &mut parser)
                    .unwrap();
            }
            assert_eq!(tm.contexts[0].get_pc(), init + 39);
            assert!(matches!(
                GLOBAL.lock().unwrap().get(log.offsets),
                Some(Variant::Table(_))
            ));
            game.inputs_manager.set_mouse_in(true);
            game.inputs_manager.notify_mouse_down(KeyCode::MouseLeft);
            game.inputs_manager.begin_frame();
            let name_table = parser.read_u16(log.click + 26).unwrap();
            let play = parser.read_u32(log.click + 29).unwrap() as usize;
            for offset in 0..5 {
                for (id, values) in [
                    (log.ages, (0..5).map(Variant::Int).collect::<Vec<_>>()),
                    (
                        log.slots,
                        (0..5)
                            .map(|i| Variant::Int((offset + i) % 5))
                            .collect::<Vec<_>>(),
                    ),
                    (
                        log.voices,
                        (0..5).map(|i| Variant::Int(600330 + i)).collect(),
                    ),
                    (
                        name_table,
                        (0..5)
                            .map(|i| Variant::String(format!("speaker{i}")))
                            .collect(),
                    ),
                ] {
                    let mut table = Table::new();
                    for (key, value) in values.into_iter().enumerate() {
                        table.insert(key as u32, value);
                    }
                    GLOBAL.lock().unwrap().set(id, Variant::Table(table));
                }
                for row in 0..5 {
                    for x in [227, 300] {
                        game.inputs_manager.notify_mouse_move(x, 80 + 140 * row);
                        GLOBAL.lock().unwrap().set(log.selected, Variant::Int(0));
                        tm.thread_start(0, log.hits[0] as u32);
                        let end = parser.read_u32(log.hits[0] + 29).unwrap() as usize;
                        for _ in 0..100 {
                            if tm.contexts[0].get_pc() == end {
                                break;
                            }
                            history
                                .before_opcode(0, &mut game, &mut tm, &sites)
                                .unwrap();
                            tm.context_dispatch_opcode(0, &mut game, &mut parser)
                                .unwrap();
                        }
                        assert_eq!(tm.contexts[0].get_pc(), end);
                        assert_eq!(
                            GLOBAL
                                .lock()
                                .unwrap()
                                .get(log.selected)
                                .and_then(Variant::as_int),
                            Some(5 - row)
                        );
                        tm.thread_start(0, log.sheet as u32);
                        let mut painted = Vec::new();
                        for _ in 0..200 {
                            if tm.contexts[0].get_pc() == log.input {
                                break;
                            }
                            history
                                .before_opcode(0, &mut game, &mut tm, &sites)
                                .unwrap();
                            let pc = tm.contexts[0].get_pc();
                            if pc == log.input {
                                break;
                            }
                            if pc == log.sheet || pc == log.speaker {
                                painted.push(pc);
                            }
                            tm.context_dispatch_opcode(0, &mut game, &mut parser)
                                .unwrap();
                        }
                        assert_eq!(tm.contexts[0].get_pc(), log.input);
                        assert_eq!(painted, [if x == 227 { log.speaker } else { log.sheet }]);
                    }
                    tm.thread_start(0, log.click as u32);
                    // The native handler uses local zero as temporary voice storage.
                    let mut frame = tm.contexts[0].capture_snapshot_v1();
                    frame.cur_stack_pos = 1;
                    tm.contexts[0].apply_snapshot_v1(&frame);
                    game.inputs_manager.notify_mouse_move(227, 80 + 140 * row);
                    GLOBAL
                        .lock()
                        .unwrap()
                        .set(log.selected, Variant::Int(row + 1));
                    assert!(!history
                        .before_opcode(0, &mut game, &mut tm, &sites)
                        .unwrap());
                    // Execute the real argument-loading code. Stop before audio I/O.
                    for _ in 0..16 {
                        let pc = tm.contexts[0].get_pc();
                        if pc == play {
                            break;
                        }
                        assert!((log.click..log.join).contains(&pc));
                        tm.context_dispatch_opcode(0, &mut game, &mut parser)
                            .unwrap();
                    }
                    let frame = tm.contexts[0].capture_snapshot_v1();
                    assert_eq!(frame.cursor, play);
                    let slot = (offset + 4 - row) % 5;
                    assert_eq!(
                        frame.stack[frame.cur_stack_base - 3].as_int(),
                        Some(600330 + slot)
                    );
                    assert!(
                        matches!(&frame.stack[frame.cur_stack_base-2],Variant::String(s) if *s == format!("speaker{slot}"))
                    );
                }
            }
        }
    }

    #[test]
    fn log_click_restores_the_selected_occurrence_and_truncates_the_future() {
        let mut tm = ThreadManager::new();
        let mut game = GameData::default();
        let mut history = History::default();
        use crate::subsystem::resources::{input_manager::KeyCode, motion_manager::V3dMotionType};
        let mut camera = game.motion_manager.camera_snapshot();
        camera.set_v3d(120, -80, 900);
        camera
            .set_motion(-140, 70, 1500, 1000, V3dMotionType::Linear, false)
            .unwrap();
        camera.exec_v3d_update(&game.motion_manager.prim_manager, false, 375);
        let expected = camera.debug_dump();
        for pc in [0x4d8a8, 0x4d7cc] {
            game.motion_manager.restore_camera(camera.clone());
            camera.exec_v3d_update(&game.motion_manager.prim_manager, false, 125);
            tm.thread_start(0, 0x4d06d);
            history
                .before_opcode(0, &mut game, &mut tm, &REFERENCE)
                .unwrap();
            game.history_manager.set_content("same".into());
            tm.thread_start(0, pc);
            history
                .before_opcode(0, &mut game, &mut tm, &REFERENCE)
                .unwrap();
            tm.thread_start(0, 0x4d5a4);
            history
                .before_opcode(0, &mut game, &mut tm, &REFERENCE)
                .unwrap();
            game.history_manager.push();
        }
        {
            let mut globals = GLOBAL.lock().unwrap();
            globals.set(1316, Variant::Int(1));
            let mut slots = Table::new();
            let mut ages = Table::new();
            let mut voices = Table::new();
            let mut offsets = Table::new();
            for (row, slot) in [3, 4, 0, 1, 2].into_iter().enumerate() {
                offsets.insert(row as u32, Variant::Int(560 - row as i32 * 140));
                slots.insert(row as u32, Variant::Int(slot));
                ages.insert(slot as u32, Variant::Int(1));
                voices.insert(slot as u32, Variant::Int(900 + slot));
            }
            globals.set(1327, Variant::Table(slots));
            globals.set(1322, Variant::Table(offsets));
            globals.set(1324, Variant::Table(ages));
            globals.set(1325, Variant::Table(voices));
        }
        let log = REFERENCE.log.as_ref().unwrap();
        game.inputs_manager.set_mouse_in(true);
        // No sprite is resident. Hover must still supply the row hit to the VM.
        game.inputs_manager.notify_mouse_move(227, 500);
        for (i, &pc) in log.hits.iter().enumerate() {
            tm.thread_start(0, pc as u32);
            history
                .before_opcode(0, &mut game, &mut tm, &REFERENCE)
                .unwrap();
            assert_eq!(
                matches!(
                    tm.contexts[0].capture_snapshot_v1().return_value,
                    Variant::True
                ),
                i == 1
            );
        }
        game.inputs_manager.notify_mouse_down(KeyCode::MouseLeft);
        game.inputs_manager.begin_frame();
        for (x, row) in [100, 207, 227, 247]
            .into_iter()
            .flat_map(|x| (0..5).map(move |row| (x, row)))
        {
            tm.thread_start(0, log.click as u32);
            game.inputs_manager.notify_mouse_move(x, 80 + 140 * row);
            assert!(!history
                .before_opcode(0, &mut game, &mut tm, &REFERENCE)
                .unwrap());
            assert_eq!(tm.contexts[0].get_pc(), log.click);
            assert_eq!(
                GLOBAL
                    .lock()
                    .unwrap()
                    .get(log.selected)
                    .and_then(Variant::as_int),
                Some(5 - row)
            );
        }
        GLOBAL.lock().unwrap().set(log.voices, Variant::Nil);
        for (x, y) in [(227, 80), (100, 80), (248, 80), (255, 80), (1225, 80)] {
            tm.thread_start(0, log.click as u32);
            game.inputs_manager.notify_mouse_move(x, y);
            assert!(!history
                .before_opcode(0, &mut game, &mut tm, &REFERENCE)
                .unwrap());
            assert_eq!(tm.contexts[0].get_pc(), log.join);
        }
        tm.thread_start(0, log.click as u32);
        GLOBAL.lock().unwrap().set(1316, Variant::Nil);
        game.inputs_manager.notify_mouse_move(300, 250);
        assert!(!history
            .before_opcode(0, &mut game, &mut tm, &REFERENCE)
            .unwrap());
        assert_eq!(tm.contexts[0].get_pc(), 0x8b252);
        tm.thread_start(0, 0x8b231);
        GLOBAL.lock().unwrap().set(1316, Variant::Int(5));
        game.inputs_manager.notify_mouse_move(300, 80);
        assert_ne!(game.motion_manager.camera_snapshot().debug_dump(), expected);
        assert!(history
            .before_opcode(0, &mut game, &mut tm, &REFERENCE)
            .unwrap());
        assert_eq!(game.motion_manager.camera_snapshot().debug_dump(), expected);
        assert_eq!(tm.contexts[0].get_pc(), 0x4d8a8);
        assert_eq!(game.history_manager.len(), 0);
        assert!(history.rows.is_empty());
    }
    #[test]
    fn f7_restores_a_point_older_than_the_native_log() {
        let mut tm = ThreadManager::new();
        let mut game = GameData::default();
        let mut history = History::default();
        for i in 0..101 {
            let label = format!("line {i}");
            tm.thread_start(0, 0x4d06d);
            history
                .before_opcode(0, &mut game, &mut tm, &REFERENCE)
                .unwrap();
            game.history_manager.set_content(label);
            tm.thread_start(0, 0x4d8a8);
            history
                .before_opcode(0, &mut game, &mut tm, &REFERENCE)
                .unwrap();
            tm.thread_start(0, 0x4d5a4);
            history
                .before_opcode(0, &mut game, &mut tm, &REFERENCE)
                .unwrap();
            game.history_manager.push();
        }
        assert_eq!(game.history_manager.len(), 100);
        let (index, label) = game.save_manager.rewind_menu.last().unwrap();
        assert_eq!(label, "line 0");
        let index = *index;
        let mut runner = super::super::VmRunner::new(tm);
        runner.rewind = history;
        game.save_manager.rewind_choice = Some((game.save_manager.rewind_revision, index));
        let mut parser = crate::script::parser::Parser::default();
        parser.sakura.rewind = Some(REFERENCE);
        runner.tick(&mut game, &mut parser, 16).unwrap();
        assert!(runner.waiting_for_jump_input);
        assert_eq!(game.history_manager.current_content(), Some("line 0"));
    }

    #[test]
    fn camera_and_primitives_from_scene_save_round_trip() {
        if let Some(path) = std::env::var_os("SAKURA_CAMERA_TEST_SAVE") {
            scene_round_trip(&path, true);
        }
    }

    #[test]
    fn legacy_scene_without_camera_resets_the_previous_view() {
        if let Some(path) = std::env::var_os("SAKURA_LEGACY_SCENE_SAVE") {
            scene_round_trip(&path, false);
        }
    }

    fn scene_round_trip(path: &std::ffi::OsStr, has_camera: bool) {
        use crate::subsystem::resources::motion_manager::V3dMotionContainer;
        let root = std::env::var("SAKURA_CAMERA_TEST_GAME").unwrap();
        let mut game = GameData::default();
        game.vfs = crate::subsystem::resources::vfs::Vfs::from_dir_ignoring_pack(
            crate::script::parser::Nls::ShiftJIS,
            std::sync::Arc::new(crate::host_api::std_fs::StdDir::new(&root)),
            Some("patch.bin"),
        )
        .unwrap();
        let bytes = std::fs::read(path).unwrap();
        let state = try_decode_state_chunk_v1(&bytes).unwrap().unwrap();
        let (camera, _) = read_sakura_state(&bytes).unwrap().unwrap();
        // RFVJ has history and fades but no camera. Loading it must leave
        // the default view, never the camera from the scene being replaced.
        assert_eq!(camera.is_some(), has_camera);
        let expected = camera.unwrap_or_else(V3dMotionContainer::new).debug_dump();
        let mut tm = ThreadManager::new();
        let mut history = History::default();
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&bytes).unwrap();
        history.current = Some(Arc::new(Point::loaded(
            vec![Arc::new(encoder.finish().unwrap())],
            String::new(),
        )));
        let mut different = game.motion_manager.camera_snapshot();
        different.set_v3d(999, -888, 770);
        game.motion_manager.restore_camera(different);
        assert!(history.restore(0, &mut game, &mut tm, &REFERENCE).unwrap());
        assert_eq!(game.motion_manager.camera_snapshot().debug_dump(), expected);
        assert_eq!(
            snapshot_codec::encode(&game.motion_manager.prim_manager.capture_snapshot_v1())
                .unwrap(),
            snapshot_codec::encode(&state.motion.prim_manager).unwrap()
        );
        println!("Recovered scene camera: {expected}");
    }

    #[test]
    fn recently_completed_row_survives_reentry_before_the_wait_loop() {
        let mut game = GameData::default();
        let mut tm = ThreadManager::new();
        let mut history = History::default();
        game.history_manager.set_content("recent line".into());
        for pc in [0x4d06d, 0x4cf38, 0x4d7d4, 0x4d5a4] {
            tm.thread_start(0, pc);
            history
                .before_opcode(0, &mut game, &mut tm, &REFERENCE)
                .unwrap();
        }
        assert!(history.restore(1, &mut game, &mut tm, &REFERENCE).unwrap());
        assert_eq!(game.history_manager.current_content(), Some("recent line"));
    }

    #[test]
    fn rewind_does_not_restart_the_previous_voice() {
        use crate::rfvp_audio::Tween;
        let mut game = crate::vm_runner::test_game_with_audio();
        let mut tm = ThreadManager::new();
        let mut hist = History::default();
        for (slot, name) in [(1, "bgm/01"), (3, "voice/01000010")] {
            game.bgm_player.load_named(slot, name, &game.vfs).unwrap();
            game.bgm_player
                .play(slot, false, 1.0, 0.5, Tween::default(), &game.vfs)
                .unwrap();
        }
        for (slot, name) in [(1, "se_env/01"), (2, "voice2/01000020")] {
            game.se_player.load_named(slot, name, &game.vfs).unwrap();
            game.se_player
                .play(slot, false, 1.0, 0.5, Tween::default(), &game.vfs)
                .unwrap();
        }
        for id in [Some(1000010), Some(1000020), None] {
            if let Some(id) = id {
                game.history_manager.set_voice(id);
            }
            for pc in [0x4d06d, 0x4d8a8, 0x4d5a4] {
                tm.thread_start(0, pc);
                hist.before_opcode(0, &mut game, &mut tm, &REFERENCE)
                    .unwrap();
            }
            game.history_manager.push();
        }
        for (bgm, se) in [(false, false), (false, true), (true, false)] {
            assert!(hist.restore(1, &mut game, &mut tm, &REFERENCE).unwrap());
            assert_eq!(game.bgm_player.is_playing(3), bgm);
            assert_eq!(game.se_player.is_playing(2), se);
            assert!(game.bgm_player.is_playing(1) && game.se_player.is_playing(1));
        }
    }

    #[test]
    fn pending_point_can_restore_then_finish_for_save() {
        let mut game = GameData::default();
        let mut tm = ThreadManager::new();
        game.history_manager.set_content("queued".into());
        let mut bytes = Vec::new();
        let extra = snapshot_codec::encode(&SakuraStateRef {
            camera: game.motion_manager.camera_snapshot(),
            history: &game.history_manager,
            fades: game.motion_manager.capture_active_fades(),
        })
        .unwrap();
        append_sakura_state(&mut bytes, &extra).unwrap();
        let state = SaveStateSnapshotV1::capture_with_vm(&mut game, tm.capture_snapshot_v1());
        append_state_chunk_v1(&mut bytes, &state).unwrap();
        // Deliberately leave the point unsubmitted, so the worker cannot win the race.
        let point = Arc::new(Point {
            label: "queued".into(),
            blocks: OnceLock::new(),
            raw: Mutex::new(Some(Arc::new(Raw { bytes, reserved: 0 }))),
        });
        let mut history = History::default();
        history.rows.push_front(Some(point.clone()));
        let prepared = history.clone();
        game.history_manager.set_content("later".into());
        assert!(history.restore(1, &mut game, &mut tm, &REFERENCE).unwrap());
        assert_eq!(game.history_manager.current_content(), Some("queued"));
        assert!(point.blocks.get().is_none());
        let mut saved = prepared.settled().unwrap();
        assert!(point.raw().is_none());
        assert!(saved.restore(1, &mut game, &mut tm, &REFERENCE).unwrap());
        assert_eq!(game.history_manager.current_content(), Some("queued"));
    }

    #[test]
    fn worker_completes_without_save_and_oversized_input_falls_back() {
        let mut history = History::default();
        history.record(vec![7; 4096], "worker".into()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !history.changed.load(Ordering::Acquire) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(history.current.as_ref().unwrap().raw().is_none());
        let mut large = Vec::with_capacity(QUEUE_LIMIT + 1);
        large.extend_from_slice(b"oversize");
        history.record(large, "fallback".into()).unwrap();
        assert!(history.current.as_ref().unwrap().raw().is_none());
    }

    #[test]
    fn cached_scene_chunks_require_an_exact_match_and_keep_the_same_boundaries() {
        let make_raw = |bytes: Vec<u8>| {
            let reserved = bytes.capacity();
            QUEUED.fetch_add(reserved, Ordering::Relaxed);
            Arc::new(Raw { bytes, reserved })
        };
        let mut cache = RecentChunks::default();
        let initial = make_raw(vec![7; 32768 * 2 + 250]);
        let first = Point::encode(&initial, None, Some(&mut cache)).unwrap();
        let mut changed = initial.bytes.clone();
        changed[2048] ^= 1; // same prefix, different content
        changed.extend_from_slice(&[8; 5000]); // old EOF isn't a boundary
        let changed = make_raw(changed);
        let cached = Point::encode(&changed, None, Some(&mut cache)).unwrap();
        assert_eq!(cached, Point::encode(&changed, None, None).unwrap());
        assert_ne!(first[0], cached[0]);
        assert!(Arc::ptr_eq(&first[1], &cached[1]));
        let mut restored = Vec::new();
        for block in cached {
            ZlibDecoder::new(block.as_slice())
                .read_to_end(&mut restored)
                .unwrap();
        }
        assert_eq!(restored, changed.bytes);
    }

    #[test]
    fn long_session_shares_unchanged_scene_blocks() {
        // A changing prefix models the variable-sized LOG at the front of a snapshot.
        let mut seed = 0x12345678u32;
        let scene: Vec<_> = (0..1024 * 1024)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect();
        let mut history = History::default();
        for line in 0..40 {
            let mut state = vec![7; line + 1];
            state.extend_from_slice(&scene);
            history.record(state, line.to_string()).unwrap();
            history.rows.push_front(history.current.take());
        }
        assert_eq!(history.settled().unwrap().rows.iter().flatten().count(), 40);
    }

    #[test]
    fn unnamed_history_row_takes_the_scripts_empty_name_branch() {
        use crate::subsystem::components::syscalls::history::{history_get, history_set};
        let mut game = GameData::default();
        history_set(
            &mut game,
            &Variant::Int(0),
            &Variant::String("speaker".into()),
        )
        .unwrap();
        history_set(&mut game, &Variant::Int(0), &Variant::Nil).unwrap();
        game.history_manager.push();
        game.history_manager.push();
        for index in [0, 1] {
            let mut name = history_get(&mut game, &Variant::Int(0), &Variant::Int(index)).unwrap();
            assert_eq!(name.as_string().map(String::as_str), Some(""));
            name.not_equal(&Variant::ConstString(String::new(), 0x8b9fd));
            assert!(name.is_nil(), "the LOG script should hide the portrait");
        }
        assert!(history_get(&mut game, &Variant::Int(0), &Variant::Int(2))
            .unwrap()
            .is_nil());
    }
}
