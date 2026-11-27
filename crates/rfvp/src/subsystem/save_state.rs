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
use crate::subsystem::resources::history_manager::HistorySnapshotV1;
use crate::subsystem::resources::motion_manager::MotionManagerSnapshotV1;
use crate::subsystem::snapshot_codec;
use crate::subsystem::resources::thread_manager::{ThreadManager, ThreadManagerSnapshotV1};
use crate::subsystem::world::GameData;

const MAX_STATE_PAYLOAD_BYTES: usize = 64 * 1024 * 1024;
const MAX_ALPHA_PAYLOAD_BYTES: usize = 64 * 1024;
#[cfg(not(feature = "no_std"))]
const ALPHA_MAGIC: [u8; 4] = *b"RFVA";
#[cfg(feature = "no_std")]
const ALPHA_MAGIC: [u8; 4] = *b"RFPA";
use crate::subsystem::resources::motion_manager::AlphaMotionSnapshotV1;
use crate::subsystem::resources::motion_manager::TimedMotionSnapshotV1;
const MAX_TIMED_PAYLOAD_BYTES: usize = 256 * 1024;
#[cfg(not(feature = "no_std"))]
const TIMED_MAGIC: [u8; 4] = *b"RFVM";
#[cfg(feature = "no_std")]
const TIMED_MAGIC: [u8; 4] = *b"RFPM";
use crate::subsystem::resources::motion_manager::EffectSnapshotV1;
const MAX_EFFECT_PAYLOAD_BYTES: usize = 66 * 1024 * 1024;
#[cfg(not(feature = "no_std"))]
const EFFECT_MAGIC: [u8; 4] = *b"RFVE";
#[cfg(feature = "no_std")]
const EFFECT_MAGIC: [u8; 4] = *b"RFPE";
const MAX_HISTORY_PAYLOAD_BYTES: usize = 1024 * 1024;
#[cfg(not(feature = "no_std"))]
const HISTORY_MAGIC: [u8; 4] = *b"RFVH";
#[cfg(feature = "no_std")]
const HISTORY_MAGIC: [u8; 4] = *b"RFPH";

fn append_history_chunk(out: &mut Vec<u8>, history: &HistorySnapshotV1) -> Result<()> {
    history.validate()?;
    let bytes = snapshot_codec::encode(history).context("serialize history extension")?;
    snapshot_codec::append_chunk(out, &bytes, HISTORY_MAGIC, MAX_HISTORY_PAYLOAD_BYTES)
}

fn append_effect_chunk(out: &mut Vec<u8>, effects: &EffectSnapshotV1) -> Result<()> {
    effects.validate()?;
    let bytes = snapshot_codec::encode(effects)?;
    snapshot_codec::append_chunk(out, &bytes, EFFECT_MAGIC, MAX_EFFECT_PAYLOAD_BYTES)
}

fn append_timed_chunk(out: &mut Vec<u8>, timed: &TimedMotionSnapshotV1) -> Result<()> {
    timed.validate()?;
    let bytes = snapshot_codec::encode(timed)?;
    snapshot_codec::append_chunk(out, &bytes, TIMED_MAGIC, MAX_TIMED_PAYLOAD_BYTES)
}

fn append_alpha_chunk(out: &mut Vec<u8>, alpha: &AlphaMotionSnapshotV1) -> Result<()> {
    alpha.validate()?;
    let bytes = snapshot_codec::encode(alpha)?;
    snapshot_codec::append_chunk(out, &bytes, ALPHA_MAGIC, MAX_ALPHA_PAYLOAD_BYTES)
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
    #[serde(skip)]
    pub(crate) history: Option<HistorySnapshotV1>,
}

