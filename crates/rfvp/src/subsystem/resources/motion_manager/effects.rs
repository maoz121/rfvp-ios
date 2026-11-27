use super::{anim::SpriteAnimContainer, lip::LipMotionContainer, snow::SnowSnapshotV1};
#[cfg(feature = "no_std")]
use alloc::vec::Vec;
use anyhow::Result;
use serde::{Deserialize, Serialize};

pub const MAX_MASK_FRAME_BYTES: usize = 64 * 1024 * 1024;

/// Original (unmasked) previous frame, in the renderer's native RGBA8 encoding.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaskFrameSnapshotV1 {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}
impl MaskFrameSnapshotV1 {
    pub fn validate(&self) -> Result<()> {
        let bytes = (self.width as usize).checked_mul(self.height as usize).and_then(|n| n.checked_mul(4));
        if self.width == 0 || self.height == 0 || bytes != Some(self.rgba.len()) || self.rgba.len() > MAX_MASK_FRAME_BYTES {
            anyhow::bail!("invalid saved mask source frame");
        }
        Ok(())
    }
    pub fn image(&self) -> Option<image::RgbaImage> {
        image::RgbaImage::from_raw(self.width, self.height, self.rgba.clone())
    }
}

/// Kept outside V1 and the earlier RFVA/RFVM extensions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EffectSnapshotV1 {
    pub version: u16,
    pub sprites: SpriteAnimContainer,
    pub lips: LipMotionContainer,
    pub snow: SnowSnapshotV1,
    pub mask_frame: Option<MaskFrameSnapshotV1>,
}
impl EffectSnapshotV1 {
    pub fn validate(&self) -> Result<()> {
        if self.version != 1 { anyhow::bail!("unsupported effect snapshot version"); }
        self.sprites.validate_snapshot()?;
        self.lips.validate_snapshot()?;
        self.snow.validate()?;
        if let Some(frame) = &self.mask_frame { frame.validate()?; }
        Ok(())
    }
}
