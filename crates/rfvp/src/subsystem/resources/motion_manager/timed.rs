use super::{normal_move, rotation_move, s2_move, v3d, z_move};
#[cfg(feature = "no_std")]
use alloc::vec::Vec;
use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Optional timing extension, kept outside the original V1 scene layout.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimedMotionSnapshotV1 {
    pub version: u16,
    pub moves: Vec<normal_move::MoveMotion>,
    pub rotations: Vec<rotation_move::RotationMotion>,
    pub scales: Vec<s2_move::ScaleMotion>,
    pub z_moves: Vec<z_move::ZMotion>,
    pub v3d: v3d::V3dMotionContainer,
}

impl TimedMotionSnapshotV1 {
    pub fn validate(&self) -> Result<()> {
        if self.version != 1 {
            anyhow::bail!("unsupported timed-motion extension version {}", self.version);
        }
        normal_move::MoveMotionContainer::validate_saved(&self.moves)?;
        rotation_move::RotationMotionContainer::validate_saved(&self.rotations)?;
        s2_move::ScaleMotionContainer::validate_saved(&self.scales)?;
        z_move::ZMotionContainer::validate_saved(&self.z_moves)?;
        self.v3d.validate_snapshot()
    }
}

/// Allocation ids are rebuilt; each prim can own one motion of each kind.
pub(super) fn validate_entries(
    len: usize,
    entries: impl Iterator<Item = (bool, u32, i32, i32)>,
) -> Result<()> {
    if len > 512 {
        anyhow::bail!("too many timed motions");
    }
    let mut seen = Vec::with_capacity(len);
    for (running, prim, duration, elapsed) in entries {
        if !running || prim >= 4096 || !(1..=300000).contains(&duration)
            || elapsed < 0 || elapsed >= duration || seen.contains(&prim)
        {
            anyhow::bail!("invalid timed motion for prim {}", prim);
        }
        seen.push(prim);
    }
    Ok(())
}
