//! Live-source Paste for native multichannel sample extensions.

use crate::error::PilError;
use crate::raster::DynamicImage;

use super::aliased::Plan;
use super::{layout, region::PasteRegion};

impl Plan<'_> {
    /// Executes native samples without converting their storage type.
    // VERIFY: source=reviewed@2027-01-02/paste-live-native; parity=pending; benchmark=pending
    pub(super) fn execute_native(&self, region: PasteRegion) -> Result<DynamicImage, PilError> {
        let mut output = self.destination.try_clone_owned()?;
        let mask = self
            .mask
            .as_deref()
            .ok_or_else(super::aliased::layout_error)?;
        let mask_layout = layout::mask_layout(mask.mode(), self.mask_alpha)
            .ok_or_else(super::aliased::layout_error)?;
        let dimensions = (
            self.source.width() as usize,
            self.destination.width() as usize,
        );
        let mask_bytes = mask.as_bytes();
        let apply = |samples: &mut [u16], channels| {
            live_samples(
                samples,
                channels,
                dimensions,
                region,
                self.position.1 > 0,
                mask_bytes,
                mask_layout,
                |s, d, m| {
                    ((u32::from(s) * u32::from(m) + u32::from(d) * (255 - u32::from(m)) + 127)
                        / 255) as u16
                },
            )
        };
        match &mut output {
            DynamicImage::ImageLumaA16(image) => apply(image, 2),
            DynamicImage::ImageRgb16(image) => apply(image, 3),
            DynamicImage::ImageRgba16(image) => apply(image, 4),
            DynamicImage::ImageRgb32F(image) => live_samples(
                image,
                3,
                dimensions,
                region,
                self.position.1 > 0,
                mask_bytes,
                mask_layout,
                blend_float,
            ),
            DynamicImage::ImageRgba32F(image) => live_samples(
                image,
                4,
                dimensions,
                region,
                self.position.1 > 0,
                mask_bytes,
                mask_layout,
                blend_float,
            ),
            _ => return Err(super::aliased::layout_error()),
        }
        Ok(output)
    }
}

// VERIFY: source=reviewed@2027-01-02/paste-live-native; parity=pending; benchmark=pending
#[expect(
    clippy::arithmetic_side_effects,
    reason = "validated raster dimensions bound pixel offsets and blend arithmetic"
)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "native u16 blend is bounded by its sample range"
)]
fn live_samples<T: Copy>(
    samples: &mut [T],
    channels: usize,
    widths: (usize, usize),
    region: PasteRegion,
    reverse: bool,
    mask: &[u8],
    layout: layout::MaskLayout,
    blend: impl Fn(T, T, u8) -> T,
) {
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
            let value = mask[(sy * widths.0 + sx) * layout.channels + layout.value_index];
            let source = (sy * widths.0 + sx) * channels;
            let destination = (dy * widths.1 + dx) * channels;
            if value == 0 {
                continue;
            }
            for band in 0..channels {
                samples[destination + band] = if value == 255 || layout.binary {
                    samples[source + band]
                } else {
                    blend(samples[source + band], samples[destination + band], value)
                };
            }
        }
    }
}

// VERIFY: source=reviewed@2027-01-02/paste-live-native; parity=pending; benchmark=pending
fn blend_float(source: f32, destination: f32, mask: u8) -> f32 {
    let weight = f32::from(mask) / 255.0;
    source * weight + destination * (1.0 - weight)
}
