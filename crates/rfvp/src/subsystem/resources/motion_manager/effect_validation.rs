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
    let mut bytes = b"synthetic effect checkpoint".to_vec();
    append_state_chunk_v1(&mut bytes, &saved).unwrap();
    let loaded = try_decode_state_chunk_v1(&bytes).unwrap().unwrap();
    let mut restored = MotionManager::new();
    restored.apply_snapshot_v1(&loaded.motion, &Vfs::default()).unwrap();
    restored
}

fn sprite_roundtrip(mode: i32) {
    let mut m = MotionManager::new();
    m.set_anim_motion(12, 101, 50, mode).unwrap();
    m.append_anim_motion(12, 102, 70).unwrap();
    m.update_anim_motions(25);
    let mut restored = file_roundtrip(&m);
    for dt in [40, 60, 50, 80] {
        m.update_anim_motions(dt);
        restored.update_anim_motions(dt);
        assert_eq!(restored.prim_manager.get_prim(12).get_sprt(), m.prim_manager.get_prim(12).get_sprt());
        assert_eq!(restored.sprite_anim_container.test_motion(12), m.sprite_anim_container.test_motion(12));
    }
}
#[test] fn looping_sprite_keeps_frame_and_timer() { sprite_roundtrip(1); }
#[test] fn once_sprite_keeps_frame_and_finishes() { sprite_roundtrip(2); }

#[test]
fn lip_keeps_frame_and_time_with_audio_state() {
    let mut m = MotionManager::new();
    m.set_lip_motion(12, 0, 201, 50, 202, 50, 203, 50).unwrap();
    m.set_lip_sync(12, true);
    m.update_lip_motions(60, false, &[true,false,false,false]);
    let mut restored = file_roundtrip(&m);
    for (dt, playing) in [(100,true),(17,true),(1,false),(80,true)] {
        m.update_lip_motions(dt, false, &[playing,false,false,false]);
        restored.update_lip_motions(dt, false, &[playing,false,false,false]);
        assert_eq!(restored.prim_manager.get_prim(12).get_texture_id(), m.prim_manager.get_prim(12).get_texture_id());
    }
}

#[test]
fn loading_an_unconfigured_scene_clears_previous_lips() {
    let snap = MotionManager::new().capture_snapshot_v1();
    let mut target = MotionManager::new();
    target.set_lip_motion(12, 0, 201, 50, 202, 50, 203, 50).unwrap();
    target.set_lip_sync(12, true);
    target.apply_snapshot_v1(&snap, &Vfs::default()).unwrap();
    let before = target.prim_manager.get_prim(12).get_texture_id();
    target.update_lip_motions(60, false, &[true,false,false,false]);
    assert_eq!(target.prim_manager.get_prim(12).get_texture_id(), before);
}

#[test]
fn snow_preserves_particles_and_configuration() {
    let mut m = MotionManager::new();
    m.set_snow_motion(0, 1280, 720, 20, 16, 16, 3, 1000, 2000, 8, 30, -10, 0, 0, 255, 255, 0, 255, 1280, 720);
    m.start_snow_motion(0);
    m.update_snow_motions(16, 1280, 720);
    let restored = file_roundtrip(&m);
    assert!(restored.test_snow_motion(0));
    let left = &restored.snow_motion_container.motions()[0];
    let right = &m.snow_motion_container.motions()[0];
    for i in 0..8 {
        assert_eq!((left.flakes[i].variant_idx,left.flakes[i].x,left.flakes[i].y,left.flakes[i].period),
            (right.flakes[i].variant_idx,right.flakes[i].x,right.flakes[i].y,right.flakes[i].period));
        assert_eq!(left.flake_ptrs[i],right.flake_ptrs[i]);
    }
}

