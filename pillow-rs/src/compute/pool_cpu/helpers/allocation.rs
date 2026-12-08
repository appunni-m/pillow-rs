//! Fallible typed allocation helpers shared by CPU strategies.

use crate::error::PilError;

/// Reserves an uninitialized typed buffer while reporting allocation failure.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn try_buffer_with_capacity<T>(capacity: usize) -> Result<Vec<T>, PilError> {
    crate::checked_dims::try_vec_with_capacity(capacity)
}

/// Allocates a filled, typed buffer while reporting reservation failure.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn try_filled_buffer<T: Clone>(length: usize, value: T) -> Result<Vec<T>, PilError> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(length)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    buffer.resize(length, value);
    Ok(buffer)
}
