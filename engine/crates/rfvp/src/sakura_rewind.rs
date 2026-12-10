//! Sakura LOG row bindings. RFVP history index zero is the newest completed row.
use std::collections::{HashSet, VecDeque};
use std::io::{Read, Write};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use anyhow::Result;
use crate::script::{global::GLOBAL, Variant};
use crate::subsystem::{resources::thread_manager::ThreadManager, save_state::*, snapshot_codec, world::GameData};

const BUDGET: usize = 32 * 1024 * 1024;

#[derive(Debug)]
struct Point { blocks: Vec<std::sync::Arc<Vec<u8>>>, label: String }

#[derive(Debug, Default, Clone)]
pub(crate) struct History {
    // The most recently completed row can seed compression of the next point.
    rows: VecDeque<Option<std::sync::Arc<Point>>>,
    current: Option<std::sync::Arc<Point>>,
    pending: bool,
}

#[path = "sakura_rewind_archive.rs"]
mod archive;
#[path = "sakura_rewind_store.rs"]
mod store;

fn table_value(globals: &crate::script::global::Global, table: u16, key: u32) -> Option<i32> {
    match globals.get(table)? {
        Variant::Table(t) => t.get(key)?.as_int(),
        _ => None,
    }
}

fn hit(game: &GameData, prim: i32) -> bool {
    let input = &game.inputs_manager;
    game.motion_manager.prim_hit(prim, true, input.get_cursor_in(), input.get_cursor_x(), input.get_cursor_y())
}

// 1327 maps the five visible rows to scrolling display slots. The megaphone
// and character sprites follow the slot, while the sheet follows the row.
fn voice_row(game: &GameData) -> Option<u32> {
    let globals = GLOBAL.lock().unwrap();
    (0..5).find(|&row| table_value(&globals, 1327, row)
        .filter(|slot| (0..=5).contains(slot))
        .is_some_and(|slot| [2510 + slot, 2551 + slot].into_iter().any(|id| { let visible = game.motion_manager.prim_manager.get_prim(id as i16).get_draw_flag(); visible && hit(game, id) })))
}

