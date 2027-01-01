//! Typed preparation and output assembly shared by grayscale mode strategies.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::{FromPrimitive, GrayImage, ImageBuffer, Pixel};

pub(crate) struct Checked<'a, P: Pixel> {
    pub(crate) input: &'a ImageBuffer<P, Vec<P::Subpixel>>,
    pub(crate) dimensions: CheckedDims,
    pub(crate) samples: &'a [P::Subpixel],
}

impl<'a, P: Pixel> Checked<'a, P> {
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub(crate) fn new(input: &'a ImageBuffer<P, Vec<P::Subpixel>>) -> Result<Self, PilError> {
        let dimensions = CheckedDims::new_allow_empty(input.width(), input.height(), 1)?;
        let sample_count = dimensions
            .total_pixels()
            .checked_mul(usize::from(P::CHANNEL_COUNT))
            .ok_or_else(|| PilError::DimensionError("Grayscale sample extent overflow".into()))?;
        let samples = input.as_raw().get(..sample_count).ok_or_else(|| {
            PilError::InternalError("Grayscale source storage is too short".into())
        })?;
        Ok(Self {
            input,
            dimensions,
            samples,
        })
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn finish(width: u32, height: u32, bytes: Vec<u8>) -> Result<GrayImage, PilError> {
    if bytes.capacity() != 0 {
        crate::compute::record_pipeline_allocation(bytes.capacity());
    }
    GrayImage::from_raw(width, height, bytes)
        .ok_or_else(|| PilError::InternalError("pil_grayscale buffer mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Converts native LA16 luma samples directly into the operation's L output.
pub(crate) fn native_luma_a16(
    source: &[u16],
    width: u32,
    height: u32,
    dimensions: CheckedDims,
) -> Result<GrayImage, PilError> {
    let mut output = try_buffer_with_capacity(dimensions.total_pixels())?;
    output.extend(
        source
            .chunks_exact(2)
            .take(dimensions.total_pixels())
            .map(|pixel| u8::from_primitive(pixel[0])),
    );
    finish(width, height, output)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Preserves Pillow's clipped I;16 grayscale behavior without an RGB8 raster.
pub(crate) fn native_luma16_clipped(
    source: &[u16],
    width: u32,
    height: u32,
    dimensions: CheckedDims,
) -> Result<GrayImage, PilError> {
    let mut output = try_buffer_with_capacity(dimensions.total_pixels())?;
    output.extend(
        source
            .iter()
            .take(dimensions.total_pixels())
            .map(|sample| (*sample).min(u16::from(u8::MAX)) as u8),
    );
    finish(width, height, output)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
/// Converts native RGB samples directly into the operation's 8-bit luma output.
pub(crate) fn native_rgb<T: Copy, const CHANNELS: usize>(
    source: &[T],
    width: u32,
    height: u32,
    dimensions: CheckedDims,
) -> Result<GrayImage, PilError>
where
    u8: FromPrimitive<T>,
{
    if !matches!(CHANNELS, 3 | 4) {
        return Err(PilError::InternalError(
            "grayscale RGB source must contain three or four channels".into(),
        ));
    }
    let expected_samples = dimensions
        .total_pixels()
        .checked_mul(CHANNELS)
        .ok_or_else(|| PilError::DimensionError("grayscale RGB sample count overflow".into()))?;
    if source.len() < expected_samples {
        return Err(PilError::InternalError(
            "grayscale RGB source shape mismatch".into(),
        ));
    }
    let mut output = try_buffer_with_capacity(dimensions.total_pixels())?;
    // ImageBuffer permits trailing storage beyond the logical image extent.
    output.extend(
        source[..expected_samples]
            .chunks_exact(CHANNELS)
            .map(|pixel| {
                crate::color::rgb_to_luma_u8(
                    u8::from_primitive(pixel[0]),
                    u8::from_primitive(pixel[1]),
                    u8::from_primitive(pixel[2]),
                )
            }),
    );
    finish(width, height, output)
}

// VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
#[cfg(any(
    target_arch = "x86_64",
    all(
        any(target_arch = "x86", target_arch = "x86_64"),
        any(
            target_feature = "sse2",
            target_feature = "ssse3",
            target_feature = "avx2"
        )
    ),
    all(target_arch = "wasm32", target_feature = "simd128"),
    all(target_arch = "aarch64", target_feature = "neon")
))]
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) trait IntoVectorOutputResult {
    fn into_result(self) -> Result<(Vec<u8>, u64, u64), PilError>;
}

impl IntoVectorOutputResult for (Vec<u8>, u64, u64) {
    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    #[inline]
    fn into_result(self) -> Result<(Vec<u8>, u64, u64), PilError> {
        Ok(self)
    }
}

impl IntoVectorOutputResult for Result<(Vec<u8>, u64, u64), PilError> {
    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    #[inline]
    fn into_result(self) -> Result<(Vec<u8>, u64, u64), PilError> {
        self
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
#[inline]
pub(crate) fn vector_output(
    width: u32,
    height: u32,
    output: impl IntoVectorOutputResult,
    path: &'static str,
) -> Result<GrayImage, PilError> {
    let (bytes, blocks, tail) = output.into_result()?;
    crate::compute::record_pipeline_operation_vector_blocks(blocks);
    crate::compute::record_pipeline_operation_scalar_tail(tail);
    crate::compute::record_pipeline_operation_path(if blocks == 0 {
        "scalar-control"
    } else {
        path
    });
    finish(width, height, bytes)
}
