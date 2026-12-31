//! Monomorphized native-pixel conversions for internal high-depth modes.

use crate::error::PilError;
use crate::pipeline::DitherMethod;
use crate::raster::{
    DynamicImage, FromColor, GrayAlphaImage, GrayImage, ImageBuffer, Luma, LumaA, Mode, Pixel,
    Primitive, Rgb, RgbImage, Rgba, RgbaImage,
};

pub(crate) trait HighDepthPixel: Pixel {
    fn luma16(&self) -> Luma<u16>;
    fn luma_alpha16(&self) -> LumaA<u16>;
    fn rgb16(&self) -> Rgb<u16>;
    fn rgba16(&self) -> Rgba<u16>;
    fn rgb32f(&self) -> Rgb<f32>;
    fn rgba32f(&self) -> Rgba<f32>;
    fn luma8(&self) -> Luma<u8>;
    fn luma_alpha8(&self) -> LumaA<u8>;
    fn rgb8(&self) -> Rgb<u8>;
    fn rgba8(&self) -> Rgba<u8>;
}

// TODO(pillow-rs#3ptb): freeze CPU parity for all five CoreOnly high-depth
// source modes across declared targets, including float limits and alpha edges.
// Cross-high-depth targets are a Rust-only extension. Each route converts
// directly from the source pixel into the destination carrier in one pass.
// The 25-pair source review found five identities handled by PreparedConvert's
// owned clone path, four same-channel depth crossings with provisional
// AVX-512F candidates, and sixteen channel/luma transforms that keep their
// direct native Default path. The four candidates are RGB16/RGBA16 to
// RGB32F/RGBA32F and the reverse pairs. Preserve each pair's FromColor clamp,
// scale, rounding, channel, and alpha rules without projecting through another
// mode or temporary raster. Candidate parity and full-call timing remain open;
// Convert-to-One has separate typed AVX-512F strategies in the exact mode
// owners.

impl<P> HighDepthPixel for P
where
    P: Pixel,
    P::Subpixel: Primitive,
    Luma<u16>: FromColor<P>,
    LumaA<u16>: FromColor<P>,
    Rgb<u16>: FromColor<P>,
    Rgba<u16>: FromColor<P>,
    Rgb<f32>: FromColor<P>,
    Rgba<f32>: FromColor<P>,
    Luma<u8>: FromColor<P>,
    LumaA<u8>: FromColor<P>,
    Rgb<u8>: FromColor<P>,
    Rgba<u8>: FromColor<P>,
{
    #[inline(always)]
    // VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
    fn luma16(&self) -> Luma<u16> {
        let mut output = Luma([0]);
        output.copy_from_color(self);
        output
    }

    #[inline(always)]
    // VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
    fn luma_alpha16(&self) -> LumaA<u16> {
        let mut output = LumaA([0; 2]);
        output.copy_from_color(self);
        output
    }

    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgb16(&self) -> Rgb<u16> {
        let mut output = Rgb([0; 3]);
        output.copy_from_color(self);
        output
    }

    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgba16(&self) -> Rgba<u16> {
        let mut output = Rgba([0; 4]);
        output.copy_from_color(self);
        output
    }

    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgb32f(&self) -> Rgb<f32> {
        let mut output = Rgb([0.0; 3]);
        output.copy_from_color(self);
        output
    }

    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgba32f(&self) -> Rgba<f32> {
        let mut output = Rgba([0.0; 4]);
        output.copy_from_color(self);
        output
    }

    #[inline(always)]
    // VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
    fn luma8(&self) -> Luma<u8> {
        let mut output = Luma([0]);
        output.copy_from_color(self);
        output
    }

    #[inline(always)]
    // VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
    fn luma_alpha8(&self) -> LumaA<u8> {
        let mut output = LumaA([0; 2]);
        output.copy_from_color(self);
        output
    }

    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgb8(&self) -> Rgb<u8> {
        let mut output = Rgb([0; 3]);
        output.copy_from_color(self);
        output
    }

    #[inline(always)]
    // VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
    fn rgba8(&self) -> Rgba<u8> {
        let mut output = Rgba([0; 4]);
        output.copy_from_color(self);
        output
    }
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute<P>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
    target: Mode,
) -> Result<DynamicImage, PilError>
where
    P: HighDepthPixel,
    P::Subpixel: Primitive,
{
    if let Some(output) = execute_cross_high_depth(source, target)? {
        return Ok(output);
    }

    match target {
        Mode::ImageLuma8 => luma(source).map(DynamicImage::ImageLuma8),
        Mode::ImageLumaA8 => luma_alpha(source).map(DynamicImage::ImageLumaA8),
        Mode::ImageRgb8 => rgb(source).map(DynamicImage::ImageRgb8),
        Mode::ImageRgbx8 => rgbx(source).map(DynamicImage::ImageRgbx8),
        Mode::ImageRgba8 => rgba(source).map(DynamicImage::ImageRgba8),
        Mode::ImageLaPremultiplied8 => {
            premultiplied_luma_alpha(source).map(DynamicImage::ImageLaPremultiplied8)
        }
        Mode::ImageRgbPremultiplied8 => {
            premultiplied_rgba(source).map(DynamicImage::ImageRgbPremultiplied8)
        }
        Mode::ImageCmyk8 => cmyk(source).map(DynamicImage::ImageCmyk8),
        Mode::ImageYCbCr8 => ycbcr(source).map(DynamicImage::ImageYCbCr8),
        Mode::ImageHsv8 => hsv(source).map(DynamicImage::ImageHsv8),
        Mode::ImageI32 => to_i32(source).map(DynamicImage::ImageI32),
        Mode::ImageF32 => to_f32(source).map(DynamicImage::ImageF32),
        _ => Err(PilError::ValueError("image has wrong mode".into())),
    }
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn execute_cross_high_depth<P>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
    target: Mode,
) -> Result<Option<DynamicImage>, PilError>
where
    P: HighDepthPixel,
    P::Subpixel: Primitive,
{
    match target {
        Mode::ImageLumaA16 => Ok(Some(DynamicImage::ImageLumaA16(map_pixels(
            source,
            |pixel| pixel.luma_alpha16(),
        )?))),
        Mode::ImageRgb16 => Ok(Some(DynamicImage::ImageRgb16(map_pixels(
            source,
            |pixel| pixel.rgb16(),
        )?))),
        Mode::ImageRgba16 => Ok(Some(DynamicImage::ImageRgba16(map_pixels(
            source,
            |pixel| pixel.rgba16(),
        )?))),
        Mode::ImageRgb32F => Ok(Some(DynamicImage::ImageRgb32F(map_pixels(
            source,
            |pixel| pixel.rgb32f(),
        )?))),
        Mode::ImageRgba32F => Ok(Some(DynamicImage::ImageRgba32F(map_pixels(
            source,
            |pixel| pixel.rgba32f(),
        )?))),
        _ => Ok(None),
    }
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn map_pixels<P, Q>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
    mut map: impl FnMut(&P) -> Q,
) -> Result<ImageBuffer<Q, Vec<Q::Subpixel>>, PilError>
where
    P: Pixel,
    P::Subpixel: Primitive,
    Q: Pixel,
    Q::Subpixel: Primitive,
{
    let mut output = ImageBuffer::<Q, Vec<Q::Subpixel>>::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        *destination = map(pixel);
    }
    Ok(output)
}

