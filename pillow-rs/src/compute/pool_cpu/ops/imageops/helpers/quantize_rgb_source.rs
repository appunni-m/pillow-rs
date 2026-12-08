//! RGB quantization kernels over statically dispatched native mode samples.

use crate::checked_dims::CheckedDims;
use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::compute::pool_cpu::helpers::quantization::{
    RgbPixelSource, RgbaPixelSource, kmeans_refine_source, map_native_to_fixed_palette,
    maxcoverage_quantize_source, median_cut_quantize_source, quantize_octree_rgb_source,
    quantize_rgba_source,
};
use crate::compute::registry::support::PaletteInput;
use crate::error::PilError;
use crate::raster::color::FromPrimitive;

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Projects one mode-native sample into an 8-bit palette component.
pub(crate) trait QuantizeSampleToU8: Copy {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    /// Projects one native sample into the byte palette's component range.
    fn to_palette_u8(self) -> u8;
}

impl QuantizeSampleToU8 for u8 {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn to_palette_u8(self) -> u8 {
        self
    }
}

impl QuantizeSampleToU8 for u16 {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn to_palette_u8(self) -> u8 {
        u8::from_primitive(self)
    }
}

impl QuantizeSampleToU8 for f32 {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn to_palette_u8(self) -> u8 {
        u8::from_primitive(self)
    }
}

/// Reads interleaved native mode samples without materializing a converted raster.
struct InterleavedRgbSamples<'a, T, const CHANNELS: usize> {
    samples: &'a [T],
}

/// Limits a mode-native accessor to its logical image extent without copying.
struct LogicalRgbSamples<'a, S: ?Sized> {
    source: &'a S,
    pixel_count: usize,
}

impl<S: RgbPixelSource + ?Sized> RgbPixelSource for LogicalRgbSamples<'_, S> {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn pixel_count(&self) -> usize {
        self.pixel_count
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgb_at(&self, index: usize) -> [u8; 3] {
        self.source.rgb_at(index)
    }
}

/// Limits an alpha-bearing mode-native accessor to its logical image extent.
struct LogicalRgbaSamples<'a, S: ?Sized> {
    source: &'a S,
    pixel_count: usize,
}

