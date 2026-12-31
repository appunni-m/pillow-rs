//! Materialized input guards for declared implementation strategies.

use super::super::{GuardAssessment, RequestFacts, SecondaryInputFacts, StrategyInputs};
use crate::pipeline::ResampleFilter;
use crate::raster::Mode;

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn thumbnail_i32_stream_guard(input: StrategyInputs) -> GuardAssessment {
    let (width, height, filter, reducing_gap_bits) = match input.request {
        RequestFacts::Thumbnail {
            width,
            height,
            filter,
            reducing_gap_bits,
        } => (width, height, filter, reducing_gap_bits),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    if width == 0 || height == 0 {
        return GuardAssessment::Ineligible;
    }
    let output = (
        width.max(1).min(input.width),
        height.max(1).min(input.height),
    );
    let reducing_gap = reducing_gap_bits.map(f64::from_bits);
    let Ok(factors) = crate::compute::helpers::resampling::thumbnail::reduce_factors_with_gap(
        (input.width, input.height),
        output,
        reducing_gap,
    ) else {
        return GuardAssessment::Ineligible;
    };
    if matches!(filter, ResampleFilter::Nearest)
        || factors != (2, 2)
        || !crate::compute::helpers::resampling::thumbnail::uses_even_two_by_two_reduction(
            (input.width, input.height),
            output,
            filter,
        )
    {
        return GuardAssessment::Ineligible;
    }
    let source_layout = checked_native_bytes_guard(input, 4);
    if !matches!(source_layout, GuardAssessment::Satisfied) {
        return source_layout;
    }
    if crate::checked_dims::CheckedDims::new(output.0, output.1, 4).is_err() {
        GuardAssessment::Ineligible
    } else {
        GuardAssessment::Satisfied
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn thumbnail_i32_avx512f_guard(input: StrategyInputs) -> GuardAssessment {
    match thumbnail_i32_stream_guard(input) {
        GuardAssessment::Satisfied
            if input.width >= 32
                && input.width.is_multiple_of(2)
                && input.height.is_multiple_of(2) =>
        {
            GuardAssessment::Satisfied
        }
        GuardAssessment::Satisfied => GuardAssessment::Ineligible,
        other => other,
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn reduce_f32_vector_guard(input: StrategyInputs, lanes: u8) -> GuardAssessment {
    reduce_32bit_vector_guard(input, lanes)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn reduce_i32_vector_guard(input: StrategyInputs, lanes: u8) -> GuardAssessment {
    reduce_32bit_vector_guard(input, lanes)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn reduce_32bit_vector_guard(input: StrategyInputs, lanes: u8) -> GuardAssessment {
    let (x_factor, y_factor) = match input.request {
        RequestFacts::Reduce { x_factor, y_factor } => (x_factor, y_factor),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    if x_factor != 2
        || y_factor != 2
        || !input.width.is_multiple_of(2)
        || !input.height.is_multiple_of(2)
        || !(input.width / 2).is_multiple_of(u32::from(lanes))
    {
        return GuardAssessment::Ineligible;
    }
    let source = checked_native_bytes_guard(input, 4);
    if !matches!(source, GuardAssessment::Satisfied) {
        return source;
    }
    let output_width = input.width.div_ceil(x_factor);
    let output_height = input.height.div_ceil(y_factor);
    match crate::checked_dims::CheckedDims::new(output_width, output_height, 4) {
        Ok(output) if output.total_bytes() > 0 => GuardAssessment::Satisfied,
        _ => GuardAssessment::Ineligible,
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn brightness_vector_guard(input: StrategyInputs, channels: u8) -> GuardAssessment {
    let factor_bits = match input.request {
        RequestFacts::Brightness { factor_bits } => factor_bits,
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let expected = input
        .width
        .checked_mul(input.height)
        .and_then(|pixels| pixels.checked_mul(u32::from(channels)))
        .and_then(|bytes| usize::try_from(bytes).ok());
    let factor = f64::from_bits(factor_bits);
    // Pillow Blend narrows this value to C float before applying byte lanes.
    if !factor.is_finite() || !(factor as f32).is_finite() {
        return GuardAssessment::Ineligible;
    }
    match (expected, input.byte_len) {
        (Some(expected), Some(actual)) if expected != 0 && actual == expected => {
            GuardAssessment::Satisfied
        }
        (Some(_), None) => GuardAssessment::Deferred,
        _ => GuardAssessment::Ineligible,
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn contrast_vector_guard(input: StrategyInputs, channels: u8) -> GuardAssessment {
    let factor_bits = match input.request {
        RequestFacts::Contrast { factor_bits } => factor_bits,
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let factor = f64::from_bits(factor_bits);
    if !factor.is_finite() || !(factor as f32).is_finite() {
        return GuardAssessment::Ineligible;
    }
    let expected = input
        .width
        .checked_mul(input.height)
        .and_then(|pixels| pixels.checked_mul(u32::from(channels)))
        .and_then(|bytes| usize::try_from(bytes).ok());
    match (expected, input.byte_len) {
        (Some(expected), Some(actual)) if expected >= 8 && actual == expected => {
            GuardAssessment::Satisfied
        }
        (Some(_), None) => GuardAssessment::Deferred,
        _ => GuardAssessment::Ineligible,
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn contrast_avx512f_guard(input: StrategyInputs, channels: u8) -> GuardAssessment {
    match contrast_vector_guard(input, channels) {
        GuardAssessment::Satisfied if input.byte_len.is_some_and(|length| length >= 16) => {
            GuardAssessment::Satisfied
        }
        GuardAssessment::Satisfied => GuardAssessment::Ineligible,
        other => other,
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn sharpness_vector_guard(input: StrategyInputs, channels: u8) -> GuardAssessment {
    let factor_bits = match input.request {
        RequestFacts::Sharpness { factor_bits } => factor_bits,
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let factor = f64::from_bits(factor_bits);
    if !factor.is_finite() || factor == 1.0 || input.width < 3 || input.height < 3 {
        return GuardAssessment::Ineligible;
    }
    let expected = input
        .width
        .checked_mul(input.height)
        .and_then(|pixels| pixels.checked_mul(u32::from(channels)))
        .and_then(|bytes| usize::try_from(bytes).ok());
    match (expected, input.byte_len) {
        (Some(expected), Some(actual)) if expected != 0 && actual == expected => {
            GuardAssessment::Satisfied
        }
        (Some(_), None) => GuardAssessment::Deferred,
        _ => GuardAssessment::Ineligible,
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn sharpness_avx512f_guard(
    input: StrategyInputs,
    channels: u8,
    minimum_width: u32,
) -> GuardAssessment {
    let factor_bits = match input.request {
        RequestFacts::Sharpness { factor_bits } => factor_bits,
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let factor = f64::from_bits(factor_bits);
    if channels == 0
        || minimum_width == 0
        || !factor.is_finite()
        || factor == 1.0
        || input.width < minimum_width
        || input.height < 3
    {
        return GuardAssessment::Ineligible;
    }
    let expected = input
        .width
        .checked_mul(input.height)
        .and_then(|pixels| pixels.checked_mul(u32::from(channels)))
        .and_then(|bytes| usize::try_from(bytes).ok());
    match (expected, input.byte_len) {
        (Some(expected), Some(actual)) if actual == expected => GuardAssessment::Satisfied,
        (Some(_), None) => GuardAssessment::Deferred,
        _ => GuardAssessment::Ineligible,
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn color_saturation_vector_guard(
    input: StrategyInputs,
    channels: u8,
) -> GuardAssessment {
    let factor_bits = match input.request {
        RequestFacts::ColorSaturation { factor_bits } => factor_bits,
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let factor = f64::from_bits(factor_bits);
    if !factor.is_finite() || !(factor as f32).is_finite() {
        return GuardAssessment::Ineligible;
    }
    let expected = input
        .width
        .checked_mul(input.height)
        .and_then(|pixels| pixels.checked_mul(u32::from(channels)))
        .and_then(|bytes| usize::try_from(bytes).ok());
    match (expected, input.byte_len) {
        (Some(expected), Some(actual)) if expected >= 8 && actual == expected => {
            GuardAssessment::Satisfied
        }
        (Some(_), None) => GuardAssessment::Deferred,
        _ => GuardAssessment::Ineligible,
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn color_saturation_avx512f_guard(
    input: StrategyInputs,
    channels: u8,
) -> GuardAssessment {
    match color_saturation_vector_guard(input, channels) {
        GuardAssessment::Satisfied if input.byte_len.is_some_and(|length| length >= 16) => {
            GuardAssessment::Satisfied
        }
        GuardAssessment::Satisfied => GuardAssessment::Ineligible,
        other => other,
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
// Scope: equal-dimension byte-vector Chops require matching native byte layouts.
pub(crate) fn chops_equal_dimensions_guard(input: StrategyInputs, channels: u8) -> GuardAssessment {
    match input.request {
        RequestFacts::ChopsBinary { other, .. }
            if input.width == other.width && input.height == other.height =>
        {
            // Chops applies raw per-byte arithmetic to compatible layouts;
            // three-band LAB uses the same RgbImage carrier as RGB/YCbCr/HSV.
            chops_native_bytes_guard(input, other, channels)
        }
        RequestFacts::Unspecified => GuardAssessment::Deferred,
        _ => GuardAssessment::Ineligible,
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
// Scope: ChopsAdd/Sub vector eligibility checks shape, finite parameters, and row threshold.
pub(crate) fn chops_add_subtract_guard(input: StrategyInputs, channels: u8) -> GuardAssessment {
    let (other, scale_bits, offset_bits) = match input.request {
        RequestFacts::ChopsBinary {
            other,
            affine_scale_bits: Some(scale_bits),
            affine_offset_bits: Some(offset_bits),
        } => (other, scale_bits, offset_bits),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    if input.width != other.width || input.height != other.height {
        return GuardAssessment::Ineligible;
    }
    let scale = f64::from_bits(scale_bits);
    let offset = f64::from_bits(offset_bits);
    let row_bytes = input.width.checked_mul(u32::from(channels));
    if !scale.is_finite() || !offset.is_finite() {
        return GuardAssessment::Ineligible;
    }
    if scale == 1.0 && offset == 0.0 {
        return chops_native_bytes_guard(input, other, channels);
    }
    if input.width == 0 || input.height == 0 {
        return chops_native_bytes_guard(input, other, channels);
    }
    if !row_bytes.is_some_and(|bytes| bytes >= 8) {
        return GuardAssessment::Ineligible;
    }
    chops_native_bytes_guard(input, other, channels)
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) fn chops_offset_native_bytes_guard(
    input: StrategyInputs,
    channels: u8,
) -> GuardAssessment {
    // Preserve the archived capability check's checked-u32 shape arithmetic.
    // On very large images it deliberately fell back when the byte count did
    // not fit u32, even if the host's usize could represent the allocation.
    let expected = input
        .width
        .checked_mul(u32::from(channels))
        .and_then(|row_bytes| row_bytes.checked_mul(input.height));
    match (expected, input.byte_len) {
        (None, _) => GuardAssessment::Ineligible,
        (Some(_), None) => GuardAssessment::Deferred,
        (Some(0), Some(0)) => GuardAssessment::Satisfied,
        (Some(expected), Some(actual))
            if expected >= 16 && usize::try_from(expected).ok() == Some(actual) =>
        {
            GuardAssessment::Satisfied
        }
        _ => GuardAssessment::Ineligible,
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn chops_offset_avx512f_bytes_guard(
    input: StrategyInputs,
    channels: u8,
) -> GuardAssessment {
    let expected = input
        .width
        .checked_mul(u32::from(channels))
        .and_then(|row_bytes| row_bytes.checked_mul(input.height));
    match (expected, input.byte_len) {
        (None, _) => GuardAssessment::Ineligible,
        (Some(_), None) => GuardAssessment::Deferred,
        (Some(expected), Some(actual))
            if channels > 0
                && input
                    .width
                    .checked_mul(u32::from(channels))
                    .is_some_and(|row| row >= 128)
                && input.height > 0
                && usize::try_from(expected).ok() == Some(actual) =>
        {
            GuardAssessment::Satisfied
        }
        _ => GuardAssessment::Ineligible,
    }
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) fn chops_offset_native_i16_guard(input: StrategyInputs) -> GuardAssessment {
    // Match the archived I;16 capability predicate's checked-u32 byte count.
    // The row-wise typed SIMD kernel needs a complete 8-sample row block,
    // except that an empty image is a valid no-op. Narrow rows use the exact
    // mode's serial Default strategy regardless of total image height.
    let expected = input
        .width
        .checked_mul(input.height)
        .and_then(|pixels| pixels.checked_mul(2));
    match (expected, input.byte_len) {
        (None, _) => GuardAssessment::Ineligible,
        (Some(_), None) => GuardAssessment::Deferred,
        (Some(0), Some(0)) => GuardAssessment::Satisfied,
        (Some(expected), Some(actual))
            if input.width >= 8
                && expected >= 16
                && usize::try_from(expected).ok() == Some(actual) =>
        {
            GuardAssessment::Satisfied
        }
        _ => GuardAssessment::Ineligible,
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn chops_offset_avx512f_i16_guard(input: StrategyInputs) -> GuardAssessment {
    let expected = input
        .width
        .checked_mul(input.height)
        .and_then(|pixels| pixels.checked_mul(2));
    match (expected, input.byte_len) {
        (None, _) => GuardAssessment::Ineligible,
        (Some(_), None) => GuardAssessment::Deferred,
        (Some(expected), Some(actual))
            if input.width >= 64
                && input.height > 0
                && usize::try_from(expected).ok() == Some(actual) =>
        {
            GuardAssessment::Satisfied
        }
        _ => GuardAssessment::Ineligible,
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
// Scope: byte Chops architecture guards admit matching native carrier extents.
fn chops_native_bytes_guard(
    input: StrategyInputs,
    other: SecondaryInputFacts,
    channels: u8,
) -> GuardAssessment {
    let primary = native_bytes_guard(input, channels);
    if !matches!(primary, GuardAssessment::Satisfied) {
        return primary;
    }
    let expected = (other.width as usize)
        .checked_mul(other.height as usize)
        .and_then(|pixels| pixels.checked_mul(usize::from(channels)));
    match (expected, other.byte_len) {
        (None, _) => GuardAssessment::Ineligible,
        (Some(_), None) => GuardAssessment::Deferred,
        (Some(expected), Some(actual)) if actual == expected => GuardAssessment::Satisfied,
        (Some(_), Some(_)) => GuardAssessment::Ineligible,
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn convert_target_guard(
    input: StrategyInputs,
    target: Mode,
    nonempty: bool,
) -> GuardAssessment {
    match input.request {
        RequestFacts::ConvertTarget { target_mode, .. }
        | RequestFacts::ConvertMatrix { target_mode, .. }
            if target_mode == target =>
        {
            if !nonempty
                || (input.width as usize)
                    .checked_mul(input.height as usize)
                    .is_some_and(|pixels| pixels > 0)
            {
                GuardAssessment::Satisfied
            } else {
                GuardAssessment::Ineligible
            }
        }
        RequestFacts::Unspecified => GuardAssessment::Deferred,
        _ => GuardAssessment::Ineligible,
    }
}

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
pub(crate) fn convert_target_pixels_avx512f_guard(
    input: StrategyInputs,
    target: Mode,
    source_bytes_per_pixel: u8,
    minimum_pixels: usize,
) -> GuardAssessment {
    let RequestFacts::ConvertTarget { target_mode, .. } = input.request else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    if target_mode != target || source_bytes_per_pixel == 0 || minimum_pixels == 0 {
        return GuardAssessment::Ineligible;
    }
    let Some(pixels) = (input.width as usize).checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    if pixels < minimum_pixels {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = pixels.checked_mul(usize::from(source_bytes_per_pixel)) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual == expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn convert_binary_avx512f_guard(
    input: StrategyInputs,
    source_bytes_per_pixel: u8,
) -> GuardAssessment {
    let RequestFacts::ConvertTarget {
        target_mode: Mode::One,
        no_dither: true,
        ..
    } = input.request
    else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    if !matches!(source_bytes_per_pixel, 1 | 2 | 3 | 4 | 6 | 8 | 12 | 16) {
        return GuardAssessment::Ineligible;
    }
    let Some(pixels) = (input.width as usize).checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    if pixels < 16 {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = pixels.checked_mul(usize::from(source_bytes_per_pixel)) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual == expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn convert_f32_byte_projection_avx512f_guard(
    input: StrategyInputs,
    target: Mode,
) -> GuardAssessment {
    let RequestFacts::ConvertTarget { target_mode, .. } = input.request else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    if target_mode != target
        || !matches!(
            target,
            Mode::ImageLuma8
                | Mode::ImagePalette8
                | Mode::ImageRgb8
                | Mode::ImageYCbCr8
                | Mode::ImageHsv8
        )
    {
        return GuardAssessment::Ineligible;
    }
    let Some(pixels) = (input.width as usize).checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    if pixels < 16 {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = pixels.checked_mul(4) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual == expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn convert_f32_lab_avx512f_guard(input: StrategyInputs) -> GuardAssessment {
    let RequestFacts::ConvertTarget { target_mode, .. } = input.request else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    if target_mode != Mode::ImageLab8 {
        return GuardAssessment::Ineligible;
    }
    let Some(pixels) = (input.width as usize).checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    if pixels < 16 {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = pixels.checked_mul(4) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual == expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn convert_f32_packed16_avx512f_guard(
    input: StrategyInputs,
    target: Mode,
) -> GuardAssessment {
    let RequestFacts::ConvertTarget { target_mode, .. } = input.request else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    if target_mode != target
        || !matches!(
            target,
            Mode::ImageI16
                | Mode::ImageI16L
                | Mode::ImageI16B
                | Mode::ImageI16N
                | Mode::ImageLumaA8
                | Mode::ImagePaletteAlpha8
        )
    {
        return GuardAssessment::Ineligible;
    }
    let Some(pixels) = (input.width as usize).checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    if pixels < 16 {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = pixels.checked_mul(4) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual == expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn convert_i16_avx512f_guard(input: StrategyInputs, target: Mode) -> GuardAssessment {
    let RequestFacts::ConvertTarget { target_mode, .. } = input.request else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    if target_mode != target
        || !matches!(
            target,
            Mode::ImageLuma8
                | Mode::ImageLumaA8
                | Mode::ImageRgb8
                | Mode::ImageRgba8
                | Mode::ImageRgbx8
                | Mode::ImageCmyk8
                | Mode::ImageYCbCr8
                | Mode::ImageHsv8
                | Mode::ImageI32
                | Mode::ImageF32
                | Mode::ImagePalette8
                | Mode::ImagePaletteAlpha8
                | Mode::ImageI16
                | Mode::ImageI16L
                | Mode::ImageI16B
                | Mode::ImageI16N
        )
    {
        return GuardAssessment::Ineligible;
    }
    let Some(pixels) = (input.width as usize).checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    if pixels < 16 {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = pixels.checked_mul(2) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual == expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn convert_four_byte_avx512f_guard(
    input: StrategyInputs,
    target: Mode,
    source_bytes_per_pixel: u8,
) -> GuardAssessment {
    let RequestFacts::ConvertTarget { target_mode, .. } = input.request else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    if target_mode != target || source_bytes_per_pixel == 0 {
        return GuardAssessment::Ineligible;
    }
    let Some(pixels) = (input.width as usize).checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    if pixels < 16 {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = pixels.checked_mul(usize::from(source_bytes_per_pixel)) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual == expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn convert_rgb24_avx512f_guard(input: StrategyInputs, target: Mode) -> GuardAssessment {
    let RequestFacts::ConvertTarget { target_mode, .. } = input.request else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    if target_mode != target
        || !matches!(
            target,
            Mode::ImageLuma8
                | Mode::ImageLumaA8
                | Mode::ImageLaPremultiplied8
                | Mode::ImageHsv8
                | Mode::ImageRgb8
                | Mode::ImageI16
                | Mode::ImageI16L
                | Mode::ImageI16B
                | Mode::ImageI16N
                | Mode::ImageYCbCr8
        )
    {
        return GuardAssessment::Ineligible;
    }
    let Some(pixels) = (input.width as usize).checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    if pixels < 16 {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = pixels.checked_mul(3) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual == expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn transform_byte_kernels_guard(
    input: StrategyInputs,
    channels: u8,
    minimum_output_width: u32,
    affine_nearest: bool,
    affine_bilinear: bool,
    projective_nearest: bool,
) -> GuardAssessment {
    if !(1..=4).contains(&channels) {
        return GuardAssessment::Ineligible;
    }
    let facts = match input.request {
        RequestFacts::Transform { .. } => input.request,
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let RequestFacts::Transform {
        method,
        data_len,
        filter,
        coefficients_finite,
        output_width,
        output_height,
        ..
    } = facts
    else {
        return GuardAssessment::Ineligible;
    };
    let supported_request = match method {
        0 if filter == crate::pipeline::ResampleFilter::Nearest => affine_nearest && data_len == 6,
        0 if filter == crate::pipeline::ResampleFilter::Bilinear => {
            affine_bilinear && data_len == 6 && input.width != 0 && input.height != 0
        }
        1 | 2 if filter == crate::pipeline::ResampleFilter::Nearest => {
            projective_nearest && data_len == 8 && input.width != 0 && input.height != 0
        }
        _ => false,
    };
    if !supported_request
        || !coefficients_finite
        || output_width == 0
        || output_width < minimum_output_width
        || output_height == 0
        || crate::checked_dims::CheckedDims::new(output_width, output_height, channels).is_err()
    {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, channels)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn transform_i16_affine_guard(
    input: StrategyInputs,
    nearest: bool,
    bilinear: bool,
) -> GuardAssessment {
    let facts = match input.request {
        RequestFacts::Transform { .. } => input.request,
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let RequestFacts::Transform {
        method,
        data_len,
        filter,
        coefficients_finite,
        output_width,
        output_height,
        ..
    } = facts
    else {
        return GuardAssessment::Ineligible;
    };
    let supported_filter = match filter {
        crate::pipeline::ResampleFilter::Nearest => nearest,
        crate::pipeline::ResampleFilter::Bilinear => bilinear,
        _ => false,
    };
    if method != 0
        || data_len != 6
        || !supported_filter
        || !coefficients_finite
        || input.width == 0
        || input.height == 0
        || output_width == 0
        || output_height == 0
        || crate::checked_dims::CheckedDims::new(input.width, input.height, 2).is_err()
        || crate::checked_dims::CheckedDims::new(output_width, output_height, 2).is_err()
    {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, 2)
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) fn native_bytes_guard(input: StrategyInputs, channels: u8) -> GuardAssessment {
    let expected = (input.width as usize)
        .checked_mul(input.height as usize)
        .and_then(|pixels| pixels.checked_mul(usize::from(channels)));
    exact_byte_layout(input.byte_len, expected)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn checked_native_bytes_guard(input: StrategyInputs, channels: u8) -> GuardAssessment {
    let expected = crate::checked_dims::CheckedDims::new(input.width, input.height, channels)
        .ok()
        .map(|dims| dims.total_bytes());
    exact_byte_layout(input.byte_len, expected)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn get_extrema_i32_avx512f_guard(input: StrategyInputs) -> GuardAssessment {
    match checked_native_bytes_guard(input, 4) {
        GuardAssessment::Satisfied if input.byte_len.is_some_and(|length| length >= 64) => {
            GuardAssessment::Satisfied
        }
        GuardAssessment::Satisfied => GuardAssessment::Ineligible,
        other => other,
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn exact_byte_layout(byte_len: Option<usize>, expected: Option<usize>) -> GuardAssessment {
    match (expected, byte_len) {
        (None, _) => GuardAssessment::Ineligible,
        (Some(_), None) => GuardAssessment::Deferred,
        (Some(expected), Some(actual)) if expected == actual => GuardAssessment::Satisfied,
        (Some(_), Some(_)) => GuardAssessment::Ineligible,
    }
}
