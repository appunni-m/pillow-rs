//! Scalar pixel transforms shared by exact-mode implementations.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;

/// Inverts the declared pixels and preserves storage beyond the image extent.
///
/// `ImageBuffer::from_raw` accepts a backing slice longer than its dimensions.
/// Architecture kernels operate on the checked pixel prefix, so the serial
/// leaf must leave any retained suffix unchanged as well.
// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn invert_bytes(
    source: &[u8],
    width: u32,
    height: u32,
    channels: u8,
) -> Result<Vec<u8>, PilError> {
    let dimensions = crate::checked_dims::CheckedDims::new_allow_empty(width, height, channels)?;
    let pixel_bytes = dimensions.total_bytes();
    if source.len() < pixel_bytes {
        return Err(PilError::InternalError(
            "invert native byte prefix is short".into(),
        ));
    }
    let mut output = try_buffer_with_capacity(source.len())?;
    output.extend_from_slice(source);
    for value in &mut output[..pixel_bytes] {
        *value = u8::MAX - *value;
    }
    Ok(output)
}

/// Inverts only the declared typed samples and retains any backing suffix.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
#[inline]
pub(crate) fn invert_typed_samples<T: Copy>(
    source: &[T],
    width: u32,
    height: u32,
    bytes_per_pixel: u8,
    mut invert: impl FnMut(T) -> T,
) -> Result<Vec<T>, PilError> {
    let dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(width, height, bytes_per_pixel)?;
    let sample_size = std::mem::size_of::<T>();
    let total_bytes = dimensions.total_bytes();
    if sample_size == 0 || total_bytes % sample_size != 0 {
        return Err(PilError::InternalError(
            "invert typed dimensions are not sample-aligned".into(),
        ));
    }
    let sample_count = total_bytes / sample_size;
    if source.len() < sample_count {
        return Err(PilError::InternalError(
            "invert native typed prefix is short".into(),
        ));
    }
    let mut output = try_buffer_with_capacity(source.len())?;
    output.extend_from_slice(source);
    for value in &mut output[..sample_count] {
        *value = invert(*value);
    }
    Ok(output)
}
