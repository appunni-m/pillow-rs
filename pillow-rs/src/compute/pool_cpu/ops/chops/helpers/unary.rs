//! Serial native-mode ImageChops unary strategies.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::{try_buffer_with_capacity, try_filled_buffer};
use crate::error::PilError;
use crate::raster::buffer::{HiddenPixelLanes, ImageBuffer};
use crate::raster::traits::Pixel;
use crate::raster::{DynamicImage, GrayImage};

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
// Scope: Constant constructs the fixed L output with its final repeated sample.
pub(crate) fn constant(width: u32, height: u32, value: u8) -> Result<DynamicImage, PilError> {
    let dimensions = CheckedDims::new_allow_empty(width, height, 1)?;
    let pixels = try_filled_buffer(dimensions.total_pixels(), value)?;
    let image = GrayImage::from_raw(width, height, pixels)
        .ok_or_else(|| PilError::InternalError("Chops Constant buffer shape mismatch".into()))?;
    Ok(DynamicImage::ImageLuma8(image))
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
// Scope: Duplicate preserves the exact typed image and retained sidecars.
pub(crate) fn duplicate(image: &DynamicImage) -> Result<DynamicImage, PilError> {
    // NO_PILLOW_SUPPORT for internal high-depth sources: preserve their exact
    // native identity through this core-only route.
    image.try_clone_owned()
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn invert<P, S>(
    image: &ImageBuffer<P, Vec<S>>,
) -> Result<ImageBuffer<P, Vec<S>>, PilError>
where
    P: Pixel<Subpixel = S>,
    S: InvertSample,
{
    let mut values = try_buffer_with_capacity(image.as_raw().len())?;
    values.extend(
        image
            .as_raw()
            .iter()
            .copied()
            .map(InvertSample::invert_storage),
    );
    let mut output = ImageBuffer::<P, Vec<S>>::from_raw(image.width(), image.height(), values)
        .ok_or_else(|| PilError::InternalError("invert Chops buffer shape mismatch".into()))?;
    carry_inverted_hidden_lanes(image, &mut output)?;
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn carry_inverted_hidden_lanes<P, S>(
    source: &ImageBuffer<P, Vec<S>>,
    output: &mut ImageBuffer<P, Vec<S>>,
) -> Result<(), PilError>
where
    P: Pixel<Subpixel = S>,
{
    let lanes = source
        .hidden_pixel_lanes()
        .map(|lanes| lanes.try_map_values(|value| !value))
        .transpose()?;
    if output.replace_hidden_pixel_lanes(lanes) {
        Ok(())
    } else {
        Err(PilError::InternalError(
            "invert Chops hidden lane shape mismatch".into(),
        ))
    }
}

// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
/// Preserves an inverted three-band fallback byte when no producer sidecar
/// was present on the source carrier.
pub(crate) fn carry_inverted_lane_fallback(
    source: &DynamicImage,
    output: &mut DynamicImage,
) -> Result<(), PilError> {
    let mode = source.mode();
    if mode.hidden_pixel_lane_count() != Some(1) || source.hidden_pixel_lanes().is_some() {
        return Ok(());
    }
    let pixel_count = (source.width() as usize)
        .checked_mul(source.height() as usize)
        .ok_or_else(|| PilError::InternalError("Chops hidden lane extent overflow".into()))?;
    if pixel_count == 0 {
        return Ok(());
    }
    let fallback =
        crate::compute::pool_cpu::helpers::bytes::hidden_lanes::default_hidden_pixel_lanes(mode, 0)
            .ok_or_else(|| {
                PilError::InternalError("Chops mode omitted its physical-lane fallback".into())
            })?;
    let lanes = HiddenPixelLanes::constant(1, pixel_count, [!fallback[0], 0])
        .ok_or_else(|| PilError::InternalError("Chops inverted lane result was invalid".into()))?;
    if output.mode() != mode || !output.replace_hidden_pixel_lanes(Some(lanes)) {
        return Err(PilError::InternalError(
            "Chops inverted lane output did not match its mode".into(),
        ));
    }
    Ok(())
}

pub(crate) trait InvertSample: Copy {
    // VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
    fn invert_storage(self) -> Self;
}

impl InvertSample for u8 {
    // VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
    fn invert_storage(self) -> Self {
        !self
    }
}

impl InvertSample for u16 {
    // VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
    fn invert_storage(self) -> Self {
        !self
    }
}

impl InvertSample for f32 {
    // VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
    fn invert_storage(self) -> Self {
        Self::from_bits(!self.to_bits())
    }
}
