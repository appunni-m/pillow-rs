//! CPU conversion to Pillow's expanded-byte bilevel representation.

use crate::checked_dims::CheckedDims;
use crate::compute::registry::support::PaletteInput;
use crate::error::PilError;
use crate::pipeline::DitherMethod;
use crate::raster::{DynamicImage, GrayImage};

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
pub(crate) mod avx512f;

/// Declares the typed target-`1` architecture route in an exact source-mode owner.
macro_rules! declare_mode_strategy {
    ($source_type:ty, $default_strategy:path) => {
        // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
        pub(crate) fn execute_binary(
            source: &$source_type,
            dither: Option<&$crate::pipeline::DitherMethod>,
            selection: $crate::compute::registry::support::StrategySelection,
        ) -> Result<$crate::raster::DynamicImage, $crate::error::PilError> {
            match selection.implementation.architecture {
                $crate::compute::Architecture::Default => $default_strategy(source, dither),
                _ => Err($crate::error::PilError::InternalError(
                    "Convert selected an undeclared binary architecture".into(),
                )),
            }
        }
    };
}

pub(crate) use declare_mode_strategy;

/// Declares an exact-mode Convert-to-One owner with a guarded AVX-512F leaf.
macro_rules! declare_mode_strategy_avx512f {
    ($source_type:ty, $default_strategy:path, $avx512f_strategy:path) => {
        // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
        pub(crate) fn execute_binary(
            source: &$source_type,
            dither: Option<&$crate::pipeline::DitherMethod>,
            selection: $crate::compute::registry::support::StrategySelection,
        ) -> Result<$crate::raster::DynamicImage, $crate::error::PilError> {
            match selection.implementation.architecture {
                $crate::compute::Architecture::Default => $default_strategy(source, dither),
                #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
                $crate::compute::Architecture::Avx512F
                    if dither.is_some_and(|method| {
                        matches!(method, $crate::pipeline::DitherMethod::None)
                    }) =>
                {
                    $avx512f_strategy(source, selection)
                }
                _ => Err($crate::error::PilError::InternalError(
                    "Convert selected an ineligible binary architecture".into(),
                )),
            }
        }
    };
}

pub(crate) use declare_mode_strategy_avx512f;

