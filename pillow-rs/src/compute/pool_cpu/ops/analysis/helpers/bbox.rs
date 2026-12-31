//! Native GetBBox scans shared by exact-mode strategies.

use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OperationValueResult, OutputModeRule,
};
use crate::raster::buffer::HiddenPixelLanes;
use crate::raster::{GrayAlphaImage, GrayImage, Mode, RgbImage, RgbaImage};

const ALPHA_MODES: &[Mode] = &[
    Mode::ImageLumaA8,
    Mode::ImageLaPremultiplied8,
    Mode::ImagePaletteAlpha8,
    Mode::ImageRgba8,
    Mode::ImageRgbPremultiplied8,
    Mode::ImageLumaA16,
    Mode::ImageRgba16,
    Mode::ImageRgba32F,
];
const GET_BBOX_INPUTS: &[InputContract] = &[InputContract::GetBBoxAlphaOnly {
    alpha_modes: ALPHA_MODES,
}];

#[derive(Clone, Copy)]
pub(crate) enum GetBBoxSupportKind {
    Pillow,
    CoreOnly,
}

// TODO(pillow-rs#61zk): verify per-mode GetBBox AVX-512F routes, fallbacks, and
// complete-call latency before closing the suitability review.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn mode_support_with_architectures(
    mode: Mode,
    kind: GetBBoxSupportKind,
    architectures: &'static [crate::compute::registry::support::ImplementationSupport],
) -> ModeSupport {
    let support = match kind {
        GetBBoxSupportKind::Pillow => ModeSupport::cpu(
            OperationId::GetBBox,
            mode,
            OutputModeRule::NoRasterResult,
            GET_BBOX_INPUTS,
            architectures,
        ),
        GetBBoxSupportKind::CoreOnly => ModeSupport::cpu_core_only(
            OperationId::GetBBox,
            mode,
            OutputModeRule::NoRasterResult,
            GET_BBOX_INPUTS,
            architectures,
            "native high-depth GetBBox extends the Pillow mode contract",
        ),
    };
    support.with_value_result(OperationValueResult::OptionalU32Rect)
}

pub(crate) type BBox = Option<(u32, u32, u32, u32)>;