fn dialogue_age(row: u32) -> Option<usize> {
    let globals = GLOBAL.lock().unwrap();
    let slot = u32::try_from(table_value(&globals, 1327, row)?).ok()?;
    usize::try_from(table_value(&globals, 1324, slot)?).ok()
}
impl History {
    fn record(&mut self, bytes: &[u8], label: String) -> Result<()> {
        use std::sync::Arc;
        let mut pool: HashSet<Arc<Vec<u8>>> = self.rows.iter().flatten().next()
            .map(|p| p.blocks.iter().cloned().collect()).unwrap_or_default();
        let mut blocks = Vec::new();
        let mut start = 0;
        let mut hash = 0u32;
        for (i, &byte) in bytes.iter().enumerate() {
            // Content-defined boundaries resynchronize after variable-length text or VM stacks.
            hash = hash.wrapping_shl(1).wrapping_add((byte as u32 + 1).wrapping_mul(0x9e3779b1));
            let len = i + 1 - start;
            if i + 1 < bytes.len() && len < 32768 && (len < 4096 || hash & 8191 != 0) { continue; }
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
            encoder.write_all(&bytes[start..=i])?;
            let compressed = encoder.finish()?;
            let block = pool.get(&compressed).cloned().unwrap_or_else(|| {
                let block = Arc::new(compressed);
                pool.insert(block.clone());
                block
            });
            blocks.push(block);
            start = i + 1;
            hash = 0;
        }
        self.current = Some(Arc::new(Point { blocks, label }));
        let mut retained = 0;
        let mut seen = HashSet::new();
        for entry in std::iter::once(&mut self.current).chain(&mut self.rows) {
            let Some(point) = entry else { continue };
            retained += point.label.len() + point.blocks.len() * std::mem::size_of::<Arc<Vec<u8>>>();
            for block in &point.blocks {
                if seen.insert(Arc::as_ptr(block)) { retained += block.len(); }
            }
            if retained > BUDGET { *entry = None; }
        }
        while matches!(self.rows.back(), Some(None)) { self.rows.pop_back(); }
        Ok(())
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

    pub(super) fn before_opcode(&mut self, tid: u32, game: &mut GameData, tm: &mut ThreadManager) -> Result<bool> {
        match tm.contexts[tid as usize].get_pc() {
            0x4d5a4 => {
                self.rows.push_front(self.current.take());
                while matches!(self.rows.back(), Some(None)) { self.rows.pop_back(); }
            }
            0x4d06d | 0x4d1fe => {
                self.pending = true;
                self.current = None;
            }
            0x4d7cc | 0x4d7d4 | 0x4d8a8 | 0x4de7d | 0x4d59f if self.pending => {
                self.pending = false;
                let mut state = SaveStateSnapshotV1::capture_with_vm(game, tm.capture_snapshot_v1());
                // Resume at the normal input loop even if skip captured the line at cleanup.
                let context = &mut state.vm.contexts[tid as usize];
                if context.cursor == 0x4de7d { context.cursor = 0x4d8a8; }
                if let Some(flag) = context.stack.get_mut(context.cur_stack_base + 17).filter(|_| context.cursor != 0x4d59f) {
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
                let text = game.history_manager.current_content().unwrap_or(game.save_manager.get_current_script_content());
                self.record(&bytes, text.chars().take(88).collect())?;
            }
            pc @ (0x8af07 | 0x8af2f | 0x8af57 | 0x8af7f | 0x8afa7)
                if game.inputs_manager.get_input_down() & 16 != 0 => {
                if let Some(row) = voice_row(game) {
                    tm.contexts[tid as usize].set_sakura_row_hit((pc - 0x8af07) / 40 == row as usize);
                }
                return Ok(false);
            }
            0x8b231 if game.inputs_manager.get_input_down() & 16 != 0 => {
                if let Some(row) = voice_row(game) {
                    GLOBAL.lock().unwrap().set(1316, Variant::Int(row as i32 + 1));
                    return Ok(false);
                }
                let selected = GLOBAL.lock().unwrap().get(1316).and_then(Variant::as_int);
                let age = selected.filter(|row| (1..=5).contains(row))
                    .and_then(|row| dialogue_age((row - 1) as u32));
                if let Some(age) = age {
                    if self.restore(age + 1, game, tm)? { return Ok(true); }
                }
                tm.contexts[tid as usize].skip_sakura_log_voice();
                return Ok(false);
            }
            _ => return Ok(false),
        }
        self.refresh_menu(game);
        Ok(false)
    }

    pub(super) fn restore(&mut self, index: usize, game: &mut GameData, tm: &mut ThreadManager) -> Result<bool> {
        let point = if index == 0 { self.current.as_ref() } else {
            self.rows.get(index - 1).and_then(Option::as_ref)
        };
        let Some(Point { blocks, .. }) = point.map(|p| p.as_ref()) else { return Ok(false) };
        let mut decoded = Vec::new();
        const MAX_RAW: u64 = 66 * 1024 * 1024;
        for block in blocks {
            ZlibDecoder::new(block.as_slice()).take(MAX_RAW + 1 - decoded.len() as u64).read_to_end(&mut decoded)?;
        }
        anyhow::ensure!(decoded.len() as u64 <= MAX_RAW, "oversized rewind snapshot");
        let bytes = decoded.as_slice();
        let Some(state) = try_decode_state_chunk_v1(bytes)? else { return Ok(false) };
        let Some((camera, extra)) = read_sakura_state(bytes)? else { return Ok(false) };
        state.apply(game, tm)?;
        {
            let mut globals = GLOBAL.lock().unwrap();
            for id in [123, 126, 0x7ac] { globals.set(id, Variant::Nil); }
        }
        if let Some(camera) = camera { game.motion_manager.restore_camera(camera); }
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
    use crate::script::Table;

    #[test]
    fn log_click_restores_the_selected_occurrence_and_truncates_the_future() {
        let mut tm = ThreadManager::new();
        let mut game = GameData::default();
        let mut history = History::default();
        use crate::subsystem::resources::{input_manager::KeyCode, motion_manager::V3dMotionType, prim::PrimType};
        let mut camera = game.motion_manager.camera_snapshot();
        camera.set_v3d(120, -80, 900);
        camera.set_motion(-140, 70, 1500, 1000, V3dMotionType::Linear, false).unwrap();
        camera.exec_v3d_update(&game.motion_manager.prim_manager, false, 375);
        let expected = camera.debug_dump();
        for pc in [0x4d8a8, 0x4d7cc] {
            game.motion_manager.restore_camera(camera.clone());
            camera.exec_v3d_update(&game.motion_manager.prim_manager, false, 125);
            tm.thread_start(0, 0x4d06d);
            history.before_opcode(0, &mut game, &mut tm).unwrap();
            game.history_manager.set_content("same".into());
            tm.thread_start(0, pc);
            history.before_opcode(0, &mut game, &mut tm).unwrap();
            tm.thread_start(0, 0x4d5a4);
            history.before_opcode(0, &mut game, &mut tm).unwrap();
            game.history_manager.push();
        }
        {
            let mut globals = GLOBAL.lock().unwrap();
            globals.set(1316, Variant::Int(1));
            for (id, key, value) in [(1327, 0, 3), (1324, 3, 1)] {
                let mut table = Table::new();
                table.insert(key, Variant::Int(value));
                globals.set(id, Variant::Table(table));
            }
        }
        let prims = &game.motion_manager.prim_manager;
        prims.get_prim(0).set_draw_flag(true);
        for (id, x, width) in [(2516, 50, 1050), (2513, 750, 70), (2554, 90, 70)] {
            let mut p = prims.get_prim(id);
            p.set_type(PrimType::PrimTypeTile);
            p.set_draw_flag(true);
            p.set_alpha(255);
            p.set_parent(0);
            p.set_x(x);
            p.set_y(180);
            p.set_w(width);
            p.set_h(60);
        }
        tm.thread_start(0, 0x8b231);
        game.inputs_manager.set_mouse_in(true);
        game.inputs_manager.notify_mouse_down(KeyCode::MouseLeft);
        game.inputs_manager.begin_frame();
        for x in [100, 800] {
            game.inputs_manager.notify_mouse_move(x, 200);
            assert!(!history.before_opcode(0, &mut game, &mut tm).unwrap());
            assert_eq!(tm.contexts[0].get_pc(), 0x8b231);
        }
        GLOBAL.lock().unwrap().set(1316, Variant::Nil);
        game.inputs_manager.notify_mouse_move(300, 250);
        assert!(!history.before_opcode(0, &mut game, &mut tm).unwrap());
        assert_eq!(tm.contexts[0].get_pc(), 0x8b252);
        tm.thread_start(0, 0x8b231);
        GLOBAL.lock().unwrap().set(1316, Variant::Int(1));
        game.inputs_manager.notify_mouse_move(300, 200);
        assert_ne!(game.motion_manager.camera_snapshot().debug_dump(), expected);
        assert!(history.before_opcode(0, &mut game, &mut tm).unwrap());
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
            history.before_opcode(0, &mut game, &mut tm).unwrap();
            game.history_manager.set_content(label);
            tm.thread_start(0, 0x4d8a8);
            history.before_opcode(0, &mut game, &mut tm).unwrap();
            tm.thread_start(0, 0x4d5a4);
            history.before_opcode(0, &mut game, &mut tm).unwrap();
            game.history_manager.push();
        }
        assert_eq!(game.history_manager.len(), 100);
        let (index, label) = game.save_manager.rewind_menu.last().unwrap();
        assert_eq!(label, "line 0");
        let index = *index;
        let mut runner = super::super::VmRunner::new(tm);
        runner.rewind = history;
        game.save_manager.rewind_choice = Some((game.save_manager.rewind_revision, index));
        runner.tick(&mut game, &mut Default::default(), 16).unwrap();
        assert!(runner.waiting_for_jump_input);
        assert_eq!(game.history_manager.current_content(), Some("line 0"));
    }

    #[test]
    fn camera_and_primitives_from_scene_save_round_trip() {
        let Ok(path) = std::env::var("SAKURA_CAMERA_TEST_SAVE") else { return };
        let root = std::env::var("SAKURA_CAMERA_TEST_GAME").unwrap();
        let mut game = GameData::default();
        game.vfs = crate::subsystem::resources::vfs::Vfs::from_dir_ignoring_pack(
            crate::script::parser::Nls::ShiftJIS,
            std::sync::Arc::new(crate::host_api::std_fs::StdDir::new(&root)), Some("patch.bin")
        ).unwrap();
        let bytes = std::fs::read(path).unwrap();
        let state = try_decode_state_chunk_v1(&bytes).unwrap().unwrap();
        let (camera, _) = read_sakura_state(&bytes).unwrap().unwrap();
        let expected = camera.unwrap().debug_dump();
        let mut tm = ThreadManager::new();
        let mut history = History::default();
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&bytes).unwrap();
        history.current = Some(std::sync::Arc::new(Point { blocks: vec![std::sync::Arc::new(encoder.finish().unwrap())], label: String::new() }));
        let mut different = game.motion_manager.camera_snapshot();
        different.set_v3d(999, -888, 770);
        game.motion_manager.restore_camera(different);
        assert!(history.restore(0, &mut game, &mut tm).unwrap());
        assert_eq!(game.motion_manager.camera_snapshot().debug_dump(), expected);
        assert_eq!(snapshot_codec::encode(&game.motion_manager.prim_manager.capture_snapshot_v1()).unwrap(),
                   snapshot_codec::encode(&state.motion.prim_manager).unwrap());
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
            history.before_opcode(0, &mut game, &mut tm).unwrap();
        }
        assert!(history.restore(1, &mut game, &mut tm).unwrap());
        assert_eq!(game.history_manager.current_content(), Some("recent line"));
    }

