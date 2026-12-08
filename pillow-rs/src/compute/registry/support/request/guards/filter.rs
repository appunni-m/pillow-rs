//! Filter-specific input guards for declared CPU strategies.

use super::super::{GuardAssessment, RequestFacts, StrategyGuard, StrategyInputs};
use super::core::checked_native_bytes_guard;

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter3x3_native_bytes_vectorizable_guard(
    input: StrategyInputs,
    channels: u8,
) -> GuardAssessment {
    if !(1..=4).contains(&channels) {
        return GuardAssessment::Ineligible;
    }
    let layout = StrategyGuard::CheckedNativeBytes { channels }.assess(input);
    if !matches!(layout, GuardAssessment::Satisfied) {
        return layout;
    }
    let (kernel_bits, scale_bits) = match input.request {
        RequestFacts::Filter3x3 {
            kernel_bits,
            scale_bits,
            ..
        } => (kernel_bits, scale_bits),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let scale = f32::from_bits(scale_bits);
    if input.width == 0
        || input.height == 0
        || !scale.is_finite()
        || scale == 0.0
        || kernel_bits
            .iter()
            .any(|bits| !f32::from_bits(*bits).is_finite())
    {
        GuardAssessment::Ineligible
    } else {
        GuardAssessment::Satisfied
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter5x5_native_bytes_vectorizable_guard(
    input: StrategyInputs,
    channels: u8,
) -> GuardAssessment {
    if !(1..=4).contains(&channels) {
        return GuardAssessment::Ineligible;
    }
    let (kernel_bits, scale_bits) = match input.request {
        RequestFacts::Filter5x5 {
            kernel_bits,
            scale_bits,
            ..
        } => (kernel_bits, scale_bits),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let layout = StrategyGuard::CheckedNativeBytes { channels }.assess(input);
    if !matches!(layout, GuardAssessment::Satisfied) {
        return layout;
    }
    let scale = f32::from_bits(scale_bits);
    let valid_parameters = scale.is_finite()
        && scale != 0.0
        && kernel_bits
            .iter()
            .all(|bits| f32::from_bits(*bits).is_finite());
    if input.width == 0 || input.height == 0 || !valid_parameters {
        GuardAssessment::Ineligible
    } else {
        GuardAssessment::Satisfied
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn filter5x5_i32_binomial_fma_guard(input: StrategyInputs) -> GuardAssessment {
    let (kernel_bits, scale_bits, offset_bits) = match input.request {
        RequestFacts::Filter5x5 {
            kernel_bits,
            scale_bits,
            offset_bits,
        } => (kernel_bits, scale_bits, offset_bits),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let scale = f32::from_bits(scale_bits);
    if !scale.is_finite() || scale == 0.0 || f32::from_bits(offset_bits) != 0.0 {
        return GuardAssessment::Ineligible;
    }
    let layout = checked_native_bytes_guard(input, 4);
    if !matches!(layout, GuardAssessment::Satisfied) {
        return layout;
    }
    if input.width == 0 || input.height == 0 {
        return GuardAssessment::Ineligible;
    }

    let factors = [1.0f32, 4.0, 6.0, 4.0, 1.0];
    let exact_binomial = kernel_bits.iter().enumerate().all(|(index, bits)| {
        let coefficient = f32::from_bits(*bits);
        if !coefficient.is_finite() {
            return false;
        }
        let normalized = coefficient / scale;
        let expected = factors[index % 5] * factors[index / 5] / 256.0;
        normalized.to_bits() == expected.to_bits()
    });
    if exact_binomial {
        GuardAssessment::Satisfied
    } else {
        GuardAssessment::Ineligible
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter5x5_i32_vectorizable_guard(input: StrategyInputs) -> GuardAssessment {
    let (kernel_bits, scale_bits) = match input.request {
        RequestFacts::Filter5x5 {
            kernel_bits,
            scale_bits,
            ..
        } => (kernel_bits, scale_bits),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let layout = checked_native_bytes_guard(input, 4);
    if !matches!(layout, GuardAssessment::Satisfied) {
        return layout;
    }
    let scale = f32::from_bits(scale_bits);
    let valid_parameters = scale.is_finite()
        && scale != 0.0
        && kernel_bits
            .iter()
            .all(|bits| f32::from_bits(*bits).is_finite());
    if input.width != 0 && input.height != 0 && valid_parameters {
        GuardAssessment::Satisfied
    } else {
        GuardAssessment::Ineligible
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter_native_byte_blur_guard(
    input: StrategyInputs,
    channels: u8,
) -> GuardAssessment {
    if !(1..=4).contains(&channels) || input.width == 0 || input.height == 0 {
        return GuardAssessment::Ineligible;
    }
    let (active_blur, identity_copy) = match input.request {
        RequestFacts::GaussianBlur { sigma_bits } => {
            let sigma = f32::from_bits(sigma_bits);
            if !sigma.is_finite() {
                (false, false)
            } else if sigma == 0.0 {
                (false, true)
            } else {
                let radius =
                    crate::compute::helpers::filters::gaussian_blur_three_pass_radius(sigma.abs());
                (radius.is_finite() && radius > 0.0, false)
            }
        }
        RequestFacts::BoxBlur { radius } => (radius != 0, radius == 0),
        RequestFacts::BoxBlurXY {
            radius_x_bits,
            radius_y_bits,
            passes,
        } => {
            let radius_x = f32::from_bits(radius_x_bits);
            let radius_y = f32::from_bits(radius_y_bits);
            let valid = passes != 0
                && radius_x.is_finite()
                && radius_y.is_finite()
                && radius_x >= 0.0
                && radius_y >= 0.0;
            (
                valid && (radius_x != 0.0 || radius_y != 0.0),
                valid && radius_x == 0.0 && radius_y == 0.0,
            )
        }
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let identity_copy_is_vectorizable = (input.width as usize)
        .checked_mul(input.height as usize)
        .and_then(|pixels| pixels.checked_mul(usize::from(channels)))
        .is_some_and(|bytes| bytes >= 16);
    if !active_blur && !(identity_copy && identity_copy_is_vectorizable) {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, channels)
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter_rgba_gaussian_blur_radius_seven_guard(
    input: StrategyInputs,
) -> GuardAssessment {
    let sigma = match input.request {
        RequestFacts::GaussianBlur { sigma_bits } => f32::from_bits(sigma_bits).abs(),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let radius = crate::compute::helpers::filters::gaussian_blur_three_pass_radius(sigma);
    if !sigma.is_finite()
        || sigma == 0.0
        || !(7.0..8.0).contains(&radius)
        || input.width == 0
        || input.height == 0
    {
        return GuardAssessment::Ineligible;
    }
    let (_, _, fractional_weight) =
        crate::compute::helpers::filters::gaussian_blur_box_parameters(sigma);
    // The archived RGBA radius-seven fast path excludes integral weights.
    if fractional_weight == 0 {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, 4)
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter_rgba_gaussian_blur_radius_seven_avx512f_guard(
    input: StrategyInputs,
) -> GuardAssessment {
    let eligibility = filter_rgba_gaussian_blur_radius_seven_guard(input);
    if !matches!(eligibility, GuardAssessment::Satisfied) {
        return eligibility;
    }
    if input.width < 32 || input.height < 32 {
        return GuardAssessment::Ineligible;
    }
    GuardAssessment::Satisfied
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter_luma_rank_window_guard(input: StrategyInputs) -> GuardAssessment {
    let (size, rank) = match input.request {
        RequestFacts::FilterWindow { size, rank, .. } => (size, rank),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let area = u64::from(size) * u64::from(size);
    if size == 0
        || size.is_multiple_of(2)
        || size > 15
        || input.width == 0
        || input.height == 0
        || rank.is_some_and(|rank| u64::from(rank) >= area)
    {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, 1)
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter_native_byte_extrema_guard(
    input: StrategyInputs,
    channels: u8,
) -> GuardAssessment {
    if !(1..=4).contains(&channels) {
        return GuardAssessment::Ineligible;
    }
    let size = match input.request {
        RequestFacts::FilterWindow { size, .. } => size,
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    if size == 0 || size.is_multiple_of(2) || input.width == 0 || input.height == 0 {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, channels)
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter_native_byte_rank_window_guard(
    input: StrategyInputs,
    channels: u8,
) -> GuardAssessment {
    if !(1..=4).contains(&channels) {
        return GuardAssessment::Ineligible;
    }
    let (size, rank) = match input.request {
        RequestFacts::FilterWindow { size, rank, .. } => (size, rank),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let area = u64::from(size) * u64::from(size);
    if size == 0
        || size.is_multiple_of(2)
        || size > 15
        || input.width == 0
        || input.height == 0
        || rank.is_some_and(|rank| u64::from(rank) >= area)
    {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, channels)
}

// VERIFY: source=reviewed@2026-12-05; parity=pass@migration-parity-de042d8a4480460c8d2be1f284c38af6; benchmark=pending
pub(crate) fn filter_f32_rank_window_guard(
    input: StrategyInputs,
    max_size: u32,
) -> GuardAssessment {
    let (size, rank, compatibility) = match input.request {
        RequestFacts::FilterWindow {
            size,
            rank,
            f32_rank_compatibility,
        } => (size, rank, f32_rank_compatibility),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    if size == 0
        || size % 2 == 0
        || size > max_size
        || input.width == 0
        || input.height == 0
        || rank.is_some_and(|rank| u64::from(rank) >= u64::from(size) * u64::from(size))
    {
        return GuardAssessment::Ineligible;
    }
    match checked_native_bytes_guard(input, 4) {
        GuardAssessment::Satisfied => match compatibility {
            Some(super::super::F32RankCompatibility::VectorOrdering) => GuardAssessment::Satisfied,
            Some(super::super::F32RankCompatibility::DefaultComparator) => {
                GuardAssessment::Ineligible
            }
            None => GuardAssessment::Deferred,
        },
        other => other,
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter_f32_avx512_rank_window_guard(
    input: StrategyInputs,
    max_size: u32,
    minimum_width: u32,
    max_pixels: u64,
) -> GuardAssessment {
    let rank_window = filter_f32_rank_window_guard(input, max_size);
    if !matches!(rank_window, GuardAssessment::Satisfied) {
        return rank_window;
    }
    let size = match input.request {
        RequestFacts::FilterWindow { size, .. } => size,
        _ => return GuardAssessment::Ineligible,
    };
    let pixels = u64::from(input.width) * u64::from(input.height);
    if size == 1 || input.width < minimum_width || pixels > max_pixels {
        GuardAssessment::Ineligible
    } else {
        GuardAssessment::Satisfied
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter_i32_avx512_rank_window_guard(
    input: StrategyInputs,
    max_size: u32,
    minimum_width: u32,
    max_pixels: u64,
) -> GuardAssessment {
    let (size, rank) = match input.request {
        RequestFacts::FilterWindow { size, rank, .. } => (size, rank),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    if size == 0
        || size == 1
        || size % 2 == 0
        || size > max_size
        || input.width < minimum_width
        || input.height == 0
        || rank.is_some_and(|rank| u64::from(rank) >= u64::from(size) * u64::from(size))
    {
        return GuardAssessment::Ineligible;
    }
    match checked_native_bytes_guard(input, 4) {
        GuardAssessment::Satisfied => {
            if u64::from(input.width) * u64::from(input.height) <= max_pixels {
                GuardAssessment::Satisfied
            } else {
                GuardAssessment::Ineligible
            }
        }
        other => other,
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter_unsharp_rgb150_guard(input: StrategyInputs) -> GuardAssessment {
    match input.request {
        RequestFacts::UnsharpMask { percent: 150, .. } => (),
        RequestFacts::UnsharpMask { .. } => return GuardAssessment::Ineligible,
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    }
    if input.width == 0 || input.height == 0 {
        return GuardAssessment::Ineligible;
    }
    match checked_native_bytes_guard(input, 3) {
        GuardAssessment::Satisfied if input.byte_len.is_some_and(|length| length >= 16) => {
            GuardAssessment::Satisfied
        }
        GuardAssessment::Satisfied => GuardAssessment::Ineligible,
        other => other,
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter3x3_i32_vectorizable_guard(
    input: StrategyInputs,
    channels: u8,
) -> GuardAssessment {
    let (kernel_bits, scale_bits) = match input.request {
        RequestFacts::Filter3x3 {
            kernel_bits,
            scale_bits,
            ..
        } => (kernel_bits, scale_bits),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let layout = StrategyGuard::CheckedNativeBytes { channels }.assess(input);
    if !matches!(layout, GuardAssessment::Satisfied) {
        return layout;
    }
    let scale = f32::from_bits(scale_bits);
    let valid_parameters = scale.is_finite()
        && scale != 0.0
        && kernel_bits
            .iter()
            .all(|bits| f32::from_bits(*bits).is_finite());
    if valid_parameters && input.width != 0 && input.height != 0 {
        GuardAssessment::Satisfied
    } else {
        GuardAssessment::Ineligible
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter3x3_i32_avx512f_guard(input: StrategyInputs) -> GuardAssessment {
    let (kernel_bits, scale_bits) = match input.request {
        RequestFacts::Filter3x3 {
            kernel_bits,
            scale_bits,
            ..
        } => (kernel_bits, scale_bits),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let layout = checked_native_bytes_guard(input, 4);
    if !matches!(layout, GuardAssessment::Satisfied) {
        return layout;
    }
    let scale = f32::from_bits(scale_bits);
    let valid_parameters = scale.is_finite()
        && scale != 0.0
        && kernel_bits
            .iter()
            .all(|bits| f32::from_bits(*bits).is_finite());
    if valid_parameters && input.width >= 18 && input.height >= 3 {
        GuardAssessment::Satisfied
    } else {
        GuardAssessment::Ineligible
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
pub(crate) fn filter5x5_i32_avx512f_guard(input: StrategyInputs) -> GuardAssessment {
    let (kernel_bits, scale_bits) = match input.request {
        RequestFacts::Filter5x5 {
            kernel_bits,
            scale_bits,
            ..
        } => (kernel_bits, scale_bits),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let layout = checked_native_bytes_guard(input, 4);
    if !matches!(layout, GuardAssessment::Satisfied) {
        return layout;
    }
    let scale = f32::from_bits(scale_bits);
    let valid_parameters = scale.is_finite()
        && scale != 0.0
        && kernel_bits
            .iter()
            .all(|bits| f32::from_bits(*bits).is_finite());
    if valid_parameters && input.width >= 20 && input.height >= 5 {
        GuardAssessment::Satisfied
    } else {
        GuardAssessment::Ineligible
    }
}
