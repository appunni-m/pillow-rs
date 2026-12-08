//! Fallible typed sample-buffer construction for Rotate strategies.

use crate::error::PilError;

/// Allocates a filled typed buffer for a checked pixel/sample shape.
// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn try_filled_samples<T: Clone>(
    pixel_count: usize,
    channels: usize,
    sample: T,
) -> Result<Vec<T>, PilError> {
    let sample_count = pixel_count
        .checked_mul(channels)
        .ok_or_else(|| PilError::DimensionError("Rotate sample count overflow".into()))?;
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(sample_count)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    samples.resize(sample_count, sample);
    Ok(samples)
}