// RGB-to-HSV/YCbCr historically build from logical samples with no hidden
// physical-lane sidecar. Keep that representation while allocating fallibly.
// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn map_pixels_without_hidden_lanes<P, Q>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
    map: impl FnMut(&P) -> Q,
) -> Result<ImageBuffer<Q, Vec<Q::Subpixel>>, PilError>
where
    P: Pixel,
    P::Subpixel: Primitive,
    Q: Pixel,
    Q::Subpixel: Primitive,
{
    let mut output = map_pixels(source, map)?;
    if !output.replace_hidden_pixel_lanes(None) {
        return Err(PilError::InternalError(
            "high-depth Color output dimensions are invalid".into(),
        ));
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn premultiplied_luma_alpha<P: HighDepthPixel>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
) -> Result<GrayAlphaImage, PilError>
where
    P::Subpixel: Primitive,
{
    let mut output = GrayAlphaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let LumaA([luma, alpha]) = pixel.luma_alpha8();
        let luma = crate::compute::pool_cpu::ops::color::helpers::convert::pixel::premultiply_byte(
            luma, alpha,
        );
        *destination = LumaA([luma, alpha]);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn premultiplied_rgba<P: HighDepthPixel>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
) -> Result<RgbaImage, PilError>
where
    P::Subpixel: Primitive,
{
    let mut output = RgbaImage::try_new(source.width(), source.height())?;
    for (destination, pixel) in output.pixels_mut().zip(source.pixels()) {
        let Rgba([red, green, blue, alpha]) = pixel.rgba8();
        *destination = Rgba([
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::premultiply_byte(
                red, alpha,
            ),
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::premultiply_byte(
                green, alpha,
            ),
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::premultiply_byte(
                blue, alpha,
            ),
            alpha,
        ]);
    }
    Ok(output)
}

// NO_PILLOW_SUPPORT: Pillow has no I;16 target for these internal high-depth
// sources. Convert each native pixel directly to its u16 luma sample; this
// keeps LA16 values intact and computes RGB luma before any byte projection.
// TODO(pillow-rs#3ptb): add focused CoreOnly parity for LA16/RGB16/RGBA16 and
// RGB32F/RGBA32F I;16 targets, including all four byte-order identities.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute_i16<P>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
    target: Mode,
) -> Result<DynamicImage, PilError>
where
    P: HighDepthPixel,
    P::Subpixel: Primitive,
{
    super::luma16::from_u16_samples(
        source.width(),
        source.height(),
        target,
        source.pixels().map(|pixel| pixel.luma16().0[0]),
    )
}

