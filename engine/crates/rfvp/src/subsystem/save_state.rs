#[cfg(feature = "no_std")]
use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::audio_player::{BgmPlayerSnapshotV1, SePlayerSnapshotV1};
use crate::script::global::GLOBAL;
use crate::script::Variant;
use crate::subsystem::resources::motion_manager::MotionManagerSnapshotV1;
use crate::subsystem::snapshot_codec;
use crate::subsystem::resources::thread_manager::{ThreadManager, ThreadManagerSnapshotV1};
use crate::subsystem::world::GameData;

const MAX_STATE_PAYLOAD_BYTES: usize = 64 * 1024 * 1024;

#[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
const SAKURA_MAGIC: [u8; 4] = *b"RFVJ";
#[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
const MAX_SAKURA_STATE_BYTES: usize = 1024 * 1024;

#[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
#[derive(Serialize)]
pub(crate) struct SakuraStateRef<'a> {
    pub camera: super::resources::motion_manager::V3dMotionContainer,
    pub history: &'a super::resources::history_manager::HistoryManager,
    pub fades: Vec<super::resources::motion_manager::SavedAlphaMotion>,
}

#[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
#[derive(Deserialize)]
pub(crate) struct SakuraState {
    pub history: super::resources::history_manager::HistoryManager,
    pub fades: Vec<super::resources::motion_manager::SavedAlphaMotion>,
}

#[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
pub(crate) fn append_sakura_state(out: &mut Vec<u8>, state: &[u8]) -> Result<()> {
    snapshot_codec::append_chunk(out, state, *b"RFJ2", MAX_SAKURA_STATE_BYTES)
}

