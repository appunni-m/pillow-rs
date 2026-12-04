//! Native-sample projection loops shared by exact-mode strategies.

use crate::raster::buffer::HiddenPixelLanes;
use crate::raster::{Mode, RgbImage, RgbaImage};

pub(crate) type ProjectionAxes = (Vec<u32>, Vec<u32>);

/// Result and execution evidence produced by a prepared projection strategy.
#[derive(Debug)]
pub(crate) struct ProjectionOutput {
    /// Horizontal and vertical `0`/`1` projection axes.
    pub(crate) axes: ProjectionAxes,
    /// Number of full vector blocks processed by an architecture kernel.
    pub(crate) vector_blocks: u64,
    /// Number of scalar pixels processed by a vector kernel's tail path.
    pub(crate) scalar_tail: u64,
}

impl ProjectionOutput {
    // VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
    pub(crate) fn serial(axes: ProjectionAxes) -> Self {
        Self {
            axes,
            vector_blocks: 0,
            scalar_tail: 0,
        }
    }
    // VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
    pub(crate) fn vector(axes: ProjectionAxes, vector_blocks: u64, scalar_tail: u64) -> Self {
        Self {
            axes,
            vector_blocks,
            scalar_tail,
        }
    }
}
// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
pub(crate) fn native_pixel_bytes(mode: Mode) -> usize {
    match mode {
        Mode::One | Mode::ImageLuma8 | Mode::ImagePalette8 => 1,
        Mode::ImageLumaA8 | Mode::ImageLaPremultiplied8 | Mode::ImagePaletteAlpha8 => 2,
        Mode::ImageRgb8 | Mode::ImageYCbCr8 | Mode::ImageLab8 | Mode::ImageHsv8 => 3,
        Mode::ImageRgba8
        | Mode::ImageRgbPremultiplied8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
        | Mode::ImageI32
        | Mode::ImageF32 => 4,
        Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => 2,
        Mode::ImageLumaA16 => 4,
        Mode::ImageRgb16 => 6,
        Mode::ImageRgba16 => 8,
        Mode::ImageRgb32F => 12,
        Mode::ImageRgba32F => 16,
    }
}
// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
pub(crate) fn storage_error(mode: Mode) -> crate::error::PilError {
    crate::error::PilError::InternalError(format!(
        "GetProjection mode {mode:?} did not match its exact raster variant"
    ))
}
// TODO(pillow-rs#3ptb): freeze overlong-carrier output/fault behavior through
// the target-only GetProjection mode and architecture matrix.
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Project native samples without changing their mode or pixel representation.
pub(crate) fn project_native_bytes(
    bytes: &[u8],
    width: u32,
    height: u32,
    bytes_per_pixel: usize,
) -> Result<ProjectionAxes, crate::error::PilError> {
    let width = width as usize;
    let height = height as usize;
    let sample_count = width.checked_mul(height).ok_or_else(|| {
        crate::error::PilError::DimensionError("getprojection sample count overflow".into())
    })?;
    let expected_bytes = sample_count.checked_mul(bytes_per_pixel).ok_or_else(|| {
        crate::error::PilError::DimensionError("getprojection byte count overflow".into())
    })?;
    if bytes_per_pixel == 0 {
        return Err(crate::error::PilError::InternalError(
            "GetProjection native byte storage did not match its mode dimensions".into(),
        ));
    }
    let bytes = bytes.get(..expected_bytes).ok_or_else(|| {
        crate::error::PilError::InternalError(
            "GetProjection native byte storage did not match its mode dimensions".into(),
        )
    })?;

    let mut horizontal = vec![0; width];
    let mut vertical = vec![0; height];
    if width == 0 {
        return Ok((horizontal, vertical));
    }
    for (index, pixel) in bytes.chunks_exact(bytes_per_pixel).enumerate() {
        if pixel.iter().any(|sample| *sample != 0) {
            horizontal[index % width] = 1;
            vertical[index / width] = 1;
        }
    }
    Ok((horizontal, vertical))
}

/// Project LA, La, and PA pixels using their complete four-byte storage word.
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
// TODO(pillow-rs#3ptb): import the generated cases into the frozen input snapshot and run every selector.
pub(crate) fn project_two_band_bytes(
    bytes: &[u8],
    width: u32,
    height: u32,
    hidden_lanes: Option<&HiddenPixelLanes>,
) -> Result<ProjectionAxes, crate::error::PilError> {
    let width = width as usize;
    let height = height as usize;
    let sample_count = width.checked_mul(height).ok_or_else(|| {
        crate::error::PilError::DimensionError("getprojection sample count overflow".into())
    })?;
    let expected_bytes = sample_count.checked_mul(2).ok_or_else(|| {
        crate::error::PilError::DimensionError("getprojection byte count overflow".into())
    })?;
    let bytes = bytes.get(..expected_bytes).ok_or_else(|| {
        crate::error::PilError::InternalError(
            "GetProjection two-band storage did not match its dimensions".into(),
        )
    })?;
    if hidden_lanes
        .is_some_and(|lanes| lanes.lane_count() != 2 || lanes.pixel_count() != sample_count)
    {
        return Err(crate::error::PilError::InternalError(
            "GetProjection omitted lanes did not match two-band storage".into(),
        ));
    }

    let mut horizontal = vec![0; width];
    let mut vertical = vec![0; height];
    for (index, pixel) in bytes.chunks_exact(2).enumerate() {
        let hidden_nonzero = hidden_lanes
            .and_then(|lanes| lanes.for_pixel(index))
            .is_some_and(|lanes| lanes.iter().any(|sample| *sample != 0));
        if pixel.iter().any(|sample| *sample != 0) || hidden_nonzero {
            horizontal[index % width] = 1;
            vertical[index / width] = 1;
        }
    }
    Ok((horizontal, vertical))
}