// TODO(pillow-rs#3ptb): generate and freeze the Convert-to-One matrix across
// exact source modes, dither choices, sizes, and architecture requests; run
// target-output checks, allocation-fault contracts, and focused benchmarks.
// TODO(pillow-rs#fvsp): revisit LAB AVX-512F only if its mode-owned conversion
// can show a source-level gain over the cached scalar 33³ tetrahedral LUT path.
// The source crosswalk covers all twenty-two mode owners and their guarded
// executor routes. P/PA palette gathers, RGBa exact-unpremultiply, RGB/YCbCr
// packed-triplet, HSV factor-table, and the five typed high-depth gathers need
// full-call timing before retaining their current minimum-size admission. All
// twenty-two routes still need parity, fallback receipts, native
// compilation/selection, and full-call timing.

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
/// Thresholds indexed palette colors for P/PA-to-One without consulting alpha.
pub(crate) fn palette_indices_to_binary(
    width: u32,
    height: u32,
    indices: impl ExactSizeIterator<Item = u8>,
    palette: PaletteInput<'_>,
) -> Result<DynamicImage, PilError> {
    let dims = CheckedDims::new_allow_empty(width, height, 1)?;
    if indices.len() != dims.total_pixels() {
        return Err(PilError::InternalError(
            "palette binary source did not match its output extent".into(),
        ));
    }
    let mut output = GrayImage::from_raw(width, height, dims.try_alloc_buffer()?)
        .ok_or_else(|| PilError::InternalError("binary output shape mismatch".into()))?;
    // Pillow's p2bit and pa2bit threshold the indexed palette RGB; pa2bit
    // reads the PA index and ignores its per-pixel alpha byte:
    // https://github.com/python-pillow/Pillow/blob/13.0.0/src/libImaging/Convert.c#L803-L817.
    for (destination, index) in output.pixels_mut().zip(indices) {
        let [red, green, blue] =
            crate::compute::pool_cpu::ops::color::helpers::convert::palette::color(index, palette);
        let luminance = 299 * i32::from(red) + 587 * i32::from(green) + 114 * i32::from(blue);
        destination[0] = if luminance >= 128_000 { u8::MAX } else { 0 };
    }
    Ok(DynamicImage::One(output))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
/// Applies the grayscale `1` kernel directly to a mode owner's sample iterator.
pub(crate) fn gray_stream_to_binary(
    width: u32,
    height: u32,
    samples: impl ExactSizeIterator<Item = u8>,
    dither: Option<&DitherMethod>,
) -> Result<DynamicImage, PilError> {
    let dims = CheckedDims::new_allow_empty(width, height, 1)?;
    if samples.len() != dims.total_pixels() {
        return Err(PilError::InternalError(
            "binary grayscale source did not match its output extent".into(),
        ));
    }
    let mut output = GrayImage::from_raw(width, height, dims.try_alloc_buffer()?)
        .ok_or_else(|| PilError::InternalError("binary output shape mismatch".into()))?;
    if no_dither(dither) {
        threshold_samples(width, height, samples, &mut output)?;
    } else {
        diffuse_gray_samples(samples, &mut output)?;
    }
    Ok(DynamicImage::One(output))
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
/// Applies Pillow's direct RGB threshold or device-space diffusion path.
pub(crate) fn rgb_samples_to_binary(
    width: u32,
    height: u32,
    samples: impl ExactSizeIterator<Item = [u8; 3]>,
    dither: Option<&DitherMethod>,
) -> Result<DynamicImage, PilError> {
    let dims = CheckedDims::new_allow_empty(width, height, 1)?;
    if samples.len() != dims.total_pixels() {
        return Err(PilError::InternalError(
            "binary RGB source did not match its output extent".into(),
        ));
    }
    let mut output = GrayImage::from_raw(width, height, dims.try_alloc_buffer()?)
        .ok_or_else(|| PilError::InternalError("binary output shape mismatch".into()))?;
    if no_dither(dither) {
        threshold_rgb_samples(width, height, samples, &mut output)?;
    } else {
        diffuse_rgb_samples(samples, &mut output)?;
    }
    Ok(DynamicImage::One(output))
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn threshold_rgb_samples(
    width: u32,
    height: u32,
    samples: impl ExactSizeIterator<Item = [u8; 3]>,
    output: &mut GrayImage,
) -> Result<(), PilError> {
    let expected = CheckedDims::new_allow_empty(width, height, 1)?.total_pixels();
    if samples.len() != expected {
        return Err(PilError::InternalError(
            "binary RGB source did not match its output extent".into(),
        ));
    }
    // Pillow's rgb2bit path thresholds the unrounded weighted sum. Converting
    // through an L byte first changes boundary pixels:
    // https://github.com/python-pillow/Pillow/blob/13.0.0/src/libImaging/Convert.c#L2513-L2524.
    for (destination, [red, green, blue]) in output.pixels_mut().zip(samples) {
        let luminance = 299 * i32::from(red) + 587 * i32::from(green) + 114 * i32::from(blue);
        destination[0] = if luminance >= 128_000 { u8::MAX } else { 0 };
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn threshold_samples(
    width: u32,
    height: u32,
    samples: impl ExactSizeIterator<Item = u8>,
    output: &mut GrayImage,
) -> Result<(), PilError> {
    let expected = CheckedDims::new_allow_empty(width, height, 1)?.total_pixels();
    if samples.len() != expected {
        return Err(PilError::InternalError(
            "binary grayscale source did not match its output extent".into(),
        ));
    }
    for (destination, sample) in output.pixels_mut().zip(samples) {
        destination[0] = if sample >= 128 { u8::MAX } else { 0 };
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn no_dither(dither: Option<&DitherMethod>) -> bool {
    dither.is_some_and(|method| matches!(method, DitherMethod::None))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
pub(crate) fn clip_luma16_sample(sample: u16) -> u8 {
    sample.min(u16::from(u8::MAX)) as u8
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn diffuse_rgb_samples(
    samples: impl ExactSizeIterator<Item = [u8; 3]>,
    output: &mut GrayImage,
) -> Result<(), PilError> {
    let (width, height) = output.dimensions();
    let width_usize = width as usize;
    let pixel_count = CheckedDims::new_allow_empty(width, height, 1)?.total_pixels();
    if samples.len() != pixel_count {
        return Err(PilError::InternalError(
            "binary RGB source did not match its output extent".into(),
        ));
    }
    let mut samples = samples;
    let mut errors = allocate_diffusion_error_row(width)?;
    for y in 0..height as usize {
        let mut carry = 0i32;
        let mut delayed_five = 0i32;
        let mut delayed_one = 0i32;
        for x in 0..width_usize {
            let [red, green, blue] = samples.next().ok_or_else(|| {
                PilError::InternalError("binary RGB source ended before its output".into())
            })?;
            let r = i32::from(red);
            let g = i32::from(green);
            let b = i32::from(blue);
            let luminance = (299 * r + 587 * g + 114 * b) / 1000;
            let value = (luminance + (carry + errors[x + 1]) / 16).clamp(0, 255);
            let quantized = if value > 128 { 255 } else { 0 };
            output.get_pixel_mut(x as u32, y as u32)[0] = quantized as u8;
            carry = value - quantized;
            let original_error = carry;
            let doubled = carry + carry;
            carry += doubled;
            errors[x] = carry + delayed_five;
            carry += doubled;
            delayed_five = carry + delayed_one;
            delayed_one = original_error;
            carry += doubled;
        }
        errors[width_usize] = delayed_five;
    }
    if samples.next().is_some() {
        return Err(PilError::InternalError(
            "binary RGB source exceeded its output extent".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn diffuse_gray_samples(
    samples: impl ExactSizeIterator<Item = u8>,
    output: &mut GrayImage,
) -> Result<(), PilError> {
    let (width, height) = output.dimensions();
    let width_usize = width as usize;
    let expected_pixels = CheckedDims::new_allow_empty(width, height, 1)?.total_pixels();
    if samples.len() != expected_pixels {
        return Err(PilError::InternalError(
            "binary grayscale source did not match its output extent".into(),
        ));
    }
    let mut samples = samples;
    let mut errors = allocate_diffusion_error_row(width)?;
    for y in 0..height as usize {
        let mut carry = 0i32;
        let mut delayed_five = 0i32;
        let mut delayed_one = 0i32;
        for x in 0..width_usize {
            let sample = samples.next().ok_or_else(|| {
                PilError::InternalError("binary grayscale source ended before its output".into())
            })?;
            let value = (i32::from(sample) + (carry + errors[x + 1]) / 16).clamp(0, 255);
            let quantized = if value > 128 { 255 } else { 0 };
            output.get_pixel_mut(x as u32, y as u32)[0] = quantized as u8;
            carry = value - quantized;
            let original_error = carry;
            let doubled = carry + carry;
            carry += doubled;
            errors[x] = carry + delayed_five;
            carry += doubled;
            delayed_five = carry + delayed_one;
            delayed_one = original_error;
            carry += doubled;
        }
        errors[width_usize] = delayed_five;
    }
    if samples.next().is_some() {
        return Err(PilError::InternalError(
            "binary grayscale source exceeded its output extent".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn allocate_diffusion_error_row(width: u32) -> Result<Vec<i32>, PilError> {
    let error_count = usize::try_from(width)
        .ok()
        .and_then(|width| width.checked_add(1))
        .ok_or_else(|| PilError::MemoryError("binary dither row is too large".into()))?;
    let mut errors = Vec::new();
    errors
        .try_reserve_exact(error_count)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    errors.resize(error_count, 0);
    if errors.capacity() != 0 {
        crate::compute::record_pipeline_allocation(errors.capacity() * std::mem::size_of::<i32>());
    }
    Ok(errors)
}