fn mask_roundtrip(mode: DissolveType) {
    let mut m = MotionManager::new();
    m.start_dissolve(1000, mode);
    m.tick_dissolve(250);
    let mut restored = file_roundtrip(&m);
    assert_eq!(restored.get_dissolve_type(), mode);
    for dt in [100,300,500] {
        m.tick_dissolve(dt); restored.tick_dissolve(dt);
        assert_eq!(restored.get_dissolve_type(),m.get_dissolve_type());
        assert_eq!(restored.get_dissolve_alpha(),m.get_dissolve_alpha());
    }
}
#[test] fn hard_mask_keeps_type_and_progress() { mask_roundtrip(DissolveType::MaskFadeIn); }
#[test] fn soft_mask_keeps_type_and_progress() { mask_roundtrip(DissolveType::MaskFadeInOut); }
#[test] fn mask_out_keeps_type_and_progress() { mask_roundtrip(DissolveType::MaskFadeOut); }

fn mask_pixels(mode: DissolveType) {
    use crate::rendering::mask_dissolve::MaskDissolveFrame;
    use image::{Rgba, RgbaImage, DynamicImage};
    let mut m = MotionManager::new();
    let mut mask = GraphBuff::new();
    mask.texture = Some(DynamicImage::ImageRgba8(RgbaImage::from_fn(8, 4, |x,_| Rgba([255,255,255,(x*255/7) as u8]))));
    mask.texture_ready = true; mask.width = 8; mask.height = 4;
    m.set_dissolve_mask_graph(mask);
    m.start_dissolve(1000, mode);
    let source = RgbaImage::from_fn(16, 8, |x,y| Rgba([(x*13) as u8,(y*29) as u8,37,255]));
    m.cache_mask_source_frame(source.clone()).unwrap();
    m.tick_dissolve(250);
    let mut continuous = MaskDissolveFrame::default();
    continuous.set_snapshot(&m, source);
    continuous.prepare(&m);
    let mut restored = file_roundtrip(&m);
    let mut render = MaskDissolveFrame::default();
    assert!(render.wants_snapshot(&restored));
    // App must use the stored original frame, never whatever is currently on its render target.
    render.set_snapshot(&restored, restored.mask_source_frame().unwrap().image().unwrap());
    for dt in [0,100,200,300,300] {
        m.tick_dissolve(dt); restored.tick_dissolve(dt);
        continuous.prepare(&m); render.prepare(&restored);
        assert_eq!(render.image.as_ref().map(|i|i.to_rgba8()), continuous.image.as_ref().map(|i|i.to_rgba8()));
        if dt == 0 {
            let image = render.image.as_ref().unwrap().to_rgba8();
            assert!(image.pixels().any(|p|p[3]>0) && image.pixels().any(|p|p[3]<255));
            if let Ok(dir) = std::env::var("RFVP_EFFECT_RENDER_DIR") {
                std::fs::create_dir_all(&dir).unwrap();
                image.save(std::path::Path::new(&dir).join(format!("mask-{:?}.png",mode))).unwrap();
            }
        }
    }
    assert!(restored.mask_source_frame().is_none());
}
#[test] fn hard_mask_restores_original_source_pixels() { mask_pixels(DissolveType::MaskFadeIn); }
#[test] fn soft_mask_restores_original_source_pixels() { mask_pixels(DissolveType::MaskFadeInOut); }

#[test]
fn legacy_wipe_does_not_capture_the_load_menu_or_reuse_another_wipe() {
    use crate::rendering::mask_dissolve::MaskDissolveFrame;
    let mut m = MotionManager::new();
    m.start_dissolve(1000,DissolveType::MaskFadeIn);
    let mut renderer = MaskDissolveFrame::default();
    renderer.set_snapshot(&m,image::RgbaImage::new(8,8));
    let old_serial = m.get_dissolve_serial();
    let mut legacy = m.capture_snapshot_v1(); legacy.effects = None;
    m.apply_snapshot_v1(&legacy,&Vfs::default()).unwrap();
    assert_ne!(old_serial,m.get_dissolve_serial());
    assert!(!renderer.wants_snapshot(&m));
    renderer.prepare(&m);
    assert!(renderer.image.is_none()); // Missing historical image is reported; no fake reconstruction.
}

