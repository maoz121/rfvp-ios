#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
pub(crate) mod gpu_prim;
#[cfg(all(target_os = "windows", not(feature = "no_std"), feature = "gpu-render",
          feature = "native-video", feature = "audio"))]
pub(crate) mod bgm_subtitles;
#[cfg(feature = "no_std")]
pub(crate) mod prim_commands;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
pub(crate) mod render_tree;
pub(crate) mod mask_dissolve;
#[cfg(feature = "psx")]
pub(crate) mod ps1_stream;
