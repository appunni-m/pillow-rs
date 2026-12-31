//! AVX-512F projections from exact native u16 Convert source modes.
// TODO(pillow-rs#3ptb): verify every I;16 endian source/target pair's output,
// fault order, selection receipt, native execution, and full-call latency.

#![allow(unsafe_code)]

use super::clip;
use crate::checked_dims::CheckedDims;
use crate::compute::{
    Architecture,
    pool_cpu::helpers::allocation::try_buffer_with_capacity,
    registry::support::{Backend, OperationId, StrategyGuard, StrategySelection},
};
use crate::error::PilError;
use crate::raster::{DynamicImage, ImageBuffer, Mode, Pixel};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

const PIXELS_PER_BLOCK: usize = 16;

/// Converts native u16 samples into an exact AVX-512F target carrier.
// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &super::Samples,
    target: Mode,
    selection: StrategySelection,
    source_mode: Mode,
) -> Result<DynamicImage, PilError> {
    validate_selection(target, &selection, source_mode)?;
    let source_dims = CheckedDims::new_allow_empty(source.width(), source.height(), 2)?;
    if source.as_raw().len() != source_dims.total_pixels() {
        return Err(PilError::InternalError(
            "I;16 AVX-512F source samples do not match dimensions".into(),
        ));
    }
    let pixels = source_dims.total_pixels();
    let vector_pixels = pixels / PIXELS_PER_BLOCK * PIXELS_PER_BLOCK;
    let channels = target_channels(target)?;
    let output_dims = CheckedDims::new_allow_empty(source.width(), source.height(), channels)?;
    let mut output = try_buffer_with_capacity(output_dims.total_bytes())?;
    output.resize(output_dims.total_bytes(), 0);
    match target {
        Mode::ImageLuma8 | Mode::ImagePalette8 => {
            // SAFETY: the exact-target guard proves AVX-512F and a full block.
            unsafe { convert_byte_blocks(source.as_raw(), &mut output, vector_pixels) };
        }
        Mode::ImageLumaA8 | Mode::ImagePaletteAlpha8 => {
            // SAFETY: each full block writes sixteen two-byte output pixels.
            unsafe { convert_luma_alpha_blocks(source.as_raw(), &mut output, vector_pixels) };
        }
        Mode::ImageRgb8 | Mode::ImageYCbCr8 | Mode::ImageHsv8 => {
            // SAFETY: admission checked host AVX-512F support and the exact
            // source extent; each block writes sixteen three-byte pixels.
            unsafe {
                convert_three_byte_blocks(source.as_raw(), &mut output, vector_pixels, target)
            };
        }
        Mode::ImageRgba8 | Mode::ImageRgbx8 => {
            // SAFETY: each full block writes sixteen four-byte output pixels.
            unsafe {
                convert_four_byte_blocks::<false>(source.as_raw(), &mut output, vector_pixels)
            };
        }
        Mode::ImageCmyk8 => {
            // SAFETY: each full block writes sixteen four-byte output pixels.
            unsafe {
                convert_four_byte_blocks::<true>(source.as_raw(), &mut output, vector_pixels)
            };
        }
        Mode::ImageI32 => {
            // SAFETY: each full block writes sixteen four-byte i32 samples.
            unsafe { convert_i32_blocks(source.as_raw(), &mut output, vector_pixels) };
        }
        Mode::ImageF32 => {
            // SAFETY: each full block writes sixteen four-byte f32 samples.
            unsafe { convert_f32_blocks(source.as_raw(), &mut output, vector_pixels) };
        }
        _ => unreachable!("I;16 AVX-512F target validation admitted another mode"),
    }
    for pixel in vector_pixels..pixels {
        write_scalar_sample(source.as_raw()[pixel], pixel, target, &mut output);
    }
    record_path(target, vector_pixels, pixels);
    crate::compute::record_pipeline_allocation(output.capacity());
    finish_bytes(source, target, output)
}