// NO_PILLOW_SUPPORT: native high-depth source pixels converted to P/PA are a
// Rust-only extension; Pillow has no public mode identity for these sources.
// TODO(pillow-rs#3ptb): add target-only parity coverage across CPU Architecture
// requests and assert the exact P/PA result identity and Default fallback.
// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute_palette_target<P>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
    target: Mode,
    dither: Option<DitherMethod>,
) -> Result<super::super::super::ops::PreparedConvertOutput, PilError>
where
    P: HighDepthPixel,
    P::Subpixel: Primitive,
{
    if !matches!(target, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8) {
        return Err(PilError::ValueError("image has wrong mode".into()));
    }
    let metadata = if target == Mode::ImagePaletteAlpha8 {
        super::super::super::ops::ConvertWrapperMetadata::ExifOnly
    } else {
        super::super::super::ops::ConvertWrapperMetadata::PreserveSource
    };
    crate::compute::pool_cpu::ops::color::helpers::convert::palette::web_palette_from_pixels(
        source.width(),
        source.height(),
        source.pixels().map(|pixel| pixel.rgb8().0),
        !matches!(dither, Some(DitherMethod::None)),
        target,
        metadata,
    )
}

// Convert each typed pixel through the same RGB8 and truncating grayscale
// formulas as the old fallback, without materializing an intermediate raster.
// NO_PILLOW_SUPPORT: these five internal source modes have no Pillow raster
// identity; Convert-to-One consumes their native carriers without a temporary raster.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_binary<P>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
    dither: Option<&DitherMethod>,
) -> Result<DynamicImage, PilError>
where
    P: HighDepthPixel,
    P::Subpixel: Primitive,
{
    let samples = source
        .pixels()
        .map(|pixel| crate::color::grayscale_rgb_pixel(&pixel.rgb8().0, 0));
    crate::compute::pool_cpu::ops::color::helpers::convert::binary::gray_stream_to_binary(
        source.width(),
        source.height(),
        samples,
        dither,
    )
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn luma<P: HighDepthPixel>(source: &ImageBuffer<P, Vec<P::Subpixel>>) -> Result<GrayImage, PilError>
where
    P::Subpixel: Primitive,
{
    map_pixels(source, |pixel| pixel.luma8())
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn luma_alpha<P: HighDepthPixel>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
) -> Result<GrayAlphaImage, PilError>
where
    P::Subpixel: Primitive,
{
    map_pixels(source, |pixel| pixel.luma_alpha8())
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn rgb<P: HighDepthPixel>(source: &ImageBuffer<P, Vec<P::Subpixel>>) -> Result<RgbImage, PilError>
where
    P::Subpixel: Primitive,
{
    map_pixels(source, |pixel| pixel.rgb8())
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn rgbx<P: HighDepthPixel>(source: &ImageBuffer<P, Vec<P::Subpixel>>) -> Result<RgbaImage, PilError>
where
    P::Subpixel: Primitive,
{
    map_pixels(source, |pixel| {
        let [red, green, blue] = pixel.rgb8().0;
        Rgba([red, green, blue, u8::MAX])
    })
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn rgba<P: HighDepthPixel>(source: &ImageBuffer<P, Vec<P::Subpixel>>) -> Result<RgbaImage, PilError>
where
    P::Subpixel: Primitive,
{
    map_pixels(source, |pixel| pixel.rgba8())
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn cmyk<P: HighDepthPixel>(source: &ImageBuffer<P, Vec<P::Subpixel>>) -> Result<RgbaImage, PilError>
where
    P::Subpixel: Primitive,
{
    map_pixels(source, |pixel| {
        let [red, green, blue] = pixel.rgb8().0;
        Rgba([u8::MAX - red, u8::MAX - green, u8::MAX - blue, 0])
    })
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn ycbcr<P: HighDepthPixel>(source: &ImageBuffer<P, Vec<P::Subpixel>>) -> Result<RgbImage, PilError>
where
    P::Subpixel: Primitive,
{
    let tables = crate::color::ycbcr_tables();
    map_pixels_without_hidden_lanes(source, |pixel| {
        Rgb(crate::color::rgb_pixel_to_ycbcr_with_tables(
            pixel.rgb8().0,
            tables,
        ))
    })
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn hsv<P: HighDepthPixel>(source: &ImageBuffer<P, Vec<P::Subpixel>>) -> Result<RgbImage, PilError>
where
    P::Subpixel: Primitive,
{
    map_pixels_without_hidden_lanes(source, |pixel| {
        let [red, green, blue] = pixel.rgb8().0;
        Rgb(crate::color::rgb_pixel_to_hsv(red, green, blue))
    })
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn to_i32<P: HighDepthPixel>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
) -> Result<RgbaImage, PilError>
where
    P::Subpixel: Primitive,
{
    map_pixels(source, |pixel| {
        let [red, green, blue] = pixel.rgb8().0;
        Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_i32_rgb(
                red, green, blue,
            ),
        )
    })
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
fn to_f32<P: HighDepthPixel>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
) -> Result<RgbaImage, PilError>
where
    P::Subpixel: Primitive,
{
    map_pixels(source, |pixel| {
        let [red, green, blue] = pixel.rgb8().0;
        Rgba(
            crate::compute::pool_cpu::ops::color::helpers::convert::pixel::scalar_f32_rgb(
                red, green, blue,
            ),
        )
    })
}
