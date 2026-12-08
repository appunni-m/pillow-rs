use std::ops::{Deref, DerefMut, Range};

use crate::raster::traits::Pixel;

use super::ImageBuffer;

impl<P, Container> ImageBuffer<P, Container>
where
    P: Pixel,
    Container: Deref<Target = [P::Subpixel]> + DerefMut,
{
    /// Copies a pixel region without changing the mode-owned lane sidecar.
    // VERIFY: source=reviewed@2026-12-07; sidecar=preserved; parity=pending; benchmark=pending
    pub(crate) fn copy_region_from(&mut self, source: &Self, x: u32, y: u32) -> bool {
        let Some(right) = x.checked_add(source.width) else {
            return false;
        };
        let Some(bottom) = y.checked_add(source.height) else {
            return false;
        };
        if right > self.width || bottom > self.height {
            return false;
        }
        let channels = usize::from(P::CHANNEL_COUNT);
        let Some(row_len) = (source.width as usize).checked_mul(channels) else {
            return false;
        };
        let Some(source_len) = row_len.checked_mul(source.height as usize) else {
            return false;
        };
        let Some(destination_stride) = (self.width as usize).checked_mul(channels) else {
            return false;
        };
        let Some(destination_x) = (x as usize).checked_mul(channels) else {
            return false;
        };
        let source_data = &source.data;
        let destination_data = &mut self.data;
        if source_data.len() < source_len {
            return false;
        }
        for row in 0..source.height as usize {
            let Some(source_start) = row.checked_mul(row_len) else {
                return false;
            };
            let Some(source_end) = source_start.checked_add(row_len) else {
                return false;
            };
            let Some(destination_start) = (y as usize)
                .checked_add(row)
                .and_then(|row| row.checked_mul(destination_stride))
                .and_then(|offset| offset.checked_add(destination_x))
            else {
                return false;
            };
            let Some(destination_end) = destination_start.checked_add(row_len) else {
                return false;
            };
            let (Some(source_row), Some(destination_row)) = (
                source_data.get(source_start..source_end),
                destination_data.get_mut(destination_start..destination_end),
            ) else {
                return false;
            };
            destination_row.copy_from_slice(source_row);
        }
        true
    }

    // VERIFY: source=reviewed@2026-12-07; sidecar=preserved; parity=pending; benchmark=pending
    /// Updates logical samples while leaving mode-owned physical lanes intact.
    #[track_caller]
    pub(crate) fn put_pixel_preserving_hidden_lanes(&mut self, x: u32, y: u32, pixel: P) {
        let pixel_indices = match self.pixel_indices(x, y) {
            None => panic!(
                "Image index {:?} out of bounds {:?}",
                (x, y),
                (self.width, self.height)
            ),
            Some(pixel_indices) => pixel_indices,
        };
        *<P as Pixel>::from_slice_mut(&mut self.data[pixel_indices]) = pixel;
    }

    /// Writes a prevalidated sample span while preserving paired physical lanes.
    /// The caller must validate `range` and update any corresponding sidecar first.
    // VERIFY: source=reviewed@2026-12-07; sidecar=preserved; parity=pending; benchmark=pending
    pub(crate) fn write_validated_samples_preserving_hidden_lanes(
        &mut self,
        range: Range<usize>,
        samples: &[P::Subpixel],
    ) {
        self.data[range].copy_from_slice(samples);
    }
}
