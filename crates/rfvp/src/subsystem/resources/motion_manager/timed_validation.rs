use super::*;
use crate::audio_player::{BgmPlayerSnapshotV1, SePlayerSnapshotV1};
use crate::subsystem::{save_state::{SaveStateSnapshotV1, AudioSnapshotV1, append_state_chunk_v1, try_decode_state_chunk_v1}, resources::thread_manager::ThreadManager};

fn file_roundtrip(m: &MotionManager) -> MotionManager {
    let saved = SaveStateSnapshotV1 {
        version: 1, motion: m.capture_snapshot_v1(),
        audio: AudioSnapshotV1 {
            bgm: BgmPlayerSnapshotV1 { version: 1, slots: Vec::new() },
            se: SePlayerSnapshotV1 { version: 1, slots: Vec::new() },
        }, globals_non_volatile: Vec::new(), vm: ThreadManager::new().capture_snapshot_v1(),
        history: None,
    };
    let mut file = b"synthetic save".to_vec();
    append_state_chunk_v1(&mut file, &saved).unwrap();
    let loaded = try_decode_state_chunk_v1(&file).unwrap().unwrap();
    let mut restored = MotionManager::new();
    restored.apply_snapshot_v1(&loaded.motion, &Vfs::default()).unwrap();
    restored
}

#[test]
fn move_survives_mid_motion_file_roundtrip() {
    let mut m = MotionManager::new();
    m.set_move_motion(12, 0, -100, 400, 100, 1000, MoveMotionType::Linear, false).unwrap();
    m.update_move_motions(250, false);
    let mut restored = file_roundtrip(&m);
    m.update_move_motions(500, false);
    restored.update_move_motions(500, false);
    assert_eq!(restored.prim_manager.get_prim(12).get_x(), m.prim_manager.get_prim(12).get_x());
    assert_eq!(restored.prim_manager.get_prim(12).get_y(), m.prim_manager.get_prim(12).get_y());
}

#[test]
fn rotation_survives_mid_motion_file_roundtrip() {
    let mut m = MotionManager::new();
    m.set_rotation_motion(12, 0, 1000, 1000, RotationMotionType::Linear, false).unwrap();
    m.update_rotation_motions(250, false);
    let mut restored = file_roundtrip(&m);
    m.update_rotation_motions(500, false);
    restored.update_rotation_motions(500, false);
    assert_eq!(restored.prim_manager.get_prim(12).get_rotation(), m.prim_manager.get_prim(12).get_rotation());
}

#[test]
fn scale_survives_mid_motion_file_roundtrip() {
    let mut m = MotionManager::new();
    m.set_scale_motion(12, 1000, 1000, 2000, 3000, 1000, ScaleMotionType::Linear, false).unwrap();
    m.update_s2_move_motions(250, false);
    let mut restored = file_roundtrip(&m);
    m.update_s2_move_motions(500, false);
    restored.update_s2_move_motions(500, false);
    assert_eq!(restored.prim_manager.get_prim(12).get_factor_x(), m.prim_manager.get_prim(12).get_factor_x());
    assert_eq!(restored.prim_manager.get_prim(12).get_factor_y(), m.prim_manager.get_prim(12).get_factor_y());
}

#[test]
fn z_survives_mid_motion_file_roundtrip() {
    let mut m = MotionManager::new();
    m.set_z_motion(12, 0, 1000, 1000, ZMotionType::Linear, false).unwrap();
    m.update_z_motions(250, false);
    let mut restored = file_roundtrip(&m);
    m.update_z_motions(500, false);
    restored.update_z_motions(500, false);
    assert_eq!(restored.prim_manager.get_prim(12).get_z(), m.prim_manager.get_prim(12).get_z());
}

#[test]
fn v3d_survives_mid_motion_file_roundtrip() {
    let mut m = MotionManager::new();
    m.set_v3d(10, 20, 30);
    m.set_v3d_motion(1010, 2020, 3030, 1000, V3dMotionType::Linear, false).unwrap();
    m.update_v3d_motions(250, false);
    let mut restored = file_roundtrip(&m);
    m.update_v3d_motions(500, false);
    restored.update_v3d_motions(500, false);
    assert_eq!((restored.get_v3d_x(),restored.get_v3d_y(),restored.get_v3d_z()), (m.get_v3d_x(),m.get_v3d_y(),m.get_v3d_z()));
}

