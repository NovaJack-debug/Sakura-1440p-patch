#[cfg(feature = "no_std")]
use alloc::vec::Vec;
use anyhow::Result;

#[cfg(not(feature = "no_std"))]
use crate::debug_ui;
use crate::script::{context::ThreadState, parser::Parser};
use crate::subsystem::resources::{
    motion_manager::DissolveType, thread_manager::ThreadManager, thread_wrapper::ThreadRequest,
};
use crate::subsystem::save_state::try_decode_state_chunk_v1;
use crate::subsystem::world::GameData;

#[cfg(target_os = "uefi")]
macro_rules! uefi_vm_stage {
    ($($arg:tt)*) => {};
}

#[cfg(not(target_os = "uefi"))]
macro_rules! uefi_vm_stage {
    ($($arg:tt)*) => {};
}

#[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
#[path = "sakura_rewind.rs"]
pub(crate) mod sakura_rewind;

/// The bytes of a save slot's file.
fn read_slot_for_load(game: &GameData, slot: u32) -> Result<Vec<u8>> {
    game.save_manager.read_slot_file(slot)
}

/// Drives the script VM (which is coroutine-based, not OS-thread based).
///
/// Design goal: isolate context-switching and opcode execution from the rest of the engine loop,
/// while keeping the refactor minimally invasive.
#[derive(Debug)]
pub struct VmRunner {
    tm: ThreadManager,
    #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
    waiting_for_jump_input: bool,
    #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
    rewind: sakura_rewind::History,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct VmTickReport {
    /// Reserved for compatibility with the existing host/worker interface.
    /// With opcode-budget slicing removed, the VM no longer reports artificial forced yields.
    pub forced_yield: bool,
    /// Reserved for compatibility with the existing host/worker interface.
    pub forced_yield_contexts: u32,
}

impl VmRunner {
    pub fn new(tm: ThreadManager) -> Self {
        Self {
            tm,
            #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
            waiting_for_jump_input: false,
            #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
            rewind: Default::default(),
        }
    }

    pub fn thread_manager(&self) -> &ThreadManager {
        &self.tm
    }

    pub fn thread_manager_mut(&mut self) -> &mut ThreadManager {
        &mut self.tm
    }

    pub fn start_main(&mut self, entry_point: u32) {
        self.tm.start_main(entry_point);
    }