#[test]
fn sprite_pause_and_lip_freeze_continue_after_restore() {
    let mut m = MotionManager::new();
    m.set_anim_motion(12,101,50,1).unwrap(); m.append_anim_motion(12,102,70).unwrap();
    m.set_lip_motion(13,0,201,50,202,50,203,50).unwrap(); m.set_lip_sync(13,true);
    m.update_anim_motions(25); m.update_lip_motions(60,false,&[true,false,false,false]);
    m.prim_manager.get_prim(12).set_paused(true);
    let mut restored = file_roundtrip(&m);
    restored.update_anim_motions(1000); restored.update_lip_motions(1000,true,&[true,false,false,false]);
    assert_eq!(restored.prim_manager.get_prim(12).get_sprt(),m.prim_manager.get_prim(12).get_sprt());
    assert_eq!(restored.prim_manager.get_prim(13).get_texture_id(),m.prim_manager.get_prim(13).get_texture_id());
    restored.prim_manager.get_prim(12).set_paused(false); m.prim_manager.get_prim(12).set_paused(false);
    for dt in [40,-1,75] {
        m.update_anim_motions(dt); restored.update_anim_motions(dt);
        m.update_lip_motions(dt,false,&[true,false,false,false]); restored.update_lip_motions(dt,false,&[true,false,false,false]);
        assert_eq!(restored.prim_manager.get_prim(12).get_sprt(),m.prim_manager.get_prim(12).get_sprt());
        assert_eq!(restored.prim_manager.get_prim(13).get_texture_id(),m.prim_manager.get_prim(13).get_texture_id());
    }
}

#[test]
fn stopped_snow_keeps_configuration_and_nonrandom_drift_replays() {
    let mut m = MotionManager::new();
    m.set_snow_motion(0,1280,720,20,16,16,3,1000,2000,8,30,-10,0,0,255,255,0,255,1280,720);
    let mut snapshot = m.capture_snapshot_v1();
    for f in &mut snapshot.effects.as_mut().unwrap().snow.slots[0].flakes { f.x=600.0; f.y=300.0; f.period=1500.0; }
    m.apply_snapshot_v1(&snapshot,&Vfs::default()).unwrap();
    let mut restored = file_roundtrip(&m);
    assert!(!restored.test_snow_motion(0));
    m.start_snow_motion(0); restored.start_snow_motion(0);
    for dt in [16,80,100] {
        m.update_snow_motions(dt,1280,720); restored.update_snow_motions(dt,1280,720);
        let a=&m.snow_motions()[0]; let b=&restored.snow_motions()[0];
        for i in 0..8 { assert_eq!((a.flakes[i].x,a.flakes[i].y,a.flakes[i].period),(b.flakes[i].x,b.flakes[i].y,b.flakes[i].period)); }
    }
}

#[test]
fn malformed_effects_are_rejected_before_scene_mutation() {
    let mut m = MotionManager::new();
    m.set_anim_motion(12,101,50,1).unwrap();
    m.set_lip_motion(13,0,201,50,202,50,203,50).unwrap();
    let base=m.capture_snapshot_v1();
    let value=serde_json::to_value(base.effects.as_ref().unwrap()).unwrap();
    let mut cases=Vec::new();
    let mut v=value.clone();v["sprites"]["anims"][0]["current"]=99.into();cases.push(v);
    let mut v=value.clone();v["sprites"]["anims"][0]["steps"][0]["time_ms"]=0.into();cases.push(v);
    let mut v=value.clone();v["lips"]["slots"][0]["cur_frame"]=4.into();cases.push(v);
    let mut v=value.clone();v["snow"]["slots"][0]["settings"]["flake_count"]=1025.into();cases.push(v);
    let mut v=value.clone();v["mask_frame"]=serde_json::json!({"width":8,"height":8,"rgba":[0,0,0,255]});cases.push(v);
    for v in cases {
        let mut saved=base.clone();saved.effects=Some(serde_json::from_value(v).unwrap());
        let mut target=MotionManager::new();target.prim_manager.get_prim(12).set_x(999);
        assert!(target.apply_snapshot_v1(&saved,&Vfs::default()).is_err());
        assert_eq!(target.prim_manager.get_prim(12).get_x(),999);
    }
}
