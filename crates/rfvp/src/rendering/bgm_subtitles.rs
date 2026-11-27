//! Subtitle overlays driven by the positions of the actual BGM handles.
use std::{path::{Component, Path, PathBuf}, sync::Arc};

use glam::Mat4;
use image::{DynamicImage, RgbaImage};

use crate::audio_player::BGM_SLOT_COUNT;
use crate::rfvp_render::{pipelines::sprite::SpritePipeline, GpuCommonResources, GpuTexture, RenderTarget};
use crate::subsystem::resources::videoplayer::subtitles::AssTrack;
use crate::utils::file::app_base_path;

fn sidecar_path(name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    if path.as_os_str().is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    Some(Path::new("subtitle").join(path).with_extension("ass"))
}

#[derive(Default)]
struct CaptionSlot {
    source: Option<Arc<str>>,
    raster: Option<AssTrack>,
    pixels: Option<DynamicImage>,
    texture: Option<GpuTexture>,
    visible: bool,
}

impl CaptionSlot {
    fn update(
        &mut self, resources: &GpuCommonResources, size: (u32, u32),
        playback: Option<(Arc<str>, u64)>,
    ) {
        let Some((name, position_ms)) = playback else {
            *self = Self::default();
            return;
        };
        if self.source.as_deref() != Some(name.as_ref())
            || self.pixels.as_ref().is_some_and(|image| (image.width(), image.height()) != size)
        {
            *self = Self::default();
            if let Some(sidecar) = sidecar_path(&name) {
                let base = app_base_path();
                let base = base.get_path();
                match AssTrack::open_file(&base.join(sidecar), base, size) {
                    Ok(Some(track)) => {
                        log::info!("BGM subtitle track loaded for {name}");
                        self.raster = Some(track);
                        self.pixels = Some(DynamicImage::ImageRgba8(RgbaImage::new(size.0, size.1)));
                    }
                    Ok(None) => {}
                    Err(error) => log::warn!("BGM subtitles unavailable for {name}: {error:#}"),
                }
            }
            self.source = Some(name);
        }
        let (Some(raster), Some(image)) = (&mut self.raster, &mut self.pixels) else { return };
        if let Some(visible) = raster.draw_overlay(image.as_mut_rgba8().unwrap(), position_ms) {
            self.visible = visible;
            if visible {
                if let Some(texture) = &mut self.texture {
                    texture.update_rgba8(resources, image);
                } else {
                    self.texture = Some(GpuTexture::new(resources, image, Some("BGM subtitles")));
                }
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct BgmSubtitles {
    slots: [CaptionSlot; BGM_SLOT_COUNT],
}

impl BgmSubtitles {
    pub(crate) fn update(
        &mut self, resources: &GpuCommonResources, size: (u32, u32),
        playback: [Option<(Arc<str>, u64)>; BGM_SLOT_COUNT],
    ) {
        for (slot, playing) in self.slots.iter_mut().zip(playback) {
            slot.update(resources, size, playing);
        }
    }

    pub(crate) fn draw<'a>(
        &'a self, sprite: &'a SpritePipeline, scene: &'a RenderTarget,
        pass: &mut wgpu::RenderPass<'a>, transform: Mat4,
    ) {
        for slot in &self.slots {
            if let Some(tex) = slot.texture.as_ref().filter(|_| slot.visible) {
                sprite.draw(pass, scene.vertex_source(), tex.bind_group(), transform);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        audio_player::BgmPlayer,
        host_api::{std_fs::StdDir, AudioStreamId},
        rfvp_audio::{AudioManager, Tween},
        rfvp_render::{BindGroupLayouts, Pipelines},
        script::parser::Nls,
        subsystem::resources::vfs::Vfs,
    };
    use std::{sync::RwLock, time::{Duration, Instant}};

    #[test]
    fn subtitle_paths_are_relative_to_the_game() {
        assert_eq!(sidecar_path("BGM/073.wav"), Some(PathBuf::from("subtitle/BGM/073.ass")));
        for name in ["", "../073", "BGM/../../073", "D:\\073", "/BGM/073"] {
            assert!(sidecar_path(name).is_none(), "{name}");
        }
    }

    #[test]
    #[ignore = "requires the local game, ASS sidecars, GPU and Windows audio"]
    fn bgm_subtitles_follow_playback_switch_stop_and_restore() {
        let size = (1280, 720);
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .expect("GPU adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("BGM lyric regression"),
                required_features: wgpu::Features::PUSH_CONSTANTS,
                required_limits: wgpu::Limits { max_push_constant_size: 80, ..wgpu::Limits::default() },
            }, None,
        )).expect("GPU device");
        let queue = Arc::new(queue);
        let layouts = BindGroupLayouts::new(&device);
        let pipelines = Pipelines::new(&device, &queue, &layouts, RenderTarget::FORMAT);
        let resources = GpuCommonResources {
            device, queue, bind_group_layouts: layouts, pipelines, render_buffer_size: RwLock::new(size),
        };
        let scene = RenderTarget::new(&resources, size, size, Some("subtitle test target"));
        let audio = Arc::new(AudioManager::new());
        let mut player = BgmPlayer::new(audio.clone());
        let base = app_base_path();
        let vfs = Vfs::from_dir(Nls::ShiftJIS, Arc::new(StdDir::new(base.get_path().clone())))
            .expect("open game VFS");
        for (slot, name) in [(0, "BGM/073"), (1, "BGM/074")] {
            player.load_named(slot, name, &vfs).expect("load original BGM");
            player.play(slot, false, 0.0, 0.5, Tween::default(), &vfs).expect("start BGM clock");
        }
        let playback = || std::array::from_fn(|slot| audio.backend().bgm_playback(AudioStreamId::bgm(slot)));
        let mut overlay = BgmSubtitles::default();
        let pixel_count = |overlay: &BgmSubtitles| {
            let mut encoder = resources.device.create_command_encoder(&Default::default());
            {
                let mut pass = scene.begin_srgb_render_pass(&mut encoder, None);
                overlay.draw(&resources.pipelines.sprite, &scene, &mut pass, scene.projection_matrix());
            }
            let readback = scene.encode_readback_rgba8(&resources.device, &mut encoder);
            resources.queue.submit([encoder.finish()]);
            readback.map_to_rgba8(&resources.device).chunks_exact(4)
                .filter(|pixel| pixel[..3] != [0, 0, 0]).count()
        };
        let starts = [35_520, 19_150];
        let mut first_visible = [None; 2];
        let start = Instant::now();
        while first_visible.iter().any(Option::is_none) {
            assert!(start.elapsed() < Duration::from_secs(52), "both caption tracks should appear");
            let samples = playback();
            overlay.update(&resources, size, samples.clone());
            for (slot, start_ms) in starts.iter().copied().enumerate() {
                if let Some((name, position)) = &samples[slot] {
                    if *position < start_ms {
                        assert!(!overlay.slots[slot].visible, "caption before the first event");
                    }
                    if overlay.slots[slot].visible && first_visible[slot].is_none() {
                        assert!(*position < start_ms + 3_000, "caption start too late at {position} ms");
                        let non_black = pixel_count(&overlay);
                        assert!(non_black > 0);
                        println!("{name}: first observed caption at {position} ms, {non_black} non-black GPU pixels");
                        first_visible[slot] = Some(*position);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(35));
        }
        let snapshot = player.capture_snapshot_v1();
        player.load_named(0, "BGM/074", &vfs).expect("queue a different track");
        assert_eq!(playback()[0].as_ref().unwrap().0.as_ref(), "BGM/073");
        player.play(0, false, 0.0, 0.5, Tween::default(), &vfs).expect("switch tracks");
        overlay.update(&resources, size, playback());
        assert!(!overlay.slots[0].visible);
        assert_eq!(playback()[0].as_ref().unwrap().0.as_ref(), "BGM/074");
        player.apply_snapshot_v1(&snapshot, &vfs).expect("restore saved BGM");
        overlay.update(&resources, size, playback());
        assert_eq!(playback()[0].as_ref().unwrap().0.as_ref(), "BGM/073");
        assert!(playback().iter().flatten().all(|(_, position)| *position < 2_000));
        assert_eq!(pixel_count(&overlay), 0, "restore restarts the BGM and clears later lyrics");
        player.stop(0, Tween::default());
        player.stop(1, Tween::default());
        overlay.update(&resources, size, playback());
        assert!(playback().iter().all(Option::is_none));
        assert_eq!(pixel_count(&overlay), 0);
        println!("Loading, replacing, restoring, and stopping BGM all passed");
    }
}