    /// Execute one engine frame worth of script VM work.
    ///
    /// `frame_time_ms` is the elapsed time budget for timers (wait/sleep/etc.).
    pub fn tick(
        &mut self,
        game: &mut GameData,
        parser: &mut Parser,
        frame_time_ms: u64,
    ) -> Result<VmTickReport> {
        uefi_vm_stage!("[UEFI] VmRunner::tick entered");
        use crate::subsystem::resources::input_manager::KeyCode;
        let skip = game.inputs_manager.get_input_state() & (1u32 << KeyCode::Ctrl as u32) != 0;
        game.bgm_player.set_voice_skip(skip);
        game.se_player.set_voice_skip(skip);
        uefi_vm_stage!("[UEFI] VmRunner::tick before process_deferred_text_requests");
        self.process_deferred_text_requests(game);
        uefi_vm_stage!("[UEFI] VmRunner::tick after process_deferred_text_requests");
        // The VM itself is cooperative; the engine decides when to advance contexts.
        // If the game is halted (e.g. waiting for IO / modal UI), we do not advance contexts.
        if game.get_halt() {
            uefi_vm_stage!("[UEFI] VmRunner::tick game halted");
            #[cfg(not(feature = "no_std"))]
            if debug_ui::enabled() {
                game.debug_vm_mut().update_from_thread_manager(&self.tm);
            }
            return Ok(VmTickReport::default());
        }

        #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
        if let Some((revision, index)) = game.save_manager.rewind_choice.take() {
            if let Some(sites) = &parser.sakura.rewind {
                if !game.save_manager.is_should_load() && revision == game.save_manager.rewind_revision
                    && self.rewind.restore(index, game, &mut self.tm, sites)? {
                    self.waiting_for_jump_input = true;
                    return Ok(VmTickReport::default());
                }
            }
        }
        #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
        if game.save_manager.sakura_text_jump {
            self.rewind.poll_compression(game);
        }
        #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
        if self.waiting_for_jump_input {
            // Leave the restored line on screen until a new input. The renderer still
            // animates the scene and text while the script is waiting here.
            if game.inputs_manager.get_input_down() == 0
                && game.inputs_manager.get_wheel_value() == 0
                && !game.get_close_pending()
                && !game.get_game_should_exit()
                && !game.save_manager.is_should_load()
            {
                return Ok(VmTickReport::default());
            }
            self.waiting_for_jump_input = false;
        }

        // If a save capture is pending, snapshot the VM state now (on the VM thread) so the
        // render thread can serialize it without accessing the VM internals.
        if game.save_manager.wants_vm_snapshot_capture()
            && !game.save_manager.has_pending_vm_snapshot()
        {
            uefi_vm_stage!("[UEFI] VmRunner::tick before capture_snapshot_v1 pre");
            let started = crate::perf::start();
            let snap = self.tm.capture_snapshot_v1();
            #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
            if game.save_manager.sakura_text_jump {
                game.save_manager.prepared_rewind = self.rewind.clone();
            }
            game.save_manager.set_pending_vm_snapshot(snap);
            crate::perf::stop(21, started);
            uefi_vm_stage!("[UEFI] VmRunner::tick after capture_snapshot_v1 pre");
        }

        // Process deferred load requests at a safe point (between VM ticks).
        uefi_vm_stage!("[UEFI] VmRunner::tick before take_load_request");
        if let Some(slot) = game.save_manager.take_load_request() {
            match read_slot_for_load(game, slot) {
                Ok(bytes) => {
                    let snapshot = try_decode_state_chunk_v1(&bytes);
                    #[cfg(all(windows, feature = "gpu-render", not(feature = "old_school")))]
                    if game.save_manager.sakura_text_jump {
                        if let Ok(Some(state)) = &snapshot {
                            let addresses = state.vm.contexts.iter()
                                .flat_map(|context| context.instruction_addresses())
                                .collect();
                            if !parser.accepts_saved_addresses(addresses) {
                                log::warn!("读档已取消。存档 {slot} 的剧情位置与当前汉化版本不匹配。");
                                game.inputs_manager.set_flash();
                                return Ok(VmTickReport::default());
                            }
                        }
                    }
                    let nls = game.get_nls();
                    if let Err(e) = game
                        .save_manager
                        .load_slot_into_current_from_bytes(slot, nls, &bytes)
                    {
                        log::error!(
                            "load: failed to parse save header for slot {}: {:#}",
                            slot,
                            e
                        );
                    }

                    match snapshot {
                        Ok(Some(mut s)) => {
                            #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
                            if game.save_manager.sakura_text_jump {
                                // The script saved immediately before ThreadNext at this site.
                                // On any load of that checkpoint, the original FVP returns True
                                // so the script restores the scene instead of saving it again.
                                if let Some([saved, resume]) = parser.sakura.checkpoint {
                                    for context in &mut s.vm.contexts {
                                        if context.cursor == saved {
                                            context.cursor = resume;
                                            context.return_value = crate::script::Variant::True;
                                        }
                                    }
                                }
                            }
                            #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
                            let applied = if game.save_manager.sakura_text_jump && parser.sakura.rewind.is_some() {
                                let dir = game.save_manager.history_dir.clone();
                                self.rewind.load_with_scene(dir.as_deref(), slot, &bytes, || s.apply(game, &mut self.tm))
                            } else {
                                s.apply(game, &mut self.tm)
                            };
                            #[cfg(not(all(windows, not(feature = "no_std"), feature = "gpu-render")))]
                            let applied = s.apply(game, &mut self.tm);
                            if let Err(e) = applied {
                                log::error!("load: apply SaveStateSnapshotV1 failed: {:#}", e);
                            } else {
                                #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
                                if game.save_manager.sakura_text_jump {
                                    // The pending rewind write belonged to the frame that
                                    // created this save. Do not replay it after a load.
                                    crate::script::global::GLOBAL.lock().unwrap()
                                        .set(1832, crate::script::Variant::Nil);
                                    game.inputs_manager.set_flash();
                                    if game.save_manager.is_sakura_checkpoint(slot) {
                                        // The click that activated a history row belongs to the
                                        // old state. It must not advance the restored dialogue.
                                        self.waiting_for_jump_input = true;
                                    }
                                    game.history_manager = Default::default();
                                    if parser.sakura.rewind.is_none() {
                                        self.rewind = Default::default();
                                    }
                                    game.save_manager.prepared_rewind = self.rewind.clone();
                                    self.rewind.refresh_menu(game);
                                    match crate::subsystem::save_state::read_sakura_state(&bytes) {
                                        Ok(Some((camera, state))) => {
                                            if let Some(camera) = camera {
                                                game.motion_manager.restore_camera(camera);
                                            }
                                            game.history_manager = state.history;
                                            game.motion_manager.restore_active_fades(state.fades);
                                        }
                                        Ok(None) => {}
                                        Err(err) => log::warn!("load: invalid Sakura state for slot {slot}: {err:#}"),
                                    }
                                    game.save_manager.replace_prepared_after_load(bytes);
                                    log::debug!("Sakura restored RFVP slot {slot}");
                                }
                            }
                        }
                        Ok(None) => {
                            // No state chunk: header-only save (engine save, older rfvp save, or
                            // one written by the other kind of build).
                            log::warn!(
                                "load: no state chunk found in slot {} (header-only load)",
                                slot
                            );
                        }
                        Err(e) => {
                            log::error!(
                                "load: failed to decode state chunk for slot {}: {:#}",
                                slot,
                                e
                            );
                        }
                    }
                }
                Err(e) => {
                    log::error!("load: failed to read save slot {}: {:#}", slot, e);
                }
            }

            // Do not advance contexts in the same tick; resume on the next frame.
            #[cfg(not(feature = "no_std"))]
            if debug_ui::enabled() {
                game.debug_vm_mut().update_from_thread_manager(&self.tm);
            }
            return Ok(VmTickReport::default());
        }
        uefi_vm_stage!("[UEFI] VmRunner::tick after take_load_request");

        // In the original engine, dissolve is a global visual state that can unblock VM waits.
        uefi_vm_stage!("[UEFI] VmRunner::tick before dissolve state");
        let dissolve_type = game.motion_manager.get_dissolve_type();
        uefi_vm_stage!("[UEFI] VmRunner::tick after dissolve state");

        let report = VmTickReport::default();

        let total = self.tm.total_contexts() as u32;
        uefi_vm_stage!("[UEFI] VmRunner::tick total_contexts={}", total);
        for tid in 0..total {
            uefi_vm_stage!("[UEFI] VmRunner::tick loop tid={}", tid);
            if game.get_halt() {
                break;
            }

            // Legacy behavior: when the game is terminating, only the last-running context keeps advancing.
            if game.get_game_should_exit() && game.get_last_current_thread() != tid {
                continue;
            }

            uefi_vm_stage!("[UEFI] VmRunner::tick before advance_timers tid={}", tid);
            self.advance_timers_and_state(tid, dissolve_type, frame_time_ms);
            uefi_vm_stage!("[UEFI] VmRunner::tick after advance_timers tid={}", tid);

            let status = self.tm.get_context_status(tid);
            uefi_vm_stage!(
                "[UEFI] VmRunner::tick status tid={} bits={}",
                tid,
                status.bits()
            );
            if status.contains(ThreadState::CONTEXT_STATUS_RUNNING)
                && !status.contains(ThreadState::CONTEXT_STATUS_WAIT)
                && !status.contains(ThreadState::CONTEXT_STATUS_SLEEP)
                && !status.contains(ThreadState::CONTEXT_STATUS_TEXT)
                && !status.contains(ThreadState::CONTEXT_STATUS_DISSOLVE_WAIT)
            {
                uefi_vm_stage!("[UEFI] VmRunner::tick before run_one_context tid={}", tid);
                self.run_one_context(tid, game, parser)?;
                #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
                if self.waiting_for_jump_input { break; }
                uefi_vm_stage!("[UEFI] VmRunner::tick after run_one_context tid={}", tid);
            }
        }

        // ExitMode(3): once the designated "last current" context has actually exited,
        // signal the host loop. Ordinary should_break/yield must not count as exit.
        if game.get_lock_scripter() {
            let main_tid = game.get_last_current_thread();
            let st = self.tm.get_context_status(main_tid);
            if st == ThreadState::CONTEXT_STATUS_NONE {
                game.set_main_thread_exited(true);
            }
        }

        // If a save capture is pending, snapshot VM state after the tick so the render thread
        // can serialize a consistent coroutine state for this frame.
        if game.save_manager.wants_vm_snapshot_capture() {
            let started = crate::perf::start();
            let snap = self.tm.capture_snapshot_v1();
            #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
            if game.save_manager.sakura_text_jump {
                game.save_manager.prepared_rewind = self.rewind.clone();
            }
            game.save_manager.set_pending_vm_snapshot(snap);
            crate::perf::stop(21, started);
        }

        #[cfg(not(feature = "no_std"))]
        if debug_ui::enabled() {
            game.debug_vm_mut().update_from_thread_manager(&self.tm);
        }

        Ok(report)
    }

