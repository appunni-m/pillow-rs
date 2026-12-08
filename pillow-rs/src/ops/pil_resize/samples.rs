use std::borrow::Cow;

use crate::error::PilError;

/// Borrow little-endian F-mode sample bytes as native `f32` values when their
/// length and alignment permit a checked cast.
#[must_use]
pub(crate) fn f32_samples_borrowed_from_le_bytes(
    bytes: &[u8],
    sample_count: usize,
) -> Option<&[f32]> {
    #[cfg(target_endian = "little")]
    {
        let sample_bytes = bytes.get(..sample_count.saturating_mul(4)).unwrap_or(bytes);
        if let Ok(samples) = bytemuck::try_cast_slice::<u8, f32>(sample_bytes)
            && samples.len() == sample_count
        {
            return Some(samples);
        }
    }
    None
}

/// View little-endian F-mode sample bytes as native `f32` values when that is
/// safe, otherwise decode into owned samples with fallible allocation. Select
/// at most `sample_count` words and ignore incomplete trailing bytes, matching
/// the old `chunks_exact(4).take(sample_count)` decoders.
#[must_use]
// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn try_f32_samples_from_le_bytes(
    bytes: &[u8],
    sample_count: usize,
) -> Result<Cow<'_, [f32]>, PilError> {
    if let Some(samples) = f32_samples_borrowed_from_le_bytes(bytes, sample_count) {
        return Ok(Cow::Borrowed(samples));
    }
    let sample_bytes = bytes.get(..sample_count.saturating_mul(4)).unwrap_or(bytes);
    let sample_len = (sample_bytes.len() / 4).min(sample_count);
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(sample_len)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for sample in sample_bytes.chunks_exact(4).take(sample_count) {
        samples.push(f32::from_le_bytes([
            sample[0], sample[1], sample[2], sample[3],
        ]));
    }
    Ok(Cow::Owned(samples))
}

/// Borrow little-endian I-mode sample bytes as native `i32` values when their
/// length and alignment permit a checked cast.
#[must_use]
pub(crate) fn i32_samples_borrowed_from_le_bytes(
    bytes: &[u8],
    sample_count: usize,
) -> Option<&[i32]> {
    #[cfg(target_endian = "little")]
    {
        let sample_bytes = bytes.get(..sample_count.saturating_mul(4)).unwrap_or(bytes);
        if let Ok(samples) = bytemuck::try_cast_slice::<u8, i32>(sample_bytes)
            && samples.len() == sample_count
        {
            return Some(samples);
        }
    }
    None
}

/// Decode signed I-mode samples with a fallible owned fallback.
#[must_use]
// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn try_i32_samples_from_le_bytes(
    bytes: &[u8],
    sample_count: usize,
) -> Result<Cow<'_, [i32]>, PilError> {
    if let Some(samples) = i32_samples_borrowed_from_le_bytes(bytes, sample_count) {
        return Ok(Cow::Borrowed(samples));
    }
    let sample_bytes = bytes.get(..sample_count.saturating_mul(4)).unwrap_or(bytes);
    let sample_len = (sample_bytes.len() / 4).min(sample_count);
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(sample_len)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    samples.extend(i32_sample_iter(sample_bytes, sample_count));
    Ok(Cow::Owned(samples))
}

fn i32_sample_iter(bytes: &[u8], sample_count: usize) -> impl Iterator<Item = i32> + '_ {
    bytes
        .chunks_exact(4)
        .take(sample_count)
        .map(|sample| i32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]))
}