/// Converts native u16 samples into a palette target and attaches its metadata.
// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target(
    source: &super::Samples,
    target: Mode,
    selection: StrategySelection,
    source_mode: Mode,
) -> Result<crate::compute::pool_cpu::ops::color::ops::PreparedConvertOutput, PilError> {
    let wrapper_metadata = match target {
        Mode::ImagePalette8 => {
            crate::compute::pool_cpu::ops::color::ops::ConvertWrapperMetadata::PreserveSource
        }
        Mode::ImagePaletteAlpha8 => {
            crate::compute::pool_cpu::ops::color::ops::ConvertWrapperMetadata::ExifOnly
        }
        _ => {
            return Err(PilError::InternalError(
                "I;16 palette strategy received a non-palette target".into(),
            ));
        }
    };
    let image = execute(source, target, selection, source_mode)?;
    Ok(
        crate::compute::pool_cpu::ops::color::ops::PreparedConvertOutput {
            image,
            palette: Some(
                crate::compute::pool_cpu::helpers::quantization::identity_grayscale_palette()?,
            ),
            palette_alpha: None,
            wrapper_metadata: Some(wrapper_metadata),
        },
    )
}

// VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=pending
fn validate_selection(
    target: Mode,
    selection: &StrategySelection,
    source_mode: Mode,
) -> Result<(), PilError> {
    if !matches!(
        source_mode,
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N
    ) || !supports_target(target)
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || selection.implementation.operation != OperationId::Convert
        || selection.implementation.mode != source_mode
        || selection.implementation.backend != Backend::Cpu
        || selection.implementation.architecture != Architecture::Avx512F
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || selection.guard
            != (StrategyGuard::ConvertI16Avx512F {
                target_mode: target,
            })
    {
        return Err(PilError::InternalError(
            "I;16 Convert received an ineligible AVX-512F strategy".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn supports_target(target: Mode) -> bool {
    matches!(
        target,
        Mode::ImageLuma8
            | Mode::ImageLumaA8
            | Mode::ImageRgb8
            | Mode::ImageRgba8
            | Mode::ImageRgbx8
            | Mode::ImageCmyk8
            | Mode::ImageYCbCr8
            | Mode::ImageHsv8
            | Mode::ImageI32
            | Mode::ImageF32
            | Mode::ImagePalette8
            | Mode::ImagePaletteAlpha8
    )
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn target_channels(target: Mode) -> Result<u8, PilError> {
    match target {
        Mode::ImageLuma8 | Mode::ImagePalette8 => Ok(1),
        Mode::ImageLumaA8 | Mode::ImagePaletteAlpha8 => Ok(2),
        Mode::ImageRgb8 | Mode::ImageYCbCr8 | Mode::ImageHsv8 => Ok(3),
        Mode::ImageRgba8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
        | Mode::ImageI32
        | Mode::ImageF32 => Ok(4),
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn write_scalar_sample(sample: u16, pixel: usize, target: Mode, output: &mut [u8]) {
    let clipped = clip(sample);
    let offset = pixel * usize::from(target_channels(target).expect("validated target"));
    match target {
        Mode::ImageLuma8 | Mode::ImagePalette8 => output[offset] = clipped,
        Mode::ImageLumaA8 | Mode::ImagePaletteAlpha8 => {
            output[offset..offset + 2].copy_from_slice(&[clipped, u8::MAX]);
        }
        Mode::ImageRgb8 => output[offset..offset + 3].copy_from_slice(&[clipped, clipped, clipped]),
        Mode::ImageYCbCr8 => output[offset..offset + 3].copy_from_slice(&[clipped, 128, 128]),
        Mode::ImageHsv8 => output[offset..offset + 3].copy_from_slice(&[0, 0, clipped]),
        Mode::ImageRgba8 | Mode::ImageRgbx8 => {
            output[offset..offset + 4].copy_from_slice(&[clipped, clipped, clipped, u8::MAX]);
        }
        Mode::ImageCmyk8 => {
            output[offset..offset + 4].copy_from_slice(&[0, 0, 0, u8::MAX.wrapping_sub(clipped)]);
        }
        Mode::ImageI32 => {
            output[offset..offset + 4].copy_from_slice(&i32::from(sample).to_le_bytes());
        }
        Mode::ImageF32 => {
            output[offset..offset + 4].copy_from_slice(&f32::from(sample).to_le_bytes());
        }
        _ => unreachable!("scalar byte target was validated"),
    }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn record_path(target: Mode, vector_pixels: usize, pixels: usize) {
    let path = match target {
        Mode::ImageLuma8 => "avx512f-i16-to-luma",
        Mode::ImageLumaA8 => "avx512f-i16-to-luma-alpha",
        Mode::ImageRgb8 => "avx512f-i16-to-rgb",
        Mode::ImageRgba8 => "avx512f-i16-to-rgba",
        Mode::ImageRgbx8 => "avx512f-i16-to-rgbx",
        Mode::ImageCmyk8 => "avx512f-i16-to-cmyk",
        Mode::ImageYCbCr8 => "avx512f-i16-to-ycbcr",
        Mode::ImageHsv8 => "avx512f-i16-to-hsv",
        Mode::ImageI32 => "avx512f-i16-to-i32",
        Mode::ImageF32 => "avx512f-i16-to-f32",
        Mode::ImagePalette8 => "avx512f-i16-to-palette",
        Mode::ImagePaletteAlpha8 => "avx512f-i16-to-palette-alpha",
        _ => unreachable!("AVX-512F receipt requested for another target"),
    };
    if vector_pixels == 0 {
        crate::compute::record_pipeline_operation_path("scalar-control");
        return;
    }
    crate::compute::record_pipeline_operation_vector_blocks(
        (vector_pixels / PIXELS_PER_BLOCK) as u64,
    );
    crate::compute::record_pipeline_operation_scalar_tail((pixels - vector_pixels) as u64);
    crate::compute::record_pipeline_operation_path(path);
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn finish_bytes(
    source: &super::Samples,
    target: Mode,
    output: Vec<u8>,
) -> Result<DynamicImage, PilError> {
    let image = match target {
        Mode::ImageLuma8 => byte_buffer(source, output).map(DynamicImage::ImageLuma8),
        Mode::ImagePalette8 => byte_buffer(source, output).map(DynamicImage::ImagePalette8),
        Mode::ImageLumaA8 => byte_buffer(source, output).map(DynamicImage::ImageLumaA8),
        Mode::ImageRgb8 => byte_buffer(source, output).map(DynamicImage::ImageRgb8),
        Mode::ImageYCbCr8 => byte_buffer(source, output).map(DynamicImage::ImageYCbCr8),
        Mode::ImageHsv8 => byte_buffer(source, output).map(DynamicImage::ImageHsv8),
        Mode::ImagePaletteAlpha8 => {
            byte_buffer(source, output).map(DynamicImage::ImagePaletteAlpha8)
        }
        Mode::ImageRgba8 => byte_buffer(source, output).map(DynamicImage::ImageRgba8),
        Mode::ImageRgbx8 => byte_buffer(source, output).map(DynamicImage::ImageRgbx8),
        Mode::ImageCmyk8 => byte_buffer(source, output).map(DynamicImage::ImageCmyk8),
        Mode::ImageI32 => byte_buffer(source, output).map(DynamicImage::ImageI32),
        Mode::ImageF32 => byte_buffer(source, output).map(DynamicImage::ImageF32),
        _ => None,
    };
    image.ok_or_else(|| PilError::InternalError("I;16 AVX-512F output shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn byte_buffer<P: Pixel<Subpixel = u8>>(
    source: &super::Samples,
    output: Vec<u8>,
) -> Option<ImageBuffer<P, Vec<u8>>> {
    ImageBuffer::from_raw(source.width(), source.height(), output)
}

/// Widens sixteen native u16 samples and clamps them to the Pillow byte range.
///
/// # Safety
/// AVX-512F must be available and a complete sixteen-sample block must exist
/// at `offset` in `source`.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn clipped_lanes(source: &[u16], offset: usize) -> arch::__m512i {
    // SAFETY: the caller validates a complete block and supplies native u16 storage.
    unsafe {
        let packed = arch::_mm256_loadu_si256(source.as_ptr().add(offset).cast());
        let widened = arch::_mm512_cvtepu16_epi32(packed);
        arch::_mm512_min_epu32(widened, arch::_mm512_set1_epi32(255))
    }
}

/// Writes clamped I;16 projections as one-byte output pixels.
///
/// # Safety
/// AVX-512F must be available, the pixel count must be a multiple of sixteen,
/// and the output must have one byte per source sample.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_byte_blocks(source: &[u16], output: &mut [u8], pixels: usize) {
    for offset in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: each iteration covers a complete checked block.
        let clipped = unsafe { clipped_lanes(source, offset) };
        // SAFETY: narrowing writes sixteen bytes at the matching pixel offset.
        unsafe {
            let bytes = arch::_mm512_cvtepi32_epi8(clipped);
            arch::_mm_storeu_si128(output.as_mut_ptr().add(offset).cast(), bytes);
        }
    }
}

/// Writes clamped I;16 samples with an opaque alpha byte.
///
/// # Safety
/// AVX-512F must be available, the pixel count must be a multiple of sixteen,
/// and the output must have two bytes per source sample.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_luma_alpha_blocks(source: &[u16], output: &mut [u8], pixels: usize) {
    for offset in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: each iteration covers a complete checked block.
        let clipped = unsafe { clipped_lanes(source, offset) };
        let packed = arch::_mm512_or_si512(clipped, arch::_mm512_set1_epi32(0xff00));
        // SAFETY: narrowing writes sixteen complete two-byte pixels.
        unsafe {
            let pairs = arch::_mm512_cvtepi32_epi16(packed);
            arch::_mm256_storeu_si256(output.as_mut_ptr().add(offset * 2).cast(), pairs);
        }
    }
}

/// Clips sixteen samples in AVX-512F and packs the exact RGB-family lanes.
///
/// RGB repeats the clipped value, YCbCr uses neutral chroma, and HSV uses zero
/// hue and saturation. AVX-512F has no byte compaction, so vector clipping is
/// followed by scalar triplet packing to preserve each mode's three-byte layout.
///
/// # Safety
/// AVX-512F must be available, `pixels` must be a multiple of sixteen, and
/// the source and output must cover the corresponding three-byte pixels.
/// `target` must be RGB, YCbCr, or HSV.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_three_byte_blocks(
    source: &[u16],
    output: &mut [u8],
    pixels: usize,
    target: Mode,
) {
    for offset in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: each iteration covers sixteen validated source samples.
        let clipped = unsafe { clipped_lanes(source, offset) };
        let mut lanes = [0u32; PIXELS_PER_BLOCK];
        // SAFETY: the stack array covers all sixteen widened lanes.
        unsafe { arch::_mm512_storeu_si512(lanes.as_mut_ptr().cast(), clipped) };
        for (lane, sample) in lanes.into_iter().enumerate() {
            write_scalar_sample(sample as u16, offset + lane, target, output);
        }
    }
}

/// Writes clamped grayscale bytes into RGBA/RGBX or CMYK pixels.
///
/// # Safety
/// AVX-512F must be available, the pixel count must be a multiple of sixteen,
/// and the output must have four bytes per source sample.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_four_byte_blocks<const CMYK: bool>(
    source: &[u16],
    output: &mut [u8],
    pixels: usize,
) {
    for offset in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: each iteration covers a complete checked block.
        let clipped = unsafe { clipped_lanes(source, offset) };
        let packed = if CMYK {
            let key = arch::_mm512_sub_epi32(arch::_mm512_set1_epi32(255), clipped);
            arch::_mm512_slli_epi32::<24>(key)
        } else {
            arch::_mm512_or_si512(
                arch::_mm512_or_si512(clipped, arch::_mm512_slli_epi32::<8>(clipped)),
                arch::_mm512_or_si512(
                    arch::_mm512_slli_epi32::<16>(clipped),
                    arch::_mm512_set1_epi32(0xff00_0000u32 as i32),
                ),
            )
        };
        // SAFETY: each store writes sixteen complete four-byte pixels.
        unsafe {
            arch::_mm512_storeu_si512(output.as_mut_ptr().add(offset * 4).cast(), packed);
        }
    }
}

/// Widens u16 input samples into complete i32 output pixels.
///
/// # Safety
/// AVX-512F must be available, the pixel count must be a multiple of sixteen,
/// and the output must have four bytes per source sample.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_i32_blocks(source: &[u16], output: &mut [u8], pixels: usize) {
    for offset in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: each iteration covers a complete checked block.
        unsafe {
            let packed = arch::_mm256_loadu_si256(source.as_ptr().add(offset).cast());
            let widened = arch::_mm512_cvtepu16_epi32(packed);
            arch::_mm512_storeu_si512(output.as_mut_ptr().add(offset * 4).cast(), widened);
        }
    }
}

/// Converts sixteen native u16 samples exactly to float32 output samples.
///
/// # Safety
/// AVX-512F must be available, the pixel count must be a multiple of sixteen,
/// and the output must have four bytes per source sample.
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn convert_f32_blocks(source: &[u16], output: &mut [u8], pixels: usize) {
    for offset in (0..pixels).step_by(PIXELS_PER_BLOCK) {
        // SAFETY: each iteration covers a complete checked block.
        unsafe {
            let packed = arch::_mm256_loadu_si256(source.as_ptr().add(offset).cast());
            let widened = arch::_mm512_cvtepu16_epi32(packed);
            let values = arch::_mm512_cvtepi32_ps(widened);
            arch::_mm512_storeu_ps(output.as_mut_ptr().add(offset * 4).cast(), values);
        }
    }
}