    #[test]
    fn long_session_shares_unchanged_scene_blocks() {
        // A changing prefix models the variable-sized LOG at the front of a snapshot.
        let mut seed = 0x12345678u32;
        let scene: Vec<_> = (0..1024 * 1024).map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as u8
        }).collect();
        let mut history = History::default();
        for line in 0..40 {
            let mut state = vec![7; line + 1];
            state.extend_from_slice(&scene);
            history.record(&state, line.to_string()).unwrap();
            history.rows.push_front(history.current.take());
        }
        assert_eq!(history.rows.iter().flatten().count(), 40);
    }

    #[test]
    fn unnamed_history_row_takes_the_scripts_empty_name_branch() {
        use crate::subsystem::components::syscalls::history::{history_set, history_get};
        let mut game = GameData::default();
        history_set(&mut game, &Variant::Int(0), &Variant::String("speaker".into())).unwrap();
        history_set(&mut game, &Variant::Int(0), &Variant::Nil).unwrap();
        game.history_manager.push();
        game.history_manager.push();
        for index in [0, 1] {
            let mut name = history_get(&mut game, &Variant::Int(0), &Variant::Int(index)).unwrap();
            assert_eq!(name.as_string().map(String::as_str), Some(""));
            name.not_equal(&Variant::ConstString(String::new(), 0x8b9fd));
            assert!(name.is_nil(), "the LOG script should hide the portrait");
        }
        assert!(history_get(&mut game, &Variant::Int(0), &Variant::Int(2)).unwrap().is_nil());
    }
}