impl<S: RgbaPixelSource + ?Sized> RgbaPixelSource for LogicalRgbaSamples<'_, S> {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn pixel_count(&self) -> usize {
        self.pixel_count
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgba_at(&self, index: usize) -> [u8; 4] {
        self.source.rgba_at(index)
    }
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Runs the exact RGB quantizer over a native interleaved mode buffer.
pub(crate) fn execute_interleaved<T, const CHANNELS: usize>(
    samples: &[T],
    width: u32,
    height: u32,
    colors: usize,
    kmeans: u32,
    method: u32,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError>
where
    T: QuantizeSampleToU8,
{
    let source = InterleavedRgbSamples::<T, CHANNELS>::new(samples);
    execute(&source, width, height, colors, kmeans, method)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Maps native RGB lanes from an interleaved mode carrier to a fixed palette.
pub(crate) fn execute_interleaved_with_palette<T, const CHANNELS: usize>(
    samples: &[T],
    width: u32,
    height: u32,
    palette: &[[u8; 3]],
    dither: bool,
) -> Result<Vec<u8>, PilError>
where
    T: QuantizeSampleToU8,
{
    let source = InterleavedRgbSamples::<T, CHANNELS>::new(samples);
    map_native_to_fixed_palette(&source, width, height, palette, dither)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Runs quantization over I;16 samples using its clipped byte projection.
pub(crate) fn execute_clipped_luma16(
    samples: &[u16],
    width: u32,
    height: u32,
    colors: usize,
    kmeans: u32,
    method: u32,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError> {
    let source = ClippedLuma16Samples::new(samples);
    execute(&source, width, height, colors, kmeans, method)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Quantizes native I-mode scalars using a clamped byte-grayscale projection.
pub(crate) fn execute_i32_scalar(
    samples: &[u8],
    width: u32,
    height: u32,
    colors: usize,
    kmeans: u32,
    method: u32,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError> {
    execute(
        &I32ScalarSamples(samples),
        width,
        height,
        colors,
        kmeans,
        method,
    )
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Quantizes native F-mode scalars using the raster float-to-byte projection.
pub(crate) fn execute_f32_scalar(
    samples: &[u8],
    width: u32,
    height: u32,
    colors: usize,
    kmeans: u32,
    method: u32,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError> {
    execute(
        &F32ScalarSamples(samples),
        width,
        height,
        colors,
        kmeans,
        method,
    )
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Quantizes two- or four-channel native samples into an alpha palette.
pub(crate) fn execute_rgba_interleaved<T, const CHANNELS: usize>(
    samples: &[T],
    width: u32,
    height: u32,
    colors: usize,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError>
where
    T: QuantizeSampleToU8,
{
    let source = InterleavedRgbaSamples::<T, CHANNELS>::new(samples);
    execute_rgba_source(&source, width, height, colors)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Quantizes native premultiplied luma-alpha samples without a staging raster.
pub(crate) fn execute_premultiplied_luma_alpha(
    samples: &[u8],
    width: u32,
    height: u32,
    colors: usize,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError> {
    let source = PremultipliedLumaAlphaSamples(samples);
    execute_rgba_source(&source, width, height, colors)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Quantizes native RGBa samples after per-pixel unpremultiplication.
pub(crate) fn execute_premultiplied_rgba(
    samples: &[u8],
    width: u32,
    height: u32,
    colors: usize,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError> {
    let source = PremultipliedRgbaSamples(samples);
    execute_rgba_source(&source, width, height, colors)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Quantizes PA indices with attached palette colors and per-pixel alpha.
pub(crate) fn execute_palette_alpha(
    samples: &[u8],
    palette: PaletteInput<'_>,
    width: u32,
    height: u32,
    colors: usize,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError> {
    let source = PaletteAlphaSamples::new(samples, palette);
    execute_rgba_source(&source, width, height, colors)
}

impl<'a, T, const CHANNELS: usize> InterleavedRgbSamples<'a, T, CHANNELS> {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    /// Creates a statically shaped view over a native image buffer.
    pub(crate) const fn new(samples: &'a [T]) -> Self {
        Self { samples }
    }
}

impl<T: QuantizeSampleToU8, const CHANNELS: usize> RgbPixelSource
    for InterleavedRgbSamples<'_, T, CHANNELS>
{
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn pixel_count(&self) -> usize {
        self.samples.len() / CHANNELS
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgb_at(&self, index: usize) -> [u8; 3] {
        let offset = index * CHANNELS;
        let first = self.samples[offset].to_palette_u8();
        if CHANNELS < 3 {
            [first, first, first]
        } else {
            [
                first,
                self.samples[offset + 1].to_palette_u8(),
                self.samples[offset + 2].to_palette_u8(),
            ]
        }
    }
}

struct InterleavedRgbaSamples<'a, T, const CHANNELS: usize> {
    samples: &'a [T],
}

impl<'a, T, const CHANNELS: usize> InterleavedRgbaSamples<'a, T, CHANNELS> {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    const fn new(samples: &'a [T]) -> Self {
        Self { samples }
    }
}

impl<T: QuantizeSampleToU8, const CHANNELS: usize> RgbaPixelSource
    for InterleavedRgbaSamples<'_, T, CHANNELS>
{
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn pixel_count(&self) -> usize {
        self.samples.len() / CHANNELS
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgba_at(&self, index: usize) -> [u8; 4] {
        let offset = index * CHANNELS;
        let first = self.samples[offset].to_palette_u8();
        if CHANNELS == 2 {
            [
                first,
                first,
                first,
                self.samples[offset + 1].to_palette_u8(),
            ]
        } else {
            [
                first,
                self.samples[offset + 1].to_palette_u8(),
                self.samples[offset + 2].to_palette_u8(),
                self.samples[offset + 3].to_palette_u8(),
            ]
        }
    }
}

struct PremultipliedLumaAlphaSamples<'a>(&'a [u8]);

impl RgbaPixelSource for PremultipliedLumaAlphaSamples<'_> {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn pixel_count(&self) -> usize {
        self.0.len() / 2
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgba_at(&self, index: usize) -> [u8; 4] {
        let offset = index * 2;
        let alpha = self.0[offset + 1];
        let luma = crate::compute::pool_cpu::helpers::bytes::unpremultiply::unpremultiply_byte(
            self.0[offset],
            alpha,
        );
        [luma, luma, luma, alpha]
    }
}

struct PremultipliedRgbaSamples<'a>(&'a [u8]);

impl RgbaPixelSource for PremultipliedRgbaSamples<'_> {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn pixel_count(&self) -> usize {
        self.0.len() / 4
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgba_at(&self, index: usize) -> [u8; 4] {
        let offset = index * 4;
        let alpha = self.0[offset + 3];
        let unpremultiply =
            crate::compute::pool_cpu::helpers::bytes::unpremultiply::unpremultiply_byte;
        [
            unpremultiply(self.0[offset], alpha),
            unpremultiply(self.0[offset + 1], alpha),
            unpremultiply(self.0[offset + 2], alpha),
            alpha,
        ]
    }
}

struct PaletteAlphaSamples<'a> {
    samples: &'a [u8],
    palette: [[u8; 3]; 256],
    palette_alpha: &'a [u8],
}

impl<'a> PaletteAlphaSamples<'a> {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    fn new(samples: &'a [u8], palette: PaletteInput<'a>) -> Self {
        let mut colors = [[0_u8; 3]; 256];
        let rgb = palette.rgb.unwrap_or_default();
        for (index, color) in colors.iter_mut().enumerate() {
            let offset = index * 3;
            *color = [
                rgb.get(offset).copied().unwrap_or(0),
                rgb.get(offset + 1).copied().unwrap_or(0),
                rgb.get(offset + 2).copied().unwrap_or(0),
            ];
        }
        Self {
            samples,
            palette: colors,
            palette_alpha: palette.alpha,
        }
    }
}

impl RgbaPixelSource for PaletteAlphaSamples<'_> {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn pixel_count(&self) -> usize {
        self.samples.len() / 2
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgba_at(&self, index: usize) -> [u8; 4] {
        let offset = index * 2;
        let palette_index = usize::from(self.samples[offset]);
        let color = self.palette[palette_index];
        let sample_alpha = self.samples[offset + 1];
        let palette_alpha = self
            .palette_alpha
            .get(palette_index)
            .copied()
            .unwrap_or(u8::MAX);
        let alpha = ((u16::from(sample_alpha) * u16::from(palette_alpha) + 127) / 255) as u8;
        [color[0], color[1], color[2], alpha]
    }
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
fn execute_rgba_source<S: RgbaPixelSource + ?Sized>(
    source: &S,
    width: u32,
    height: u32,
    colors: usize,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError> {
    let dimensions = CheckedDims::new_allow_empty(width, height, 1)?;
    let pixel_count = dimensions.total_pixels();
    if source.pixel_count() < pixel_count {
        return Err(PilError::InternalError(
            "Quantize RGBA source is shorter than its logical image extent".into(),
        ));
    }
    let logical_source = LogicalRgbaSamples {
        source,
        pixel_count,
    };
    let (indices, palette, alpha) = quantize_rgba_source(&logical_source, width, height, colors)?;
    Ok((indices, palette, Some(alpha)))
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Reads Pillow I;16 samples with its byte-clipping conversion semantics.
struct ClippedLuma16Samples<'a>(&'a [u16]);

impl<'a> ClippedLuma16Samples<'a> {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    /// Creates a view that clips native I;16 values to the byte range.
    pub(crate) const fn new(samples: &'a [u16]) -> Self {
        Self(samples)
    }
}

impl RgbPixelSource for ClippedLuma16Samples<'_> {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn pixel_count(&self) -> usize {
        self.0.len()
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgb_at(&self, index: usize) -> [u8; 3] {
        let sample = self.0[index].min(u16::from(u8::MAX)) as u8;
        [sample, sample, sample]
    }
}

struct I32ScalarSamples<'a>(&'a [u8]);

impl RgbPixelSource for I32ScalarSamples<'_> {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn pixel_count(&self) -> usize {
        self.0.len() / 4
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgb_at(&self, index: usize) -> [u8; 3] {
        let offset = index * 4;
        let value = i32::from_le_bytes([
            self.0[offset],
            self.0[offset + 1],
            self.0[offset + 2],
            self.0[offset + 3],
        ]);
        let sample = value.clamp(0, i32::from(u8::MAX)) as u8;
        [sample, sample, sample]
    }
}

struct F32ScalarSamples<'a>(&'a [u8]);

impl RgbPixelSource for F32ScalarSamples<'_> {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn pixel_count(&self) -> usize {
        self.0.len() / 4
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    #[inline(always)]
    fn rgb_at(&self, index: usize) -> [u8; 3] {
        let offset = index * 4;
        let value = f32::from_le_bytes([
            self.0[offset],
            self.0[offset + 1],
            self.0[offset + 2],
            self.0[offset + 3],
        ]);
        let sample = value.to_palette_u8();
        [sample, sample, sample]
    }
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
/// Runs the shared RGB algorithms over one mode's operation-defined samples.
pub(crate) fn execute<S>(
    source: &S,
    width: u32,
    height: u32,
    colors: usize,
    kmeans: u32,
    method: u32,
) -> Result<(Vec<u8>, Vec<u8>, Option<Vec<u8>>), PilError>
where
    S: RgbPixelSource + ?Sized,
{
    // ImageBuffer::from_raw permits a backing suffix beyond width × height.
    // Quantize produces one P index per logical pixel, so exclude that suffix
    // from every reducer and palette decision without staging or conversion.
    // TODO(pillow-rs#3ptb): freeze overlong direct Rust scalar, interleaved,
    // and alpha carriers as target-only quantization outputs.
    let dimensions = CheckedDims::new_allow_empty(width, height, 1)?;
    let pixel_count = dimensions.total_pixels();
    if source.pixel_count() < pixel_count {
        return Err(PilError::InternalError(
            "Quantize RGB source is shorter than its logical image extent".into(),
        ));
    }
    let logical_source = LogicalRgbSamples {
        source,
        pixel_count,
    };
    match method {
        2 => {
            let (indices, palette) =
                quantize_octree_rgb_source(&logical_source, width, height, colors)?;
            Ok((indices, rgba_palette_rgb(&palette)?, None))
        }
        1 => {
            let (indices, palette) = maxcoverage_quantize_source(&logical_source, colors, kmeans)?;
            Ok((indices, flatten_rgb_palette(&palette)?, None))
        }
        0 => {
            let (indices, mut palette) = median_cut_quantize_source(&logical_source, colors)?;
            let indices = refine_median_cut_kmeans(&logical_source, indices, &mut palette, kmeans)?;
            Ok((indices, flatten_rgb_palette(&palette)?, None))
        }
        3 => Err(PilError::ValueError(
            "dependency required by this method was not enabled at compile time".into(),
        )),
        _ => Err(PilError::ValueError("quantization error".into())),
    }
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible-propagated; parity=pending; benchmark=pending
fn refine_median_cut_kmeans<S>(
    source: &S,
    indices: Vec<u8>,
    palette: &mut [[u8; 3]],
    kmeans: u32,
) -> Result<Vec<u8>, PilError>
where
    S: RgbPixelSource + ?Sized,
{
    if kmeans == 0 {
        return Ok(indices);
    }
    let mut wide_indices = try_buffer_with_capacity(indices.len())?;
    wide_indices.extend(indices.into_iter().map(u32::from));
    kmeans_refine_source(source, palette, &mut wide_indices, kmeans - 1)?;
    let mut output = try_buffer_with_capacity(wide_indices.len())?;
    output.extend(wide_indices.into_iter().map(|index| index as u8));
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn flatten_rgb_palette(palette: &[[u8; 3]]) -> Result<Vec<u8>, PilError> {
    let output_len = palette
        .len()
        .checked_mul(3)
        .ok_or_else(|| PilError::InternalError("quantize palette size overflow".into()))?;
    let mut output = try_buffer_with_capacity(output_len)?;
    for color in palette {
        output.extend_from_slice(color);
    }
    Ok(output)
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn rgba_palette_rgb(palette: &[u8]) -> Result<Vec<u8>, PilError> {
    let color_count = palette.len() / 4;
    let output_len = color_count
        .checked_mul(3)
        .ok_or_else(|| PilError::InternalError("quantize palette size overflow".into()))?;
    let mut output = try_buffer_with_capacity(output_len)?;
    for color in palette.chunks_exact(4) {
        output.extend_from_slice(&color[..3]);
    }
    Ok(output)
}
