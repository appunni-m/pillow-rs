//! Logical byte extents for Pillow's native four-byte scalar carriers.

use crate::error::PilError;
use crate::raster::Mode;

/// Borrow declared I/F samples, excluding bytes beyond the logical image.
// TODO(pillow-rs#3ptb): freeze target-only I/F GetData, Stat, GetColors, and
// GetExtrema outputs for overlong backing storage, including empty extents.
// TODO(pillow-rs#3ptb): reconcile logical extents with the exact I/F Image
// preflight check before extending the policy to other operations.
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn logical_scalar_bytes(
    samples: &[u8],
    width: u32,
    height: u32,
    mode: Mode,
) -> Result<&[u8], PilError> {
    let logical_len = usize::try_from(width)
        .ok()
        .and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| carrier_mismatch(mode))?;
    samples
        .get(..logical_len)
        .ok_or_else(|| carrier_mismatch(mode))
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
fn carrier_mismatch(mode: Mode) -> PilError {
    PilError::InternalError(format!(
        "{} image has invalid scalar storage",
        mode.pillow_name().unwrap_or("unknown")
    ))
}
