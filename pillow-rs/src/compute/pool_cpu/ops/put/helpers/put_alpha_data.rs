//! Original typed alpha-mask loops and borrowed prepared dependencies.

use super::alpha_mask::{MaskStrategy, normalize_sample};
use super::put_alpha::{logical_pixel_count, set_default_alpha_output_hidden_lanes};
use crate::error::PilError;
use crate::raster::{
    GrayAlphaImage, GrayImage, ImageBuffer, Luma, LumaA, Mode, Pixel, Rgb, Rgb32FImage, RgbImage,
    Rgba, Rgba32FImage, RgbaImage,
};

pub(crate) struct AlphaDataInput<'a, P: Pixel> {
    pub(crate) image: &'a crate::raster::ImageBuffer<P, Vec<P::Subpixel>>,
    pub(crate) mask: MaskStrategy<'a>,
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn facts<P: Pixel>(
    input: &AlphaDataInput<'_, P>,
) -> crate::compute::registry::support::StrategyInputs {
    crate::compute::registry::support::StrategyInputs {
        width: input.image.width(),
        height: input.image.height(),
        byte_len: Some(std::mem::size_of_val(input.image.as_raw().as_slice())),
        palette: crate::compute::registry::support::PaletteKnowledge::Absent,
        request: crate::compute::registry::support::RequestFacts::PutAlphaData {
            mask: input.mask.facts(),
        },
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn native_mask<'a, P: Pixel<Subpixel = u8>>(
    input: &AlphaDataInput<'a, P>,
) -> Option<MaskStrategy<'a>> {
    let mask = input.mask.image();
    (input.image.dimensions() == mask.dimensions()
        && input.image.as_raw().len()
            == mask
                .as_raw()
                .len()
                .saturating_mul(usize::from(P::CHANNEL_COUNT)))
    .then_some(input.mask)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn luma_mask(
    luma: &GrayImage,
    mask: MaskStrategy<'_>,
    output_mode: Mode,
) -> Result<GrayAlphaImage, PilError> {
    mask.with_samples(
        |samples| luma_mask_samples::<true>(luma, samples, output_mode),
        |samples| luma_mask_samples::<false>(luma, samples, output_mode),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn luma_mask_samples<const ONE: bool>(
    luma: &GrayImage,
    mask: &[u8],
    output_mode: Mode,
) -> Result<GrayAlphaImage, PilError> {
    let mut output = GrayAlphaImage::try_new(luma.width(), luma.height())?;
    for ((destination, source), alpha) in output.pixels_mut().zip(luma.pixels()).zip(mask) {
        destination[0] = source[0];
        destination[1] = normalize_sample::<ONE>(*alpha);
    }
    set_default_alpha_output_hidden_lanes(&mut output, output_mode)?;
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn luma_alpha_mask(
    luma: &GrayAlphaImage,
    mask: MaskStrategy<'_>,
) -> Result<GrayAlphaImage, PilError> {
    mask.with_samples(
        |samples| luma_alpha_mask_samples::<true>(luma, samples),
        |samples| luma_alpha_mask_samples::<false>(luma, samples),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn luma_alpha_mask_samples<const ONE: bool>(
    luma: &GrayAlphaImage,
    mask: &[u8],
) -> Result<GrayAlphaImage, PilError> {
    let mut output = luma.try_clone_owned()?;
    let hidden_lanes = output.take_hidden_pixel_lanes();
    let pixel_count = logical_pixel_count(output.width(), output.height());
    for (pixel, alpha) in output
        .as_mut()
        .chunks_exact_mut(2)
        .take(pixel_count)
        .zip(mask.iter().take(pixel_count))
    {
        pixel[1] = normalize_sample::<ONE>(*alpha);
    }
    // putband changes the visible alpha band and leaves Pillow's other raw
    // lanes untouched. Preserve those lanes across the compact carrier write.
    let lanes_restored = output.replace_hidden_pixel_lanes(hidden_lanes);
    debug_assert!(lanes_restored);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn rgba_mask(rgba: &RgbaImage, mask: MaskStrategy<'_>) -> Result<RgbaImage, PilError> {
    mask.with_samples(
        |samples| rgba_mask_samples::<true>(rgba, samples),
        |samples| rgba_mask_samples::<false>(rgba, samples),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn rgba_mask_samples<const ONE: bool>(
    rgba: &RgbaImage,
    mask: &[u8],
) -> Result<RgbaImage, PilError> {
    let mut output = RgbaImage::try_new(rgba.width(), rgba.height())?;
    for ((destination, source), alpha) in output.pixels_mut().zip(rgba.pixels()).zip(mask) {
        *destination = *source;
        destination[3] = normalize_sample::<ONE>(*alpha);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn native_rgba_mask(
    source: &RgbaImage,
    mask: MaskStrategy<'_>,
) -> Result<RgbaImage, PilError> {
    mask.with_samples(
        |samples| native_rgba_mask_samples::<true>(source, samples),
        |samples| native_rgba_mask_samples::<false>(source, samples),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn native_rgba_mask_samples<const ONE: bool>(
    source: &RgbaImage,
    mask: &[u8],
) -> Result<RgbaImage, PilError> {
    let mut output = source.try_clone_owned()?;
    replace_rgba_mask::<ONE>(&mut output, mask);
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn replace_rgba_mask<const ONE: bool>(output: &mut RgbaImage, mask: &[u8]) {
    let pixel_count = logical_pixel_count(output.width(), output.height());
    for (pixel, alpha) in output
        .as_mut()
        .chunks_exact_mut(4)
        .take(pixel_count)
        .zip(mask.iter().take(pixel_count))
    {
        pixel[3] = normalize_sample::<ONE>(*alpha);
    }
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn luma16_mask(
    image: &ImageBuffer<Luma<u16>, Vec<u16>>,
    mask: MaskStrategy<'_>,
) -> Result<ImageBuffer<LumaA<u16>, Vec<u16>>, PilError> {
    mask.with_samples(
        |samples| luma16_mask_samples::<true>(image, samples),
        |samples| luma16_mask_samples::<false>(image, samples),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn luma16_mask_samples<const ONE: bool>(
    image: &ImageBuffer<Luma<u16>, Vec<u16>>,
    mask: &[u8],
) -> Result<ImageBuffer<LumaA<u16>, Vec<u16>>, PilError> {
    let mut output = ImageBuffer::try_new(image.width(), image.height())?;
    for ((destination, source), alpha) in output.pixels_mut().zip(image.pixels()).zip(mask) {
        let alpha = normalize_sample::<ONE>(*alpha);
        *destination = LumaA([source[0], super::put_alpha::alpha_u8_to_u16(alpha)]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn replace_luma_alpha16_mask(
    image: &ImageBuffer<LumaA<u16>, Vec<u16>>,
    mask: MaskStrategy<'_>,
) -> Result<ImageBuffer<LumaA<u16>, Vec<u16>>, PilError> {
    mask.with_samples(
        |samples| replace_luma_alpha16_mask_samples::<true>(image, samples),
        |samples| replace_luma_alpha16_mask_samples::<false>(image, samples),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn replace_luma_alpha16_mask_samples<const ONE: bool>(
    image: &ImageBuffer<LumaA<u16>, Vec<u16>>,
    mask: &[u8],
) -> Result<ImageBuffer<LumaA<u16>, Vec<u16>>, PilError> {
    let mut output = image.try_clone_owned()?;
    let pixel_count = logical_pixel_count(output.width(), output.height());
    for (pixel, alpha) in output
        .pixels_mut()
        .take(pixel_count)
        .zip(mask.iter().take(pixel_count))
    {
        let alpha = normalize_sample::<ONE>(*alpha);
        pixel[1] = super::put_alpha::alpha_u8_to_u16(alpha);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn rgb16_mask(
    image: &ImageBuffer<Rgb<u16>, Vec<u16>>,
    mask: MaskStrategy<'_>,
) -> Result<ImageBuffer<Rgba<u16>, Vec<u16>>, PilError> {
    mask.with_samples(
        |samples| rgb16_mask_samples::<true>(image, samples),
        |samples| rgb16_mask_samples::<false>(image, samples),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn rgb16_mask_samples<const ONE: bool>(
    image: &ImageBuffer<Rgb<u16>, Vec<u16>>,
    mask: &[u8],
) -> Result<ImageBuffer<Rgba<u16>, Vec<u16>>, PilError> {
    let mut output = ImageBuffer::try_new(image.width(), image.height())?;
    for ((destination, source), alpha) in output.pixels_mut().zip(image.pixels()).zip(mask) {
        *destination = Rgba([
            source[0],
            source[1],
            source[2],
            super::put_alpha::alpha_u8_to_u16(normalize_sample::<ONE>(*alpha)),
        ]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn rgba16_mask(
    image: &ImageBuffer<Rgba<u16>, Vec<u16>>,
    mask: MaskStrategy<'_>,
) -> Result<ImageBuffer<Rgba<u16>, Vec<u16>>, PilError> {
    mask.with_samples(
        |samples| rgba16_mask_samples::<true>(image, samples),
        |samples| rgba16_mask_samples::<false>(image, samples),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn rgba16_mask_samples<const ONE: bool>(
    image: &ImageBuffer<Rgba<u16>, Vec<u16>>,
    mask: &[u8],
) -> Result<ImageBuffer<Rgba<u16>, Vec<u16>>, PilError> {
    let mut output = image.try_clone_owned()?;
    let pixel_count = logical_pixel_count(output.width(), output.height());
    for (pixel, alpha) in output
        .pixels_mut()
        .take(pixel_count)
        .zip(mask.iter().take(pixel_count))
    {
        pixel[3] = super::put_alpha::alpha_u8_to_u16(normalize_sample::<ONE>(*alpha));
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn rgb32f_mask(
    image: &Rgb32FImage,
    mask: MaskStrategy<'_>,
) -> Result<Rgba32FImage, PilError> {
    mask.with_samples(
        |samples| rgb32f_mask_samples::<true>(image, samples),
        |samples| rgb32f_mask_samples::<false>(image, samples),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn rgb32f_mask_samples<const ONE: bool>(
    image: &Rgb32FImage,
    mask: &[u8],
) -> Result<Rgba32FImage, PilError> {
    let mut output = Rgba32FImage::try_new(image.width(), image.height())?;
    for ((destination, source), alpha) in output.pixels_mut().zip(image.pixels()).zip(mask) {
        *destination = Rgba([
            source[0],
            source[1],
            source[2],
            super::put_alpha::alpha_u8_to_f32(normalize_sample::<ONE>(*alpha)),
        ]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn rgba32f_mask(
    image: &Rgba32FImage,
    mask: MaskStrategy<'_>,
) -> Result<Rgba32FImage, PilError> {
    mask.with_samples(
        |samples| rgba32f_mask_samples::<true>(image, samples),
        |samples| rgba32f_mask_samples::<false>(image, samples),
    )
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn rgba32f_mask_samples<const ONE: bool>(
    image: &Rgba32FImage,
    mask: &[u8],
) -> Result<Rgba32FImage, PilError> {
    let mut output = image.try_clone_owned()?;
    let pixel_count = logical_pixel_count(output.width(), output.height());
    for (pixel, alpha) in output
        .pixels_mut()
        .take(pixel_count)
        .zip(mask.iter().take(pixel_count))
    {
        pixel[3] = super::put_alpha::alpha_u8_to_f32(normalize_sample::<ONE>(*alpha));
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn native_rgb_mask(
    source: &RgbImage,
    mask: MaskStrategy<'_>,
) -> Result<RgbaImage, PilError> {
    mask.with_samples(
        |samples| native_rgb_mask_samples::<true>(source, samples),
        |samples| native_rgb_mask_samples::<false>(source, samples),
    )
}

// VERIFY: source=reviewed@2027-01-02/packed-rgb-mask-blocks; allocation=fallible; parity=pass@native-arm64-putalpha-packed-rgb-mask-boundaries; benchmark=fail@native-arm64-putalpha-packed-rgb-mask-default-1024x768
fn native_rgb_mask_samples<const ONE: bool>(
    source: &RgbImage,
    mask: &[u8],
) -> Result<RgbaImage, PilError> {
    let dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(source.width(), source.height(), 4)?;
    let mut output = crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity(
        dimensions.total_bytes(),
    )?;
    let pixels = dimensions.total_pixels();
    let blocks = pixels / 4 * 4;
    let colors = &source.as_raw()[..pixels * 3];
    let mask = &mask[..pixels];
    for (color, alpha) in colors[..blocks * 3]
        .chunks_exact(12)
        .zip(mask[..blocks].chunks_exact(4))
    {
        output.extend_from_slice(&[
            color[0],
            color[1],
            color[2],
            normalize_sample::<ONE>(alpha[0]),
            color[3],
            color[4],
            color[5],
            normalize_sample::<ONE>(alpha[1]),
            color[6],
            color[7],
            color[8],
            normalize_sample::<ONE>(alpha[2]),
            color[9],
            color[10],
            color[11],
            normalize_sample::<ONE>(alpha[3]),
        ]);
    }
    output.extend(
        colors[blocks * 3..]
            .chunks_exact(3)
            .zip(&mask[blocks..])
            .flat_map(|(color, alpha)| {
                [
                    color[0],
                    color[1],
                    color[2],
                    normalize_sample::<ONE>(*alpha),
                ]
            }),
    );
    RgbaImage::from_raw(source.width(), source.height(), output)
        .ok_or_else(|| PilError::InternalError("RGB PutAlphaData output shape mismatch".into()))
}
