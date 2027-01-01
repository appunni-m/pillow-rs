//! Native-byte Contrast blending shared by exact mode strategies.

use crate::raster::GenericImageView;

use crate::compute::helpers::enhance::ContrastBase;
use crate::error::PilError;
use crate::raster::buffer::HiddenPixelLanes;
use crate::raster::{DynamicImage, ImageBuffer, Mode, Pixel};

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod avx512f;

// VERIFY: source=reviewed@2027-01-01/blend-boundaries; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &[u8],
    base: &ContrastBase,
    factor: f64,
) -> Result<Vec<u8>, PilError> {
    let channels = base.channels;
    if !(1..=4).contains(&channels)
        || base.alpha.is_some_and(|alpha| alpha >= channels)
        || source.len() % channels != 0
    {
        return Err(PilError::InternalError(
            "Contrast source bytes did not match its exact mode".into(),
        ));
    }

    let lookup = contrast_lookup(base, factor);
    let mut output = Vec::new();
    output
        .try_reserve_exact(source.len())
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    if let Some(lookup) = lookup {
        let lookup = &lookup[..channels * 256];
        for pixel in source.chunks_exact(channels) {
            for (channel, &sample) in pixel.iter().enumerate() {
                output.push(lookup[channel * 256 + usize::from(sample)]);
            }
        }
        return Ok(output);
    }

    let factor = factor as f32;
    for pixel in source.chunks_exact(channels) {
        for (channel, &sample) in pixel.iter().enumerate() {
            if base.alpha == Some(channel) && factor.is_finite() {
                output.push(sample);
            } else if base.alpha == Some(channel) {
                // Pillow blends even equal alpha samples for non-finite factors.
                output.push(super::native::blend_u8(sample, sample, factor));
            } else {
                output.push(super::native::blend_u8(
                    base.values[channel],
                    sample,
                    factor,
                ));
            }
        }
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-08; allocation=stack; parity=pending; benchmark=pending
fn contrast_lookup(base: &ContrastBase, factor: f64) -> Option<[u8; 4 * 256]> {
    let factor = factor as f32;
    if !factor.is_finite() || !(1..=4).contains(&base.channels) {
        return None;
    }
    let mut lookup = [0; 4 * 256];
    for channel in 0..base.channels {
        for sample in 0..=u8::MAX {
            lookup[channel * 256 + usize::from(sample)] = if base.alpha == Some(channel) {
                sample
            } else {
                super::native::blend_u8(base.values[channel], sample, factor)
            };
        }
    }
    Some(lookup)
}

/// Applies Contrast's native byte formula to compact omitted pixel lanes.
// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn carry_hidden_lanes(
    source: &DynamicImage,
    output: &mut DynamicImage,
    base: &ContrastBase,
    factor: f64,
) -> Result<(), PilError> {
    if source.mode() != output.mode() || source.dimensions() != output.dimensions() {
        return Err(PilError::InternalError(
            "Contrast output did not preserve its source layout".into(),
        ));
    }
    let mode = source.mode();
    let Some(lane_count) = mode.hidden_pixel_lane_count() else {
        return Ok(());
    };
    if !matches!(
        mode,
        Mode::ImageLumaA8 | Mode::ImageRgb8 | Mode::ImageYCbCr8 | Mode::ImageHsv8
    ) {
        return Err(PilError::InternalError(
            "Contrast has no physical-lane strategy for this mode".into(),
        ));
    }
    let pixel_count = (source.width() as usize)
        .checked_mul(source.height() as usize)
        .ok_or_else(|| PilError::DimensionError("Contrast lane extent overflow".into()))?;
    let mut midpoints = [0; 2];
    for lane in 0..lane_count {
        let offset = mode.hidden_pixel_lane_offset(lane).ok_or_else(|| {
            PilError::InternalError("Contrast hidden-lane offset was unavailable".into())
        })?;
        midpoints[lane] = base.values[offset];
    }
    if lane_count == 2 && midpoints[0] != midpoints[1] {
        return Err(PilError::InternalError(
            "Contrast hidden lanes require distinct midpoint handling".into(),
        ));
    }

    let alpha = factor as f32;
    let lanes = match source.hidden_pixel_lanes() {
        Some(lanes) if lanes.lane_count() != lane_count || lanes.pixel_count() != pixel_count => {
            return Err(PilError::InternalError(
                "Contrast source lane payload did not match its mode".into(),
            ));
        }
        Some(lanes) if alpha == 1.0 => Some(lanes.try_clone()?),
        Some(_) | None if alpha == 0.0 => {
            let lanes = HiddenPixelLanes::constant(lane_count, pixel_count, midpoints)
                .ok_or_else(|| PilError::InternalError("invalid Contrast lane layout".into()))?;
            (pixel_count > 0).then_some(lanes)
        }
        Some(lanes) => Some(
            lanes.try_map_values(|sample| super::native::blend_u8(midpoints[0], sample, alpha))?,
        ),
        None => None,
    };
    if output.replace_hidden_pixel_lanes(lanes) {
        Ok(())
    } else {
        Err(PilError::InternalError(
            "Contrast output physical lanes did not match its mode".into(),
        ))
    }
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_vector<P, const CHANNELS: usize>(
    source: &ImageBuffer<P, Vec<u8>>,
    base: &ContrastBase,
    factor: f64,
) -> Result<ImageBuffer<P, Vec<u8>>, PilError>
where
    P: Pixel<Subpixel = u8>,
{
    if !(1..=4).contains(&CHANNELS)
        || base.channels != CHANNELS
        || base.alpha.is_some_and(|alpha| alpha >= CHANNELS)
    {
        return Err(PilError::InternalError(
            "Contrast vector base did not match its exact mode".into(),
        ));
    }
    let lookup = contrast_lookup(base, factor).ok_or_else(|| {
        PilError::InternalError("Contrast vector strategy received a non-finite factor".into())
    })?;
    super::contrast_vector::execute::<P, CHANNELS>(source, &lookup[..CHANNELS * 256])
}

// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) fn execute_avx512f<P, const CHANNELS: usize>(
    source: &ImageBuffer<P, Vec<u8>>,
    base: &ContrastBase,
    factor: f64,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<ImageBuffer<P, Vec<u8>>, PilError>
where
    P: Pixel<Subpixel = u8>,
{
    if !(1..=4).contains(&CHANNELS)
        || base.channels != CHANNELS
        || base.alpha.is_some_and(|alpha| alpha >= CHANNELS)
    {
        return Err(PilError::InternalError(
            "Contrast AVX-512F base did not match its exact mode".into(),
        ));
    }
    let lookup = contrast_lookup(base, factor).ok_or_else(|| {
        PilError::InternalError("Contrast AVX-512F strategy received a non-finite factor".into())
    })?;
    avx512f::execute::<P, CHANNELS>(source, &lookup[..CHANNELS * 256], selection)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_image<P>(
    source: &ImageBuffer<P, Vec<u8>>,
    base: &ContrastBase,
    factor: f64,
) -> Result<ImageBuffer<P, Vec<u8>>, PilError>
where
    P: Pixel<Subpixel = u8>,
{
    let channels = u8::try_from(base.channels)
        .map_err(|_| PilError::InternalError("Contrast channel count overflowed".into()))?;
    let dimensions = crate::checked_dims::CheckedDims::new_allow_empty(
        source.width(),
        source.height(),
        channels,
    )?;
    let bytes = source
        .as_raw()
        .get(..dimensions.total_bytes())
        .ok_or_else(|| PilError::InternalError("Contrast source storage is too short".into()))?;
    let output = execute(bytes, base, factor)?;
    ImageBuffer::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("Contrast output dimensions were invalid".into()))
}
