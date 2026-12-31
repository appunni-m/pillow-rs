//! Original serial band algorithms, shared only by modes with the same contract.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::{try_buffer_with_capacity, try_filled_buffer};
use crate::compute::registry::support::{
    ImplementationSupport, InputContract, ModeSupport, OperationId, OutputModeRule,
    PaletteKnowledge, RequestFacts, StrategyInputs,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, ImageBuffer, Luma, Mode, Pixel, Rgb, RgbaImage};

pub(crate) struct CheckedBand<'a, P: Pixel> {
    pub(crate) input: &'a ImageBuffer<P, Vec<P::Subpixel>>,
    pub(crate) dimensions: CheckedDims,
    pub(crate) index: usize,
}

impl<'a, P: Pixel> CheckedBand<'a, P> {
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(crate) fn new(
        input: &'a ImageBuffer<P, Vec<P::Subpixel>>,
        index: u8,
    ) -> Result<Self, PilError> {
        let source_bytes_per_pixel = usize::from(P::CHANNEL_COUNT)
            .checked_mul(core::mem::size_of::<P::Subpixel>())
            .and_then(|bytes| u8::try_from(bytes).ok())
            .ok_or_else(|| {
                PilError::InternalError(
                    "ExtractBand source pixel width does not fit its dimension contract".into(),
                )
            })?;
        let dimensions =
            CheckedDims::new_allow_empty(input.width(), input.height(), source_bytes_per_pixel)?;
        Ok(Self {
            input,
            dimensions,
            index: usize::from(index),
        })
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn facts<P: Pixel>(
    input: &ImageBuffer<P, Vec<P::Subpixel>>,
    index: u8,
) -> StrategyInputs {
    StrategyInputs {
        width: input.width(),
        height: input.height(),
        byte_len: Some(core::mem::size_of_val(input.as_raw().as_slice())),
        palette: PaletteKnowledge::Unknown,
        request: RequestFacts::ExtractBand { index },
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn output_mode(mode: Mode) -> Mode {
    match mode {
        Mode::ImageLumaA16 | Mode::ImageRgb16 | Mode::ImageRgba16 => Mode::ImageI16,
        Mode::ImageRgb32F | Mode::ImageRgba32F => Mode::ImageF32,
        Mode::One
        | Mode::ImageLuma8
        | Mode::ImageLumaA8
        | Mode::ImageLaPremultiplied8
        | Mode::ImagePalette8
        | Mode::ImagePaletteAlpha8
        | Mode::ImageRgb8
        | Mode::ImageRgba8
        | Mode::ImageRgbPremultiplied8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
        | Mode::ImageYCbCr8
        | Mode::ImageLab8
        | Mode::ImageHsv8
        | Mode::ImageI32
        | Mode::ImageF32
        | Mode::ImageI16
        | Mode::ImageI16L
        | Mode::ImageI16B
        | Mode::ImageI16N => Mode::ImageLuma8,
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn output_bytes_per_pixel(mode: Mode) -> u8 {
    match output_mode(mode) {
        Mode::ImageI16 => 2,
        Mode::ImageF32 => 4,
        _ => 1,
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) const fn support(
    mode: Mode,
    inputs: &'static [InputContract],
    architectures: &'static [ImplementationSupport],
) -> ModeSupport {
    let output = OutputModeRule::Fixed(output_mode(mode));
    match mode {
        // NO_PILLOW_SUPPORT: preserve native high-depth samples in band extraction.
        Mode::ImageLumaA16
        | Mode::ImageRgb16
        | Mode::ImageRgba16
        | Mode::ImageRgb32F
        | Mode::ImageRgba32F => ModeSupport::cpu_core_only(
            OperationId::ExtractBand,
            mode,
            output,
            inputs,
            architectures,
            "native high-depth ExtractBand extends the Pillow mode contract",
        ),
        Mode::One
        | Mode::ImageLuma8
        | Mode::ImageLumaA8
        | Mode::ImageLaPremultiplied8
        | Mode::ImagePalette8
        | Mode::ImagePaletteAlpha8
        | Mode::ImageRgb8
        | Mode::ImageRgba8
        | Mode::ImageRgbPremultiplied8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
        | Mode::ImageYCbCr8
        | Mode::ImageLab8
        | Mode::ImageHsv8
        | Mode::ImageI32
        | Mode::ImageF32
        | Mode::ImageI16
        | Mode::ImageI16L
        | Mode::ImageI16B
        | Mode::ImageI16N => ModeSupport::cpu(
            OperationId::ExtractBand,
            mode,
            output,
            inputs,
            architectures,
        ),
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn finish_bytes(width: u32, height: u32, samples: Vec<u8>) -> Result<DynamicImage, PilError> {
    if samples.capacity() != 0 {
        crate::compute::record_pipeline_allocation(samples.capacity());
    }
    crate::image_utils::raw_bytes_to_image_allow_empty(width, height, samples, 1)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn gray(width: u32, height: u32) -> Result<GrayImage, PilError> {
    let output = GrayImage::try_new(width, height)?;
    if output.as_raw().capacity() != 0 {
        crate::compute::record_pipeline_allocation(output.as_raw().capacity());
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn luma(input: CheckedBand<'_, Luma<u8>>) -> Result<DynamicImage, PilError> {
    let pixel_count = input.dimensions.total_pixels();
    let samples = if input.index < 3 {
        let mut samples = try_buffer_with_capacity(pixel_count)?;
        samples.extend(input.input.as_raw().iter().copied().take(pixel_count));
        samples
    } else {
        try_filled_buffer(pixel_count, u8::MAX)?
    };
    finish_bytes(input.input.width(), input.input.height(), samples)
}

// TODO(pillow-rs#3ptb): Rerun LAB GetBand parity with direct stored A/B bytes.
// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn rgb(input: CheckedBand<'_, Rgb<u8>>) -> Result<DynamicImage, PilError> {
    let channel = input.index.min(3);
    let pixel_count = input.dimensions.total_pixels();
    let samples = if channel < 3 {
        let mut samples = try_buffer_with_capacity(pixel_count)?;
        samples.extend(
            input
                .input
                .as_raw()
                .chunks_exact(3)
                .take(pixel_count)
                .map(|pixel| pixel[channel]),
        );
        samples
    } else {
        try_filled_buffer(pixel_count, u8::MAX)?
    };
    finish_bytes(input.input.width(), input.input.height(), samples)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Copies the stored LAB channel selected by Pillow's `Image.getchannel`.
pub(crate) fn lab(input: CheckedBand<'_, Rgb<u8>>) -> Result<DynamicImage, PilError> {
    let channel = input.index.min(3);
    let pixel_count = input.dimensions.total_pixels();
    let samples = if channel < 3 {
        let mut samples = try_buffer_with_capacity(pixel_count)?;
        samples.extend(
            input
                .input
                .as_raw()
                .chunks_exact(3)
                .take(pixel_count)
                .map(|pixel| pixel[channel]),
        );
        samples
    } else {
        try_filled_buffer(pixel_count, u8::MAX)?
    };
    finish_bytes(input.input.width(), input.input.height(), samples)
}

/// LA and RGBA retain their original four-pixel unrolling and logical tail.
// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn grouped<P: Pixel<Subpixel = u8>, const CHANNELS: usize>(
    input: CheckedBand<'_, P>,
) -> Result<DynamicImage, PilError> {
    let mut gray = gray(input.input.width(), input.input.height())?;
    let band = input.index.min(CHANNELS - 1);
    let source = input.input.as_raw();
    let output = gray.as_mut();
    let pixel_count = input.dimensions.total_pixels();
    let grouped_pixels = pixel_count / 4 * 4;
    for (dst, pixels) in output[..grouped_pixels]
        .chunks_exact_mut(4)
        .zip(source.chunks_exact(CHANNELS * 4).take(grouped_pixels / 4))
    {
        dst[0] = pixels[band];
        dst[1] = pixels[band + CHANNELS];
        dst[2] = pixels[band + CHANNELS * 2];
        dst[3] = pixels[band + CHANNELS * 3];
    }
    let source_tail = source.get(grouped_pixels * CHANNELS..).unwrap_or_default();
    for (dst, pixel) in output[grouped_pixels..].iter_mut().zip(
        source_tail
            .chunks_exact(CHANNELS)
            .take(pixel_count - grouped_pixels),
    ) {
        *dst = pixel[band];
    }
    Ok(DynamicImage::ImageLuma8(gray))
}

/// Writes an already validated byte-band request directly to its final slice.
/// Missing source pixels retain the zero fill of the image-producing default.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn grouped_into<P: Pixel<Subpixel = u8>, const CHANNELS: usize>(
    input: CheckedBand<'_, P>,
    output: &mut [u8],
) -> Result<(u64, u64, &'static str), PilError> {
    let pixel_count = input.dimensions.total_pixels();
    let Some(source_len) = pixel_count.checked_mul(CHANNELS) else {
        return Err(PilError::InternalError(
            "ExtractBand source length overflow".into(),
        ));
    };
    if output.len() != pixel_count {
        return Err(PilError::InternalError(
            "SIMD ExtractBand output length mismatch".into(),
        ));
    }
    let source = input.input.as_raw();
    if source.len() < source_len {
        output.fill(0);
    }
    let band = input.index.min(CHANNELS - 1);
    let grouped_pixels = pixel_count / 4 * 4;
    for (dst, pixels) in output[..grouped_pixels]
        .chunks_exact_mut(4)
        .zip(source.chunks_exact(CHANNELS * 4).take(grouped_pixels / 4))
    {
        dst[0] = pixels[band];
        dst[1] = pixels[band + CHANNELS];
        dst[2] = pixels[band + CHANNELS * 2];
        dst[3] = pixels[band + CHANNELS * 3];
    }
    let source_tail = source.get(grouped_pixels * CHANNELS..).unwrap_or_default();
    for (dst, pixel) in output[grouped_pixels..].iter_mut().zip(
        source_tail
            .chunks_exact(CHANNELS)
            .take(pixel_count - grouped_pixels),
    ) {
        *dst = pixel[band];
    }
    Ok((0, 0, "cpu"))
}

/// Extracts one CoreOnly high-depth band as a native unsigned 16-bit image.
/// None supplies the mode's opaque maximum for defensive RGB band requests.
// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn native_u16<P: Pixel<Subpixel = u16>>(
    input: CheckedBand<'_, P>,
    selected: Option<usize>,
) -> Result<DynamicImage, PilError> {
    let dimensions = CheckedDims::new_allow_empty(input.input.width(), input.input.height(), 2)?;
    let channels = usize::from(P::CHANNEL_COUNT);
    let pixel_count = dimensions.total_pixels();
    let required_samples = pixel_count
        .checked_mul(channels)
        .ok_or_else(|| PilError::InternalError("ExtractBand source length overflow".into()))?;
    let source = input.input.as_raw();
    if source.len() < required_samples {
        return Err(PilError::InternalError(
            "ExtractBand source buffer shape mismatch".into(),
        ));
    }
    let channel = selected.filter(|&index| index < usize::from(P::CHANNEL_COUNT));
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(pixel_count)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    for pixel in source.chunks_exact(channels).take(pixel_count) {
        samples.push(channel.map_or(u16::MAX, |index| pixel[index]));
    }
    if samples.capacity() != 0 {
        crate::compute::record_pipeline_allocation(
            samples.capacity() * core::mem::size_of::<u16>(),
        );
    }
    finish_native_u16(input.input.width(), input.input.height(), samples)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn finish_native_u16(width: u32, height: u32, samples: Vec<u16>) -> Result<DynamicImage, PilError> {
    let image = ImageBuffer::<Luma<u16>, Vec<u16>>::from_raw(width, height, samples)
        .ok_or_else(|| PilError::InternalError("ExtractBand u16 buffer shape mismatch".into()))?;
    Ok(DynamicImage::ImageI16(image))
}

/// Extracts one CoreOnly high-depth band as the native F32 scalar carrier.
/// None supplies 1.0 for defensive RGB band requests.
// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn native_f32<P: Pixel<Subpixel = f32>>(
    input: CheckedBand<'_, P>,
    selected: Option<usize>,
) -> Result<DynamicImage, PilError> {
    let channels = usize::from(P::CHANNEL_COUNT);
    let pixel_count = input.dimensions.total_pixels();
    let required_samples = pixel_count
        .checked_mul(channels)
        .ok_or_else(|| PilError::InternalError("ExtractBand source length overflow".into()))?;
    let source = input.input.as_raw();
    if source.len() < required_samples {
        return Err(PilError::InternalError(
            "ExtractBand source buffer shape mismatch".into(),
        ));
    }
    let dimensions = CheckedDims::new_allow_empty(input.input.width(), input.input.height(), 4)?;
    let mut bytes = dimensions.try_alloc_buffer()?;
    let channel = selected.filter(|&index| index < channels);
    for (destination, pixel) in bytes
        .chunks_exact_mut(4)
        .zip(source.chunks_exact(channels).take(pixel_count))
    {
        destination.copy_from_slice(&channel.map_or(1.0f32, |index| pixel[index]).to_le_bytes());
    }
    if bytes.capacity() != 0 {
        crate::compute::record_pipeline_allocation(bytes.capacity());
    }
    finish_native_f32(input.input.width(), input.input.height(), bytes)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn finish_native_f32(width: u32, height: u32, bytes: Vec<u8>) -> Result<DynamicImage, PilError> {
    let image = RgbaImage::from_raw(width, height, bytes)
        .ok_or_else(|| PilError::InternalError("ExtractBand f32 buffer shape mismatch".into()))?;
    Ok(DynamicImage::ImageF32(image))
}

/// Extracts a native u16 band with AVX-512F after operation-level admission.
// VERIFY: source=reviewed@2026-12-15; allocation=fallible-propagated; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) fn native_u16_avx512f<P: Pixel<Subpixel = u16>>(
    input: CheckedBand<'_, P>,
    selected: Option<usize>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<DynamicImage, PilError> {
    let channels = usize::from(P::CHANNEL_COUNT);
    let pixels = input.dimensions.total_pixels();
    let required_samples = pixels
        .checked_mul(channels)
        .ok_or_else(|| PilError::InternalError("ExtractBand source length overflow".into()))?;
    validate_avx512f_input(
        pixels,
        required_samples,
        input.input.as_raw().len(),
        selected,
        channels,
        2,
        selection,
    )?;
    let channel = selected.filter(|&index| index < channels);
    let mut samples = try_buffer_with_capacity(pixels)?;
    samples.resize(pixels, 0_u16);
    // SAFETY: the validation above proves the host feature, exact input shape,
    // valid selected channel, and bounded gather indexes.
    #[allow(unsafe_code)]
    let (blocks, tail) = unsafe {
        super::extract_band_avx512f::u16_into(input.input.as_raw(), &mut samples, channels, channel)
    };
    if samples.capacity() != 0 {
        crate::compute::record_pipeline_allocation(
            samples.capacity() * core::mem::size_of::<u16>(),
        );
    }
    record_native_avx512f_path(blocks, tail, channel.is_some());
    finish_native_u16(input.input.width(), input.input.height(), samples)
}

/// Extracts native f32 bit patterns with AVX-512F after operation-level admission.
// VERIFY: source=reviewed@2026-12-15; allocation=fallible-propagated; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) fn native_f32_avx512f<P: Pixel<Subpixel = f32>>(
    input: CheckedBand<'_, P>,
    selected: Option<usize>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<DynamicImage, PilError> {
    let channels = usize::from(P::CHANNEL_COUNT);
    let pixels = input.dimensions.total_pixels();
    let required_samples = pixels
        .checked_mul(channels)
        .ok_or_else(|| PilError::InternalError("ExtractBand source length overflow".into()))?;
    validate_avx512f_input(
        pixels,
        required_samples,
        input.input.as_raw().len(),
        selected,
        channels,
        3,
        selection,
    )?;
    let channel = selected.filter(|&index| index < channels);
    let mut bytes = CheckedDims::new_allow_empty(input.input.width(), input.input.height(), 4)?
        .try_alloc_buffer()?;
    // SAFETY: the validation above proves the host feature, exact input shape,
    // valid selected channel, and bounded gather indexes.
    #[allow(unsafe_code)]
    let (blocks, tail) = unsafe {
        super::extract_band_avx512f::f32_into(input.input.as_raw(), &mut bytes, channels, channel)
    };
    if bytes.capacity() != 0 {
        crate::compute::record_pipeline_allocation(bytes.capacity());
    }
    record_native_avx512f_path(blocks, tail, channel.is_some());
    finish_native_f32(input.input.width(), input.input.height(), bytes)
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn validate_avx512f_input(
    pixels: usize,
    required_samples: usize,
    actual_samples: usize,
    channel: Option<usize>,
    channels: usize,
    minimum_channels: usize,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<(), PilError> {
    if !selection.selects_available_architecture(crate::compute::Architecture::Avx512F) {
        return Err(PilError::InternalError(
            "AVX-512F ExtractBand strategy is unavailable on this CPU".into(),
        ));
    }
    if channels < minimum_channels
        || channels > 4
        || pixels < 16
        || actual_samples != required_samples
        || required_samples > i32::MAX as usize
    {
        return Err(PilError::InternalError(
            "AVX-512F ExtractBand received an unsupported native layout".into(),
        ));
    }
    if channel.is_some_and(|index| index >= channels) {
        return Err(PilError::InternalError(
            "AVX-512F ExtractBand channel is outside the native layout".into(),
        ));
    }
    Ok(())
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn record_native_avx512f_path(blocks: u64, tail: u64, gathers_samples: bool) {
    if blocks != 0 {
        crate::compute::record_pipeline_operation_vector_blocks(blocks);
    }
    if tail != 0 {
        crate::compute::record_pipeline_operation_scalar_tail(tail);
    }
    crate::compute::record_pipeline_operation_path(if blocks == 0 {
        "scalar-gather"
    } else if gathers_samples {
        "avx512f-gather"
    } else {
        "avx512f-opaque-fill"
    });
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn clipped_luma16(input: CheckedBand<'_, Luma<u16>>) -> Result<DynamicImage, PilError> {
    let pixel_count = input.dimensions.total_pixels();
    let samples = if input.index < 3 {
        let mut samples = try_buffer_with_capacity(pixel_count)?;
        samples.extend(
            input
                .input
                .as_raw()
                .iter()
                .take(pixel_count)
                .map(|sample| (*sample).min(u16::from(u8::MAX)) as u8),
        );
        samples
    } else {
        try_filled_buffer(pixel_count, u8::MAX)?
    };
    finish_bytes(input.input.width(), input.input.height(), samples)
}

#[cfg(any(
    target_arch = "x86_64",
    all(
        target_arch = "x86",
        any(target_feature = "sse2", target_feature = "ssse3")
    ),
    all(target_arch = "wasm32", target_feature = "simd128"),
    all(target_arch = "aarch64", target_feature = "neon"),
))]
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn vector_output(
    width: u32,
    height: u32,
    output: (Vec<u8>, u64, u64),
    path: &'static str,
) -> Result<DynamicImage, PilError> {
    let (output, blocks, tail) = output;
    if blocks != 0 {
        crate::compute::record_pipeline_operation_vector_blocks(blocks);
    }
    if tail != 0 {
        crate::compute::record_pipeline_operation_scalar_tail(tail);
    }
    crate::compute::record_pipeline_operation_path(if blocks == 0 {
        "scalar-gather"
    } else {
        path
    });
    GrayImage::from_raw(width, height, output)
        .map(DynamicImage::ImageLuma8)
        .ok_or_else(|| PilError::InternalError("SIMD ExtractBand buffer shape mismatch".into()))
}
