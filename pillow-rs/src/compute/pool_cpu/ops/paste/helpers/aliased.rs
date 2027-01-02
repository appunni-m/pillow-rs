//! Ordered Paste execution when an operand refers to the live destination.

use std::sync::Arc;

use crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::pipeline::PasteAliases;
use crate::raster::DynamicImage;
use crate::raster::buffer::HiddenPixelLanes;

use super::{i16, layout, region::PasteRegion};

pub(crate) struct Plan<'a> {
    pub(crate) destination: &'a DynamicImage,
    pub(crate) source: Arc<DynamicImage>,
    pub(crate) mask: Option<Arc<DynamicImage>>,
    pub(crate) mask_alpha: bool,
    pub(crate) position: (i64, i64),
    pub(crate) aliases: PasteAliases,
    pub(crate) selection: StrategySelection,
}

impl Plan<'_> {
    /// Reads aliased operands from the progressively updated destination.
    // VERIFY: source=reviewed@2027-01-02/paste-live-alias; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
        let region = PasteRegion::clipped(
            self.position.0,
            self.position.1,
            (self.source.width(), self.source.height()),
            (self.destination.width(), self.destination.height()),
        );
        if self.destination.mode().pillow_pixel_size().is_none() {
            return self.execute_native(region);
        }
        let mode = self.destination.mode();
        let pixel_size = mode.pillow_pixel_size().ok_or_else(layout_error)?;
        let mut output = physical_bytes(self.destination)?;
        let source = physical_bytes(&self.source)?;
        let mask_image = self.mask.as_deref().ok_or_else(layout_error)?;
        let mask = physical_bytes(mask_image)?;
        let mask_layout =
            layout::mask_layout(mask_image.mode(), self.mask_alpha).ok_or_else(layout_error)?;
        let mask_size = mask_image
            .mode()
            .pillow_pixel_size()
            .ok_or_else(layout_error)?;
        let reverse = self.aliases.source && self.position.1 > 0;
        for step in 0..region.height as usize {
            let row = if reverse {
                region.height as usize - 1 - step
            } else {
                step
            };
            for column in 0..region.width as usize {
                let sx = region.source_left as usize + column;
                let sy = region.source_top as usize + row;
                let dx = region.destination_left as usize + column;
                let dy = region.destination_top as usize + row;
                let source_pixel = sy * self.source.width() as usize + sx;
                let destination_pixel = dy * self.destination.width() as usize + dx;
                let mask_pixel = sy * mask_image.width() as usize + sx;
                let mask_offset = mask_pixel * mask_size
                    + if mask_size == 4 {
                        3
                    } else {
                        mask_layout.value_index
                    };
                let value = if self.aliases.mask {
                    output[mask_offset]
                } else {
                    mask[mask_offset]
                };
                if value == 0 && !mask_layout.premultiplied {
                    continue;
                }
                // Pillow's I;16 masked image8 loop advances one byte per pixel.
                if pixel_size == 2 && !mask_layout.binary {
                    let source_offset = sy * self.source.width() as usize * 2 + sx;
                    let destination_offset = dy * self.destination.width() as usize * 2 + dx;
                    let source_byte = if self.aliases.source {
                        output[source_offset]
                    } else {
                        source[source_offset]
                    };
                    output[destination_offset] = i16::blend_byte(
                        source_byte,
                        output[destination_offset],
                        value,
                        mask_layout.premultiplied,
                    );
                    continue;
                }
                let source_offset = source_pixel * pixel_size;
                let destination_offset = destination_pixel * pixel_size;
                let input = if self.aliases.source {
                    &output
                } else {
                    &source
                };
                let mut pixel = [0; 4];
                pixel[..pixel_size]
                    .copy_from_slice(&input[source_offset..source_offset + pixel_size]);
                for (band, sample) in pixel[..pixel_size].iter().copied().enumerate() {
                    let destination = &mut output[destination_offset + band];
                    *destination = if value == 255 || mask_layout.binary {
                        sample
                    } else {
                        i16::blend_byte(sample, *destination, value, mask_layout.premultiplied)
                    };
                }
            }
        }
        restore_physical(self.destination, &output)
    }
}

// VERIFY: source=reviewed@2027-01-02/paste-live-alias; parity=pending; benchmark=pending
fn physical_bytes(image: &DynamicImage) -> Result<Vec<u8>, PilError> {
    let mode = image.mode();
    if mode.pillow_pixel_size() == Some(4) {
        return layout::physical_four_byte_source(image)?.ok_or_else(layout_error);
    }
    if let Some(samples) = i16::source_samples(image) {
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(samples.len().saturating_mul(2))
            .map_err(|error| PilError::MemoryError(error.to_string()))?;
        for &sample in samples {
            bytes.extend_from_slice(&if i16::high_byte_first(mode) {
                sample.to_be_bytes()
            } else {
                sample.to_le_bytes()
            });
        }
        return Ok(bytes);
    }
    try_copy_bytes(image.as_bytes())
}

// VERIFY: source=reviewed@2027-01-02/paste-live-alias; parity=pending; benchmark=pending
fn restore_physical(image: &DynamicImage, bytes: &[u8]) -> Result<DynamicImage, PilError> {
    let mode = image.mode();
    let mut output = image.try_clone_owned()?;
    if let Some(buffer) = output.as_mut_luma16() {
        for (sample, pair) in buffer.iter_mut().zip(bytes.chunks_exact(2)) {
            let pair = [pair[0], pair[1]];
            *sample = if i16::high_byte_first(mode) {
                u16::from_be_bytes(pair)
            } else {
                u16::from_le_bytes(pair)
            };
        }
        return Ok(output);
    }
    let logical_width = mode.byte_carrier_pixel_width().ok_or_else(layout_error)?;
    let physical_width = mode.pillow_pixel_size().ok_or_else(layout_error)?;
    let lane_count = mode.hidden_pixel_lane_count();
    let pixels = bytes.len() / physical_width;
    let logical = output.as_bytes_mut().ok_or_else(layout_error)?;
    let mut lanes = Vec::new();
    if let Some(count) = lane_count {
        lanes
            .try_reserve_exact(pixels.saturating_mul(count))
            .map_err(|error| PilError::MemoryError(error.to_string()))?;
    }
    for (index, pixel) in bytes.chunks_exact(physical_width).enumerate() {
        for band in 0..logical_width {
            let offset = mode
                .byte_carrier_physical_offset(band)
                .ok_or_else(layout_error)?;
            logical[index * logical_width + band] = pixel[offset];
        }
        for lane in 0..lane_count.unwrap_or(0) {
            lanes.push(
                pixel[mode
                    .hidden_pixel_lane_offset(lane)
                    .ok_or_else(layout_error)?],
            );
        }
    }
    if let Some(count) = lane_count {
        let lanes = HiddenPixelLanes::per_pixel(count, pixels, lanes).ok_or_else(layout_error)?;
        if !output.replace_hidden_pixel_lanes(Some(lanes)) {
            return Err(layout_error());
        }
    }
    Ok(output)
}

// VERIFY: source=reviewed@2027-01-02/paste-live-alias; parity=pending; benchmark=pending
pub(super) fn layout_error() -> PilError {
    PilError::InternalError("aliased Paste storage did not match its mode".into())
}
