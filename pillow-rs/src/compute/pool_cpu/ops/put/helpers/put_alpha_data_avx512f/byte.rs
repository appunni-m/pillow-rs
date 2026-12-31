#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

use super::{BYTE_GROUP, checked_layout, record_execution, require_avx512f};
use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::bytes::{
    hidden_lanes::default_hidden_lanes_for_bytes,
    unpremultiply::{
        avx512f::{ALPHA_RECIPROCALS, unpremultiply_byte_lanes},
        unpremultiply_byte,
    },
};
use crate::compute::pool_cpu::ops::put::helpers::{
    alpha_mask::normalize_sample, put_alpha::set_default_alpha_output_hidden_lanes,
    put_alpha_data::AlphaDataInput,
};
use crate::error::PilError;
use crate::raster::{GrayAlphaImage, GrayImage, Luma, LumaA, Mode, Rgb, RgbImage, Rgba, RgbaImage};

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn one_to_la(
    input: AlphaDataInput<'_, Luma<u8>>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<GrayAlphaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 1)?;
    input.mask.with_samples(
        |mask| expand_luma::<true, true>(input.image, mask, dimensions, Mode::ImageLumaA8),
        |mask| expand_luma::<true, false>(input.image, mask, dimensions, Mode::ImageLumaA8),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn luma_to_alpha(
    input: AlphaDataInput<'_, Luma<u8>>,
    output_mode: Mode,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<GrayAlphaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 1)?;
    input.mask.with_samples(
        |mask| expand_luma::<false, true>(input.image, mask, dimensions, output_mode),
        |mask| expand_luma::<false, false>(input.image, mask, dimensions, output_mode),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn replace_la(
    input: AlphaDataInput<'_, LumaA<u8>>,
    output_mode: Mode,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<GrayAlphaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 2)?;
    input.mask.with_samples(
        |mask| replace_la_samples::<true>(input.image, mask, dimensions, output_mode),
        |mask| replace_la_samples::<false>(input.image, mask, dimensions, output_mode),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn expand_luma<const SOURCE_ONE: bool, const MASK_ONE: bool>(
    image: &GrayImage,
    mask: &[u8],
    dimensions: CheckedDims,
    output_mode: Mode,
) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(image.width(), image.height())?;
    let full_pixels = dimensions.total_pixels() / BYTE_GROUP * BYTE_GROUP;
    let bytes = output.as_mut();
    // SAFETY: checked_layout validates both input spans; the rounded count
    // bounds complete 16-sample source/mask loads and 32-byte output stores.
    unsafe {
        expand_luma_blocks::<SOURCE_ONE, MASK_ONE>(
            image.as_raw().as_ptr(),
            mask.as_ptr(),
            bytes.as_mut_ptr(),
            full_pixels,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        let luma = image.as_raw()[pixel];
        bytes[pixel * 2] = if SOURCE_ONE && luma != 0 {
            u8::MAX
        } else {
            luma
        };
        bytes[pixel * 2 + 1] = normalize_sample::<MASK_ONE>(mask[pixel]);
    }
    set_default_alpha_output_hidden_lanes(&mut output, output_mode)?;
    record_execution(
        full_pixels / BYTE_GROUP,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn replace_la_samples<const MASK_ONE: bool>(
    image: &GrayAlphaImage,
    mask: &[u8],
    dimensions: CheckedDims,
    output_mode: Mode,
) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(image.width(), image.height())?;
    if !output.remap_hidden_pixel_lanes_from(image, |index| index)? {
        return Err(PilError::InternalError(
            "AVX-512F PutAlphaData could not copy hidden LA/PA lanes".into(),
        ));
    }
    let hidden_lanes = output.take_hidden_pixel_lanes();
    let bytes = output.as_mut();
    let full_pixels = dimensions.total_pixels() / BYTE_GROUP * BYTE_GROUP;
    // SAFETY: checked_layout validates both input spans; each masked final
    // gather lane is restored below so vector reads stay within the image.
    unsafe {
        replace_la_blocks::<MASK_ONE>(
            image.as_raw().as_ptr(),
            mask.as_ptr(),
            bytes.as_mut_ptr(),
            full_pixels,
        );
    }
    for block in (BYTE_GROUP - 1..full_pixels).step_by(BYTE_GROUP) {
        bytes[block * 2] = image.as_raw()[block * 2];
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        bytes[pixel * 2] = image.as_raw()[pixel * 2];
        bytes[pixel * 2 + 1] = normalize_sample::<MASK_ONE>(mask[pixel]);
    }
    if !output.replace_hidden_pixel_lanes(hidden_lanes) {
        return Err(PilError::InternalError(
            "AVX-512F PutAlphaData could not restore hidden LA/PA lanes".into(),
        ));
    }
    if !matches!(output_mode, Mode::ImageLumaA8 | Mode::ImagePaletteAlpha8) {
        return Err(PilError::InternalError(
            "PutAlphaData omitted lanes require an LA or PA output mode".into(),
        ));
    }
    let blocks = full_pixels / BYTE_GROUP;
    record_execution(blocks, dimensions.total_pixels() - full_pixels + blocks);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn rgb_to_rgba(
    input: AlphaDataInput<'_, Rgb<u8>>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<RgbaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 3)?;
    input.mask.with_samples(
        |mask| rgb_to_rgba_samples::<true>(input.image, mask, dimensions),
        |mask| rgb_to_rgba_samples::<false>(input.image, mask, dimensions),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn rgb_to_rgba_samples<const MASK_ONE: bool>(
    image: &RgbImage,
    mask: &[u8],
    dimensions: CheckedDims,
) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(image.width(), image.height())?;
    let bytes = output.as_mut();
    let full_pixels = dimensions.total_pixels() / BYTE_GROUP * BYTE_GROUP;
    // SAFETY: checked_layout validates the packed source and mask lengths;
    // gather lane 15 is masked and written below.
    unsafe {
        rgb_to_rgba_blocks::<MASK_ONE>(
            image.as_raw().as_ptr(),
            mask.as_ptr(),
            bytes.as_mut_ptr(),
            full_pixels,
        );
    }
    for block in (BYTE_GROUP - 1..full_pixels).step_by(BYTE_GROUP) {
        write_rgb_pixel::<MASK_ONE>(image.as_raw(), mask, bytes, block);
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        write_rgb_pixel::<MASK_ONE>(image.as_raw(), mask, bytes, pixel);
    }
    let blocks = full_pixels / BYTE_GROUP;
    record_execution(blocks, dimensions.total_pixels() - full_pixels + blocks);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn write_rgb_pixel<const MASK_ONE: bool>(
    source: &[u8],
    mask: &[u8],
    output: &mut [u8],
    pixel: usize,
) {
    let source_offset = pixel * 3;
    let output_offset = pixel * 4;
    output[output_offset..output_offset + 3]
        .copy_from_slice(&source[source_offset..source_offset + 3]);
    output[output_offset + 3] = normalize_sample::<MASK_ONE>(mask[pixel]);
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn rgba_replace_alpha(
    input: AlphaDataInput<'_, Rgba<u8>>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<RgbaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 4)?;
    input.mask.with_samples(
        |mask| rgba_replace_alpha_samples::<true>(input.image, mask, dimensions),
        |mask| rgba_replace_alpha_samples::<false>(input.image, mask, dimensions),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn rgba_replace_alpha_samples<const MASK_ONE: bool>(
    image: &RgbaImage,
    mask: &[u8],
    dimensions: CheckedDims,
) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(image.width(), image.height())?;
    let bytes = output.as_mut();
    let full_pixels = dimensions.total_pixels() / BYTE_GROUP * BYTE_GROUP;
    // SAFETY: checked_layout validates both 64-byte source/output blocks and
    // the 16-byte mask loads; all remaining pixels use the scalar loop.
    unsafe {
        rgba_replace_alpha_blocks::<MASK_ONE>(
            image.as_raw().as_ptr(),
            mask.as_ptr(),
            bytes.as_mut_ptr(),
            full_pixels,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        let offset = pixel * 4;
        bytes[offset..offset + 3].copy_from_slice(&image.as_raw()[offset..offset + 3]);
        bytes[offset + 3] = normalize_sample::<MASK_ONE>(mask[pixel]);
    }
    record_execution(
        full_pixels / BYTE_GROUP,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn la_premultiplied_replace_alpha(
    input: AlphaDataInput<'_, LumaA<u8>>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<GrayAlphaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 2)?;
    input.mask.with_samples(
        |mask| la_premultiplied_samples::<true>(input.image, mask, dimensions),
        |mask| la_premultiplied_samples::<false>(input.image, mask, dimensions),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn la_premultiplied_samples<const MASK_ONE: bool>(
    image: &GrayAlphaImage,
    mask: &[u8],
    dimensions: CheckedDims,
) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(image.width(), image.height())?;
    let bytes = output.as_mut();
    let full_pixels = dimensions.total_pixels() / BYTE_GROUP * BYTE_GROUP;
    // SAFETY: checked_layout validates exact two-byte pixels and equal mask
    // dimensions; each complete block writes sixteen LA pixels.
    unsafe {
        la_premultiplied_blocks::<MASK_ONE>(
            image.as_raw().as_ptr(),
            mask.as_ptr(),
            bytes.as_mut_ptr(),
            full_pixels,
        );
    }
    for pixel in (BYTE_GROUP - 1..full_pixels).step_by(BYTE_GROUP) {
        let offset = pixel * 2;
        bytes[offset] = unpremultiply_byte(image.as_raw()[offset], image.as_raw()[offset + 1]);
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        let offset = pixel * 2;
        bytes[offset] = unpremultiply_byte(image.as_raw()[offset], image.as_raw()[offset + 1]);
        bytes[offset + 1] = normalize_sample::<MASK_ONE>(mask[pixel]);
    }
    let hidden_lanes =
        default_hidden_lanes_for_bytes(Mode::ImageLumaA8, bytes, dimensions.total_pixels())?;
    if !output.replace_hidden_pixel_lanes(hidden_lanes) {
        return Err(PilError::InternalError(
            "AVX-512F PutAlphaData could not prepare unpremultiplied LA lanes".into(),
        ));
    }
    let blocks = full_pixels / BYTE_GROUP;
    record_execution(blocks, dimensions.total_pixels() - full_pixels + blocks);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn rgb_premultiplied_replace_alpha(
    input: AlphaDataInput<'_, Rgba<u8>>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<RgbaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 4)?;
    input.mask.with_samples(
        |mask| rgba_premultiplied_samples::<true>(input.image, mask, dimensions),
        |mask| rgba_premultiplied_samples::<false>(input.image, mask, dimensions),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn rgba_premultiplied_samples<const MASK_ONE: bool>(
    image: &RgbaImage,
    mask: &[u8],
    dimensions: CheckedDims,
) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(image.width(), image.height())?;
    let bytes = output.as_mut();
    let full_pixels = dimensions.total_pixels() / BYTE_GROUP * BYTE_GROUP;
    // SAFETY: checked_layout validates equal packed RGBA and mask extents;
    // every vector iteration reads and writes sixteen complete pixels.
    unsafe {
        rgba_premultiplied_blocks::<MASK_ONE>(
            image.as_raw().as_ptr(),
            mask.as_ptr(),
            bytes.as_mut_ptr(),
            full_pixels,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        let offset = pixel * 4;
        let alpha = image.as_raw()[offset + 3];
        bytes[offset] = unpremultiply_byte(image.as_raw()[offset], alpha);
        bytes[offset + 1] = unpremultiply_byte(image.as_raw()[offset + 1], alpha);
        bytes[offset + 2] = unpremultiply_byte(image.as_raw()[offset + 2], alpha);
        bytes[offset + 3] = normalize_sample::<MASK_ONE>(mask[pixel]);
    }
    record_execution(
        full_pixels / BYTE_GROUP,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn cmyk_to_rgba(
    input: AlphaDataInput<'_, Rgba<u8>>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<RgbaImage, PilError> {
    require_avx512f(selection)?;
    let dimensions = checked_layout(input.image, input.mask.image(), 4)?;
    input.mask.with_samples(
        |mask| cmyk_to_rgba_samples::<true>(input.image, mask, dimensions),
        |mask| cmyk_to_rgba_samples::<false>(input.image, mask, dimensions),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn cmyk_to_rgba_samples<const MASK_ONE: bool>(
    image: &RgbaImage,
    mask: &[u8],
    dimensions: CheckedDims,
) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(image.width(), image.height())?;
    let bytes = output.as_mut();
    let full_pixels = dimensions.total_pixels() / BYTE_GROUP * BYTE_GROUP;
    // SAFETY: checked_layout validates equal, packed 4-byte source/output
    // spans and 16 mask samples for each AVX-512F block.
    unsafe {
        cmyk_to_rgba_blocks::<MASK_ONE>(
            image.as_raw().as_ptr(),
            mask.as_ptr(),
            bytes.as_mut_ptr(),
            full_pixels,
        );
    }
    for pixel in full_pixels..dimensions.total_pixels() {
        let offset = pixel * 4;
        let [red, green, blue] = crate::color::cmyk_pixel_to_rgb([
            image.as_raw()[offset],
            image.as_raw()[offset + 1],
            image.as_raw()[offset + 2],
            image.as_raw()[offset + 3],
        ]);
        bytes[offset..offset + 4].copy_from_slice(&[
            red,
            green,
            blue,
            normalize_sample::<MASK_ONE>(mask[pixel]),
        ]);
    }
    record_execution(
        full_pixels / BYTE_GROUP,
        dimensions.total_pixels() - full_pixels,
    );
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn expand_luma_blocks<const SOURCE_ONE: bool, const MASK_ONE: bool>(
    source: *const u8,
    mask: *const u8,
    output: *mut u8,
    pixels: usize,
) {
    // SAFETY: caller supplies 16 readable source and mask bytes and 32 output
    // bytes for each iteration.
    unsafe {
        let one = arch::_mm512_set1_epi32(1);
        let byte_max = arch::_mm512_set1_epi32(i32::from(u8::MAX));
        let alpha_shift = arch::_mm512_set1_epi32(8);
        for pixel in (0..pixels).step_by(BYTE_GROUP) {
            let source_bytes = arch::_mm_loadu_si128(source.add(pixel).cast());
            let mask_bytes = arch::_mm_loadu_si128(mask.add(pixel).cast());
            let mut luma = arch::_mm512_cvtepu8_epi32(source_bytes);
            let mut alpha = arch::_mm512_cvtepu8_epi32(mask_bytes);
            if SOURCE_ONE {
                luma = arch::_mm512_mullo_epi32(arch::_mm512_min_epu32(luma, one), byte_max);
            }
            if MASK_ONE {
                alpha = arch::_mm512_mullo_epi32(arch::_mm512_min_epu32(alpha, one), byte_max);
            }
            let values = arch::_mm512_or_si512(luma, arch::_mm512_sllv_epi32(alpha, alpha_shift));
            let packed = arch::_mm512_cvtepi32_epi16(values);
            arch::_mm256_storeu_si256(output.add(pixel * 2).cast(), packed);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn replace_la_blocks<const MASK_ONE: bool>(
    source: *const u8,
    mask: *const u8,
    output: *mut u8,
    pixels: usize,
) {
    // SAFETY: lanes 0..14 read complete source pixels; the final overlapping
    // dword gather is masked and the caller writes that pixel scalarly.
    unsafe {
        let indices =
            arch::_mm512_set_epi32(30, 28, 26, 24, 22, 20, 18, 16, 14, 12, 10, 8, 6, 4, 2, 0);
        let luma_mask = arch::_mm512_set1_epi32(255);
        let one = arch::_mm512_set1_epi32(1);
        let maximum = arch::_mm512_set1_epi32(i32::from(u8::MAX));
        let alpha_shift = arch::_mm512_set1_epi32(8);
        for pixel in (0..pixels).step_by(BYTE_GROUP) {
            let source = source.add(pixel * 2).cast();
            let values = arch::_mm512_mask_i32gather_epi32(
                arch::_mm512_setzero_si512(),
                0x7fff,
                indices,
                source,
                1,
            );
            let luma = arch::_mm512_and_si512(values, luma_mask);
            let mask_bytes = arch::_mm_loadu_si128(mask.add(pixel).cast());
            let mut alpha = arch::_mm512_cvtepu8_epi32(mask_bytes);
            if MASK_ONE {
                alpha = arch::_mm512_mullo_epi32(arch::_mm512_min_epu32(alpha, one), maximum);
            }
            let values = arch::_mm512_or_si512(luma, arch::_mm512_sllv_epi32(alpha, alpha_shift));
            let packed = arch::_mm512_cvtepi32_epi16(values);
            arch::_mm256_storeu_si256(output.add(pixel * 2).cast(), packed);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn rgb_to_rgba_blocks<const MASK_ONE: bool>(
    source: *const u8,
    mask: *const u8,
    output: *mut u8,
    pixels: usize,
) {
    // SAFETY: source gather lanes 0..14 remain within 48 bytes; lane 15 is
    // masked and the caller copies it through the scalar helper.
    unsafe {
        let indices =
            arch::_mm512_set_epi32(45, 42, 39, 36, 33, 30, 27, 24, 21, 18, 15, 12, 9, 6, 3, 0);
        let rgb_mask = arch::_mm512_set1_epi32(0x00ff_ffff);
        let one = arch::_mm512_set1_epi32(1);
        let maximum = arch::_mm512_set1_epi32(i32::from(u8::MAX));
        let alpha_shift = arch::_mm512_set1_epi32(24);
        for pixel in (0..pixels).step_by(BYTE_GROUP) {
            let input = source.add(pixel * 3).cast();
            let rgb = arch::_mm512_mask_i32gather_epi32(
                arch::_mm512_setzero_si512(),
                0x7fff,
                indices,
                input,
                1,
            );
            let mask_bytes = arch::_mm_loadu_si128(mask.add(pixel).cast());
            let mut alpha = arch::_mm512_cvtepu8_epi32(mask_bytes);
            if MASK_ONE {
                alpha = arch::_mm512_mullo_epi32(arch::_mm512_min_epu32(alpha, one), maximum);
            }
            let alpha = arch::_mm512_sllv_epi32(alpha, alpha_shift);
            let values = arch::_mm512_or_si512(arch::_mm512_and_si512(rgb, rgb_mask), alpha);
            arch::_mm512_storeu_si512(output.add(pixel * 4).cast(), values);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn rgba_replace_alpha_blocks<const MASK_ONE: bool>(
    source: *const u8,
    mask: *const u8,
    output: *mut u8,
    pixels: usize,
) {
    // SAFETY: each iteration reads/writes 16 complete RGBA pixels and 16 mask
    // bytes within spans validated by the caller.
    unsafe {
        let rgb_mask = arch::_mm512_set1_epi32(0x00ff_ffff);
        let one = arch::_mm512_set1_epi32(1);
        let maximum = arch::_mm512_set1_epi32(i32::from(u8::MAX));
        let alpha_shift = arch::_mm512_set1_epi32(24);
        for pixel in (0..pixels).step_by(BYTE_GROUP) {
            let source = arch::_mm512_loadu_si512(source.add(pixel * 4).cast());
            let mask_bytes = arch::_mm_loadu_si128(mask.add(pixel).cast());
            let mut alpha = arch::_mm512_cvtepu8_epi32(mask_bytes);
            if MASK_ONE {
                alpha = arch::_mm512_mullo_epi32(arch::_mm512_min_epu32(alpha, one), maximum);
            }
            let alpha = arch::_mm512_sllv_epi32(alpha, alpha_shift);
            let values = arch::_mm512_or_si512(arch::_mm512_and_si512(source, rgb_mask), alpha);
            arch::_mm512_storeu_si512(output.add(pixel * 4).cast(), values);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn la_premultiplied_blocks<const MASK_ONE: bool>(
    source: *const u8,
    mask: *const u8,
    output: *mut u8,
    pixels: usize,
) {
    // SAFETY: lanes 0..14 read complete source pixels; the last source lane
    // is masked and corrected scalarly, while all sixteen mask bytes are valid.
    unsafe {
        let indices =
            arch::_mm512_set_epi32(30, 28, 26, 24, 22, 20, 18, 16, 14, 12, 10, 8, 6, 4, 2, 0);
        let byte_mask = arch::_mm512_set1_epi32(255);
        let one = arch::_mm512_set1_epi32(1);
        let maximum = arch::_mm512_set1_epi32(i32::from(u8::MAX));
        let alpha_shift = arch::_mm512_set1_epi32(8);
        for pixel in (0..pixels).step_by(BYTE_GROUP) {
            let values = arch::_mm512_mask_i32gather_epi32(
                arch::_mm512_setzero_si512(),
                0x7fff,
                indices,
                source.add(pixel * 2).cast(),
                1,
            );
            let luma = arch::_mm512_and_si512(values, byte_mask);
            let source_alpha =
                arch::_mm512_and_si512(arch::_mm512_srli_epi32(values, 8), byte_mask);
            let reciprocal =
                arch::_mm512_i32gather_epi32(source_alpha, ALPHA_RECIPROCALS.as_ptr(), 4);
            let luma = unpremultiply_byte_lanes(luma, source_alpha, reciprocal);
            let mask_bytes = arch::_mm_loadu_si128(mask.add(pixel).cast());
            let mut output_alpha = arch::_mm512_cvtepu8_epi32(mask_bytes);
            if MASK_ONE {
                output_alpha =
                    arch::_mm512_mullo_epi32(arch::_mm512_min_epu32(output_alpha, one), maximum);
            }
            let values =
                arch::_mm512_or_si512(luma, arch::_mm512_sllv_epi32(output_alpha, alpha_shift));
            let packed = arch::_mm512_cvtepi32_epi16(values);
            arch::_mm256_storeu_si256(output.add(pixel * 2).cast(), packed);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn rgba_premultiplied_blocks<const MASK_ONE: bool>(
    source: *const u8,
    mask: *const u8,
    output: *mut u8,
    pixels: usize,
) {
    // SAFETY: each iteration reads/writes 64 RGBA bytes and sixteen mask
    // bytes within the exact extents checked by the safe entry point.
    unsafe {
        let byte_mask = arch::_mm512_set1_epi32(255);
        let one = arch::_mm512_set1_epi32(1);
        let maximum = arch::_mm512_set1_epi32(i32::from(u8::MAX));
        for pixel in (0..pixels).step_by(BYTE_GROUP) {
            let packed = arch::_mm512_loadu_si512(source.add(pixel * 4).cast());
            let source_alpha =
                arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 24), byte_mask);
            let reciprocal =
                arch::_mm512_i32gather_epi32(source_alpha, ALPHA_RECIPROCALS.as_ptr(), 4);
            let red = unpremultiply_byte_lanes(
                arch::_mm512_and_si512(packed, byte_mask),
                source_alpha,
                reciprocal,
            );
            let green = unpremultiply_byte_lanes(
                arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 8), byte_mask),
                source_alpha,
                reciprocal,
            );
            let blue = unpremultiply_byte_lanes(
                arch::_mm512_and_si512(arch::_mm512_srli_epi32(packed, 16), byte_mask),
                source_alpha,
                reciprocal,
            );
            let mask_bytes = arch::_mm_loadu_si128(mask.add(pixel).cast());
            let mut output_alpha = arch::_mm512_cvtepu8_epi32(mask_bytes);
            if MASK_ONE {
                output_alpha =
                    arch::_mm512_mullo_epi32(arch::_mm512_min_epu32(output_alpha, one), maximum);
            }
            let values = arch::_mm512_or_si512(
                arch::_mm512_or_si512(
                    arch::_mm512_or_si512(red, arch::_mm512_slli_epi32(green, 8)),
                    arch::_mm512_slli_epi32(blue, 16),
                ),
                arch::_mm512_slli_epi32(output_alpha, 24),
            );
            arch::_mm512_storeu_si512(output.add(pixel * 4).cast(), values);
        }
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn cmyk_to_rgba_blocks<const MASK_ONE: bool>(
    source: *const u8,
    mask: *const u8,
    output: *mut u8,
    pixels: usize,
) {
    // SAFETY: complete 64-byte CMYK/RGBA and 16-byte mask spans are validated
    // by the caller for every iteration.
    unsafe {
        let byte_mask = arch::_mm512_set1_epi32(255);
        let mask_one = arch::_mm512_set1_epi32(1);
        let byte_max = arch::_mm512_set1_epi32(255);
        let rounding = arch::_mm512_set1_epi32(128);
        for pixel in (0..pixels).step_by(BYTE_GROUP) {
            let input = arch::_mm512_loadu_si512(source.add(pixel * 4).cast());
            let cyan = arch::_mm512_and_si512(input, byte_mask);
            let magenta = arch::_mm512_and_si512(arch::_mm512_srli_epi32(input, 8), byte_mask);
            let yellow = arch::_mm512_and_si512(arch::_mm512_srli_epi32(input, 16), byte_mask);
            let key = arch::_mm512_and_si512(arch::_mm512_srli_epi32(input, 24), byte_mask);
            let remaining = arch::_mm512_sub_epi32(byte_mask, key);
            let red = crate::compute::pool_cpu::ops::put::helpers::put_alpha_avx512f::cmyk_channel(
                cyan, remaining, rounding,
            );
            let green =
                crate::compute::pool_cpu::ops::put::helpers::put_alpha_avx512f::cmyk_channel(
                    magenta, remaining, rounding,
                );
            let blue = crate::compute::pool_cpu::ops::put::helpers::put_alpha_avx512f::cmyk_channel(
                yellow, remaining, rounding,
            );
            let mask_bytes = arch::_mm_loadu_si128(mask.add(pixel).cast());
            let mut alpha = arch::_mm512_cvtepu8_epi32(mask_bytes);
            if MASK_ONE {
                alpha = arch::_mm512_mullo_epi32(arch::_mm512_min_epu32(alpha, mask_one), byte_max);
            }
            let values = arch::_mm512_or_si512(
                arch::_mm512_or_si512(
                    arch::_mm512_or_si512(red, arch::_mm512_slli_epi32(green, 8)),
                    arch::_mm512_slli_epi32(blue, 16),
                ),
                arch::_mm512_slli_epi32(alpha, 24),
            );
            arch::_mm512_storeu_si512(output.add(pixel * 4).cast(), values);
        }
    }
}
