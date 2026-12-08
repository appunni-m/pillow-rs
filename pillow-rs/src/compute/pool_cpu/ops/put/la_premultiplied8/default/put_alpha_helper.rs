//! Direct La-to-LA unpremultiplication fused with alpha replacement.

use crate::compute::pool_cpu::helpers::bytes::hidden_lanes::default_hidden_lanes_for_bytes;
use crate::compute::pool_cpu::helpers::bytes::unpremultiply::unpremultiply_byte;
use crate::compute::pool_cpu::ops::put::helpers::alpha_mask::{MaskStrategy, normalize_sample};
use crate::error::PilError;
use crate::raster::{GrayAlphaImage, Mode};

/// Replaces alpha across the logical image extent, ignoring any backing suffix.
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn replace_alpha(
    source: &GrayAlphaImage,
    alpha: u8,
) -> Result<GrayAlphaImage, PilError> {
    let pixel_count = logical_pixel_count(source)?;
    replace_alpha_samples(source, std::iter::repeat(alpha).take(pixel_count))
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn replace_alpha_mask(
    source: &GrayAlphaImage,
    mask: MaskStrategy<'_>,
) -> Result<GrayAlphaImage, PilError> {
    mask.with_samples(
        |samples| replace_alpha_mask_samples::<true>(source, samples),
        |samples| replace_alpha_mask_samples::<false>(source, samples),
    )
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
fn replace_alpha_mask_samples<const ONE: bool>(
    source: &GrayAlphaImage,
    alpha_samples: &[u8],
) -> Result<GrayAlphaImage, PilError> {
    let pixel_count = logical_pixel_count(source)?;
    replace_alpha_samples(
        source,
        alpha_samples
            .iter()
            .copied()
            .take(pixel_count)
            .map(normalize_sample::<ONE>),
    )
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn replace_alpha_samples(
    source: &GrayAlphaImage,
    mut alpha_samples: impl ExactSizeIterator<Item = u8>,
) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(source.width(), source.height())?;
    let logical_byte_len = output.as_raw().len();
    let pixel_count = logical_byte_len / 2;
    if source.as_raw().len() < logical_byte_len {
        return Err(PilError::InternalError(
            "PutAlpha La source was shorter than its logical extent".into(),
        ));
    }
    if alpha_samples.len() != pixel_count {
        return Err(PilError::InternalError(
            "PutAlpha La samples did not match the source extent".into(),
        ));
    }

    for ((destination, pixel), alpha) in output
        .as_mut()
        .chunks_exact_mut(2)
        .zip(source.as_raw()[..logical_byte_len].chunks_exact(2))
        .zip(&mut alpha_samples)
    {
        destination[0] = unpremultiply_byte(pixel[0], pixel[1]);
        destination[1] = alpha;
    }

    let lanes = default_hidden_lanes_for_bytes(Mode::ImageLumaA8, output.as_raw(), pixel_count)?;
    if !output.replace_hidden_pixel_lanes(lanes) {
        return Err(PilError::InternalError(
            "PutAlpha La result lanes did not match its extent".into(),
        ));
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
fn logical_pixel_count(source: &GrayAlphaImage) -> Result<usize, PilError> {
    (source.width() as usize)
        .checked_mul(source.height() as usize)
        .ok_or_else(|| PilError::InternalError("PutAlpha La extent overflowed".into()))
}