struct Bounds {
    width: usize,
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Bounds {
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    fn new(width: u32, height: u32) -> Self {
        Self {
            width: width as usize,
            left: width,
            top: height,
            right: 0,
            bottom: 0,
        }
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    #[inline(always)]
    fn include(&mut self, x: u32, y: u32) {
        self.left = self.left.min(x);
        self.top = self.top.min(y);
        self.right = self.right.max(x);
        self.bottom = self.bottom.max(y);
    }

    // Callers derive `index` from exact-size pixel iterators bounded by u32 dimensions.
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    #[allow(clippy::cast_possible_truncation)]
    #[inline(always)]
    fn include_index(&mut self, index: usize) {
        let x = (index % self.width) as u32;
        let y = (index / self.width) as u32;
        self.include(x, y);
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    #[inline(always)]
    fn include_row(&mut self, y: u32, left: u32, right: u32) {
        self.include(left, y);
        self.include(right, y);
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    fn finish(self) -> BBox {
        if self.width == 0 {
            return None;
        }
        (self.left <= self.right).then_some((self.left, self.top, self.right + 1, self.bottom + 1))
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[inline]
fn coordinate(index: usize) -> u32 {
    u32::try_from(index).expect("pixel indices are bounded by u32 image dimensions")
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[inline]
fn exclusive_edge(index: usize) -> u32 {
    coordinate(index)
        .checked_add(1)
        .expect("exclusive image edges fit in u32")
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn luma8(image: &GrayImage) -> BBox {
    let (width, height) = image.dimensions();
    let mut bounds = Bounds::new(width, height);
    for (index, pixel) in image.pixels().enumerate() {
        if pixel[0] != 0 {
            bounds.include_index(index);
        }
    }
    bounds.finish()
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn luma_alpha8(
    image: &GrayAlphaImage,
    alpha_only: bool,
    hidden_lanes: Option<&HiddenPixelLanes>,
) -> BBox {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    if alpha_only {
        let mut bounds = Bounds::new(width, height);
        for (index, pixel) in image.pixels().enumerate() {
            if pixel[1] != 0 {
                bounds.include_index(index);
            }
        }
        return bounds.finish();
    }
    if let Some(hidden_lanes) = hidden_lanes {
        if hidden_lanes.is_constant() {
            if hidden_lanes
                .for_pixel(0)
                .is_some_and(|lanes| lanes.iter().any(|&sample| sample != 0))
            {
                return Some((0, 0, width, height));
            }
        } else {
            let mut bounds = Bounds::new(width, height);
            for (index, pixel) in image.pixels().enumerate() {
                let hidden_nonzero = hidden_lanes
                    .for_pixel(index)
                    .is_some_and(|lanes| lanes.iter().any(|&sample| sample != 0));
                if pixel[0] != 0 || pixel[1] != 0 || hidden_nonzero {
                    bounds.include_index(index);
                }
            }
            return bounds.finish();
        }
    }
    let mut bounds = Bounds::new(width, height);
    for (index, pixel) in image.pixels().enumerate() {
        if pixel[0] != 0 || pixel[1] != 0 {
            bounds.include_index(index);
        }
    }
    bounds.finish()
}

// TODO(pillow-rs#3ptb): freeze overlong carrier outputs and fault behavior
// through the target-only analysis contract.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
/// Pillow's byte RGB scan keeps a grouped early blank test and row-bound scan.
pub(crate) fn rgb8(image: &RgbImage) -> BBox {
    if image.width() == 0 || image.height() == 0 {
        return None;
    }
    let row_stride = (image.width() as usize).checked_mul(3)?;
    let logical_bytes = row_stride.checked_mul(image.height() as usize)?;
    let raw = image.as_raw().get(..logical_bytes)?;
    let is_nonzero = |pixel: &[u8]| pixel.iter().any(|&sample| sample != 0);
    let has_nonzero = raw[..3].iter().any(|&sample| sample != 0) || {
        let (words, remainder) = raw[3..].as_chunks::<8>();
        words.iter().any(|word| u64::from_ne_bytes(*word) != 0)
            || remainder.iter().any(|&sample| sample != 0)
    };
    if !has_nonzero {
        return None;
    }
    let rows = raw.chunks_exact(row_stride);
    let first = rows.clone().enumerate().find_map(|(y, row)| {
        let mut pixels = row.chunks_exact(3);
        let left = pixels.clone().position(is_nonzero)?;
        let right = pixels.rposition(is_nonzero).unwrap_or(left);
        Some((y, left, right))
    });
    let (top, left, right) = first?;
    if left == 0
        && right + 1 == image.width() as usize
        && let Some(bottom) = rows
            .clone()
            .enumerate()
            .rposition(|(_, row)| row.chunks_exact(3).any(is_nonzero))
    {
        return Some((0, coordinate(top), image.width(), exclusive_edge(bottom)));
    }

    let (mut bbox_left, mut bbox_right, mut bbox_bottom) =
        (coordinate(left), exclusive_edge(right), exclusive_edge(top));
    for (y, row) in rows.enumerate().skip(top + 1) {
        let mut pixels = row.chunks_exact(3);
        let Some(row_left) = pixels.clone().position(is_nonzero) else {
            continue;
        };
        let row_right = pixels.rposition(is_nonzero).unwrap_or(row_left);
        bbox_left = bbox_left.min(coordinate(row_left));
        bbox_right = bbox_right.max(exclusive_edge(row_right));
        bbox_bottom = exclusive_edge(y);
    }
    Some((bbox_left, coordinate(top), bbox_right, bbox_bottom))
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn rgba8(image: &RgbaImage, alpha_only: bool) -> BBox {
    let (width, height) = image.dimensions();
    let mut bounds = Bounds::new(width, height);
    for (index, pixel) in image.pixels().enumerate() {
        let nonzero = if alpha_only {
            pixel[3] != 0
        } else {
            pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0 || pixel[3] != 0
        };
        if nonzero {
            bounds.include_index(index);
        }
    }
    bounds.finish()
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn four_byte8(image: &RgbaImage) -> BBox {
    let (width, height) = image.dimensions();
    let mut bounds = Bounds::new(width, height);
    for (index, pixel) in image.pixels().enumerate() {
        if pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0 || pixel[3] != 0 {
            bounds.include_index(index);
        }
    }
    bounds.finish()
}

/// AVX-512F GetBBox scan for exact four-byte native modes.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[allow(unsafe_code)]
pub(crate) fn four_byte8_avx512f(
    raw: &[u8],
    width: u32,
    height: u32,
    alpha_only: bool,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<BBox, crate::error::PilError> {
    if width == 0 || height == 0 {
        return Ok(None);
    }
    // A read scan validates existing storage; the allocation pixel cap does
    // not apply to an image that has already been materialized.
    let row_bytes = (width as usize).checked_mul(4).ok_or_else(|| {
        crate::error::PilError::InternalError("AVX-512F GetBBox row size overflowed".into())
    })?;
    let expected_bytes = row_bytes.checked_mul(height as usize).ok_or_else(|| {
        crate::error::PilError::InternalError("AVX-512F GetBBox image size overflowed".into())
    })?;
    if raw.len() != expected_bytes {
        return Err(crate::error::PilError::InternalError(
            "AVX-512F GetBBox received an invalid four-byte image".into(),
        ));
    }
    if row_bytes < 64
        || !selection.selects_available_architecture(crate::compute::Architecture::Avx512F)
    {
        return Err(crate::error::PilError::InternalError(
            "AVX-512F GetBBox received an ineligible image".into(),
        ));
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(
        u64::from(width / 16) * u64::from(height),
    );
    crate::compute::record_pipeline_operation_scalar_tail(
        u64::from(width % 16) * u64::from(height),
    );
    let mut bounds = Bounds::new(width, height);
    for (y, row) in raw.chunks_exact(row_bytes).enumerate() {
        // SAFETY: the host feature, exact storage, and complete row block were
        // verified above; each row is a disjoint slice of that storage.
        if let Some((left, right)) = unsafe { super::bbox_avx512f::row_bounds(row, alpha_only) } {
            bounds.include_row(coordinate(y), coordinate(left), coordinate(right));
        }
    }
    Ok(bounds.finish())
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
/// Pillow's `I` mode treats each stored four-byte signed sample as one word.
pub(crate) fn i32_carrier(raw: &[u8], width: u32, height: u32) -> BBox {
    let (width, height) = (width as usize, height as usize);
    if width == 0 || height == 0 {
        return None;
    }
    let row_bytes = width.checked_mul(4)?;
    let rows = raw.chunks_exact(row_bytes).take(height);
    let mut bounds = Bounds::new(width as u32, height as u32);
    for (y, row) in rows.clone().enumerate() {
        if let Some((left, right)) = i32_row_bounds(row) {
            bounds.include_row(coordinate(y), left, right);
            if bounds.left == 0 && bounds.right == width as u32 - 1 {
                if let Some((last_y, _)) = rows
                    .clone()
                    .enumerate()
                    .rev()
                    .find(|(_, row)| i32_row_bounds(row).is_some())
                {
                    bounds.bottom = coordinate(last_y);
                }
                break;
            }
        }
    }
    bounds.finish()
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[inline]
fn i32_row_bounds(row: &[u8]) -> Option<(u32, u32)> {
    let mut groups = row.chunks_exact(32);
    let (mut word0, mut word1, mut word2, mut word3) = (0u64, 0u64, 0u64, 0u64);
    for group in &mut groups {
        word0 |= u64::from_le_bytes(group[0..8].try_into().expect("8-byte word"));
        word1 |= u64::from_le_bytes(group[8..16].try_into().expect("8-byte word"));
        word2 |= u64::from_le_bytes(group[16..24].try_into().expect("8-byte word"));
        word3 |= u64::from_le_bytes(group[24..32].try_into().expect("8-byte word"));
    }
    if word0 | word1 | word2 | word3 == 0 && !groups.remainder().iter().any(|&byte| byte != 0) {
        return None;
    }

    let mut samples = row.chunks_exact(4);
    let is_nonzero =
        |sample: &[u8]| u32::from_le_bytes(sample.try_into().expect("4-byte I-mode sample")) != 0;
    let left = samples.clone().position(is_nonzero)?;
    let right = samples.rposition(is_nonzero).unwrap_or(left);
    Some((coordinate(left), coordinate(right)))
}

// Pillow 13.0 `GetBBox.c` applies an INT32 bit mask to F-mode storage, so the
// negative-zero sign bit is nonzero here, and NaN payloads are nonzero too.
// TODO(pillow-rs#3ptb): freeze the exact Pillow 13.0 outputs for these F32
// inputs across Pillow F and the corresponding CoreOnly F32 modes.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
/// Scans the F carrier using the stored word's zero bit pattern.
pub(crate) fn f32_carrier(raw: &[u8], width: u32, height: u32) -> BBox {
    let (width, height) = (width as usize, height as usize);
    if width == 0 || height == 0 {
        return None;
    }
    let row_bytes = width.checked_mul(4)?;
    let mut bounds = Bounds::new(width as u32, height as u32);
    let mut full_width = false;
    for (y, row) in raw.chunks_exact(row_bytes).take(height).enumerate() {
        if let Some((left, right)) = f32_row_bounds(row) {
            bounds.include_row(coordinate(y), left, right);
            if bounds.left == 0 && bounds.right == width as u32 - 1 {
                full_width = true;
                break;
            }
        }
    }
    if full_width {
        for (y, row) in raw.chunks_exact(row_bytes).take(height).enumerate().rev() {
            if f32_row_bounds(row).is_some() {
                bounds.bottom = coordinate(y);
                break;
            }
        }
    }
    bounds.finish()
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[inline(always)]
fn f32_row_bounds(row: &[u8]) -> Option<(u32, u32)> {
    let mut left = 0usize;
    let mut right = row.len() / 4;
    let is_nonzero = |x: usize| {
        let offset = x * 4;
        u32::from_le_bytes([
            row[offset],
            row[offset + 1],
            row[offset + 2],
            row[offset + 3],
        ]) != 0
    };

    while left < right {
        let right_x = right - 1;
        let left_nonzero = is_nonzero(left);
        let right_nonzero = if right_x == left {
            left_nonzero
        } else {
            is_nonzero(right_x)
        };
        if left_nonzero && right_nonzero {
            return Some((coordinate(left), coordinate(right_x)));
        }
        if left_nonzero {
            let mut x = right_x;
            while x > left {
                x -= 1;
                if is_nonzero(x) {
                    return Some((coordinate(left), coordinate(x)));
                }
            }
            return Some((coordinate(left), coordinate(left)));
        }
        if right_nonzero {
            let mut x = left;
            while x < right_x {
                x += 1;
                if is_nonzero(x) {
                    return Some((coordinate(x), coordinate(right_x)));
                }
            }
            return Some((coordinate(right_x), coordinate(right_x)));
        }
        left += 1;
        right -= 1;
    }
    None
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
/// Scans native I;16 samples; byte order does not affect zero detection.
pub(crate) fn u16_samples<const CHANNELS: usize>(
    samples: &[u16],
    width: u32,
    height: u32,
    selected_channel: Option<usize>,
) -> BBox {
    scan_samples::<u16, CHANNELS, _>(samples, width, height, selected_channel, |sample| {
        *sample != 0
    })
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn f32_samples<const CHANNELS: usize>(
    samples: &[f32],
    width: u32,
    height: u32,
    selected_channel: Option<usize>,
) -> BBox {
    scan_samples::<f32, CHANNELS, _>(samples, width, height, selected_channel, |sample| {
        sample.to_bits() != 0
    })
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn scan_samples<T, const CHANNELS: usize, F>(
    samples: &[T],
    width: u32,
    height: u32,
    selected_channel: Option<usize>,
    is_nonzero: F,
) -> BBox
where
    F: Fn(&T) -> bool,
{
    if width == 0 || height == 0 || CHANNELS == 0 {
        return None;
    }
    let pixel_count = (width as usize).checked_mul(height as usize)?;
    let mut bounds = Bounds::new(width, height);
    if let Some(channel) = selected_channel {
        for (index, pixel) in samples.chunks_exact(CHANNELS).take(pixel_count).enumerate() {
            if is_nonzero(&pixel[channel]) {
                bounds.include_index(index);
            }
        }
    } else {
        for (index, pixel) in samples.chunks_exact(CHANNELS).take(pixel_count).enumerate() {
            if pixel.iter().any(|sample| is_nonzero(sample)) {
                bounds.include_index(index);
            }
        }
    }
    bounds.finish()
}

/// AVX-512F GetBBox scan for exact native LA16 and RGBA16 modes.
// NO_PILLOW_SUPPORT: native high-depth GetBBox extends the internal raster API.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) fn u16_samples_avx512f<const CHANNELS: usize>(
    samples: &[u16],
    width: u32,
    height: u32,
    alpha_only: bool,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<BBox, crate::error::PilError> {
    if !matches!(CHANNELS, 2 | 4) {
        return Err(crate::error::PilError::InternalError(
            "AVX-512F GetBBox supports only two- or four-channel u16 pixels".into(),
        ));
    }
    if width == 0 || height == 0 {
        return Ok(None);
    }
    let row_samples = (width as usize)
        .checked_mul(CHANNELS)
        .ok_or_else(|| crate::error::PilError::InternalError("GetBBox row overflow".into()))?;
    let row_bytes = row_samples
        .checked_mul(std::mem::size_of::<u16>())
        .ok_or_else(|| crate::error::PilError::InternalError("GetBBox row overflow".into()))?;
    let expected_samples = row_samples
        .checked_mul(height as usize)
        .ok_or_else(|| crate::error::PilError::InternalError("GetBBox image overflow".into()))?;
    if samples.len() != expected_samples {
        return Err(crate::error::PilError::InternalError(
            "AVX-512F GetBBox received invalid native u16 storage".into(),
        ));
    }
    if row_bytes < 64
        || !selection.selects_available_architecture(crate::compute::Architecture::Avx512F)
    {
        return Err(crate::error::PilError::InternalError(
            "AVX-512F GetBBox received an ineligible native u16 image".into(),
        ));
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    let vector_pixels = if CHANNELS == 2 { 16 } else { 8 };
    crate::compute::record_pipeline_operation_vector_blocks(
        u64::from(width / vector_pixels) * u64::from(height),
    );
    crate::compute::record_pipeline_operation_scalar_tail(
        u64::from(width % vector_pixels) * u64::from(height),
    );
    let mut bounds = Bounds::new(width, height);
    for (y, row) in samples.chunks_exact(row_samples).enumerate() {
        // SAFETY: exact storage, full 64-byte blocks, and host support were
        // checked above; each row is a disjoint slice of the image.
        #[allow(unsafe_code)]
        let row_bounds = unsafe {
            if CHANNELS == 2 {
                super::bbox_u16_avx512f::luma_a16_row_bounds(row, alpha_only)
            } else {
                super::bbox_u16_avx512f::rgba16_row_bounds(row, alpha_only)
            }
        };
        if let Some((left, right)) = row_bounds {
            bounds.include_row(coordinate(y), coordinate(left), coordinate(right));
        }
    }
    Ok(bounds.finish())
}

/// AVX-512F GetBBox scan for exact native RGB32F and RGBA32F modes.
// NO_PILLOW_SUPPORT: native high-depth GetBBox extends the internal raster API.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) fn f32_samples_avx512f<const CHANNELS: usize>(
    samples: &[f32],
    width: u32,
    height: u32,
    alpha_only: bool,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<BBox, crate::error::PilError> {
    if !matches!(CHANNELS, 3 | 4) {
        return Err(crate::error::PilError::InternalError(
            "AVX-512F GetBBox supports only three- or four-channel f32 pixels".into(),
        ));
    }
    if width == 0 || height == 0 {
        return Ok(None);
    }
    let row_samples = (width as usize)
        .checked_mul(CHANNELS)
        .ok_or_else(|| crate::error::PilError::InternalError("GetBBox row overflow".into()))?;
    let row_bytes = row_samples
        .checked_mul(std::mem::size_of::<f32>())
        .ok_or_else(|| crate::error::PilError::InternalError("GetBBox row overflow".into()))?;
    let expected_samples = row_samples
        .checked_mul(height as usize)
        .ok_or_else(|| crate::error::PilError::InternalError("GetBBox image overflow".into()))?;
    if samples.len() != expected_samples {
        return Err(crate::error::PilError::InternalError(
            "AVX-512F GetBBox received invalid native f32 storage".into(),
        ));
    }
    if row_bytes < CHANNELS * 16
        || !selection.selects_available_architecture(crate::compute::Architecture::Avx512F)
    {
        return Err(crate::error::PilError::InternalError(
            "AVX-512F GetBBox received an ineligible native f32 image".into(),
        ));
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(
        u64::from(width / 4) * u64::from(height),
    );
    crate::compute::record_pipeline_operation_scalar_tail(u64::from(width % 4) * u64::from(height));
    let mut bounds = Bounds::new(width, height);
    for (y, row) in samples.chunks_exact(row_samples).enumerate() {
        // SAFETY: exact storage, full four-pixel blocks, and host support were
        // checked above; each row is a disjoint slice of the image.
        #[allow(unsafe_code)]
        let row_bounds =
            unsafe { super::bbox_f32_avx512f::row_bounds::<CHANNELS>(row, alpha_only) };
        if let Some((left, right)) = row_bounds {
            bounds.include_row(coordinate(y), coordinate(left), coordinate(right));
        }
    }
    Ok(bounds.finish())
}

/// AVX-512F GetBBox scan for single-channel and RGB16 native u16 rows.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) fn u16_packed_samples_avx512f<const CHANNELS: usize>(
    samples: &[u16],
    width: u32,
    height: u32,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<BBox, crate::error::PilError> {
    if !matches!(CHANNELS, 1 | 3) {
        return Err(crate::error::PilError::InternalError(
            "packed AVX-512F GetBBox supports only one- or three-channel u16 pixels".into(),
        ));
    }
    if width == 0 || height == 0 {
        return Ok(None);
    }
    let row_samples = (width as usize)
        .checked_mul(CHANNELS)
        .ok_or_else(|| crate::error::PilError::InternalError("GetBBox row overflow".into()))?;
    let row_bytes = row_samples
        .checked_mul(std::mem::size_of::<u16>())
        .ok_or_else(|| crate::error::PilError::InternalError("GetBBox row overflow".into()))?;
    let expected_samples = row_samples
        .checked_mul(height as usize)
        .ok_or_else(|| crate::error::PilError::InternalError("GetBBox image overflow".into()))?;
    if samples.len() != expected_samples {
        return Err(crate::error::PilError::InternalError(
            "packed AVX-512F GetBBox received invalid native u16 storage".into(),
        ));
    }
    if row_bytes < 64
        || !selection.selects_available_architecture(crate::compute::Architecture::Avx512F)
    {
        return Err(crate::error::PilError::InternalError(
            "packed AVX-512F GetBBox received an ineligible native u16 image".into(),
        ));
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(
        u64::try_from(row_samples / 32).expect("sample block count fits u64") * u64::from(height),
    );
    crate::compute::record_pipeline_operation_scalar_tail(
        u64::try_from(row_samples % 32).expect("sample tail count fits u64") * u64::from(height),
    );
    let mut bounds = Bounds::new(width, height);
    for (y, row) in samples.chunks_exact(row_samples).enumerate() {
        // SAFETY: exact storage, full 32-sample blocks, and host support were
        // checked above; each row is a disjoint slice of the image.
        #[allow(unsafe_code)]
        let row_bounds = unsafe { super::bbox_u16_packed_avx512f::row_bounds::<CHANNELS>(row) };
        if let Some((left, right)) = row_bounds {
            bounds.include_row(coordinate(y), coordinate(left), coordinate(right));
        }
    }
    Ok(bounds.finish())
}

/// AVX-512F GetBBox scan for exact two-byte pixel modes.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) fn u8_pairs_avx512f(
    image: &GrayAlphaImage,
    alpha_only: bool,
    hidden_lanes: Option<&HiddenPixelLanes>,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<BBox, crate::error::PilError> {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return Ok(None);
    }
    let row_bytes = (width as usize)
        .checked_mul(2)
        .ok_or_else(|| crate::error::PilError::InternalError("GetBBox row overflow".into()))?;
    let expected_bytes = row_bytes
        .checked_mul(height as usize)
        .ok_or_else(|| crate::error::PilError::InternalError("GetBBox image overflow".into()))?;
    let raw = image.as_raw();
    if raw.len() != expected_bytes {
        return Err(crate::error::PilError::InternalError(
            "AVX-512F GetBBox received invalid two-byte storage".into(),
        ));
    }
    if row_bytes < 64
        || !selection.selects_available_architecture(crate::compute::Architecture::Avx512F)
    {
        return Err(crate::error::PilError::InternalError(
            "AVX-512F GetBBox received an ineligible two-byte image".into(),
        ));
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(
        u64::from(width / 32) * u64::from(height),
    );
    crate::compute::record_pipeline_operation_scalar_tail(
        u64::from(width % 32) * u64::from(height),
    );
    let mut bounds = Bounds::new(width, height);
    for (y, row) in raw.chunks_exact(row_bytes).enumerate() {
        // SAFETY: exact storage, full 64-byte blocks, and host support were
        // checked above; each row is a disjoint slice of the image.
        #[allow(unsafe_code)]
        let row_bounds = unsafe { super::bbox_u8_pair_avx512f::row_bounds(row, alpha_only) };
        if let Some((left, right)) = row_bounds {
            bounds.include_row(coordinate(y), coordinate(left), coordinate(right));
        }
    }
    if !alpha_only {
        if let Some(hidden_lanes) = hidden_lanes {
            if hidden_lanes.is_constant() {
                if hidden_lanes
                    .for_pixel(0)
                    .is_some_and(|lanes| lanes.iter().any(|&sample| sample != 0))
                {
                    return Ok(Some((0, 0, width, height)));
                }
            } else {
                let pixel_count =
                    (width as usize)
                        .checked_mul(height as usize)
                        .ok_or_else(|| {
                            crate::error::PilError::InternalError("GetBBox image overflow".into())
                        })?;
                for index in 0..pixel_count {
                    if hidden_lanes
                        .for_pixel(index)
                        .is_some_and(|lanes| lanes.iter().any(|&sample| sample != 0))
                    {
                        bounds.include_index(index);
                    }
                }
            }
        }
    }
    Ok(bounds.finish())
}

/// AVX-512F GetBBox scan for exact one- or three-byte pixel modes.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) fn byte_pixels_avx512f<const BYTES_PER_PIXEL: usize>(
    raw: &[u8],
    width: u32,
    height: u32,
    selection: &crate::compute::registry::support::StrategySelection,
) -> Result<BBox, crate::error::PilError> {
    if !matches!(BYTES_PER_PIXEL, 1 | 3) {
        return Err(crate::error::PilError::InternalError(
            "AVX-512F byte GetBBox supports only one- or three-byte pixels".into(),
        ));
    }
    if width == 0 || height == 0 {
        return Ok(None);
    }
    let row_bytes = (width as usize)
        .checked_mul(BYTES_PER_PIXEL)
        .ok_or_else(|| crate::error::PilError::InternalError("GetBBox row overflow".into()))?;
    let expected_bytes = row_bytes
        .checked_mul(height as usize)
        .ok_or_else(|| crate::error::PilError::InternalError("GetBBox image overflow".into()))?;
    if raw.len() != expected_bytes {
        return Err(crate::error::PilError::InternalError(
            "AVX-512F GetBBox received invalid byte-pixel storage".into(),
        ));
    }
    if row_bytes < 64
        || !selection.selects_available_architecture(crate::compute::Architecture::Avx512F)
    {
        return Err(crate::error::PilError::InternalError(
            "AVX-512F GetBBox received an ineligible one-byte image".into(),
        ));
    }
    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(
        u64::try_from(row_bytes / 64).expect("vector block count fits u64") * u64::from(height),
    );
    crate::compute::record_pipeline_operation_scalar_tail(
        u64::try_from(row_bytes % 64).expect("byte tail count fits u64") * u64::from(height),
    );
    let mut bounds = Bounds::new(width, height);
    for (y, row) in raw.chunks_exact(row_bytes).enumerate() {
        // SAFETY: exact storage, full 64-byte blocks, and host support were
        // checked above; each row is a disjoint slice of the image.
        #[allow(unsafe_code)]
        let row_bounds =
            unsafe { super::bbox_byte_pixels_avx512f::row_bounds::<BYTES_PER_PIXEL>(row) };
        if let Some((left, right)) = row_bounds {
            bounds.include_row(coordinate(y), coordinate(left), coordinate(right));
        }
    }
    Ok(bounds.finish())
}
