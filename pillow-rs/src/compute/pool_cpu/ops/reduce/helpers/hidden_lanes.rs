//! Omitted physical-byte behavior for Pillow Reduce.
//!
//! Pillow writes zero to omitted lanes for complete blocks, then averages all
//! four physical bytes for partial right, bottom, and corner blocks. The
//! Pillow 13.0 source review confirmed this rule; public output and follow-on
//! `Paste` parity remain pending.
//! TODO(pillow-rs#3ptb): freeze Reduce hidden-lane edge cases and follow-on
//! Paste parity through the public wrapper.

use crate::compute::pool_cpu::helpers::bytes::hidden_lanes::default_hidden_pixel_lanes;
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
/// Preserves identity lanes and reproduces Pillow's reduced physical lanes.
pub(crate) fn finish(
    source: &DynamicImage,
    output: &mut DynamicImage,
    factors: (u32, u32),
) -> Result<(), PilError> {
    let mode = source.mode();
    if output.mode() != mode {
        return Err(PilError::InternalError(
            "Reduce output changed mode while composing physical lanes".into(),
        ));
    }
    let Some(lane_count) = mode.hidden_pixel_lane_count() else {
        return Ok(());
    };
    if factors.0 < 2 && factors.1 < 2 {
        if output.hidden_pixel_lanes() == source.hidden_pixel_lanes() {
            return Ok(());
        }
        if !output.remap_hidden_pixel_lanes_from(source, |index| index)? {
            return Err(invalid_lane_output());
        }
        return Ok(());
    }
    if mode == Mode::ImageLumaA8 {
        // Public LA Reduce converts through La and back. The return conversion
        // rebuilds both omitted bytes from the resulting logical luma.
        if !output.replace_hidden_pixel_lanes(None) {
            return Err(invalid_lane_output());
        }
        return Ok(());
    }

    let pixel_count = usize::try_from(output.width())
        .ok()
        .and_then(|width| {
            usize::try_from(output.height())
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .ok_or_else(|| PilError::DimensionError("Reduce lane output extent overflow".into()))?;
    let carrier_width = mode
        .byte_carrier_pixel_width()
        .ok_or_else(invalid_lane_output)?;
    let source_bytes = source.as_bytes();
    let fallback = |index: usize| {
        let first_sample = index
            .checked_mul(carrier_width)
            .and_then(|start| source_bytes.get(start))
            .copied()?;
        default_hidden_pixel_lanes(mode, first_sample)
    };
    let lanes = super::native_bytes::reduce_hidden_pixel_lanes(
        source.hidden_pixel_lanes(),
        lane_count,
        source.width(),
        source.height(),
        factors.0,
        factors.1,
        fallback,
    )?
    .ok_or_else(invalid_lane_output)?;
    if lanes.pixel_count() != pixel_count {
        return Err(invalid_lane_output());
    }
    if !output.replace_hidden_pixel_lanes(Some(lanes)) {
        return Err(invalid_lane_output());
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
fn invalid_lane_output() -> PilError {
    PilError::InternalError("Reduce physical lane output was invalid".into())
}