    fn process_deferred_text_requests(&mut self, game: &mut GameData) {
        let mut keep = std::collections::VecDeque::new();
        while let Some(req) = game.thread_wrapper.pop() {
            match req {
                ThreadRequest::TextResume(id) => {
                    let mut st = self.tm.get_context_status(id);
                    if st.contains(ThreadState::CONTEXT_STATUS_TEXT) {
                        st.remove(ThreadState::CONTEXT_STATUS_TEXT);
                        st.insert(ThreadState::CONTEXT_STATUS_RUNNING);
                        self.tm.set_context_status(id, st);
                    }
                }
                other => keep.push_back(other),
            }
        }
        while let Some(req) = keep.pop_front() {
            match req {
                ThreadRequest::Start(id, addr) => game.thread_wrapper.thread_start(id, addr),
                ThreadRequest::Wait(time) => game.thread_wrapper.thread_wait(time),
                ThreadRequest::DissolveWait() => game.thread_wrapper.dissolve_wait(),
                ThreadRequest::Sleep(time) => game.thread_wrapper.thread_sleep(time),
                ThreadRequest::Raise(time) => game.thread_wrapper.thread_raise(time),
                ThreadRequest::Next() => game.thread_wrapper.thread_next(),
                ThreadRequest::TextWait(id) => game.thread_wrapper.thread_text_wait(id),
                ThreadRequest::Exit(id) => game.thread_wrapper.thread_exit(id),
                ThreadRequest::ShouldBreak() => game.thread_wrapper.should_break(),
                ThreadRequest::TextResume(id) => game.thread_wrapper.thread_text_resume(id),
            }
        }
    }

