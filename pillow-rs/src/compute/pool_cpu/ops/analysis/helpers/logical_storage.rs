//! Logical byte extents for tightly packed image carriers.

use crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes;
use crate::error::PilError;
use crate::raster::{ImageBuffer, Mode, Pixel};

// TODO(pillow-rs#3ptb): freeze output/fault behavior for overlong carriers,
// including empty extents, across direct analysis reads.
/// Borrow the declared native samples, excluding any backing suffix.
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn logical_samples<P>(
    image: &ImageBuffer<P, Vec<P::Subpixel>>,
    mode: Mode,
) -> Result<&[P::Subpixel], PilError>
where
    P: Pixel,
{
    let sample_count = logical_sample_count(image.width(), image.height(), P::CHANNEL_COUNT, mode)?;
    image
        .as_raw()
        .get(..sample_count)
        .ok_or_else(|| carrier_mismatch(mode))
}

/// Borrow the declared byte-backed pixels, excluding any backing suffix.
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn logical_byte_storage<P>(
    image: &ImageBuffer<P, Vec<u8>>,
    mode: Mode,
) -> Result<&[u8], PilError>
where
    P: Pixel<Subpixel = u8>,
{
    logical_samples(image, mode)
}

/// Copy the logical byte-backed pixels into the operation's returned buffer.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn copy_logical_byte_storage<P>(
    image: &ImageBuffer<P, Vec<u8>>,
    mode: Mode,
) -> Result<Vec<u8>, PilError>
where
    P: Pixel<Subpixel = u8>,
{
    try_copy_bytes(logical_byte_storage(image, mode)?)
}

/// Borrow the logical byte prefix for a carrier without a typed pixel wrapper.
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn logical_byte_slice(
    samples: &[u8],
    width: u32,
    height: u32,
    channels: u8,
    mode: Mode,
) -> Result<&[u8], PilError> {
    let logical_len = logical_sample_count(width, height, channels, mode)?;
    samples
        .get(..logical_len)
        .ok_or_else(|| carrier_mismatch(mode))
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
fn logical_sample_count(
    width: u32,
    height: u32,
    channels: u8,
    mode: Mode,
) -> Result<usize, PilError> {
    usize::try_from(width)
        .ok()
        .and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .and_then(|pixels| pixels.checked_mul(usize::from(channels)))
        .ok_or_else(|| carrier_mismatch(mode))
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
fn carrier_mismatch(mode: Mode) -> PilError {
    PilError::InternalError(format!(
        "{} image storage does not cover its logical extent",
        mode.pillow_name().unwrap_or("unknown")
    ))
}
