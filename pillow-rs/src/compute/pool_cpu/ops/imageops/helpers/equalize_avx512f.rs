//! Exact-mode AVX-512F Equalize adapters for L, RGB, and palette-expanded RGB.

use crate::compute::pool_cpu::ops::imageops::helpers::histogram;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, RgbImage};

// TODO(pillow-rs#3ptb): verify L/RGB/P output, fault order, selected and
// fallback receipts, native x86 latency, and the small-image admission floor.
// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
fn apply_bytes(
    raw: &[u8],
    width: u32,
    height: u32,
    channels: usize,
    lut: &[u8],
    selection: &StrategySelection,
) -> Result<Vec<u8>, PilError> {
    let source = histogram::logical_byte_prefix(raw, width, height, channels)
        .ok_or_else(|| PilError::InternalError("histogram native buffer shape mismatch".into()))?;
    let mut output = crate::compute::pool_cpu::helpers::bytes::native_lut::avx512f::apply(
        source, lut, channels, selection,
    )?;
    output
        .try_reserve_exact(raw.len() - source.len())
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    output.extend_from_slice(&raw[source.len()..]);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn apply_luma(
    input: &GrayImage,
    lut: &[u8],
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    let (width, height) = input.dimensions();
    if width == 0 || height == 0 || histogram::lut_is_identity(lut, 1) {
        crate::compute::record_pipeline_operation_path("native-copy");
        return Ok(DynamicImage::ImageLuma8(input.try_clone_owned()?));
    }
    let bytes = apply_bytes(input.as_raw(), width, height, 1, lut, selection)?;
    let output = GrayImage::from_raw(width, height, bytes)
        .ok_or_else(|| PilError::InternalError("histogram L buffer shape mismatch".into()))?;
    Ok(DynamicImage::ImageLuma8(output))
}

// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn apply_rgb(
    input: &RgbImage,
    lut: &[u8],
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    let (width, height) = input.dimensions();
    if width == 0 || height == 0 || histogram::lut_is_identity(lut, 3) {
        crate::compute::record_pipeline_operation_path("native-copy");
        return Ok(DynamicImage::ImageRgb8(input.try_clone_owned()?));
    }
    let bytes = apply_bytes(input.as_raw(), width, height, 3, lut, selection)?;
    let output = RgbImage::from_raw(width, height, bytes)
        .ok_or_else(|| PilError::InternalError("histogram RGB buffer shape mismatch".into()))?;
    Ok(DynamicImage::ImageRgb8(output))
}

// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn apply_rgb_in_place(
    mut input: RgbImage,
    lut: &[u8],
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    if lut.len() != 3 * 256 {
        return Err(PilError::InternalError(
            "P Equalize RGB lookup table shape mismatch".into(),
        ));
    }
    let (width, height) = input.dimensions();
    if width == 0 || height == 0 || histogram::lut_is_identity(lut, 3) {
        crate::compute::record_pipeline_operation_path("native-copy");
        return Ok(DynamicImage::ImageRgb8(input));
    }
    crate::compute::pool_cpu::helpers::bytes::native_lut::avx512f::apply_in_place(
        input.as_mut(),
        lut,
        3,
        selection,
    )?;
    Ok(DynamicImage::ImageRgb8(input))
}
