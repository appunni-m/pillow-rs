//! Exact-mode Transform architecture admission guards.

use super::super::{GuardAssessment, RequestFacts, StrategyInputs};
use super::core::checked_native_bytes_guard;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn transform_f32_affine_bilinear_guard(
    input: StrategyInputs,
    minimum_output_width: u32,
) -> GuardAssessment {
    let RequestFacts::Transform {
        method,
        data_len,
        filter,
        coefficients_finite,
        output_width,
        output_height,
        ..
    } = input.request
    else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    if method != 0
        || data_len != 6
        || filter != crate::pipeline::ResampleFilter::Bilinear
        || !coefficients_finite
        || input.width == 0
        || input.height == 0
        || output_width < minimum_output_width
        || output_height == 0
        || crate::checked_dims::CheckedDims::new(input.width, input.height, 4).is_err()
        || crate::checked_dims::CheckedDims::new(output_width, output_height, 4).is_err()
    {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, 4)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn transform_f32_projective_bilinear_guard(
    input: StrategyInputs,
    minimum_output_width: u32,
) -> GuardAssessment {
    let RequestFacts::Transform {
        method,
        data_len,
        filter,
        coefficients_finite,
        output_width,
        output_height,
        ..
    } = input.request
    else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    if !matches!(method, 1 | 2)
        || data_len != 8
        || filter != crate::pipeline::ResampleFilter::Bilinear
        || !coefficients_finite
        || input.width == 0
        || input.height == 0
        || output_width < minimum_output_width
        || output_height == 0
        || crate::checked_dims::CheckedDims::new(input.width, input.height, 4).is_err()
        || crate::checked_dims::CheckedDims::new(output_width, output_height, 4).is_err()
    {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, 4)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn transform_f32_mesh_bilinear_guard(
    input: StrategyInputs,
    minimum_record_width: u32,
) -> GuardAssessment {
    transform_f32_mesh_guard(
        input,
        minimum_record_width,
        crate::pipeline::ResampleFilter::Bilinear,
    )
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn transform_f32_mesh_nearest_guard(
    input: StrategyInputs,
    minimum_record_width: u32,
) -> GuardAssessment {
    transform_f32_mesh_guard(
        input,
        minimum_record_width,
        crate::pipeline::ResampleFilter::Nearest,
    )
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn transform_f32_mesh_guard(
    input: StrategyInputs,
    minimum_record_width: u32,
    required_filter: crate::pipeline::ResampleFilter,
) -> GuardAssessment {
    let RequestFacts::Transform {
        method,
        data_len,
        filter,
        coefficients_finite,
        mesh_record_width,
        mesh_record_height,
        output_width,
        output_height,
    } = input.request
    else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    let source_pixels = (input.width as usize).checked_mul(input.height as usize);
    if method != 3
        || data_len != 12
        || filter != required_filter
        || !coefficients_finite
        || mesh_record_width < minimum_record_width
        || mesh_record_height == 0
        || input.width == 0
        || input.height == 0
        || output_width == 0
        || output_height == 0
        || (required_filter == crate::pipeline::ResampleFilter::Nearest
            && source_pixels.is_none_or(|pixels| pixels > i32::MAX as usize))
        || crate::checked_dims::CheckedDims::new(input.width, input.height, 4).is_err()
        || crate::checked_dims::CheckedDims::new(output_width, output_height, 4).is_err()
    {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, 4)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn transform_i32_affine_bilinear_guard(
    input: StrategyInputs,
    minimum_output_width: u32,
) -> GuardAssessment {
    let RequestFacts::Transform {
        method,
        data_len,
        filter,
        coefficients_finite,
        output_width,
        output_height,
        ..
    } = input.request
    else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    let source_pixels = (input.width as usize).checked_mul(input.height as usize);
    if method != 0
        || data_len != 6
        || filter != crate::pipeline::ResampleFilter::Bilinear
        || !coefficients_finite
        || input.width == 0
        || input.height == 0
        || output_width < minimum_output_width
        || output_height == 0
        || source_pixels.is_none_or(|pixels| pixels > i32::MAX as usize)
        || crate::checked_dims::CheckedDims::new(input.width, input.height, 4).is_err()
        || crate::checked_dims::CheckedDims::new(output_width, output_height, 4).is_err()
    {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, 4)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn transform_i32_affine_nearest_guard(
    input: StrategyInputs,
    minimum_output_width: u32,
) -> GuardAssessment {
    let RequestFacts::Transform {
        method,
        data_len,
        filter,
        coefficients_finite,
        output_width,
        output_height,
        ..
    } = input.request
    else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    let source_pixels = (input.width as usize).checked_mul(input.height as usize);
    if method != 0
        || data_len != 6
        || filter != crate::pipeline::ResampleFilter::Nearest
        || !coefficients_finite
        || input.width == 0
        || input.height == 0
        || output_width < minimum_output_width
        || output_height == 0
        || source_pixels.is_none_or(|pixels| pixels > i32::MAX as usize)
        || crate::checked_dims::CheckedDims::new(input.width, input.height, 4).is_err()
        || crate::checked_dims::CheckedDims::new(output_width, output_height, 4).is_err()
    {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, 4)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn transform_i32_projective_bilinear_guard(
    input: StrategyInputs,
    minimum_output_width: u32,
) -> GuardAssessment {
    transform_i32_projective_guard(
        input,
        minimum_output_width,
        crate::pipeline::ResampleFilter::Bilinear,
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn transform_i32_projective_nearest_guard(
    input: StrategyInputs,
    minimum_output_width: u32,
) -> GuardAssessment {
    transform_i32_projective_guard(
        input,
        minimum_output_width,
        crate::pipeline::ResampleFilter::Nearest,
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn transform_i32_mesh_bilinear_guard(
    input: StrategyInputs,
    minimum_record_width: u32,
) -> GuardAssessment {
    transform_i32_mesh_guard(
        input,
        minimum_record_width,
        crate::pipeline::ResampleFilter::Bilinear,
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn transform_i32_mesh_nearest_guard(
    input: StrategyInputs,
    minimum_record_width: u32,
) -> GuardAssessment {
    transform_i32_mesh_guard(
        input,
        minimum_record_width,
        crate::pipeline::ResampleFilter::Nearest,
    )
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn transform_i32_mesh_guard(
    input: StrategyInputs,
    minimum_record_width: u32,
    required_filter: crate::pipeline::ResampleFilter,
) -> GuardAssessment {
    let RequestFacts::Transform {
        method,
        data_len,
        filter,
        coefficients_finite,
        mesh_record_width,
        mesh_record_height,
        output_width,
        output_height,
    } = input.request
    else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    let source_pixels = (input.width as usize).checked_mul(input.height as usize);
    if method != 3
        || data_len != 12
        || filter != required_filter
        || !coefficients_finite
        || mesh_record_width < minimum_record_width
        || mesh_record_height == 0
        || input.width == 0
        || input.height == 0
        || output_width == 0
        || output_height == 0
        || source_pixels.is_none_or(|pixels| pixels > i32::MAX as usize)
        || crate::checked_dims::CheckedDims::new(input.width, input.height, 4).is_err()
        || crate::checked_dims::CheckedDims::new(output_width, output_height, 4).is_err()
    {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, 4)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn transform_i32_projective_guard(
    input: StrategyInputs,
    minimum_output_width: u32,
    required_filter: crate::pipeline::ResampleFilter,
) -> GuardAssessment {
    let RequestFacts::Transform {
        method,
        data_len,
        filter,
        coefficients_finite,
        output_width,
        output_height,
        ..
    } = input.request
    else {
        return if matches!(input.request, RequestFacts::Unspecified) {
            GuardAssessment::Deferred
        } else {
            GuardAssessment::Ineligible
        };
    };
    let source_pixels = (input.width as usize).checked_mul(input.height as usize);
    if !matches!(method, 1 | 2)
        || data_len != 8
        || filter != required_filter
        || !coefficients_finite
        || input.width == 0
        || input.height == 0
        || output_width < minimum_output_width
        || output_height == 0
        || source_pixels.is_none_or(|pixels| pixels > i32::MAX as usize)
        || crate::checked_dims::CheckedDims::new(input.width, input.height, 4).is_err()
        || crate::checked_dims::CheckedDims::new(output_width, output_height, 4).is_err()
    {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, 4)
}
