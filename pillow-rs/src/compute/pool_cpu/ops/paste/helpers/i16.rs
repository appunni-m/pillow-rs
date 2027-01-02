use crate::compute::pool_cpu::helpers::bytes::preblend;
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

use super::plan::Luma16Plan;

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn source_samples(image: &DynamicImage) -> Option<&[u16]> {
    match image {
        DynamicImage::ImageI16(image)
        | DynamicImage::ImageI16L(image)
        | DynamicImage::ImageI16B(image)
        | DynamicImage::ImageI16N(image) => Some(image.as_raw()),
        _ => None,
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) const fn high_byte_first(mode: Mode) -> bool {
    match mode {
        Mode::ImageI16B => true,
        Mode::ImageI16L => false,
        Mode::ImageI16 | Mode::ImageI16N => cfg!(target_endian = "big"),
        _ => false,
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) const fn sample_in_destination_order(
    sample: u16,
    source_high_byte_first: bool,
    destination_high_byte_first: bool,
) -> u16 {
    if source_high_byte_first == destination_high_byte_first {
        sample
    } else {
        sample.swap_bytes()
    }
}

/// Executes Pillow's typed I;16 Paste behavior without changing mode identity.
// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
#[expect(
    clippy::arithmetic_side_effects,
    reason = "validated image extents bound every row, pixel, and byte-lane offset"
)]
pub(crate) fn execute(plan: Luma16Plan<'_>, source: &[u16]) -> Result<Vec<u16>, PilError> {
    let (source_width, source_height) = plan.source_size;
    let (destination_width, _) = plan.destination_size;
    let expected_source = sample_count(source_width, source_height)?;
    let expected_destination = sample_count(plan.destination_size.0, plan.destination_size.1)?;
    if source.len() < expected_source || plan.destination.len() != expected_destination {
        return Err(PilError::InternalError(
            "I;16 Paste storage did not match dimensions".into(),
        ));
    }
    let mut output = Vec::new();
    output
        .try_reserve_exact(plan.destination.len())
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    output.extend_from_slice(plan.destination);
    if plan.region.is_empty() {
        return Ok(output);
    }
    let mask_bytes = plan.mask.as_deref().map(|mask| mask.as_bytes());
    let mask_layout = plan.mask_layout;
    let source_high_byte_first = high_byte_first(plan.source_mode);
    let destination_high_byte_first = high_byte_first(plan.mode);
    let source_left = usize::try_from(plan.region.source_left).map_err(|_| overflow("source x"))?;
    let destination_left =
        usize::try_from(plan.region.destination_left).map_err(|_| overflow("destination x"))?;
    let source_top = usize::try_from(plan.region.source_top).map_err(|_| overflow("source y"))?;
    let destination_top =
        usize::try_from(plan.region.destination_top).map_err(|_| overflow("destination y"))?;
    let copy_width = usize::try_from(plan.region.width).map_err(|_| overflow("copy width"))?;
    let copy_height = usize::try_from(plan.region.height).map_err(|_| overflow("copy height"))?;
    let source_width = usize::try_from(source_width).map_err(|_| overflow("source width"))?;
    let destination_width =
        usize::try_from(destination_width).map_err(|_| overflow("destination width"))?;
    let mask_width = source_width;

    for row in 0..copy_height {
        let source_y = source_top + row;
        let destination_y = destination_top + row;
        for column in 0..copy_width {
            let source_x = source_left + column;
            let destination_x = destination_left + column;
            let Some((bytes, layout)) = mask_bytes.zip(mask_layout) else {
                output[destination_y * destination_width + destination_x] =
                    sample_in_destination_order(
                        source[source_y * source_width + source_x],
                        source_high_byte_first,
                        destination_high_byte_first,
                    );
                continue;
            };
            let mask_index =
                (source_y * mask_width + source_x) * layout.channels + layout.value_index;
            let value = bytes[mask_index];
            if layout.binary {
                if value != 0 {
                    output[destination_y * destination_width + destination_x] =
                        sample_in_destination_order(
                            source[source_y * source_width + source_x],
                            source_high_byte_first,
                            destination_high_byte_first,
                        );
                }
                continue;
            }

            // Pillow's I;16 Paste walks the raw image8 pointer one byte per
            // mask pixel. Preserve the untouched byte and the explicit mode
            // byte order instead of widening the mask to a u16 blend.
            if value == 0 && !layout.premultiplied {
                continue;
            }
            let source_byte_x = source_x / 2;
            let destination_byte_x = destination_x / 2;
            let source_sample = source[source_y * source_width + source_byte_x];
            let destination_index = destination_y * destination_width + destination_byte_x;
            let destination_sample = output[destination_index];
            let source_shift = byte_shift(source_high_byte_first, source_x);
            let destination_shift = byte_shift(destination_high_byte_first, destination_x);
            let source_byte = ((source_sample >> source_shift) & 0xff) as u8;
            let destination_byte = ((destination_sample >> destination_shift) & 0xff) as u8;
            let blended = blend_byte(source_byte, destination_byte, value, layout.premultiplied);
            let byte_mask = 0xffu16 << destination_shift;
            output[destination_index] =
                (destination_sample & !byte_mask) | (u16::from(blended) << destination_shift);
        }
    }
    Ok(output)
}

// VERIFY: source=reviewed@2027-01-02/composite-i16-mask; parity=pending; benchmark=pending
#[expect(
    clippy::arithmetic_side_effects,
    reason = "the mask is a byte and the byte blend intermediates are bounded"
)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "Pillow stores the blended byte and selected byte lane only"
)]
pub(crate) fn blend_byte(source: u8, destination: u8, mask: u8, premultiplied: bool) -> u8 {
    if premultiplied {
        preblend::apply(source, destination, mask)
    } else {
        let inverse = 255 - u32::from(mask);
        ((u32::from(source) * u32::from(mask) + u32::from(destination) * inverse + 127) / 255) as u8
    }
}

// VERIFY: source=reviewed@2027-01-02/composite-i16-mask; parity=pending; benchmark=pending
pub(crate) fn byte_shift(high_byte_first: bool, byte_offset: usize) -> u32 {
    match (high_byte_first, byte_offset % 2) {
        (false, 0) | (true, 1) => 0,
        (true, 0) | (false, 1) => 8,
        _ => unreachable!("byte offset parity has two values"),
    }
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn sample_count(width: u32, height: u32) -> Result<usize, PilError> {
    usize::try_from(width)
        .ok()
        .and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .ok_or_else(|| overflow("sample count"))
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn overflow(part: &str) -> PilError {
    PilError::OverflowError(format!("I;16 Paste {part} overflowed"))
}
