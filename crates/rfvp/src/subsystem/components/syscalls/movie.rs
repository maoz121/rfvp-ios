#[cfg(feature = "no_std")]
use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use anyhow::Result;

use crate::script::Variant;
use crate::subsystem::resources::videoplayer::{MovieMode, MovieRequest};
use crate::subsystem::world::GameData;

use super::Syscaller;

/// Movie(path, flag)
///
/// Sakura's native player opens the soundtrack independently of the flag. Nil plays
/// the movie once, with audio when present, while the script can keep running.
/// RFVP retains its current mode for non-Nil callers.
pub fn movie_play(game_data: &mut GameData, path: &Variant, flag: &Variant) -> Result<Variant> {
    let path = match path {
        Variant::String(path) | Variant::ConstString(path, _) => path.as_str(),
        _ => return Ok(Variant::Nil),
    };

    let is_layer_effect = flag.is_nil();

    log::info!(
        "MoviePlay: path={} flag={:?} is_layer_effect={}",
        path,
        flag,
        is_layer_effect
    );

    let (w, h) = (game_data.get_width() as u32, game_data.get_height() as u32);

    let mode = if is_layer_effect {
        MovieMode::LayerWithAudio
    } else {
        MovieMode::ModalWithAudio
    };

    let audio = game_data.audio_manager();

    for cand in movie_path_candidates(path) {
        let cand = normalize_vfs_path(&cand);
        let request = MovieRequest {
            name: &cand,
            mode,
            screen_w: w,
            screen_h: h,
            vfs: &game_data.vfs,
            audio: Some(audio.clone()),
        };
        match game_data
            .video_manager
            .start(request, &mut game_data.motion_manager)
        {
            Ok(()) => return Ok(Variant::True),
            Err(e) => {
                log::debug!("Movie: start failed for {} (orig {}): {e:?}", cand, path);
            }
        }
    }

    Ok(Variant::Nil)
}

pub fn movie_state(game_data: &mut GameData, arg: &Variant) -> Result<Variant> {
    let Some(mode) = arg.as_int() else {
        return Ok(Variant::Nil);
    };

    match mode {
        0 => {
            if game_data.video_manager.is_playing() {
                Ok(Variant::True)
            } else {
                Ok(Variant::Nil)
            }
        }
        1 => {
            if !game_data.video_manager.is_loaded() {
                Ok(Variant::True)
            } else {
                Ok(Variant::Nil)
            }
        }
        _ => Ok(Variant::Nil),
    }
}

pub fn movie_stop(game_data: &mut GameData) -> Result<Variant> {
    game_data.video_manager.stop(&mut game_data.motion_manager);
    // If Movie was modal, allow the engine to resume immediately.
    game_data.set_halt(false);
    Ok(Variant::Nil)
}

fn normalize_vfs_path(p: &str) -> String {
    // Scripts usually use forward slashes, but some ports may pass backslashes.
    // Normalize to forward slashes for VFS resolution.
    let p = p.replace('\\', "/");
    // Strip leading "./".
    let p = p.strip_prefix("./").unwrap_or(&p);
    p.to_string()
}

fn movie_path_candidates(path: &str) -> Vec<String> {
    let lower = path.to_ascii_lowercase();

    fn replace_ext(p: &str, new_ext: &str) -> String {
        if let Some(idx) = p.rfind('.') {
            let mut s = p.to_string();
            s.replace_range(idx.., &format!(".{new_ext}"));
            s
        } else {
            format!("{p}.{new_ext}")
        }
    }

    // Prefer native pipelines first, then fall back to `.mp4` as the final failback.
    // - WMV: `.wmv` / `.asf`
    // - MPEG-PS/TS / MPEG-1/2 elementary: `.mpg` / `.mpeg` / `.m2v` / `.ts` / `.ps` / `.vob` / `.dat`
    let is_native = lower.ends_with(".wmv")
        || lower.ends_with(".asf")
        || lower.ends_with(".mpg")
        || lower.ends_with(".mpeg")
        || lower.ends_with(".m2v")
        || lower.ends_with(".ts")
        || lower.ends_with(".ps")
        || lower.ends_with(".vob")
        || lower.ends_with(".dat");

    if is_native {
        let mp4 = replace_ext(path, "mp4");
        if mp4 != path {
            return vec![path.to_string(), mp4];
        }
        return vec![path.to_string()];
    }

    vec![path.to_string()]
}

pub struct Movie;
impl Syscaller for Movie {
    fn call(&self, game_data: &mut GameData, args: &[Variant]) -> Result<Variant> {
        movie_play(
            game_data,
            super::get_var!(args, 0),
            super::get_var!(args, 1),
        )
    }
}

unsafe impl Send for Movie {}
unsafe impl Sync for Movie {}