    fn advance_timers_and_state(
        &mut self,
        tid: u32,
        dissolve_type: DissolveType,
        frame_time_ms: u64,
    ) {
        let status = self.tm.get_context_status(tid);

        // WAIT timer
        if status.contains(ThreadState::CONTEXT_STATUS_WAIT) {
            let wait_time = self.tm.get_context_waiting_time(tid);
            if wait_time > frame_time_ms {
                self.tm
                    .set_context_waiting_time(tid, wait_time - frame_time_ms);
            } else {
                self.tm.set_context_waiting_time(tid, 0);
                let mut new_status = status.clone();
                new_status.remove(ThreadState::CONTEXT_STATUS_WAIT);
                // Resume execution once WAIT expires.
                new_status.insert(ThreadState::CONTEXT_STATUS_RUNNING);
                self.tm.set_context_status(tid, new_status);
            }
        }

        // SLEEP timer
        if status.contains(ThreadState::CONTEXT_STATUS_SLEEP) {
            let sleep_time = self.tm.get_context_sleeping_time(tid);
            if sleep_time > frame_time_ms {
                self.tm
                    .set_context_sleeping_time(tid, sleep_time - frame_time_ms);
            } else {
                self.tm.set_context_sleeping_time(tid, 0);
                let mut new_status = status.clone();
                new_status.remove(ThreadState::CONTEXT_STATUS_SLEEP);
                new_status.insert(ThreadState::CONTEXT_STATUS_RUNNING);
                self.tm.set_context_status(tid, new_status);
            }
        }

        // Original engine (exec_script_bytecode @ 0x445440): DISSOLVE_WAIT is
        // cleared solely when Scene::dis_wait <= 1.  Dissolve2 is an rfvp-internal
        // overlay and must not participate in the script-visible wait condition.
        if status.contains(ThreadState::CONTEXT_STATUS_DISSOLVE_WAIT)
            && (dissolve_type == DissolveType::None || dissolve_type == DissolveType::Static)
        {
            let mut new_status = status.clone();
            new_status.remove(ThreadState::CONTEXT_STATUS_DISSOLVE_WAIT);
            // Resume execution once dissolve completes/static.
            new_status.insert(ThreadState::CONTEXT_STATUS_RUNNING);
            self.tm.set_context_status(tid, new_status);
        }
    }

