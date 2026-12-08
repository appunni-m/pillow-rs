//! Fallible copies for native typed sample buffers.

use crate::error::PilError;

/// Copies typed samples while propagating reservation failure.
// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn try_copy_samples<T: Copy>(source: &[T]) -> Result<Vec<T>, PilError> {
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(source.len())
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    samples.extend_from_slice(source);
    Ok(samples)
}