#[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
pub(crate) fn read_sakura_state(bytes: &[u8]) -> Result<Option<(Option<super::resources::motion_manager::V3dMotionContainer>, SakuraState)>> {
    let Some(state) =
        snapshot_codec::find_chunk(bytes, snapshot_codec::STATE_MAGIC, MAX_STATE_PAYLOAD_BYTES)?
    else {
        return Ok(None);
    };
    let history_end = bytes.len() - snapshot_codec::FOOTER_LEN - state.len();
    let prefix = &bytes[..history_end];
    if let Some(payload) = snapshot_codec::find_chunk(prefix, *b"RFJ2", MAX_SAKURA_STATE_BYTES)? {
        let (camera, state) = snapshot_codec::decode(payload)?;
        return Ok(Some((Some(camera), state)));
    }
    snapshot_codec::find_chunk(&bytes[..history_end], SAKURA_MAGIC, MAX_SAKURA_STATE_BYTES)?
        .map(|payload| snapshot_codec::decode(payload).map(|state| (None, state)))
        .transpose()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioSnapshotV1 {
    pub bgm: BgmPlayerSnapshotV1,
    pub se: SePlayerSnapshotV1,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveStateSnapshotV1 {
    pub version: u16,
    pub motion: MotionManagerSnapshotV1,
    pub audio: AudioSnapshotV1,
    /// Reverse-engineered slot save persists non-volatile globals together with the scene snapshot.
    pub globals_non_volatile: Vec<Variant>,
    /// Full VM coroutine state needed for resumable saves.
    pub vm: ThreadManagerSnapshotV1,
}

impl SaveStateSnapshotV1 {
    #[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render"))]
    pub(crate) fn remove_unused_stack_space(&mut self) {
        for context in &mut self.vm.contexts {
            let used = context.stack.iter().rposition(|value| !value.is_nil());
            context.stack.truncate(used.map_or(0, |index| index + 1));
        }
    }

    pub fn capture(game_data: &mut GameData) -> Self {


        let vm = match game_data.save_manager.take_pending_vm_snapshot() {
            Some(s) => s,
            None => {
                log::warn!("SaveStateSnapshotV1: missing VM snapshot; save will not be resumable");
                ThreadManager::new().capture_snapshot_v1()
            }
        };

        Self::capture_with_vm(game_data, vm)
    }

    pub(crate) fn capture_with_vm(game_data: &mut GameData, vm: ThreadManagerSnapshotV1) -> Self {
        let globals_non_volatile = GLOBAL.lock().unwrap().snapshot_non_volatile();
        SaveStateSnapshotV1 {
            version: 1,
            motion: game_data.motion_manager.capture_snapshot_v1(),
            audio: AudioSnapshotV1 {
                bgm: game_data.bgm_player_ref().capture_snapshot_v1(),
                se: game_data.se_player_ref().capture_snapshot_v1(),
            },
            globals_non_volatile,
            vm,
        }
    }

    pub fn apply(&self, game_data: &mut GameData, tm: &mut ThreadManager) -> Result<()> {
        let GameData {
            motion_manager,
            vfs,
            bgm_player,
            se_player,
            ..
        } = game_data;

        motion_manager
            .apply_snapshot_v1(&self.motion, vfs)
            .context("apply MotionManagerSnapshotV1")?;

        bgm_player
            .apply_snapshot_v1(&self.audio.bgm, vfs)
            .context("apply BgmPlayerSnapshotV1")?;

        se_player
            .apply_snapshot_v1(&self.audio.se, vfs)
            .context("apply SePlayerSnapshotV1")?;

        {
            let mut g = GLOBAL.lock().unwrap();
            g.restore_non_volatile(&self.globals_non_volatile);
        }

        tm.apply_snapshot_v1(&self.vm);
        Ok(())
    }
}

pub fn append_state_chunk_v1(out: &mut Vec<u8>, snap: &SaveStateSnapshotV1) -> Result<()> {
    let payload = snapshot_codec::encode(snap).context("serialize SaveStateSnapshotV1")?;
    // The footer is appended separately. Include it in the reservation to
    // avoid doubling the allocation charged to the rewind queue for 8 bytes.
    if payload.len() <= MAX_STATE_PAYLOAD_BYTES {
        out.reserve(payload.len() + snapshot_codec::FOOTER_LEN);
    }
    snapshot_codec::append_chunk(
        out,
        &payload,
        snapshot_codec::STATE_MAGIC,
        MAX_STATE_PAYLOAD_BYTES,
    )
    .context("SaveStateSnapshotV1")
}

/// `append_state_chunk_v1(out, &SaveStateSnapshotV1::capture(game_data))` without the
/// snapshot: each part is captured, appended and dropped in turn, so the PlayStation never holds
/// the whole state twice. postcard writes a struct as its fields one after another, so the bytes
/// are the same.
#[cfg(feature = "no_std")]
pub fn append_state_chunk_streamed(out: &mut Vec<u8>, game_data: &mut GameData) -> Result<()> {
    fn put<T: Serialize>(out: &mut Vec<u8>, value: &T) -> Result<()> {
        let taken = core::mem::take(out);
        *out = postcard::to_extend(value, taken).context("serialize SaveStateSnapshotV1")?;
        Ok(())
    }
    let start = out.len();
    put(out, &1u16)?;
    put(out, &game_data.motion_manager.capture_snapshot_v1())?;
    put(
        out,
        &AudioSnapshotV1 {
            bgm: game_data.bgm_player_ref().capture_snapshot_v1(),
            se: game_data.se_player_ref().capture_snapshot_v1(),
        },
    )?;
    put(out, &GLOBAL.lock().unwrap().non_volatile_view())?;
    let vm = match game_data.save_manager.take_pending_vm_snapshot() {
        Some(s) => s,
        None => {
            log::warn!("SaveStateSnapshotV1: missing VM snapshot; save will not be resumable");
            ThreadManager::new().capture_snapshot_v1()
        }
    };
    put(out, &vm)?;
    drop(vm);
    let len = u32::try_from(out.len() - start).context("SaveStateSnapshotV1 too large")?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&snapshot_codec::STATE_MAGIC);
    Ok(())
}

pub fn try_decode_state_chunk_v1(file_bytes: &[u8]) -> Result<Option<SaveStateSnapshotV1>> {
    let Some(payload) = snapshot_codec::find_chunk(
        file_bytes,
        snapshot_codec::STATE_MAGIC,
        MAX_STATE_PAYLOAD_BYTES,
    )
    .context("SaveStateSnapshotV1")?
    else {
        return Ok(None);
    };
    let snap: SaveStateSnapshotV1 =
        snapshot_codec::decode(payload).context("deserialize SaveStateSnapshotV1")?;
    if snap.version != 1 {
        bail!("unsupported SaveStateSnapshotV1 version: {}", snap.version);
    }
    Ok(Some(snap))
}

#[cfg(all(test, not(feature = "no_std")))]
mod tests {
    use super::*;

    #[cfg(all(windows, feature = "gpu-render"))]
    #[test]
    fn rewind_camera_round_trip() {
        use super::super::resources::motion_manager::{V3dMotionContainer, V3dMotionType};
        let mut camera = V3dMotionContainer::new();
        camera.set_v3d(42, -86, 725);
        camera.set_motion(11, 72, 950, 400, V3dMotionType::Linear, false).unwrap();
        camera.set_paused(true);
        let expected = snapshot_codec::encode(&camera).unwrap();
        let history = Default::default();
        let payload = snapshot_codec::encode(&SakuraStateRef { camera, history: &history, fades: vec![] }).unwrap();
        let mut slot = vec![];
        append_sakura_state(&mut slot, &payload).unwrap();
        snapshot_codec::append_chunk(&mut slot, &[], snapshot_codec::STATE_MAGIC, MAX_STATE_PAYLOAD_BYTES).unwrap();
        let (restored, _) = read_sakura_state(&slot).unwrap().unwrap();
        assert_eq!(snapshot_codec::encode(&restored.unwrap()).unwrap(), expected);
        if let Ok(path) = std::env::var("RFVP_TEST_SAVE") {
            let old = std::fs::read(path).unwrap();
            assert!(read_sakura_state(&old).unwrap().unwrap().0.is_none());
        }
    }

    /// Slot files written by the desktop build must keep loading. Point `RFVP_TEST_SAVE` at a
    /// real `rfvp_sNNN.bin` to check one; without it the test does nothing.
    #[test]
    fn a_desktop_slot_file_still_decodes() {
        let Ok(path) = std::env::var("RFVP_TEST_SAVE") else {
            return;
        };
        let bytes = std::fs::read(&path).expect("read the save");
        let snap = try_decode_state_chunk_v1(&bytes)
            .expect("decode")
            .expect("the save has no state chunk");
        assert_eq!(snap.version, 1);
        println!("{path}: {} graphs, {} contexts", snap.motion.textures.len(), snap.vm.contexts.len());

        // Writing it back out and reading that again gives the same state.
        let mut again = Vec::new();
        append_state_chunk_v1(&mut again, &snap).expect("encode");
        let back = try_decode_state_chunk_v1(&again).expect("decode again").expect("no chunk");
        assert_eq!(back.motion.textures.len(), snap.motion.textures.len());
        assert_eq!(back.vm.contexts.len(), snap.vm.contexts.len());
    }
}
