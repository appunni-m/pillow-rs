use super::super::{GuardAssessment, RequestFacts, StrategyInputs};
use super::checked_native_bytes_guard;

const AVX512F_BLOCK_BYTES: usize = 64;

/// Requires exact source bytes and at least one full output block for Pad.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn pad_avx512f_guard(
    input: StrategyInputs,
    channels: u8,
    sample_bytes: u8,
) -> GuardAssessment {
    if !(1..=4).contains(&channels) || !matches!(sample_bytes, 1 | 2 | 4) {
        return GuardAssessment::Ineligible;
    }
    let (width, height) = match input.request {
        RequestFacts::Pad { width, height, .. } => (width, height),
        RequestFacts::Unspecified => return GuardAssessment::Deferred,
        _ => return GuardAssessment::Ineligible,
    };
    let Some(bytes_per_pixel) = channels.checked_mul(sample_bytes) else {
        return GuardAssessment::Ineligible;
    };
    let output =
        match crate::checked_dims::CheckedDims::new_allow_empty(width, height, bytes_per_pixel) {
            Ok(output) => output,
            Err(_) => return GuardAssessment::Ineligible,
        };
    if output.total_bytes() < AVX512F_BLOCK_BYTES {
        return GuardAssessment::Ineligible;
    }
    checked_native_bytes_guard(input, bytes_per_pixel)
}
