//! Application-local ASS rendering for Windows media.
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use anyhow::{ensure, Context, Result};
use libloading::os::windows::{
    Library, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

const ASS_FONTPROVIDER_DIRECTWRITE: c_int = 4;

fn ass_library() -> Result<&'static Library> {
    static LIBASS: OnceLock<Library> = OnceLock::new();
    if let Some(dll) = LIBASS.get() {
        return Ok(dll);
    }

    let exe = std::env::current_exe()?;
    let dll_path = exe
        .parent()
        .context("no application directory")?
        .join("libass")
        .join("libass-9.dll");
    // Keep the app-local DLL loaded while tracks come and go. Reloading it for
    // every track retains Windows handles when using DirectWrite.
    let dll = unsafe {
        Library::load_with_flags(
            &dll_path,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    }
    .with_context(|| format!("load {}", dll_path.display()))?;
    Ok(LIBASS.get_or_init(|| dll))
}

#[repr(C)]
struct AssImage {
    width: c_int,
    height: c_int,
    stride: c_int,
    bitmap: *const u8,
    color: u32,
    x: c_int,
    y: c_int,
    next: *const AssImage,
}

type Init = unsafe extern "C" fn() -> *mut c_void;
type InitRenderer = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type Free = unsafe extern "C" fn(*mut c_void);
type SetSize = unsafe extern "C" fn(*mut c_void, c_int, c_int);
type SetFontsDir = unsafe extern "C" fn(*mut c_void, *const c_char);
type SetFonts = unsafe extern "C" fn(
    *mut c_void, *const c_char, *const c_char, c_int, *const c_char, c_int,
);
type ReadMemory = unsafe extern "C" fn(
    *mut c_void, *mut c_char, usize, *const c_char,
) -> *mut c_void;
type Render = unsafe extern "C" fn(
    *mut c_void, *mut c_void, i64, *mut c_int,
) -> *const AssImage;

/// Confined to the thread that creates it. libass owns the returned image list.
pub(crate) struct AssTrack {
    library: *mut c_void,
    renderer: *mut c_void,
    track: *mut c_void,
    done_library: Free,
    done_renderer: Free,
    free_track: Free,
    set_storage_size: SetSize,
    render: Render,
    frame_size: (u32, u32),
    storage_size: (u32, u32),
    first_pts_ms: Option<u32>,
}

impl AssTrack {
    pub(super) fn open_sidecar(movie: &Path, game_root: &Path, frame_size: (u32, u32)) -> Result<Option<Self>> {
        let sidecar = movie.with_extension("ass");
        let track = Self::open_file(&sidecar, game_root, frame_size)?;
        if track.is_some() {
            log::info!("Movie subtitle track loaded: {}", sidecar.display());
        }
        Ok(track)
    }

    pub(crate) fn open_file(path: &Path, game_root: &Path, frame_size: (u32, u32)) -> Result<Option<Self>> {
        let mut data = match std::fs::read(path) {
            Ok(data) => data,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
        };
        let subtitles = Self::open(&mut data, game_root, frame_size)
            .with_context(|| format!("open {}", path.display()))?;
        Ok(Some(subtitles))
    }

    fn open(data: &mut [u8], game_root: &Path, frame_size: (u32, u32)) -> Result<Self> {
        let subtitle_fonts = game_root.join("subtitle").join("fonts");
        let (fonts, default_family) = if subtitle_fonts.is_dir() {
            (subtitle_fonts, c"sans-serif".as_ptr())
        } else {
            (game_root.join("font"), null())
        };
        let fonts = CString::new(fonts.to_string_lossy().as_bytes())?;
        let dll = ass_library()?;
        unsafe {
            let library_init = *dll.get::<Init>(b"ass_library_init\0")?;
            let renderer_init = *dll.get::<InitRenderer>(b"ass_renderer_init\0")?;
            let set_font_dir = *dll.get::<SetFontsDir>(b"ass_set_fonts_dir\0")?;
            let set_frame_size = *dll.get::<SetSize>(b"ass_set_frame_size\0")?;
            let set_fonts = *dll.get::<SetFonts>(b"ass_set_fonts\0")?;
            let read_memory = *dll.get::<ReadMemory>(b"ass_read_memory\0")?;
            let mut subtitles = Self {
                library: null_mut(),
                renderer: null_mut(),
                track: null_mut(),
                done_library: *dll.get::<Free>(b"ass_library_done\0")?,
                done_renderer: *dll.get::<Free>(b"ass_renderer_done\0")?,
                free_track: *dll.get::<Free>(b"ass_free_track\0")?,
                set_storage_size: *dll.get::<SetSize>(b"ass_set_storage_size\0")?,
                render: *dll.get::<Render>(b"ass_render_frame\0")?,
                frame_size,
                storage_size: (0, 0),
                first_pts_ms: None,
            };
            subtitles.library = library_init();
            ensure!(!subtitles.library.is_null(), "libass initialization failed");
            set_font_dir(subtitles.library, fonts.as_ptr());
            subtitles.renderer = renderer_init(subtitles.library);
            ensure!(!subtitles.renderer.is_null(), "libass renderer initialization failed");
            set_frame_size(subtitles.renderer, frame_size.0 as c_int, frame_size.1 as c_int);
            set_fonts(subtitles.renderer, null(), default_family, ASS_FONTPROVIDER_DIRECTWRITE, null(), 1);
            subtitles.track = read_memory(subtitles.library, data.as_mut_ptr().cast(), data.len(), null());
            ensure!(!subtitles.track.is_null(), "invalid ASS track");
            Ok(subtitles)
        }
    }

    pub(super) fn draw(&mut self, rgba: &mut [u8], pts_ms: u32, storage: (u32, u32)) {
        let first_pts = *self.first_pts_ms.get_or_insert(pts_ms);
        let movie_time = i64::from(pts_ms.saturating_sub(first_pts));
        self.draw_at(rgba, movie_time, storage, false);
    }

    /// Update a transparent overlay in place. None means the previous raster is still current.
    #[cfg(feature = "gpu-render")]
    pub(crate) fn draw_overlay(
        &mut self, image: &mut image::RgbaImage, position_ms: u64,
    ) -> Option<bool> {
        debug_assert_eq!(image.dimensions(), self.frame_size);
        let time = i64::try_from(position_ms).unwrap_or(i64::MAX);
        self.draw_at(image.as_mut(), time, self.frame_size, true)
    }

    fn draw_at(
        &mut self, rgba: &mut [u8], time_ms: i64, storage: (u32, u32), overlay: bool,
    ) -> Option<bool> {
        let (frame_w, frame_h) = (self.frame_size.0 as usize, self.frame_size.1 as usize);
        if frame_w.checked_mul(frame_h).and_then(|pixels| pixels.checked_mul(4)) != Some(rgba.len()) {
            return None;
        }
        // Render and consume the list before the next libass call that can invalidate it.
        unsafe {
            if self.storage_size != storage {
                (self.set_storage_size)(self.renderer, storage.0 as c_int, storage.1 as c_int);
                self.storage_size = storage;
            }
            let mut change = 0;
            let mut image = (self.render)(self.renderer, self.track, time_ms, &mut change);
            if overlay {
                if change == 0 {
                    return None;
                }
                rgba.fill(0);
            }
            let mut visible = false;
            while let Some(current) = image.as_ref() {
                visible |= blend_image(current, rgba, frame_w, frame_h, overlay);
                image = current.next;
            }
            Some(visible)
        }
    }
}

impl Drop for AssTrack {
    fn drop(&mut self) {
        // Each handle belongs to this instance. The DLL remains loaded.
        unsafe {
            if !self.track.is_null() {
                (self.free_track)(self.track);
            }
            if !self.renderer.is_null() {
                (self.done_renderer)(self.renderer);
            }
            if !self.library.is_null() {
                (self.done_library)(self.library);
            }
        }
    }
}

/// `image` must be from a live libass render result.
unsafe fn blend_image(
    image: &AssImage, rgba: &mut [u8], frame_w: usize, frame_h: usize, overlay: bool,
) -> bool {
    let [x, y, width, height, stride] = [image.x, image.y, image.width, image.height, image.stride];
    if x < 0 || y < 0 || width <= 0 || height <= 0 || stride < width || image.bitmap.is_null() {
        return false;
    }
    let (x, y, width, height, stride) = (
        x as usize, y as usize, width as usize, height as usize, stride as usize,
    );
    if x + width > frame_w || y + height > frame_h {
        return false;
    }
    // ASS stores RGB and transparency, with coverage in a separate bitmap.
    let [r, g, b, transparency] = image.color.to_be_bytes();
    let opacity = 255 - u32::from(transparency);
    let mut visible = false;
    for row in 0..height {
        // ASS's last bitmap row is only guaranteed to contain `width` bytes.
        let mask = unsafe { std::slice::from_raw_parts(image.bitmap.add(row * stride), width) };
        let start = ((y + row) * frame_w + x) * 4;
        let pixels = rgba[start..start + width * 4].chunks_exact_mut(4);
        for (pixel, coverage) in pixels.zip(mask) {
            let alpha = (opacity * u32::from(*coverage) + 127) / 255;
            if alpha == 0 {
                continue;
            }
            visible = true;
            if overlay {
                blend_overlay_pixel(pixel, [r, g, b], alpha);
                continue;
            }
            for (component, source) in pixel.iter_mut().zip([r, g, b]) {
                *component = ((u32::from(*component) * (255 - alpha)
                    + u32::from(source) * alpha + 127) / 255) as u8;
            }
        }
    }
    visible
}

/// Straight alpha for the normal sprite pipeline.
fn blend_overlay_pixel(pixel: &mut [u8], source: [u8; 3], alpha: u32) {
    let previous = u32::from(pixel[3]) * (255 - alpha);
    let incoming = 255 * alpha;
    let total = previous + incoming;
    for (dst, src) in pixel.iter_mut().zip(source) {
        *dst = ((u32::from(*dst) * previous + u32::from(src) * incoming + total / 2) / total) as u8;
    }
    pixel[3] = ((total + 127) / 255) as u8;
}

#[cfg(test)]
mod tests {
    use super::blend_overlay_pixel;

    #[test]
    fn overlapping_caption_masks_preserve_straight_alpha() {
        let mut pixel = [0; 4];
        blend_overlay_pixel(&mut pixel, [255, 0, 0], 128);
        assert_eq!(pixel, [255, 0, 0, 128]);
        blend_overlay_pixel(&mut pixel, [0, 0, 255], 128);
        assert_eq!(pixel, [85, 0, 170, 192]);
    }
}
