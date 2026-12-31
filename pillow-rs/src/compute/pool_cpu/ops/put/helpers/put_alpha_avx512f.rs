//! AVX-512F kernels for direct constant-alpha mode strategies.

#![allow(unsafe_code)] // Exact mode dispatch and the cached host check guard target-feature leaves.

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use crate::checked_dims::CheckedDims;
use crate::error::PilError;
use crate::raster::{
    GrayAlphaImage, GrayImage, ImageBuffer, Luma, LumaA, Mode, Rgb, Rgb32FImage, RgbImage, Rgba,
    Rgba32FImage, RgbaImage,
};

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod premultiplied;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) use premultiplied::{unpremultiply_la, unpremultiply_rgba};

const VECTOR_BYTES: usize = 64;
const RGB_BLOCK_PIXELS: usize = 16;

// Replacement kernels read source lanes directly into fresh output buffers,
// avoiding a separate source-to-output copy. `try_new` still zero-initializes
// storage, so the full-call benchmark must decide whether this route wins.

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn require_avx512f(
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<(), PilError> {
    if selection.selects_available_architecture(crate::compute::Architecture::Avx512F) {
        return Ok(());
    }
    Err(PilError::InternalError(
        "AVX-512F PutAlpha strategy is unavailable on this CPU".into(),
    ))
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn record_execution(blocks: usize, scalar_pixels: usize) {
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(blocks as u64);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_pixels as u64);
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn checked_sample_layout(
    width: u32,
    height: u32,
    bytes_per_pixel: u8,
    samples_per_pixel: usize,
    actual_samples: usize,
) -> Result<CheckedDims, PilError> {
    let dimensions = CheckedDims::new(width, height, bytes_per_pixel)?;
    let expected_samples = dimensions
        .total_pixels()
        .checked_mul(samples_per_pixel)
        .ok_or_else(|| PilError::MemoryError("PutAlpha sample count overflow".into()))?;
    if actual_samples != expected_samples {
        return Err(PilError::InternalError(
            "AVX-512F PutAlpha received an invalid typed layout".into(),
        ));
    }
    Ok(dimensions)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn replace_rgba_alpha(
    image: &RgbaImage,
    alpha: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<RgbaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = CheckedDims::new(image.width(), image.height(), 4)?;
    if image.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "AVX-512F PutAlpha received an invalid RGBA layout".into(),
        ));
    }
    let mut output = RgbaImage::try_new(image.width(), image.height())?;
    let vector_bytes = dimensions.total_bytes() / VECTOR_BYTES * VECTOR_BYTES;
    let destination = output.as_mut();
    // SAFETY: the dimensions check makes both spans equal and the rounded
    // vector length contains only complete, disjoint 64-byte blocks.
    unsafe {
        replace_rgba_blocks(
            image.as_raw().as_ptr(),
            destination.as_mut_ptr(),
            vector_bytes,
            alpha,
        );
    }
    for pixel in (vector_bytes / 4)..dimensions.total_pixels() {
        let offset = pixel * 4;
        destination[offset..offset + 3].copy_from_slice(&image.as_raw()[offset..offset + 3]);
        destination[offset + 3] = alpha;
    }
    record_execution(
        vector_bytes / VECTOR_BYTES,
        dimensions.total_pixels() - vector_bytes / 4,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn replace_luma_alpha(
    image: &GrayAlphaImage,
    alpha: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<GrayAlphaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = CheckedDims::new(image.width(), image.height(), 2)?;
    if image.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "AVX-512F PutAlpha received an invalid two-byte layout".into(),
        ));
    }
    let mut output = GrayAlphaImage::try_new(image.width(), image.height())?;
    if !output.remap_hidden_pixel_lanes_from(image, |index| index)? {
        return Err(PilError::InternalError(
            "AVX-512F PutAlpha could not copy hidden LA/PA lanes".into(),
        ));
    }
    let hidden_lanes = output.take_hidden_pixel_lanes();
    let bytes = output.as_mut();
    let vector_bytes = dimensions.total_bytes() / VECTOR_BYTES * VECTOR_BYTES;
    // SAFETY: the dimensions check makes both spans equal and the rounded
    // vector length contains only complete, disjoint 64-byte blocks.
    unsafe {
        replace_luma_alpha_blocks(
            image.as_raw().as_ptr(),
            bytes.as_mut_ptr(),
            vector_bytes,
            alpha,
        );
    }
    for pixel in (vector_bytes / 2)..dimensions.total_pixels() {
        bytes[pixel * 2] = image.as_raw()[pixel * 2];
        bytes[pixel * 2 + 1] = alpha;
    }
    if !output.replace_hidden_pixel_lanes(hidden_lanes) {
        return Err(PilError::InternalError(
            "AVX-512F PutAlpha could not restore hidden LA/PA lanes".into(),
        ));
    }
    record_execution(
        vector_bytes / VECTOR_BYTES,
        dimensions.total_pixels() - vector_bytes / 2,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn expand_luma(
    image: &GrayImage,
    alpha: u8,
    output_mode: Mode,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<GrayAlphaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = CheckedDims::new(image.width(), image.height(), 1)?;
    if image.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "AVX-512F PutAlpha received an invalid one-byte layout".into(),
        ));
    }
    let mut output = GrayAlphaImage::try_new(image.width(), image.height())?;
    let full_pixels = dimensions.total_pixels() / RGB_BLOCK_PIXELS * RGB_BLOCK_PIXELS;
    let output_bytes = output.as_mut();
    // SAFETY: input and output sizes were derived from checked dimensions;
    // each target-feature block reads 16 source bytes and writes 32 output bytes.
    unsafe {
        expand_luma_blocks(
            image.as_raw().as_ptr(),
            output_bytes.as_mut_ptr(),
            full_pixels,
            alpha,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        output_bytes[pixel * 2] = image.as_raw()[pixel];
        output_bytes[pixel * 2 + 1] = alpha;
    }
    super::put_alpha::set_default_alpha_output_hidden_lanes(&mut output, output_mode)?;
    record_execution(
        full_pixels / RGB_BLOCK_PIXELS,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn expand_one(
    image: &GrayImage,
    alpha: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<GrayAlphaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = CheckedDims::new(image.width(), image.height(), 1)?;
    if image.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "AVX-512F PutAlpha received an invalid One layout".into(),
        ));
    }
    let mut output = GrayAlphaImage::try_new(image.width(), image.height())?;
    let full_pixels = dimensions.total_pixels() / RGB_BLOCK_PIXELS * RGB_BLOCK_PIXELS;
    let output_bytes = output.as_mut();
    // Pillow's bilevel conversion normalizes every nonzero source sample to 255.
    // SAFETY: checked extents bound 16 source bytes and 32 output bytes per block.
    unsafe {
        expand_one_blocks(
            image.as_raw().as_ptr(),
            output_bytes.as_mut_ptr(),
            full_pixels,
            alpha,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        output_bytes[pixel * 2] = if image.as_raw()[pixel] == 0 {
            0
        } else {
            u8::MAX
        };
        output_bytes[pixel * 2 + 1] = alpha;
    }
    super::put_alpha::set_default_alpha_output_hidden_lanes(&mut output, Mode::ImageLumaA8)?;
    record_execution(
        full_pixels / RGB_BLOCK_PIXELS,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn expand_rgb(
    image: &RgbImage,
    alpha: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<RgbaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = CheckedDims::new(image.width(), image.height(), 3)?;
    if image.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "AVX-512F PutAlpha received an invalid RGB layout".into(),
        ));
    }
    let mut output = RgbaImage::try_new(image.width(), image.height())?;
    let full_pixels = dimensions.total_pixels() / RGB_BLOCK_PIXELS * RGB_BLOCK_PIXELS;
    let output_bytes = output.as_mut();
    // SAFETY: each full block has 48 readable RGB bytes and 64 writable RGBA
    // bytes; the masked gather excludes its final lane, which is scalar below.
    unsafe {
        expand_rgb_blocks(
            image.as_raw().as_ptr(),
            output_bytes.as_mut_ptr(),
            full_pixels,
            alpha,
        );
    }
    for pixel in (RGB_BLOCK_PIXELS - 1..full_pixels).step_by(RGB_BLOCK_PIXELS) {
        let source = &image.as_raw()[pixel * 3..pixel * 3 + 3];
        let destination = &mut output_bytes[pixel * 4..pixel * 4 + 4];
        destination[..3].copy_from_slice(source);
        destination[3] = alpha;
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        let source = &image.as_raw()[pixel * 3..pixel * 3 + 3];
        let destination = &mut output_bytes[pixel * 4..pixel * 4 + 4];
        destination[..3].copy_from_slice(source);
        destination[3] = alpha;
    }
    let blocks = full_pixels / RGB_BLOCK_PIXELS;
    record_execution(blocks, dimensions.total_pixels() - full_pixels + blocks);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn convert_cmyk(
    image: &RgbaImage,
    alpha: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<RgbaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = CheckedDims::new(image.width(), image.height(), 4)?;
    if image.as_raw().len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "AVX-512F PutAlpha received an invalid CMYK layout".into(),
        ));
    }
    let mut output = RgbaImage::try_new(image.width(), image.height())?;
    let vector_bytes = dimensions.total_bytes() / VECTOR_BYTES * VECTOR_BYTES;
    let output_bytes = output.as_mut();
    // SAFETY: the dimensions check makes both spans equal and the rounded
    // vector length contains only complete, disjoint 64-byte blocks.
    unsafe {
        convert_cmyk_blocks(
            image.as_raw().as_ptr(),
            output_bytes.as_mut_ptr(),
            vector_bytes,
            alpha,
        );
    }
    for pixel in (vector_bytes / 4)..dimensions.total_pixels() {
        let offset = pixel * 4;
        let [red, green, blue] = crate::color::cmyk_pixel_to_rgb([
            image.as_raw()[offset],
            image.as_raw()[offset + 1],
            image.as_raw()[offset + 2],
            image.as_raw()[offset + 3],
        ]);
        output_bytes[offset..offset + 4].copy_from_slice(&[red, green, blue, alpha]);
    }
    record_execution(
        vector_bytes / VECTOR_BYTES,
        dimensions.total_pixels() - vector_bytes / 4,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn expand_i16_alpha(
    image: &ImageBuffer<Luma<u16>, Vec<u16>>,
    alpha: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<ImageBuffer<LumaA<u16>, Vec<u16>>, PilError> {
    require_avx512f(selection)?;
    let dimensions =
        checked_sample_layout(image.width(), image.height(), 2, 1, image.as_raw().len())?;
    let mut output: ImageBuffer<LumaA<u16>, Vec<u16>> =
        ImageBuffer::try_new(image.width(), image.height())?;
    let alpha = crate::compute::pool_cpu::ops::put::helpers::put_alpha::alpha_u8_to_u16(alpha);
    let full_pixels = dimensions.total_pixels() / RGB_BLOCK_PIXELS * RGB_BLOCK_PIXELS;
    let output_samples = output.as_mut();
    // SAFETY: checked sample counts bound 16 source u16 samples and 16 output
    // pairs for each target-feature block.
    unsafe {
        expand_i16_blocks(
            image.as_raw().as_ptr(),
            output_samples.as_mut_ptr(),
            full_pixels,
            alpha,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        output_samples[pixel * 2] = image.as_raw()[pixel];
        output_samples[pixel * 2 + 1] = alpha;
    }
    record_execution(
        full_pixels / RGB_BLOCK_PIXELS,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn replace_luma_alpha16(
    image: &ImageBuffer<LumaA<u16>, Vec<u16>>,
    alpha: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<ImageBuffer<LumaA<u16>, Vec<u16>>, PilError> {
    require_avx512f(selection)?;
    let dimensions =
        checked_sample_layout(image.width(), image.height(), 4, 2, image.as_raw().len())?;
    let mut output: ImageBuffer<LumaA<u16>, Vec<u16>> =
        ImageBuffer::try_new(image.width(), image.height())?;
    let alpha = crate::compute::pool_cpu::ops::put::helpers::put_alpha::alpha_u8_to_u16(alpha);
    let full_pixels = dimensions.total_pixels() / RGB_BLOCK_PIXELS * RGB_BLOCK_PIXELS;
    let output_samples = output.as_mut();
    // SAFETY: checked sample counts bound complete groups of 16 two-sample pixels.
    unsafe {
        replace_luma_alpha16_blocks(
            image.as_raw().as_ptr(),
            output_samples.as_mut_ptr(),
            full_pixels,
            alpha,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        output_samples[pixel * 2] = image.as_raw()[pixel * 2];
        output_samples[pixel * 2 + 1] = alpha;
    }
    record_execution(
        full_pixels / RGB_BLOCK_PIXELS,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn expand_rgb16_alpha(
    image: &ImageBuffer<Rgb<u16>, Vec<u16>>,
    alpha: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<ImageBuffer<Rgba<u16>, Vec<u16>>, PilError> {
    require_avx512f(selection)?;
    let dimensions =
        checked_sample_layout(image.width(), image.height(), 6, 3, image.as_raw().len())?;
    let mut output: ImageBuffer<Rgba<u16>, Vec<u16>> =
        ImageBuffer::try_new(image.width(), image.height())?;
    let alpha = crate::compute::pool_cpu::ops::put::helpers::put_alpha::alpha_u8_to_u16(alpha);
    let full_pixels = dimensions.total_pixels() / RGB_BLOCK_PIXELS * RGB_BLOCK_PIXELS;
    let output_samples = output.as_mut();
    // SAFETY: each full group has 96 readable RGB bytes and 128 writable RGBA
    // bytes; the masked gather excludes the last blue lane, written below.
    unsafe {
        expand_rgb16_blocks(
            image.as_raw().as_ptr(),
            output_samples.as_mut_ptr(),
            full_pixels,
            alpha,
        );
    }
    for pixel in (RGB_BLOCK_PIXELS - 1..full_pixels).step_by(RGB_BLOCK_PIXELS) {
        output_samples[pixel * 4 + 2] = image.as_raw()[pixel * 3 + 2];
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        let source = &image.as_raw()[pixel * 3..pixel * 3 + 3];
        output_samples[pixel * 4..pixel * 4 + 3].copy_from_slice(source);
        output_samples[pixel * 4 + 3] = alpha;
    }
    let blocks = full_pixels / RGB_BLOCK_PIXELS;
    record_execution(blocks, dimensions.total_pixels() - full_pixels + blocks);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn replace_rgba16_alpha(
    image: &ImageBuffer<Rgba<u16>, Vec<u16>>,
    alpha: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<ImageBuffer<Rgba<u16>, Vec<u16>>, PilError> {
    require_avx512f(selection)?;
    let dimensions =
        checked_sample_layout(image.width(), image.height(), 8, 4, image.as_raw().len())?;
    let mut output: ImageBuffer<Rgba<u16>, Vec<u16>> =
        ImageBuffer::try_new(image.width(), image.height())?;
    let alpha = crate::compute::pool_cpu::ops::put::helpers::put_alpha::alpha_u8_to_u16(alpha);
    let full_pixels = dimensions.total_pixels() / 8 * 8;
    let output_samples = output.as_mut();
    // SAFETY: checked sample counts bound complete groups of eight RGBA16 pixels.
    unsafe {
        replace_rgba16_blocks(
            image.as_raw().as_ptr(),
            output_samples.as_mut_ptr(),
            full_pixels,
            alpha,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        output_samples[pixel * 4..pixel * 4 + 3]
            .copy_from_slice(&image.as_raw()[pixel * 4..pixel * 4 + 3]);
        output_samples[pixel * 4 + 3] = alpha;
    }
    record_execution(full_pixels / 8, dimensions.total_pixels() - full_pixels);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn expand_rgb32f_alpha(
    image: &Rgb32FImage,
    alpha: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<Rgba32FImage, PilError> {
    require_avx512f(selection)?;
    let dimensions =
        checked_sample_layout(image.width(), image.height(), 12, 3, image.as_raw().len())?;
    let mut output = Rgba32FImage::try_new(image.width(), image.height())?;
    let alpha = crate::compute::pool_cpu::ops::put::helpers::put_alpha::alpha_u8_to_f32(alpha);
    let full_pixels = dimensions.total_pixels() / RGB_BLOCK_PIXELS * RGB_BLOCK_PIXELS;
    let output_samples = output.as_mut();
    // SAFETY: each full group gathers 16 in-range RGB triplets and scatters
    // their four output channels into a checked 64-float span.
    unsafe {
        expand_rgb32f_blocks(
            image.as_raw().as_ptr(),
            output_samples.as_mut_ptr(),
            full_pixels,
            alpha,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        let source = &image.as_raw()[pixel * 3..pixel * 3 + 3];
        output_samples[pixel * 4..pixel * 4 + 3].copy_from_slice(source);
        output_samples[pixel * 4 + 3] = alpha;
    }
    record_execution(
        full_pixels / RGB_BLOCK_PIXELS,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn replace_rgba32f_alpha(
    image: &Rgba32FImage,
    alpha: u8,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<Rgba32FImage, PilError> {
    require_avx512f(selection)?;
    let dimensions =
        checked_sample_layout(image.width(), image.height(), 16, 4, image.as_raw().len())?;
    let mut output = Rgba32FImage::try_new(image.width(), image.height())?;
    let alpha = crate::compute::pool_cpu::ops::put::helpers::put_alpha::alpha_u8_to_f32(alpha);
    let full_pixels = dimensions.total_pixels() / 4 * 4;
    let output_samples = output.as_mut();
    // SAFETY: checked sample counts bound complete groups of four RGBA32F pixels.
    unsafe {
        replace_rgba32f_blocks(
            image.as_raw().as_ptr(),
            output_samples.as_mut_ptr(),
            full_pixels,
            alpha,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        output_samples[pixel * 4..pixel * 4 + 3]
            .copy_from_slice(&image.as_raw()[pixel * 4..pixel * 4 + 3]);
        output_samples[pixel * 4 + 3] = alpha;
    }
    record_execution(full_pixels / 4, dimensions.total_pixels() - full_pixels);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn replace_rgba_blocks(source: *const u8, output: *mut u8, bytes: usize, alpha: u8) {
    // SAFETY: the caller supplies complete, equal, non-overlapping 64-byte spans.
    unsafe {
        let rgb_mask = arch::_mm512_set1_epi32(0x00ff_ffff);
        let alpha_value = arch::_mm512_set1_epi32(i32::from(alpha) << 24);
        for offset in (0..bytes).step_by(VECTOR_BYTES) {
            let value = arch::_mm512_loadu_si512(source.add(offset).cast());
            let value = arch::_mm512_or_si512(arch::_mm512_and_si512(value, rgb_mask), alpha_value);
            arch::_mm512_storeu_si512(output.add(offset).cast(), value);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn replace_luma_alpha_blocks(source: *const u8, output: *mut u8, bytes: usize, alpha: u8) {
    // SAFETY: the caller supplies complete, equal, non-overlapping 64-byte spans.
    unsafe {
        let luma_mask = arch::_mm512_set1_epi32(0x00ff_00ff);
        let alpha = i32::from(alpha) << 8 | i32::from(alpha) << 24;
        let alpha_value = arch::_mm512_set1_epi32(alpha);
        for offset in (0..bytes).step_by(VECTOR_BYTES) {
            let value = arch::_mm512_loadu_si512(source.add(offset).cast());
            let value =
                arch::_mm512_or_si512(arch::_mm512_and_si512(value, luma_mask), alpha_value);
            arch::_mm512_storeu_si512(output.add(offset).cast(), value);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn expand_luma_blocks(source: *const u8, output: *mut u8, pixels: usize, alpha: u8) {
    // SAFETY: each iteration reads 16 bytes and writes 32 bytes within checked spans.
    unsafe {
        let alpha = arch::_mm512_set1_epi32(i32::from(alpha) << 8);
        for pixel in (0..pixels).step_by(RGB_BLOCK_PIXELS) {
            let values = arch::_mm_loadu_si128(source.add(pixel).cast());
            let values = arch::_mm512_cvtepu8_epi32(values);
            let values = arch::_mm512_or_si512(values, alpha);
            let packed = arch::_mm512_cvtepi32_epi16(values);
            arch::_mm256_storeu_si256(output.add(pixel * 2).cast(), packed);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn expand_one_blocks(source: *const u8, output: *mut u8, pixels: usize, alpha: u8) {
    // SAFETY: each iteration reads 16 bytes and writes 32 bytes within checked spans.
    unsafe {
        let alpha = arch::_mm512_set1_epi32(i32::from(alpha) << 8);
        let one = arch::_mm512_set1_epi32(1);
        let maximum = arch::_mm512_set1_epi32(i32::from(u8::MAX));
        for pixel in (0..pixels).step_by(RGB_BLOCK_PIXELS) {
            let values = arch::_mm_loadu_si128(source.add(pixel).cast());
            let values = arch::_mm512_cvtepu8_epi32(values);
            let binary = arch::_mm512_mullo_epi32(arch::_mm512_min_epu32(values, one), maximum);
            let packed = arch::_mm512_cvtepi32_epi16(arch::_mm512_or_si512(binary, alpha));
            arch::_mm256_storeu_si256(output.add(pixel * 2).cast(), packed);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn expand_rgb_blocks(source: *const u8, output: *mut u8, pixels: usize, alpha: u8) {
    // SAFETY: each group has 48 source bytes; the masked gather reads only lanes
    // 0..14, and the output contains 16 writable RGBA pixels.
    unsafe {
        let offsets =
            arch::_mm512_set_epi32(45, 42, 39, 36, 33, 30, 27, 24, 21, 18, 15, 12, 9, 6, 3, 0);
        let mask = arch::_mm512_set1_epi32(0x00ff_ffff);
        let alpha = arch::_mm512_set1_epi32(i32::from(alpha) << 24);
        for pixel in (0..pixels).step_by(RGB_BLOCK_PIXELS) {
            let input = source.add(pixel * 3).cast();
            let values = arch::_mm512_mask_i32gather_epi32(
                arch::_mm512_setzero_si512(),
                0x7fff,
                offsets,
                input,
                1,
            );
            let values = arch::_mm512_or_si512(arch::_mm512_and_si512(values, mask), alpha);
            arch::_mm512_storeu_si512(output.add(pixel * 4).cast(), values);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_cmyk_blocks(source: *const u8, output: *mut u8, bytes: usize, alpha: u8) {
    // SAFETY: the caller supplies complete, equal, non-overlapping 64-byte spans.
    unsafe {
        let byte_mask = arch::_mm512_set1_epi32(255);
        let alpha = arch::_mm512_set1_epi32(i32::from(alpha) << 24);
        let one = arch::_mm512_set1_epi32(255);
        let rounding = arch::_mm512_set1_epi32(128);
        for offset in (0..bytes).step_by(VECTOR_BYTES) {
            let input = arch::_mm512_loadu_si512(source.add(offset).cast());
            let cyan = arch::_mm512_and_si512(input, byte_mask);
            let magenta = arch::_mm512_and_si512(arch::_mm512_srli_epi32(input, 8), byte_mask);
            let yellow = arch::_mm512_and_si512(arch::_mm512_srli_epi32(input, 16), byte_mask);
            let key = arch::_mm512_and_si512(arch::_mm512_srli_epi32(input, 24), byte_mask);
            let remaining = arch::_mm512_sub_epi32(one, key);
            let red = cmyk_channel(cyan, remaining, rounding);
            let green = cmyk_channel(magenta, remaining, rounding);
            let blue = cmyk_channel(yellow, remaining, rounding);
            let green = arch::_mm512_slli_epi32(green, 8);
            let blue = arch::_mm512_slli_epi32(blue, 16);
            let rgb = arch::_mm512_or_si512(
                arch::_mm512_or_si512(red, green),
                arch::_mm512_or_si512(blue, alpha),
            );
            arch::_mm512_storeu_si512(output.add(offset).cast(), rgb);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn expand_i16_blocks(source: *const u16, output: *mut u16, pixels: usize, alpha: u16) {
    // SAFETY: each iteration reads 16 u16 samples and writes 16 packed pairs.
    unsafe {
        let alpha = arch::_mm512_set1_epi32(i32::from(alpha) << 16);
        for pixel in (0..pixels).step_by(RGB_BLOCK_PIXELS) {
            let samples = arch::_mm256_loadu_si256(source.add(pixel).cast());
            let samples = arch::_mm512_cvtepu16_epi32(samples);
            let pairs = arch::_mm512_or_si512(samples, alpha);
            arch::_mm512_storeu_si512(output.add(pixel * 2).cast(), pairs);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn replace_luma_alpha16_blocks(
    source: *const u16,
    output: *mut u16,
    pixels: usize,
    alpha: u16,
) {
    // SAFETY: each iteration reads and writes 16 complete two-sample pixels.
    unsafe {
        let luma_mask = arch::_mm512_set1_epi32(0x0000_ffff);
        let alpha = arch::_mm512_set1_epi32(i32::from(alpha) << 16);
        for pixel in (0..pixels).step_by(RGB_BLOCK_PIXELS) {
            let values = arch::_mm512_loadu_si512(source.add(pixel * 2).cast());
            let values = arch::_mm512_or_si512(arch::_mm512_and_si512(values, luma_mask), alpha);
            arch::_mm512_storeu_si512(output.add(pixel * 2).cast(), values);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn expand_rgb16_blocks(source: *const u16, output: *mut u16, pixels: usize, alpha: u16) {
    // SAFETY: RGB reads for lanes 0..14 stay within each 16-pixel input group;
    // lane 15 of blue is masked, and both scatter spans cover 128 output bytes.
    unsafe {
        let red_indices =
            arch::_mm512_set_epi32(90, 84, 78, 72, 66, 60, 54, 48, 42, 36, 30, 24, 18, 12, 6, 0);
        let green_indices =
            arch::_mm512_set_epi32(92, 86, 80, 74, 68, 62, 56, 50, 44, 38, 32, 26, 20, 14, 8, 2);
        let blue_indices = arch::_mm512_set_epi32(
            94, 88, 82, 76, 70, 64, 58, 52, 46, 40, 34, 28, 22, 16, 10, 4,
        );
        let output_rg_indices = arch::_mm512_set_epi32(
            120, 112, 104, 96, 88, 80, 72, 64, 56, 48, 40, 32, 24, 16, 8, 0,
        );
        let output_ba_indices = arch::_mm512_set_epi32(
            124, 116, 108, 100, 92, 84, 76, 68, 60, 52, 44, 36, 28, 20, 12, 4,
        );
        let sample_mask = arch::_mm512_set1_epi32(0x0000_ffff);
        let alpha = arch::_mm512_set1_epi32(i32::from(alpha) << 16);
        for pixel in (0..pixels).step_by(RGB_BLOCK_PIXELS) {
            let input = source.add(pixel * 3).cast::<u8>().cast();
            let red = arch::_mm512_i32gather_epi32(red_indices, input, 1);
            let green = arch::_mm512_i32gather_epi32(green_indices, input, 1);
            let blue = arch::_mm512_mask_i32gather_epi32(
                arch::_mm512_setzero_si512(),
                0x7fff,
                blue_indices,
                input,
                1,
            );
            let red = arch::_mm512_and_si512(red, sample_mask);
            let green = arch::_mm512_slli_epi32(arch::_mm512_and_si512(green, sample_mask), 16);
            let blue = arch::_mm512_and_si512(blue, sample_mask);
            let ba = arch::_mm512_or_si512(blue, alpha);
            let output = output.add(pixel * 4).cast::<u8>().cast();
            arch::_mm512_i32scatter_epi32(
                output,
                output_rg_indices,
                arch::_mm512_or_si512(red, green),
                1,
            );
            arch::_mm512_i32scatter_epi32(output, output_ba_indices, ba, 1);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn replace_rgba16_blocks(source: *const u16, output: *mut u16, pixels: usize, alpha: u16) {
    // SAFETY: each iteration reads and writes eight complete RGBA16 pixels.
    unsafe {
        let preserve = arch::_mm512_set_epi32(
            0x0000_ffff,
            -1,
            0x0000_ffff,
            -1,
            0x0000_ffff,
            -1,
            0x0000_ffff,
            -1,
            0x0000_ffff,
            -1,
            0x0000_ffff,
            -1,
            0x0000_ffff,
            -1,
            0x0000_ffff,
            -1,
        );
        let alpha_lane = i32::from(alpha) << 16;
        let alpha = arch::_mm512_set_epi32(
            alpha_lane, 0, alpha_lane, 0, alpha_lane, 0, alpha_lane, 0, alpha_lane, 0, alpha_lane,
            0, alpha_lane, 0, alpha_lane, 0,
        );
        for pixel in (0..pixels).step_by(8) {
            let values = arch::_mm512_loadu_si512(source.add(pixel * 4).cast());
            let values = arch::_mm512_or_si512(arch::_mm512_and_si512(values, preserve), alpha);
            arch::_mm512_storeu_si512(output.add(pixel * 4).cast(), values);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn expand_rgb32f_blocks(source: *const f32, output: *mut f32, pixels: usize, alpha: f32) {
    // SAFETY: each 16-lane gather reads valid RGB samples and each scatter writes
    // a distinct in-range channel of the corresponding 16 RGBA output pixels.
    unsafe {
        let red_indices =
            arch::_mm512_set_epi32(45, 42, 39, 36, 33, 30, 27, 24, 21, 18, 15, 12, 9, 6, 3, 0);
        let green_indices =
            arch::_mm512_set_epi32(46, 43, 40, 37, 34, 31, 28, 25, 22, 19, 16, 13, 10, 7, 4, 1);
        let blue_indices =
            arch::_mm512_set_epi32(47, 44, 41, 38, 35, 32, 29, 26, 23, 20, 17, 14, 11, 8, 5, 2);
        let red_output =
            arch::_mm512_set_epi32(60, 56, 52, 48, 44, 40, 36, 32, 28, 24, 20, 16, 12, 8, 4, 0);
        let green_output =
            arch::_mm512_set_epi32(61, 57, 53, 49, 45, 41, 37, 33, 29, 25, 21, 17, 13, 9, 5, 1);
        let blue_output =
            arch::_mm512_set_epi32(62, 58, 54, 50, 46, 42, 38, 34, 30, 26, 22, 18, 14, 10, 6, 2);
        let alpha_output =
            arch::_mm512_set_epi32(63, 59, 55, 51, 47, 43, 39, 35, 31, 27, 23, 19, 15, 11, 7, 3);
        let alpha = arch::_mm512_set1_ps(alpha);
        for pixel in (0..pixels).step_by(RGB_BLOCK_PIXELS) {
            let input = source.add(pixel * 3);
            let red = arch::_mm512_i32gather_ps(red_indices, input, 4);
            let green = arch::_mm512_i32gather_ps(green_indices, input, 4);
            let blue = arch::_mm512_i32gather_ps(blue_indices, input, 4);
            let destination = output.add(pixel * 4);
            arch::_mm512_i32scatter_ps(destination, red_output, red, 4);
            arch::_mm512_i32scatter_ps(destination, green_output, green, 4);
            arch::_mm512_i32scatter_ps(destination, blue_output, blue, 4);
            arch::_mm512_i32scatter_ps(destination, alpha_output, alpha, 4);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn replace_rgba32f_blocks(source: *const f32, output: *mut f32, pixels: usize, alpha: f32) {
    // SAFETY: each iteration reads and writes four complete RGBA32F pixels.
    unsafe {
        let alpha_lanes = arch::_mm512_set1_ps(alpha);
        for pixel in (0..pixels).step_by(4) {
            let offset = pixel * 4;
            let values = arch::_mm512_loadu_ps(source.add(offset));
            let values = arch::_mm512_mask_mov_ps(values, 0x8888, alpha_lanes);
            arch::_mm512_storeu_ps(output.add(offset), values);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
pub(crate) unsafe fn cmyk_channel(
    color: arch::__m512i,
    remaining: arch::__m512i,
    rounding: arch::__m512i,
) -> arch::__m512i {
    // SAFETY: this helper is called only by the AVX-512F target-feature leaf.
    {
        let product = arch::_mm512_mullo_epi32(color, remaining);
        let adjusted = arch::_mm512_add_epi32(product, rounding);
        let numerator = arch::_mm512_add_epi32(arch::_mm512_srli_epi32(adjusted, 8), adjusted);
        let quotient = arch::_mm512_srli_epi32(numerator, 8);
        arch::_mm512_sub_epi32(remaining, quotient)
    }
}
