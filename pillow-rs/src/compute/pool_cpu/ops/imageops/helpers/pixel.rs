//! Scalar pixel transforms shared by exact-mode implementations.

/// Inverts the declared pixels and preserves storage beyond the image extent.
///
/// `ImageBuffer::from_raw` accepts a backing slice longer than its dimensions.
/// Architecture kernels operate on the checked pixel prefix, so the serial
/// leaf must leave any retained suffix unchanged as well.
// VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
pub(crate) fn invert_bytes(
    source: &[u8],
    width: u32,
    height: u32,
    channels: u8,
) -> Result<Vec<u8>, crate::error::PilError> {
    let dimensions = crate::checked_dims::CheckedDims::new_allow_empty(width, height, channels)?;
    let pixel_bytes = dimensions.total_bytes();
    if source.len() < pixel_bytes {
        return Err(crate::error::PilError::InternalError(
            "invert native byte prefix is short".into(),
        ));
    }
    let mut output = source.to_vec();
    for value in &mut output[..pixel_bytes] {
        *value = u8::MAX - *value;
    }
    Ok(output)
}