#[test]
fn stationary_v3d_and_pause_survive_file_roundtrip() {
    let mut m = MotionManager::new();
    m.set_v3d(123, -45, 678);
    m.set_v3d_motion_paused(true);
    let restored = file_roundtrip(&m);
    assert_eq!((restored.get_v3d_x(),restored.get_v3d_y(),restored.get_v3d_z()), (123, -45, 678));
    assert!(restored.get_v3d_motion_paused());
}

fn animated_scene(curve: i32, reverse: bool) -> MotionManager {
    let mut m = MotionManager::new();
    m.set_move_motion(12, -200, 100, 400, -500, 1000, MoveMotionType::try_from(curve).unwrap(), reverse).unwrap();
    m.set_rotation_motion(12, -500, 1000, 1000, RotationMotionType::try_from(curve).unwrap(), reverse).unwrap();
    m.set_scale_motion(12, 1000, 1200, 2000, 3000, 1000, ScaleMotionType::try_from(curve).unwrap(), reverse).unwrap();
    m.set_z_motion(12, -600, 1000, 1000, ZMotionType::try_from(curve).unwrap(), reverse).unwrap();
    m.set_v3d(10, -20, 30);
    m.set_v3d_motion(1010, -2020, 3030, 1000, V3dMotionType::try_from(curve).unwrap(), reverse).unwrap();
    m
}

fn tick(m: &mut MotionManager, dt: i64, flag: bool) {
    m.update_move_motions(dt, flag);
    m.update_rotation_motions(dt, flag);
    m.update_s2_move_motions(dt, flag);
    m.update_z_motions(dt, flag);
    m.update_v3d_motions(dt, flag);
}

fn state(m: &MotionManager) -> Vec<i32> {
    let p = m.prim_manager.get_prim(12);
    vec![p.get_x() as i32, p.get_y() as i32, p.get_rotation() as i32,
        p.get_factor_x() as i32, p.get_factor_y() as i32, p.get_z() as i32,
        m.get_v3d_x(), m.get_v3d_y(), m.get_v3d_z(),
        m.test_move_motion(12) as i32, m.test_rotation_motion(12) as i32,
        m.test_scale_motion(12) as i32, m.test_z_motion(12) as i32, m.test_v3d_motion() as i32]
}

#[test]
fn every_curve_and_negative_tick_matches_uninterrupted_execution() {
    let mut rows = Vec::new();
    for curve in 1..=5 {
        for reverse in [false, true] {
            let mut m = animated_scene(curve, reverse);
            tick(&mut m, 111, false);
            let mut restored = file_roundtrip(&m);
            assert_eq!(state(&restored), state(&m));
            for dt in [23, 177, -7, 129, 1000] {
                tick(&mut m, dt, false);
                tick(&mut restored, dt, false);
                assert_eq!(state(&restored), state(&m), "curve={curve} reverse={reverse} dt={dt}");
                rows.push(serde_json::json!({"curve":curve,"reverse":reverse,"dt":dt,"state":state(&restored)}));
            }
            assert!(!m.test_move_motion(12) && !m.test_rotation_motion(12) && !m.test_scale_motion(12) && !m.test_z_motion(12) && !m.test_v3d_motion());
        }
    }
    if let Ok(path) = std::env::var("RFVP_TIMED_REPLAY_JSON") {
        std::fs::write(path, serde_json::to_vec_pretty(&rows).unwrap()).unwrap();
    }
}

#[test]
fn pause_and_root_gates_survive_then_resume() {
    let mut m = animated_scene(2, false);
    tick(&mut m, 250, false);
    m.prim_manager.get_prim(12).set_paused(true);
    m.set_v3d_motion_paused(true);
    let mut restored = file_roundtrip(&m);
    let before = state(&m);
    tick(&mut m, 2000, false);
    tick(&mut restored, 2000, false);
    assert_eq!(state(&restored), before);
    m.prim_manager.get_prim(12).set_paused(false);
    restored.prim_manager.get_prim(12).set_paused(false);
    m.set_v3d_motion_paused(false);
    restored.set_v3d_motion_paused(false);
    tick(&mut m, 2000, true); // custom root is zero: ordinary prims and V3D stay gated.
    tick(&mut restored, 2000, true);
    assert_eq!(state(&restored), before);
    tick(&mut m, 250, false);
    tick(&mut restored, 250, false);
    assert_eq!(state(&restored), state(&m));
    assert_ne!(state(&restored), before);
}