    /// The PlayStation runs the compiled script (crate::aot), which handles the thread
    /// requests after each syscall as the loop below does after each instruction.
    #[cfg(feature = "psx_aot")]
    fn run_one_context(
        &mut self,
        tid: u32,
        game: &mut GameData,
        parser: &mut Parser,
    ) -> Result<()> {
        self.tm.run(tid, game, parser);
        Ok(())
    }

    #[cfg(not(feature = "psx_aot"))]
    fn run_one_context(
        &mut self,
        tid: u32,
        game: &mut GameData,
        parser: &mut Parser,
    ) -> Result<()> {
        uefi_vm_stage!("[UEFI] run_one_context entered tid={}", tid);
        // Keep the VM's notion of current thread aligned with GameData.
        uefi_vm_stage!("[UEFI] run_one_context before set_current_id tid={}", tid);
        self.tm.set_current_id(tid);
        uefi_vm_stage!("[UEFI] run_one_context after set_current_id tid={}", tid);
        uefi_vm_stage!(
            "[UEFI] run_one_context before set_current_thread tid={}",
            tid
        );
        game.set_current_thread(tid);
        uefi_vm_stage!(
            "[UEFI] run_one_context after set_current_thread tid={}",
            tid
        );

        uefi_vm_stage!(
            "[UEFI] run_one_context before set_context_should_break false tid={}",
            tid
        );
        self.tm.set_context_should_break(tid, false);
        uefi_vm_stage!(
            "[UEFI] run_one_context after set_context_should_break false tid={}",
            tid
        );
        while !self.tm.get_context_should_break(tid) {
            uefi_vm_stage!("[UEFI] run_one_context before dispatch tid={}", tid);
            #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
            if let Some(sites) = &parser.sakura.rewind {
                if game.save_manager.sakura_text_jump && self.rewind.before_opcode(tid, game, &mut self.tm, sites)? {
                    self.waiting_for_jump_input = true;
                    break;
                }
            }
            let result = self.tm.context_dispatch_opcode(tid, game, parser);
            uefi_vm_stage!("[UEFI] run_one_context after dispatch tid={}", tid);

            if self.tm.get_contexct_should_exit(tid) {
                game.thread_wrapper.cancel_text_requests(tid);
                game.motion_manager.text_manager.cancel_sync_print_waits(tid);
                self.tm.thread_exit(Some(tid));
                break;
            }

            if let Err(e) = result {
                // Preserve the previous "fail fast" behavior for now.
                log::error!("Error while executing the script: {:#?}", e);
                anyhow::bail!(e);
            }

            let mut must_yield = false;

            // Drain all pending requests emitted by syscalls.
            while let Some(event) = game.thread_wrapper.pop() {
                match event {
                    ThreadRequest::Start(id, addr) => {
                        game.thread_wrapper.cancel_text_requests(id);
                        game.motion_manager.text_manager.cancel_sync_print_waits(id);
                        self.tm.thread_start(id, addr);
                    }
                    ThreadRequest::Wait(time) => {
                        self.tm.thread_wait(time);
                        must_yield = true;
                    }
                    ThreadRequest::DissolveWait() => {
                        self.tm.thread_dissolve_wait();
                        must_yield = true;
                    }
                    ThreadRequest::Sleep(time) => {
                        self.tm.thread_sleep(time);
                        must_yield = true;
                    }
                    ThreadRequest::Raise(time) => {
                        self.tm.thread_raise(time);
                        must_yield = true;
                    }
                    ThreadRequest::Next() => {
                        self.tm.thread_next();
                        must_yield = true;
                    }
                    ThreadRequest::TextWait(id) => {
                        let mut st = self.tm.get_context_status(id);
                        st.insert(ThreadState::CONTEXT_STATUS_TEXT);
                        st.remove(ThreadState::CONTEXT_STATUS_RUNNING);
                        self.tm.set_context_status(id, st);
                        must_yield = true;
                    }
                    ThreadRequest::TextResume(id) => {
                        let mut st = self.tm.get_context_status(id);
                        if st.contains(ThreadState::CONTEXT_STATUS_TEXT) {
                            st.remove(ThreadState::CONTEXT_STATUS_TEXT);
                            st.insert(ThreadState::CONTEXT_STATUS_RUNNING);
                            self.tm.set_context_status(id, st);
                        }
                    }
                    ThreadRequest::Exit(id) => {
                        let target = id.unwrap_or(tid);
                        game.thread_wrapper.cancel_text_requests(target);
                        game.motion_manager.text_manager.cancel_sync_print_waits(target);
                        self.tm.thread_exit(id);
                        must_yield = true;
                    }
                    ThreadRequest::ShouldBreak() => {
                        // Must break the CURRENT context, not a global flag.
                        self.tm.set_context_should_break(tid, true);
                        self.tm.set_should_break(true);
                        must_yield = true;
                    }
                }
            }

            if must_yield {
                // Force a per-context yield at frame boundary.
                self.tm.set_context_should_break(tid, true);
                break;
            }
        }

        Ok(())
    }
}

#[cfg(all(test, not(feature = "no_std")))]
#[path = "vm_runner/tests.rs"]
mod tests;

#[cfg(all(test, windows))]
fn test_game_with_audio() -> GameData {
        use std::collections::HashSet;
        use anyhow::Result;
        use crate::host_api::{AudioParams, AudioStreamId};
        use crate::rfvp_audio::{AudioBackend, AudioManager, SoundSource, Tween};
        use crate::subsystem::resources::vfs::Vfs;
        #[derive(Default)]
        struct Playback(std::sync::Mutex<HashSet<u32>>);
        impl AudioBackend for Playback {
            fn load(&self, _: AudioStreamId, _: &SoundSource, _: &Vfs) -> Result<()> { Ok(()) }
            fn unload(&self, id: AudioStreamId) { self.stop(id, Tween::default()); }
            fn play(&self, id: AudioStreamId, _: AudioParams, _: Tween, _: &Vfs) -> Result<()> {
                self.0.lock().unwrap().insert(id.0);
                Ok(())
            }
            fn set_params(&self, _: AudioStreamId, _: AudioParams, _: Tween) {}
            fn stop(&self, id: AudioStreamId, _: Tween) { self.0.lock().unwrap().remove(&id.0); }
            fn is_playing(&self, id: AudioStreamId) -> bool { self.0.lock().unwrap().contains(&id.0) }
            fn set_master_volume(&self, _: f32) {}
        }
        let audio = AudioManager::with_backend(Box::<Playback>::default());

        let audio = std::sync::Arc::new(audio);
        let mut game = GameData::default();
        game.bgm_player = crate::audio_player::BgmPlayer::new(audio.clone());
        game.se_player = crate::audio_player::SePlayer::new(audio);
        game
}

#[cfg(all(test, windows))]
#[test]
fn sakura_ctrl_skip_voice() {
        use crate::subsystem::resources::input_manager::KeyCode;
        use crate::rfvp_audio::Tween;
        let mut game = test_game_with_audio();
        game.set_halt(true);
        let mut runner = VmRunner::new(ThreadManager::new());
        let mut parser = Parser::default();
        for (slot, path) in [(1, "bgm/01"), (3, "voice/03000010")] {
            game.bgm_player.load_named(slot, path, &game.vfs).unwrap();
            game.bgm_player.play(slot, false, 0.7, 0.5, Tween::default(), &game.vfs).unwrap();
        }
        for (slot, path) in [(0, "se_env/01"), (1, "Voice2/012")] {
            game.se_player.load_named(slot, path, &game.vfs).unwrap();
            game.se_player.play(slot, false, 0.6, 0.5, Tween::default(), &game.vfs).unwrap();
        }
        let saved = game.bgm_player.capture_snapshot_v1();
        assert!(game.bgm_player.is_playing(3));
        game.inputs_manager.notify_keycode_down(KeyCode::Ctrl, false);
        game.inputs_manager.begin_frame();
        runner.tick(&mut game, &mut parser, 16).unwrap();
        assert!(!game.bgm_player.is_playing(3) && !game.se_player.is_playing(1));
        game.bgm_player.apply_snapshot_v1(&saved, &game.vfs).unwrap();
        for _ in 0..64 {
            game.bgm_player.play(3, false, 0.7, 0.5, Tween::default(), &game.vfs).unwrap();
            assert!(!game.bgm_player.is_playing(3));
        }
        assert!(game.bgm_player.is_playing(1) && game.se_player.is_playing(0));
        game.inputs_manager.notify_keycode_up(KeyCode::Ctrl);
        game.inputs_manager.begin_frame();
        runner.tick(&mut game, &mut parser, 16).unwrap();
        assert!(!game.bgm_player.is_playing(3));
        game.bgm_player.play(3, false, 0.7, 0.5, Tween::default(), &game.vfs).unwrap();
        assert!(game.bgm_player.is_playing(3));
}
