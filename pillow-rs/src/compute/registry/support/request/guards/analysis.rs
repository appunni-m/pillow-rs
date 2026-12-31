//! Materialized input guards for analysis strategies.

use super::super::{GuardAssessment, StrategyInputs};

/// Admit a vector route only when every nonempty row has one complete block.
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn get_projection_vector_row_guard(
    input: StrategyInputs,
    bytes_per_pixel: u8,
    minimum_row_bytes: u8,
) -> GuardAssessment {
    if bytes_per_pixel == 0 || minimum_row_bytes == 0 || input.width == 0 || input.height == 0 {
        return GuardAssessment::Ineligible;
    }
    let Some(row_bytes) = (input.width as usize).checked_mul(usize::from(bytes_per_pixel)) else {
        return GuardAssessment::Ineligible;
    };
    if row_bytes < usize::from(minimum_row_bytes) {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = row_bytes.checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual >= expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}

/// Admit exact four-byte GetBBox rows with one complete dword vector per row.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn get_bbox_dword_avx512f_guard(
    input: StrategyInputs,
    bytes_per_pixel: u8,
    minimum_row_bytes: u8,
) -> GuardAssessment {
    if bytes_per_pixel != 4 || minimum_row_bytes != 64 || input.width == 0 || input.height == 0 {
        return GuardAssessment::Ineligible;
    }
    let Some(row_bytes) = (input.width as usize).checked_mul(usize::from(bytes_per_pixel)) else {
        return GuardAssessment::Ineligible;
    };
    if row_bytes < usize::from(minimum_row_bytes) {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = row_bytes.checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual == expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}

/// Admit exact u16 rows with one full AVX-512F block per row.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn get_bbox_u16_avx512f_guard(
    input: StrategyInputs,
    channels: u8,
    minimum_row_bytes: u8,
) -> GuardAssessment {
    if !matches!(channels, 1 | 2 | 3 | 4)
        || minimum_row_bytes != 64
        || input.width == 0
        || input.height == 0
    {
        return GuardAssessment::Ineligible;
    }
    let Some(row_bytes) = (input.width as usize)
        .checked_mul(usize::from(channels))
        .and_then(|samples| samples.checked_mul(std::mem::size_of::<u16>()))
    else {
        return GuardAssessment::Ineligible;
    };
    if row_bytes < usize::from(minimum_row_bytes) {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = row_bytes.checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual == expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}

/// Admit exact RGB32F/RGBA32F rows with one full AVX-512F block per row.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn get_bbox_f32_avx512f_guard(
    input: StrategyInputs,
    channels: u8,
    minimum_row_bytes: u8,
) -> GuardAssessment {
    let expected_minimum_row_bytes = match channels {
        3 => 48,
        4 => 64,
        _ => return GuardAssessment::Ineligible,
    };
    if minimum_row_bytes != expected_minimum_row_bytes || input.width == 0 || input.height == 0 {
        return GuardAssessment::Ineligible;
    }
    let Some(row_bytes) = (input.width as usize)
        .checked_mul(usize::from(channels))
        .and_then(|samples| samples.checked_mul(std::mem::size_of::<f32>()))
    else {
        return GuardAssessment::Ineligible;
    };
    if row_bytes < usize::from(minimum_row_bytes) {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = row_bytes.checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual == expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}

/// Admit exact two-byte GetBBox rows with one complete AVX-512F block.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn get_bbox_u8_pair_avx512f_guard(
    input: StrategyInputs,
    minimum_row_bytes: u8,
) -> GuardAssessment {
    if minimum_row_bytes != 64 || input.width == 0 || input.height == 0 {
        return GuardAssessment::Ineligible;
    }
    let Some(row_bytes) = (input.width as usize).checked_mul(2) else {
        return GuardAssessment::Ineligible;
    };
    if row_bytes < usize::from(minimum_row_bytes) {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = row_bytes.checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual == expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}

/// Admit exact one- or three-byte GetBBox rows with one complete AVX-512F block.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn get_bbox_byte_pixels_avx512f_guard(
    input: StrategyInputs,
    bytes_per_pixel: u8,
    minimum_row_bytes: u8,
) -> GuardAssessment {
    if !matches!(bytes_per_pixel, 1 | 3)
        || minimum_row_bytes != 64
        || input.width == 0
        || input.height == 0
    {
        return GuardAssessment::Ineligible;
    }
    let Some(row_bytes) = (input.width as usize).checked_mul(usize::from(bytes_per_pixel)) else {
        return GuardAssessment::Ineligible;
    };
    if row_bytes < usize::from(minimum_row_bytes) {
        return GuardAssessment::Ineligible;
    }
    let Some(expected_bytes) = row_bytes.checked_mul(input.height as usize) else {
        return GuardAssessment::Ineligible;
    };
    match input.byte_len {
        Some(actual) if actual == expected_bytes => GuardAssessment::Satisfied,
        Some(_) => GuardAssessment::Ineligible,
        None => GuardAssessment::Deferred,
    }
}
