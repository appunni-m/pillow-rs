//! Original serial row-copy and typed-sample crop algorithms.
//!
//! The row-copy loop is preserved from the baseline CPU crop implementation.
//! Typed samples retain the existing raster crop order and arithmetic.

use crate::checked_dims::CheckedDims;
use crate::error::PilError;
use crate::raster::{ImageBuffer, Pixel};

#[derive(Debug, Clone, Copy)]
pub(crate) struct CropRegion {
    pub(crate) source_width: u32,
    pub(crate) left: u32,
    pub(crate) top: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl CropRegion {
    /// Validates an already clipped, nonempty crop region against its source.
    // VERIFY: source=reviewed@2026-12-14; fault=pending; parity=pending; benchmark=pending
    pub(crate) fn new(
        image_width: u32,
        image_height: u32,
        left: u32,
        top: u32,
        right: u32,
        bottom: u32,
    ) -> Result<Self, PilError> {
        let width = right.checked_sub(left).ok_or_else(|| {
            PilError::ValueError("crop pipeline right edge precedes left edge".into())
        })?;
        let height = bottom.checked_sub(top).ok_or_else(|| {
            PilError::ValueError("crop pipeline bottom edge precedes top edge".into())
        })?;
        if left >= image_width
            || top >= image_height
            || right > image_width
            || bottom > image_height
            || width == 0
            || height == 0
        {
            return Err(PilError::ValueError(
                "crop pipeline coordinates must be normalized to a non-empty source region".into(),
            ));
        }
        Ok(Self {
            source_width: image_width,
            left,
            top,
            width,
            height,
        })
    }
}

pub(crate) struct ByteCrop<'a, P: Pixel<Subpixel = u8>> {
    image: &'a ImageBuffer<P, Vec<u8>>,
    region: CropRegion,
    dimensions: CheckedDims,
    shape_error: &'static str,
}

impl<'a, P: Pixel<Subpixel = u8>> ByteCrop<'a, P> {
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(crate) fn dimensions(region: CropRegion) -> Result<CheckedDims, PilError> {
        CheckedDims::new(region.width, region.height, P::CHANNEL_COUNT)
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(crate) fn new(
        image: &'a ImageBuffer<P, Vec<u8>>,
        region: CropRegion,
        shape_error: &'static str,
    ) -> Result<Self, PilError> {
        let dimensions = Self::dimensions(region)?;
        Ok(Self {
            image,
            region,
            dimensions,
            shape_error,
        })
    }

    // VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<ImageBuffer<P, Vec<u8>>, PilError> {
        let channels = usize::from(P::CHANNEL_COUNT);
        let source_stride = self.image.width() as usize * channels;
        let output_stride = self.dimensions.row_stride();
        let source = self.image.as_raw();
        let mut output = Vec::new();
        output
            .try_reserve_exact(self.dimensions.total_bytes())
            .map_err(|error| PilError::MemoryError(error.to_string()))?;
        crate::compute::record_pipeline_allocation(self.dimensions.total_bytes());
        for y in 0..self.region.height as usize {
            let source_start = (self.region.top as usize + y) * source_stride
                + self.region.left as usize * channels;
            output.extend_from_slice(&source[source_start..source_start + output_stride]);
        }
        let mut output = ImageBuffer::from_raw(self.region.width, self.region.height, output)
            .ok_or_else(|| PilError::InternalError(self.shape_error.into()))?;
        let source_width = self.region.source_width as usize;
        let left = self.region.left as usize;
        let top = self.region.top as usize;
        let output_width = self.region.width as usize;
        if !output.remap_hidden_pixel_lanes_from(self.image, |destination_index| {
            let x = destination_index % output_width;
            let y = destination_index / output_width;
            (top + y) * source_width + left + x
        })? {
            return Err(PilError::InternalError(
                "crop hidden pixel lanes did not match the output extent".into(),
            ));
        }
        Ok(output)
    }
}

pub(crate) struct SampleCrop<'a, P: Pixel> {
    image: &'a ImageBuffer<P, Vec<P::Subpixel>>,
    region: CropRegion,
}

impl<'a, P: Pixel> SampleCrop<'a, P> {
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(crate) fn new(image: &'a ImageBuffer<P, Vec<P::Subpixel>>, region: CropRegion) -> Self {
        Self { image, region }
    }

    // VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<ImageBuffer<P, Vec<P::Subpixel>>, PilError> {
        CheckedDims::new_allow_empty(self.region.width, self.region.height, P::CHANNEL_COUNT)?;
        let channels = usize::from(P::CHANNEL_COUNT);
        let source_stride = (self.image.width() as usize)
            .checked_mul(channels)
            .ok_or_else(|| PilError::DimensionError("crop source stride overflow".into()))?;
        let output_stride = (self.region.width as usize)
            .checked_mul(channels)
            .ok_or_else(|| PilError::DimensionError("crop output stride overflow".into()))?;
        let mut output =
            ImageBuffer::<P, Vec<P::Subpixel>>::try_new(self.region.width, self.region.height)?;
        let source = self.image.as_raw();
        let destination = output.as_mut();
        for row in 0..self.region.height as usize {
            let source_y = (self.region.top as usize)
                .checked_add(row)
                .ok_or_else(|| PilError::DimensionError("crop source row overflow".into()))?;
            let source_start = source_y
                .checked_mul(source_stride)
                .and_then(|offset| {
                    (self.region.left as usize)
                        .checked_mul(channels)
                        .and_then(|left| offset.checked_add(left))
                })
                .ok_or_else(|| PilError::DimensionError("crop source offset overflow".into()))?;
            let source_end = source_start
                .checked_add(output_stride)
                .ok_or_else(|| PilError::DimensionError("crop source range overflow".into()))?;
            let destination_start = row
                .checked_mul(output_stride)
                .ok_or_else(|| PilError::DimensionError("crop output offset overflow".into()))?;
            let destination_end = destination_start
                .checked_add(output_stride)
                .ok_or_else(|| PilError::DimensionError("crop output range overflow".into()))?;
            let source_row = source.get(source_start..source_end).ok_or_else(|| {
                PilError::InternalError("crop source buffer shape mismatch".into())
            })?;
            let destination_row = destination
                .get_mut(destination_start..destination_end)
                .ok_or_else(|| {
                    PilError::InternalError("crop output buffer shape mismatch".into())
                })?;
            destination_row.copy_from_slice(source_row);
        }
        let source_width = self.image.width() as usize;
        let output_width = self.region.width as usize;
        let left = self.region.left as usize;
        let top = self.region.top as usize;
        if !output.remap_hidden_pixel_lanes_from(self.image, |index| {
            let x = index % output_width;
            let y = index / output_width;
            (top + y) * source_width + left + x
        })? {
            return Err(PilError::InternalError(
                "crop hidden pixel lanes did not match the output extent".into(),
            ));
        }
        Ok(output)
    }
}