#[test]
fn restored_pools_fill_stop_reuse_and_complete() {
    let mut m = animated_scene(1, false);
    tick(&mut m, 250, false);
    let mut restored = file_roundtrip(&m);
    for id in 100..611 { // 511 free slots, in addition to prim 12.
        restored.set_move_motion(id, 0, 0, 100, 200, 100, MoveMotionType::Linear, false).unwrap();
        restored.set_rotation_motion(id, 0, 100, 100, RotationMotionType::Linear, false).unwrap();
        restored.set_scale_motion(id, 1000, 1000, 2000, 2000, 100, ScaleMotionType::Linear, false).unwrap();
        restored.set_z_motion(id, 0, 100, 100, ZMotionType::Linear, false).unwrap();
        assert!(restored.test_move_motion(id) && restored.test_rotation_motion(id) && restored.test_scale_motion(id) && restored.test_z_motion(id));
    }
    // Free each remapped slot and make sure the freed id can actually be allocated again.
    restored.stop_move_motion(12).unwrap();
    restored.stop_rotation_motion(12).unwrap();
    restored.stop_scale_motion(12).unwrap();
    restored.stop_z_motion(12).unwrap();
    restored.set_move_motion(1000, 0, 0, 100, 200, 100, MoveMotionType::Linear, false).unwrap();
    restored.set_rotation_motion(1000, 0, 100, 100, RotationMotionType::Linear, false).unwrap();
    restored.set_scale_motion(1000, 1000, 1000, 2000, 2000, 100, ScaleMotionType::Linear, false).unwrap();
    restored.set_z_motion(1000, 0, 100, 100, ZMotionType::Linear, false).unwrap();
    assert!(restored.test_move_motion(1000) && restored.test_rotation_motion(1000) && restored.test_scale_motion(1000) && restored.test_z_motion(1000));
    let mut restored = file_roundtrip(&restored); // full pool also survives encoding/decoding.
    tick(&mut restored, 1000, false);
    for id in [100, 610, 1000] {
        assert!(!restored.test_move_motion(id) && !restored.test_rotation_motion(id) && !restored.test_scale_motion(id) && !restored.test_z_motion(id));
        assert_eq!(restored.prim_manager.get_prim(id as i16).get_x(), 100);
    }
}

#[test]
fn malformed_timing_is_rejected_before_mutating_the_scene() {
    let m = animated_scene(1, false);
    let saved = m.capture_snapshot_v1();
    let base = serde_json::to_value(saved.timed_motions.as_ref().unwrap()).unwrap();
    let mut bad = Vec::new();
    let mut value = base.clone(); value["version"] = 2.into(); bad.push(value);
    let mut value = base.clone(); value["moves"][0]["duration"] = 0.into(); bad.push(value);
    let mut value = base.clone(); value["moves"][0]["elapsed"] = 1000.into(); bad.push(value);
    let mut value = base.clone(); value["rotations"][0]["prim_id"] = 4096.into(); bad.push(value);
    let mut value = base.clone(); value["scales"][0]["elapsed"] = (-1).into(); bad.push(value);
    let mut value = base.clone(); value["z_moves"][0]["running"] = false.into(); bad.push(value);
    let mut value = base.clone(); value["v3d"]["motion"]["duration"] = 0.into(); bad.push(value);
    let mut value = base.clone(); let entry = value["moves"][0].clone(); value["moves"].as_array_mut().unwrap().push(entry); bad.push(value);
    let mut value = base.clone(); let entry = value["moves"][0].clone(); value["moves"] = serde_json::Value::Array(vec![entry;513]); bad.push(value);
    for value in bad {
        let mut snap = saved.clone();
        snap.timed_motions = Some(serde_json::from_value(value).unwrap());
        let mut target = MotionManager::new();
        target.prim_manager.get_prim(12).set_x(999);
        assert!(target.apply_snapshot_v1(&snap, &Vfs::default()).is_err());
        assert_eq!(target.prim_manager.get_prim(12).get_x(), 999);
    }
}