/// Project LAB pixels after accounting for the stored neutral a/b offsets.
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn project_lab_bytes(
    bytes: &[u8],
    width: u32,
    height: u32,
) -> Result<ProjectionAxes, crate::error::PilError> {
    let width = width as usize;
    let height = height as usize;
    let sample_count = width.checked_mul(height).ok_or_else(|| {
        crate::error::PilError::DimensionError("getprojection sample count overflow".into())
    })?;
    let expected_bytes = sample_count.checked_mul(3).ok_or_else(|| {
        crate::error::PilError::DimensionError("getprojection byte count overflow".into())
    })?;
    let bytes = bytes.get(..expected_bytes).ok_or_else(|| {
        crate::error::PilError::InternalError(
            "GetProjection LAB storage did not match its dimensions".into(),
        )
    })?;

    let mut horizontal = vec![0; width];
    let mut vertical = vec![0; height];
    for (index, pixel) in bytes.chunks_exact(3).enumerate() {
        if pixel[0] != 0 || pixel[1] != 128 || pixel[2] != 128 {
            horizontal[index % width] = 1;
            vertical[index / width] = 1;
        }
    }
    Ok((horizontal, vertical))
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Preserve Pillow's I/F stored-word test, including F negative-zero bits.
pub(crate) fn project_stored_words(
    bytes: &[u8],
    width: u32,
    height: u32,
) -> Result<ProjectionAxes, crate::error::PilError> {
    let width = width as usize;
    let height = height as usize;
    let row_bytes = width.checked_mul(4).ok_or_else(|| {
        crate::error::PilError::DimensionError("getprojection row byte count overflow".into())
    })?;
    let expected_bytes = row_bytes.checked_mul(height).ok_or_else(|| {
        crate::error::PilError::DimensionError("getprojection byte count overflow".into())
    })?;
    let bytes = bytes.get(..expected_bytes).ok_or_else(|| {
        crate::error::PilError::InternalError(
            "GetProjection I/F storage did not match its dimensions".into(),
        )
    })?;

    let mut horizontal = vec![0; width];
    let mut vertical = vec![0; height];
    if row_bytes == 0 {
        return Ok((horizontal, vertical));
    }
    let mut remaining_columns = width;
    for (y, row) in bytes.chunks_exact(row_bytes).enumerate() {
        let row_nonzero = if remaining_columns == 0 {
            row.chunks_exact(4)
                .any(|sample| u32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]) != 0)
        } else {
            let mut row_nonzero = false;
            for (x, sample) in row.chunks_exact(4).enumerate() {
                if u32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]) == 0 {
                    continue;
                }
                row_nonzero = true;
                if horizontal[x] == 0 {
                    horizontal[x] = 1;
                    remaining_columns -= 1;
                }
                if remaining_columns == 0 {
                    break;
                }
            }
            row_nonzero
        };
        vertical[y] = u32::from(row_nonzero);
    }
    Ok((horizontal, vertical))
}
// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
#[inline(always)]
fn cmyk_projection_pixel_is_nonzero(samples: &[u8]) -> bool {
    let mut packed = [0; 4];
    packed.copy_from_slice(samples);
    u32::from_ne_bytes(packed) != 0
}
// TODO(pillow-rs#3ptb): verify CMYK GetProjection selected receipts after
// counting only scalar tail pixels the vector strategy actually scans.
// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
#[inline(always)]
fn cmyk_projection_scan_row(
    row: &[u8],
    width: usize,
    block_bytes: usize,
    pixels_per_block: usize,
    all_columns_covered: &mut bool,
    covered_columns: &mut usize,
    horizontal: &mut [u32],
    block_has_nonzero: &mut impl FnMut(&[u8]) -> bool,
) -> (bool, u64) {
    let blocks = row.chunks_exact(block_bytes);
    let mut scalar_tail_pixels = 0u64;
    let row_nonzero = if *all_columns_covered {
        if blocks.clone().any(&mut *block_has_nonzero) {
            true
        } else {
            let mut tail_nonzero = false;
            for pixel in blocks.remainder().chunks_exact(4) {
                scalar_tail_pixels = scalar_tail_pixels.saturating_add(1);
                if cmyk_projection_pixel_is_nonzero(pixel) {
                    tail_nonzero = true;
                    break;
                }
            }
            tail_nonzero
        }
    } else {
        let mut any = false;
        for (block_index, block) in blocks.clone().enumerate() {
            if !block_has_nonzero(block) {
                continue;
            }
            for (lane, pixel) in block.chunks_exact(4).enumerate() {
                if !cmyk_projection_pixel_is_nonzero(pixel) {
                    continue;
                }
                let x = block_index * pixels_per_block + lane;
                if horizontal[x] == 0 {
                    horizontal[x] = 1;
                    *covered_columns += 1;
                    *all_columns_covered = *covered_columns == width;
                }
                any = true;
            }
        }
        let tail_start = blocks.len() * block_bytes;
        for (tail_index, pixel) in row[tail_start..].chunks_exact(4).enumerate() {
            scalar_tail_pixels = scalar_tail_pixels.saturating_add(1);
            if !cmyk_projection_pixel_is_nonzero(pixel) {
                continue;
            }
            let x = tail_start / 4 + tail_index;
            if horizontal[x] == 0 {
                horizontal[x] = 1;
                *covered_columns += 1;
                *all_columns_covered = *covered_columns == width;
            }
            any = true;
        }
        any
    };
    (row_nonzero, scalar_tail_pixels)
}
// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
/// Scan native CMYK bytes with the existing 16-byte serial grouping.
pub(crate) fn cmyk_projection(image: &RgbaImage) -> (Vec<u32>, Vec<u32>) {
    cmyk_projection_with_blocks(image, 16, |samples| {
        let mut packed = [0; 16];
        packed.copy_from_slice(samples);
        u128::from_ne_bytes(packed) != 0
    })
    .0
}
// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
/// Preserve the existing scalar RGB row traversal for narrow images.
pub(crate) fn rgb_projection(image: &RgbImage) -> (Vec<u32>, Vec<u32>) {
    let (width, height) = (image.width() as usize, image.height() as usize);
    if width >= 64 {
        return rgb_projection_wide(image, width, height);
    }
    let mut horizontal = vec![0u32; width];
    let mut vertical = vec![0u32; height];
    for (y, row) in image.rows().enumerate() {
        let mut row_nonzero = false;
        for (x, pixel) in row.enumerate() {
            if pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0 {
                horizontal[x] = 1;
                row_nonzero = true;
            }
        }
        vertical[y] = u32::from(row_nonzero);
    }
    (horizontal, vertical)
}
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
fn rgb_projection_wide(image: &RgbImage, width: usize, height: usize) -> ProjectionAxes {
    let mut horizontal = vec![0; width];
    let mut vertical = vec![0; height];
    let row_bytes = width * 3;
    let mut covered_columns = 0usize;
    let mut all_columns_covered = false;
    for (y, row) in image
        .as_raw()
        .chunks_exact(row_bytes)
        .take(height)
        .enumerate()
    {
        if all_columns_covered {
            vertical[y] = u32::from(row.iter().any(|sample| *sample != 0));
            continue;
        }
        let mut row_nonzero = false;
        for (x, pixel) in row.chunks_exact(3).enumerate() {
            if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
                continue;
            }
            if horizontal[x] == 0 {
                horizontal[x] = 1;
                covered_columns += 1;
            }
            row_nonzero = true;
            if covered_columns == width {
                all_columns_covered = true;
                break;
            }
        }
        vertical[y] = u32::from(row_nonzero);
    }
    (horizontal, vertical)
}
// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
/// Keep CMYK block detection separate from row and axis bookkeeping.
pub(crate) fn cmyk_projection_with_blocks(
    image: &RgbaImage,
    block_bytes: usize,
    mut block_has_nonzero: impl FnMut(&[u8]) -> bool,
) -> ((Vec<u32>, Vec<u32>), u64) {
    let (width, height) = (image.width() as usize, image.height() as usize);
    let mut horizontal = vec![0u32; width];
    let mut vertical = vec![0u32; height];
    let mut covered_columns = 0usize;
    let mut all_columns_covered = width == 0;
    let row_bytes = width * 4;
    let bytes = image.as_raw();
    debug_assert!(block_bytes >= 4 && block_bytes.is_multiple_of(4));
    let pixels_per_block = block_bytes / 4;
    let mut scalar_tail_pixels = 0u64;
    for y in 0..height {
        let row = &bytes[y * row_bytes..(y + 1) * row_bytes];
        let (row_nonzero, tail_pixels) = cmyk_projection_scan_row(
            row,
            width,
            block_bytes,
            pixels_per_block,
            &mut all_columns_covered,
            &mut covered_columns,
            &mut horizontal,
            &mut block_has_nonzero,
        );
        scalar_tail_pixels = scalar_tail_pixels.saturating_add(tail_pixels);
        if row_nonzero {
            vertical[y] = 1;
        }
    }
    ((horizontal, vertical), scalar_tail_pixels)
}