impl SaveStateSnapshotV1 {
    pub fn capture(game_data: &mut GameData) -> Self {
        let globals_non_volatile = GLOBAL.lock().unwrap().snapshot_non_volatile();

        let vm = match game_data.save_manager.take_pending_vm_snapshot() {
            Some(s) => s,
            None => {
                log::warn!("SaveStateSnapshotV1: missing VM snapshot; save will not be resumable");
                ThreadManager::new().capture_snapshot_v1()
            }
        };

        SaveStateSnapshotV1 {
            version: 1,
            motion: game_data.motion_manager.capture_snapshot_v1(),
            audio: AudioSnapshotV1 {
                bgm: game_data.bgm_player_ref().capture_snapshot_v1(),
                se: game_data.se_player_ref().capture_snapshot_v1(),
            },
            globals_non_volatile,
            vm,
            history: Some(game_data.history_manager.capture_snapshot_v1()),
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
        game_data.history_manager.restore_snapshot_v1(self.history.as_ref());
        Ok(())
    }
}

pub fn append_state_chunk_v1(out: &mut Vec<u8>, snap: &SaveStateSnapshotV1) -> Result<()> {
    // Prefix the extension so the existing RFVS/RFPS footer stays at the end.
    // Older readers can still read the unchanged V1 scene/VM payload.
    let payload = snapshot_codec::encode(snap).context("serialize SaveStateSnapshotV1")?;
    if let Some(history) = &snap.history {
        append_history_chunk(out, history)?;
    }
    if let Some(effects) = &snap.motion.effects { append_effect_chunk(out, effects)?; }
    // Keep RFVA adjacent to V1 so the previous alpha-aware reader can still find it.
    if let Some(timed) = &snap.motion.timed_motions {
        append_timed_chunk(out, timed)?;
    }
    if let Some(alpha) = &snap.motion.alpha_motions {
        append_alpha_chunk(out, alpha)?;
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
    append_history_chunk(out, &game_data.history_manager.capture_snapshot_v1())?;
    append_effect_chunk(out, &game_data.motion_manager.capture_effect_snapshot_v1())?;
    append_timed_chunk(out, &game_data.motion_manager.capture_timed_snapshot_v1())?;
    append_alpha_chunk(out, &game_data.motion_manager.capture_alpha_snapshot_v1())?;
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
    let mut snap: SaveStateSnapshotV1 =
        snapshot_codec::decode(payload).context("deserialize SaveStateSnapshotV1")?;
    if snap.version != 1 {
        bail!("unsupported SaveStateSnapshotV1 version: {}", snap.version);
    }
    let mut prefix_end = file_bytes.len() - snapshot_codec::FOOTER_LEN - payload.len();
    if let Some(extra) = snapshot_codec::find_chunk(&file_bytes[..prefix_end], ALPHA_MAGIC, MAX_ALPHA_PAYLOAD_BYTES)? {
        let alpha: AlphaMotionSnapshotV1 = snapshot_codec::decode(extra).context("deserialize alpha-motion extension")?;
        alpha.validate()?;
        snap.motion.alpha_motions = Some(alpha);
        prefix_end -= snapshot_codec::FOOTER_LEN + extra.len();
    }
    if let Some(extra) = snapshot_codec::find_chunk(&file_bytes[..prefix_end], TIMED_MAGIC, MAX_TIMED_PAYLOAD_BYTES)? {
        let timed: TimedMotionSnapshotV1 = snapshot_codec::decode(extra).context("deserialize timed-motion extension")?;
        timed.validate()?;
        snap.motion.timed_motions = Some(timed);
        prefix_end -= snapshot_codec::FOOTER_LEN + extra.len();
    }
    if let Some(extra) = snapshot_codec::find_chunk(&file_bytes[..prefix_end], EFFECT_MAGIC, MAX_EFFECT_PAYLOAD_BYTES)? {
        let effects: EffectSnapshotV1 = snapshot_codec::decode(extra).context("deserialize effect extension")?;
        effects.validate()?;
        snap.motion.effects = Some(effects);
        prefix_end -= snapshot_codec::FOOTER_LEN + extra.len();
    }
    if let Some(extra) =
        snapshot_codec::find_chunk(&file_bytes[..prefix_end], HISTORY_MAGIC, MAX_HISTORY_PAYLOAD_BYTES)?
    {
        let history: HistorySnapshotV1 =
            snapshot_codec::decode(extra).context("deserialize history extension")?;
        history.validate()?;
        snap.history = Some(history);
    }
    Ok(Some(snap))
}

#[cfg(all(test, not(feature = "no_std")))]
mod save_effect_validation {
    use super::*;
    use crate::subsystem::resources::history_manager::HistoryManager;
    use crate::subsystem::resources::motion_manager::MotionManager;
    fn scene() -> SaveStateSnapshotV1 {
        let mut m = MotionManager::new();
        m.set_anim_motion(12,101,50,1).unwrap();
        m.append_anim_motion(12,102,70).unwrap();
        m.update_anim_motions(25);
        SaveStateSnapshotV1 { version:1, motion:m.capture_snapshot_v1(), audio:AudioSnapshotV1 {
            bgm:BgmPlayerSnapshotV1 { version:1, slots:Vec::new() },
            se:SePlayerSnapshotV1 { version:1, slots:Vec::new() },
        }, globals_non_volatile:Vec::new(), vm:ThreadManager::new().capture_snapshot_v1(), history: None }
    }
    #[test]
    fn effect_prefix_preserves_previous_adjacent_extension_lookups() {
        let saved=scene();let mut file=b"synthetic thumbnail header".to_vec();
        append_state_chunk_v1(&mut file,&saved).unwrap();
        let payload=snapshot_codec::find_chunk(&file,snapshot_codec::STATE_MAGIC,MAX_STATE_PAYLOAD_BYTES).unwrap().unwrap();
        assert_eq!(payload,snapshot_codec::encode(&saved).unwrap());
        let old:SaveStateSnapshotV1=snapshot_codec::decode(payload).unwrap();
        assert!(old.motion.effects.is_none());
        let mut end=file.len()-snapshot_codec::FOOTER_LEN-payload.len();
        let alpha=snapshot_codec::find_chunk(&file[..end],ALPHA_MAGIC,MAX_ALPHA_PAYLOAD_BYTES).unwrap().unwrap();
        end-=snapshot_codec::FOOTER_LEN+alpha.len();
        assert!(snapshot_codec::find_chunk(&file[..end],TIMED_MAGIC,MAX_TIMED_PAYLOAD_BYTES).unwrap().is_some());
        let restored=try_decode_state_chunk_v1(&file).unwrap().unwrap();
        let effects=restored.motion.effects.unwrap();
        let value=serde_json::to_value(effects).unwrap();
        assert_eq!(value["sprites"]["anims"][0]["time_left_ms"],25);
    }
    #[test]
    fn malformed_effect_extension_is_rejected_with_valid_older_chunks() {
        let saved=scene();
        let mut invalid=saved.motion.effects.clone().unwrap(); invalid.version=99;
        for bad_payload in [snapshot_codec::encode(&invalid).unwrap(),vec![0u8;4]] {
            let mut file=Vec::new();
            snapshot_codec::append_chunk(&mut file,&bad_payload,EFFECT_MAGIC,MAX_EFFECT_PAYLOAD_BYTES).unwrap();
            append_timed_chunk(&mut file,saved.motion.timed_motions.as_ref().unwrap()).unwrap();
            append_alpha_chunk(&mut file,saved.motion.alpha_motions.as_ref().unwrap()).unwrap();
            snapshot_codec::append_chunk(&mut file,&snapshot_codec::encode(&saved).unwrap(),snapshot_codec::STATE_MAGIC,MAX_STATE_PAYLOAD_BYTES).unwrap();
            assert!(try_decode_state_chunk_v1(&file).is_err());
        }
    }

    #[test]
    fn backlog_save_restores_entries_and_drops_later_dialogue() {
        let mut saved = scene();
        let mut history = HistoryManager::default();
        history.set_content("Earlier narration".into());
        history.push();
        history.set_name("Speaker".into());
        history.set_content("Saved line".into());
        history.set_voice(26);
        let v1_payload = snapshot_codec::encode(&saved).unwrap();
        saved.history = Some(history.capture_snapshot_v1());
        let mut file = Vec::new();
        append_state_chunk_v1(&mut file, &saved).unwrap();
        let payload = snapshot_codec::find_chunk(&file, snapshot_codec::STATE_MAGIC, MAX_STATE_PAYLOAD_BYTES)
            .unwrap()
            .unwrap();
        assert_eq!(payload, v1_payload);

        history.push();
        history.set_content("Later dialogue".into());
        let restored = try_decode_state_chunk_v1(&file).unwrap().unwrap();
        assert!(restored.motion.effects.is_some());
        history.restore_snapshot_v1(restored.history.as_ref());
        assert_eq!(history.len(), 2);
        assert_eq!(history.get_content(0).as_deref(), Some("Saved line"));
        assert_eq!(history.get_name(0).as_deref(), Some("Speaker"));
        assert_eq!(history.get_voice(0), Some(26));
        assert_eq!(history.get_content(1).as_deref(), Some("Earlier narration"));
        assert_eq!(history.get_voice(1), None);

        saved.history = None;
        let mut legacy_file = Vec::new();
        append_state_chunk_v1(&mut legacy_file, &saved).unwrap();
        let legacy = try_decode_state_chunk_v1(&legacy_file).unwrap().unwrap();
        assert!(legacy.history.is_none());
        history.restore_snapshot_v1(legacy.history.as_ref());
        assert_eq!(history.len(), 1);
        assert_eq!(history.get_content(0), None);
        assert_eq!(history.get_voice(0), None);
    }
}

#[cfg(all(test, not(feature = "no_std")))]
mod save_timed_motion_tests {
    use super::*;
    use crate::subsystem::resources::motion_manager::{MotionManager, MoveMotionType, AlphaMotionType};

    fn scene() -> SaveStateSnapshotV1 {
        let mut m = MotionManager::new();
        m.set_move_motion(12, 0, 0, 400, 200, 1000, MoveMotionType::Linear, false).unwrap();
        m.update_move_motions(250, false);
        m.set_v3d(123, -45, 678);
        m.set_alpha_motion(551, 0, 255, 175, AlphaMotionType::Linear, true).unwrap();
        m.update_alpha_motions(14, false);
        SaveStateSnapshotV1 { version: 1, motion: m.capture_snapshot_v1(), audio: AudioSnapshotV1 {
            bgm: BgmPlayerSnapshotV1 { version: 1, slots: Vec::new() },
            se: SePlayerSnapshotV1 { version: 1, slots: Vec::new() },
        }, globals_non_volatile: Vec::new(), vm: ThreadManager::new().capture_snapshot_v1(), history: None }
    }

    #[test]
    fn timed_prefix_keeps_v1_and_previous_alpha_reader_compatible() {
        let saved = scene();
        let mut file = b"synthetic thumbnail header".to_vec();
        append_state_chunk_v1(&mut file, &saved).unwrap();
        let old_payload = snapshot_codec::find_chunk(&file, snapshot_codec::STATE_MAGIC, MAX_STATE_PAYLOAD_BYTES).unwrap().unwrap();
        assert_eq!(old_payload, snapshot_codec::encode(&saved).unwrap());
        let old: SaveStateSnapshotV1 = snapshot_codec::decode(old_payload).unwrap();
        assert!(old.motion.alpha_motions.is_none() && old.motion.timed_motions.is_none());
        // Reproduce precisely the previous alpha-aware reader's adjacent-prefix lookup.
        let end = file.len() - snapshot_codec::FOOTER_LEN - old_payload.len();
        let alpha = snapshot_codec::find_chunk(&file[..end], ALPHA_MAGIC, MAX_ALPHA_PAYLOAD_BYTES).unwrap().unwrap();
        let alpha: AlphaMotionSnapshotV1 = snapshot_codec::decode(alpha).unwrap();
        assert_eq!(alpha.motions[0].get_elapsed(), 14);
        let loaded = try_decode_state_chunk_v1(&file).unwrap().unwrap();
        assert_eq!(loaded.motion.timed_motions.unwrap().moves.len(), 1);
        assert_eq!(loaded.motion.alpha_motions.unwrap().motions[0].get_elapsed(), 14);
    }

    #[test]
    fn optional_extensions_load_independently_and_legacy_resets_unsaved_motion() {
        let mut saved = scene();
        saved.motion.alpha_motions = None;
        let mut file = Vec::new();
        append_state_chunk_v1(&mut file, &saved).unwrap();
        let loaded = try_decode_state_chunk_v1(&file).unwrap().unwrap();
        assert!(loaded.motion.alpha_motions.is_none());
        assert!(loaded.motion.timed_motions.is_some());
        saved.motion = scene().motion;
        saved.motion.timed_motions = None;
        let mut file = Vec::new();
        append_state_chunk_v1(&mut file, &saved).unwrap();
        let loaded = try_decode_state_chunk_v1(&file).unwrap().unwrap();
        assert!(loaded.motion.alpha_motions.is_some());
        assert!(loaded.motion.timed_motions.is_none());
        let mut target = MotionManager::new();
        target.set_move_motion(20, 0, 0, 100, 100, 1000, MoveMotionType::Linear, false).unwrap();
        target.set_v3d(999, 999, 999);
        target.apply_snapshot_v1(&loaded.motion, &crate::subsystem::resources::vfs::Vfs::default()).unwrap();
        assert!(!target.test_move_motion(20));
        assert_eq!(target.get_v3d_x(), 0); // no camera information existed in that format.
    }

    #[test]
    fn corrupt_timed_prefix_is_rejected_even_when_v1_and_alpha_are_valid() {
        let saved = scene();
        let payload = snapshot_codec::encode(&saved).unwrap();
        let mut invalid = saved.motion.timed_motions.clone().unwrap();
        invalid.version = 99;
        let mut file = Vec::new();
        snapshot_codec::append_chunk(&mut file, &snapshot_codec::encode(&invalid).unwrap(), TIMED_MAGIC, MAX_TIMED_PAYLOAD_BYTES).unwrap();
        append_alpha_chunk(&mut file, saved.motion.alpha_motions.as_ref().unwrap()).unwrap();
        snapshot_codec::append_chunk(&mut file, &payload, snapshot_codec::STATE_MAGIC, MAX_STATE_PAYLOAD_BYTES).unwrap();
        assert!(try_decode_state_chunk_v1(&file).is_err());
        for invalid_length in [256 * 1024 + 1, 100] {
            let mut file = Vec::new();
            file.extend_from_slice(&(invalid_length as u32).to_le_bytes());
            file.extend_from_slice(&TIMED_MAGIC);
            append_alpha_chunk(&mut file, saved.motion.alpha_motions.as_ref().unwrap()).unwrap();
            snapshot_codec::append_chunk(&mut file, &payload, snapshot_codec::STATE_MAGIC, MAX_STATE_PAYLOAD_BYTES).unwrap();
            assert!(try_decode_state_chunk_v1(&file).is_err());
        }
    }
}

#[cfg(all(test, not(feature = "no_std")))]
mod tests {
    use super::*;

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
        for (id, item) in snap.motion.text_manager.items.iter().enumerate() {
            if item.loaded || !item.content_text.is_empty() {
                println!("text {id}: loaded={} chars={}/{} bytes={} suspended={}", item.loaded, item.visible_chars, item.total_chars, item.content_text.len(), item.is_suspended);
            }
        }
        for ctx in &snap.vm.contexts {
            if ctx.state_bits != 0 { println!("thread {}: pc={:#x} state={} break={}",ctx.id,ctx.cursor,ctx.state_bits,ctx.should_break); }
        }
        println!("{path}: {} graphs, {} contexts", snap.motion.textures.len(), snap.vm.contexts.len());

        // Writing it back out and reading that again gives the same state.
        let mut again = Vec::new();
        append_state_chunk_v1(&mut again, &snap).expect("encode");
        let back = try_decode_state_chunk_v1(&again).expect("decode again").expect("no chunk");
        assert_eq!(back.motion.textures.len(), snap.motion.textures.len());
        assert_eq!(back.vm.contexts.len(), snap.vm.contexts.len());
    }
}
#[cfg(all(test, not(feature = "no_std")))]
mod save_alpha_tests {
    use super::*;
    use crate::subsystem::resources::{motion_manager::{MotionManager, AlphaMotionType}, vfs::Vfs};
    fn scene() -> SaveStateSnapshotV1 {
        let mut motion = MotionManager::new();
        motion.set_alpha_motion(551, 0, 255, 175, AlphaMotionType::Linear, true).unwrap();
        motion.update_alpha_motions(14, false);
        SaveStateSnapshotV1 { version: 1, motion: motion.capture_snapshot_v1(), audio: AudioSnapshotV1 {
            bgm: BgmPlayerSnapshotV1 { version: 1, slots: Vec::new() },
            se: SePlayerSnapshotV1 { version: 1, slots: Vec::new() },
        }, globals_non_volatile: Vec::new(), vm: ThreadManager::new().capture_snapshot_v1(), history: None }
    }
    #[test]
    fn new_file_preserves_elapsed_fade_and_remains_readable_as_v1() {
        let saved = scene();
        let mut file = b"synthetic slot header".to_vec();
        append_state_chunk_v1(&mut file, &saved).unwrap();
        let old_payload = snapshot_codec::find_chunk(&file, snapshot_codec::STATE_MAGIC, MAX_STATE_PAYLOAD_BYTES).unwrap().unwrap();
        let old_reader: SaveStateSnapshotV1 = snapshot_codec::decode(old_payload).unwrap();
        assert!(old_reader.motion.alpha_motions.is_none());
        let loaded = try_decode_state_chunk_v1(&file).unwrap().unwrap();
        let alpha = loaded.motion.alpha_motions.as_ref().unwrap();
        assert_eq!(alpha.motions[0].get_elapsed(), 14);
        let mut restored = MotionManager::new();
        restored.apply_snapshot_v1(&loaded.motion, &Vfs::default()).unwrap();
        restored.update_alpha_motions(161, false);
        assert_eq!(restored.prim_manager().get_prim(551).get_alpha(), 255);
    }
    #[test]
    fn legacy_v1_payload_without_extension_still_decodes() {
        let mut saved = scene();
        saved.vm.contexts[0].cursor = 123;
        saved.vm.contexts[0].return_value = Variant::Nil;
        let payload = snapshot_codec::encode(&saved).unwrap();
        let mut file = Vec::new();
        snapshot_codec::append_chunk(&mut file, &payload, snapshot_codec::STATE_MAGIC, MAX_STATE_PAYLOAD_BYTES).unwrap();
        let loaded = try_decode_state_chunk_v1(&file).unwrap().unwrap();
        assert!(loaded.motion.alpha_motions.is_none());
        assert_eq!(loaded.vm.contexts[0].cursor, 123);
        assert!(matches!(loaded.vm.contexts[0].return_value, Variant::Nil));
    }
    #[test]
    fn malformed_fade_extension_is_rejected_before_restoring() {
        let mut saved = scene();
        saved.motion.alpha_motions.as_mut().unwrap().motions[0].set_duration(0);
        let mut file = Vec::new();
        let bad = snapshot_codec::encode(saved.motion.alpha_motions.as_ref().unwrap()).unwrap();
        snapshot_codec::append_chunk(&mut file, &bad, ALPHA_MAGIC, MAX_ALPHA_PAYLOAD_BYTES).unwrap();
        let old_payload = snapshot_codec::encode(&saved).unwrap();
        snapshot_codec::append_chunk(&mut file, &old_payload, snapshot_codec::STATE_MAGIC, MAX_STATE_PAYLOAD_BYTES).unwrap();
        assert!(try_decode_state_chunk_v1(&file).is_err());
    }
    #[test]
    fn text_reveal_and_fade_survive_file_roundtrip_together() {
        use crate::subsystem::resources::{color_manager::ColorItem, gaiji_manager::GaijiManager, text_manager::FontEnumerator};
        let fonts = FontEnumerator::new();
        let gaiji = GaijiManager::new();
        for scale in [1.0, 1.5, 2.0] {
            let mut original = MotionManager::new();
            let text = &mut original.text_manager;
            text.set_render_scale(scale);
            text.set_text_buff(0, 851, 150);
            text.set_text_size1(0, 33);
            text.set_text_size2(0, 16);
            text.set_text_outline1(0, 5);
            text.set_text_shadow_dist(0, 5);
            text.set_text_color1(0, &ColorItem::white());
            text.apply_text_format(0, Some(-5), Some(-5), Some(42), Some(42), None, None);
            text.set_text_speed(0, 1000);
            text.set_text_ruby_mode(0, 2);
            text.set_text_content(0, "保存確認……字体 ABC 123。");
            text.rasterize_slot_if_needed(0, &fonts, &gaiji, false).unwrap();
            original.set_alpha_motion(551, 0, 255, 175, AlphaMotionType::Linear, true).unwrap();
            original.text_manager.tick(14, 7000, false);
            original.update_alpha_motions(14, false);
            let mut saved = scene();
            saved.motion = original.capture_snapshot_v1();
            assert!(saved.motion.text_manager.items[0].visible_chars < saved.motion.text_manager.items[0].total_chars);
            let mut file = Vec::new();
            append_state_chunk_v1(&mut file, &saved).unwrap();
            let loaded = try_decode_state_chunk_v1(&file).unwrap().unwrap();
            let mut restored = MotionManager::new();
            restored.text_manager.set_render_scale(scale);
            restored.apply_snapshot_v1(&loaded.motion, &Vfs::default()).unwrap();
            restored.text_manager.rasterize_slot_if_needed(0, &fonts, &gaiji, false).unwrap();
            for _ in 0..64 {
                original.text_manager.tick(16, 7000, false);
                original.update_alpha_motions(16, false);
                restored.text_manager.tick(16, 7000, false);
                restored.update_alpha_motions(16, false);
                assert_eq!(restored.prim_manager().get_prim(551).get_alpha(), original.prim_manager().get_prim(551).get_alpha());
            }
            original.text_manager.rasterize_slot_if_needed(0, &fonts, &gaiji, false).unwrap();
            restored.text_manager.rasterize_slot_if_needed(0, &fonts, &gaiji, false).unwrap();
            let rgba = restored.text_manager.slot_rgba_bytes(0).unwrap();
            assert!(rgba.chunks_exact(4).any(|p|p[3] > 0));
            assert_eq!(rgba, original.text_manager.slot_rgba_bytes(0).unwrap(), "saved reveal lost pixels at scale {scale}");
            assert_eq!(restored.prim_manager().get_prim(551).get_alpha(), 255);
            let state = restored.text_manager.capture_snapshot_v1();
            assert_eq!(state.items[0].visible_chars, state.items[0].total_chars);
            if let Ok(dir) = std::env::var("RFVP_SAVE_RENDER_DIR") {
                std::fs::create_dir_all(&dir).unwrap();
                let w = (851.0 * scale).round() as u32;
                let h = (150.0 * scale).round() as u32;
                assert_eq!(rgba.len(), w as usize * h as usize * 4);
                image::RgbaImage::from_raw(w, h, rgba.to_vec()).unwrap().save(std::path::Path::new(&dir).join(format!("restored-{scale}.png"))).unwrap();
            }
        }
    }

}