pub struct MovieState;
impl Syscaller for MovieState {
    fn call(&self, game_data: &mut GameData, args: &[Variant]) -> Result<Variant> {
        movie_state(game_data, super::get_var!(args, 0))
    }
}

unsafe impl Send for MovieState {}
unsafe impl Sync for MovieState {}

pub struct MovieStop;
impl Syscaller for MovieStop {
    fn call(&self, game_data: &mut GameData, _args: &[Variant]) -> Result<Variant> {
        movie_stop(game_data)
    }
}

unsafe impl Send for MovieStop {}
unsafe impl Sync for MovieStop {}

#[cfg(all(test, target_os = "windows", feature = "native-video", feature = "audio"))]
mod tests {
    use std::time::{Duration, Instant};

    use super::{movie_play, movie_stop, GameData, Variant};
    use crate::host_api::AudioStreamId;
    use crate::subsystem::resources::videoplayer::subtitles::AssTrack;
    use crate::subsystem::resources::window::Window;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessHandleCount(process: isize, count: *mut u32) -> i32;
    }

    fn process_handles() -> u32 {
        let mut count = 0;
        assert_ne!(unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) }, 0);
        count
    }

    #[test]
    #[ignore = "requires a local WMV with ASS subtitles and a Windows audio output"]
    fn repeated_movie_handles_on_windows() {
        let project = std::path::PathBuf::from(
            std::env::var_os("FVP_BASE_PATH").expect("set FVP_BASE_PATH"),
        );
        let track = AssTrack::open_file(&project.join("movie/02.ass"), &project, (1280, 720))
            .expect("initialize ASS fixture");
        assert!(track.is_some(), "the ASS sidecar must exist");
        drop(track);

        let movie = Variant::String("movie/02.wmv".into());
        let mut game = GameData::default();
        game.set_window(Window::new((1280, 720), 1.0));
        let audio = game.audio_manager();
        let mut retained = [0; 8];

        println!("movie_handles,round,before,during,after");
        for (index, after) in retained.iter_mut().enumerate() {
            let before = process_handles();
            let result = movie_play(&mut game, &movie, &Variant::Nil).expect("start movie");
            assert!(result.is_true());
            let start = Instant::now();
            let mut audio_started = false;
            while start.elapsed() < Duration::from_secs(4) {
                game.video_manager.tick(&mut game.motion_manager).expect("movie tick");
                audio_started |= audio.backend().is_playing(AudioStreamId::MOVIE);
                std::thread::sleep(Duration::from_millis(8));
            }
            assert!(audio_started);
            let during = process_handles();
            movie_stop(&mut game).expect("stop movie");
            assert!(!game.video_manager.is_loaded());
            assert!(!audio.backend().is_playing(AudioStreamId::MOVIE));
            std::thread::sleep(Duration::from_secs(2));
            *after = process_handles();
            let round = index + 1;
            println!("movie_handles,{round},{before},{during},{after}");
        }

        assert!(retained[7] <= retained[0] + 16, "handles grew across stops: {retained:?}");
    }

    #[test]
    #[ignore = "requires a local WMV with audio and a Windows audio output"]
    fn layer_movie_plays_and_releases_soundtrack() {
        let movie = std::env::var("FVP_MOVIE_PROBE_NAME").expect("set FVP_MOVIE_PROBE_NAME");
        let play_to_end = std::env::var("FVP_MOVIE_PROBE_END").as_deref() == Ok("eof");
        let mut game = GameData::default();
        game.set_window(Window::new((1280, 720), 1.0));
        let audio = game.audio_manager();
        let result = movie_play(&mut game, &Variant::String(movie.into()), &Variant::Nil)
            .expect("start movie");
        assert!(result.is_true(), "the movie must load");
        assert!(!game.video_manager.is_modal_active());
        assert!(!game.get_halt());

        let started_at = Instant::now();
        let mut audio_started = false;
        while game.video_manager.is_playing() {
            game.video_manager.tick(&mut game.motion_manager).expect("movie tick");
            if !audio_started && audio.backend().is_playing(AudioStreamId::MOVIE) {
                audio_started = true;
                println!("movie audio started after {} ms", started_at.elapsed().as_millis());
            }
            assert!(
                audio_started || started_at.elapsed() < Duration::from_secs(5),
                "the Movie syscall with Nil never started the soundtrack",
            );
            if !play_to_end && started_at.elapsed() >= Duration::from_secs(8) {
                movie_stop(&mut game).expect("stop movie");
                break;
            }
            assert!(started_at.elapsed() < Duration::from_secs(200), "movie did not finish");
            std::thread::sleep(Duration::from_millis(8));
        }
        assert!(audio_started, "the soundtrack must play");
        assert!(!game.video_manager.is_loaded(), "movie resources must be released");
        assert!(!audio.backend().is_playing(AudioStreamId::MOVIE));
        println!("movie stopped after {} ms (EOF={play_to_end})", started_at.elapsed().as_millis());
    }
}
