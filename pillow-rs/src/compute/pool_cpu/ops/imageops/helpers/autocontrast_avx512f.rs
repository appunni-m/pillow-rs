//! Exact-mode AVX-512F Autocontrast adapters for native byte LUTs.

use crate::compute::pool_cpu::ops::imageops::helpers::histogram;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, RgbImage};

// TODO(pillow-rs#3ptb): verify L/RGB/P output and fault order, selected and
// fallback receipts, native x86 latency, and the LUT admission floor.
// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn apply_exact(
    raw: &[u8],
    width: u32,
    height: u32,
    channels: usize,
    lut: &[u8],
    selection: &StrategySelection,
) -> Result<Vec<u8>, PilError> {
    let channel_count = u8::try_from(channels)
        .map_err(|_| PilError::InternalError("Autocontrast channel count overflowed".into()))?;
    let dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(width, height, channel_count)?;
    if raw.len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "Autocontrast AVX-512F received an ineligible native layout".into(),
        ));
    }
    crate::compute::pool_cpu::helpers::bytes::native_lut::avx512f::apply(
        raw, lut, channels, selection,
    )
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn apply_luma(
    input: &GrayImage,
    lut: &[u8],
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    let (width, height) = input.dimensions();
    if width == 0 || height == 0 {
        crate::compute::record_pipeline_operation_path("native-copy");
        return Ok(DynamicImage::ImageLuma8(input.try_clone_owned()?));
    }
    let bytes = apply_exact(input.as_raw(), width, height, 1, lut, selection)?;
    let output = GrayImage::from_raw(width, height, bytes)
        .ok_or_else(|| PilError::InternalError("Autocontrast L buffer mismatch".into()))?;
    Ok(DynamicImage::ImageLuma8(output))
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn apply_rgb(
    input: &RgbImage,
    lut: &[u8],
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    let (width, height) = input.dimensions();
    if width == 0 || height == 0 {
        crate::compute::record_pipeline_operation_path("native-copy");
        return Ok(DynamicImage::ImageRgb8(input.try_clone_owned()?));
    }
    let bytes = apply_exact(input.as_raw(), width, height, 3, lut, selection)?;
    let output = RgbImage::from_raw(width, height, bytes)
        .ok_or_else(|| PilError::InternalError("Autocontrast RGB buffer mismatch".into()))?;
    Ok(DynamicImage::ImageRgb8(output))
}

// NO_PILLOW_SUPPORT: the direct Rust P strategy transforms palette indices;
// Pillow ImageOps Autocontrast keeps its existing palette-entry behavior.
// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn apply_palette(
    input: &GrayImage,
    lut: &[u8],
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    if lut.len() != 256 {
        return Err(PilError::InternalError(
            "P Autocontrast lookup table must contain 256 entries".into(),
        ));
    }
    let (width, height) = input.dimensions();
    if width == 0 || height == 0 || histogram::lut_is_identity(lut, 1) {
        crate::compute::record_pipeline_operation_path("native-copy");
        return Ok(DynamicImage::ImagePalette8(input.try_clone_owned()?));
    }
    let bytes = apply_exact(input.as_raw(), width, height, 1, lut, selection)?;
    let output = GrayImage::from_raw(width, height, bytes)
        .ok_or_else(|| PilError::InternalError("Autocontrast P buffer mismatch".into()))?;
    Ok(DynamicImage::ImagePalette8(output))
}
