//! Compact storage for physical pixel lanes omitted by logical carriers.

use crate::error::PilError;

/// Physical bytes omitted by a mode's logical typed carrier.
///
/// Mode-specific raster code supplies the lane count and physical interpretation.
/// This value stores pixels only; it does not identify an image mode.
#[derive(Debug, Hash, PartialEq, Eq, Clone)]
pub(crate) struct HiddenPixelLanes {
    lane_count: usize,
    pixel_count: usize,
    values: HiddenLaneValues,
}

#[derive(Debug, Hash, PartialEq, Eq, Clone)]
enum HiddenLaneValues {
    Constant([u8; 2]),
    PerPixel(Vec<u8>),
}

// VERIFY: source=reviewed@2027-01-02/paste-canonical-neon; parity=pending; benchmark=pending
fn repeated_luma_lanes(samples: &[u8], lanes: &[u8]) -> bool {
    if samples.len() != lanes.len() {
        return false;
    }
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    let (samples, lanes) = {
        let prefix = samples.len() / 32 * 32;
        if !repeated_luma_neon(&samples[..prefix], &lanes[..prefix]) {
            return false;
        }
        (&samples[prefix..], &lanes[prefix..])
    };
    let mut samples = samples.chunks_exact(8);
    let mut lanes = lanes.chunks_exact(8);
    for (samples, lanes) in samples.by_ref().zip(lanes.by_ref()) {
        let Ok(samples) = <[u8; 8]>::try_from(samples) else {
            return false;
        };
        let Ok(lanes) = <[u8; 8]>::try_from(lanes) else {
            return false;
        };
        let luma = u64::from_le_bytes(samples) & 0x00ff_00ff_00ff_00ff;
        if luma * 0x101 != u64::from_le_bytes(lanes) {
            return false;
        }
    }
    samples
        .remainder()
        .chunks_exact(2)
        .zip(lanes.remainder().chunks_exact(2))
        .all(|(pixel, lanes)| lanes[0] == pixel[0] && lanes[1] == pixel[0])
}

/// Compare interleaved logical pixels with their two physical lanes.
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
#[allow(unsafe_code)]
// VERIFY: source=reviewed@2027-01-02/paste-canonical-neon-unrolled; parity=pending; benchmark=pending
fn repeated_luma_neon(samples: &[u8], lanes: &[u8]) -> bool {
    use core::arch::aarch64::{vandq_u8, vceqq_u8, vdupq_n_u8, vld2q_u8, vminvq_u8};

    if samples.len() != lanes.len() || !samples.len().is_multiple_of(32) {
        return false;
    }
    let mut samples = samples.chunks_exact(128);
    let mut lanes = lanes.chunks_exact(128);
    for (samples, lanes) in samples.by_ref().zip(lanes.by_ref()) {
        // SAFETY: each offset identifies a complete 32-byte block in the
        // validated 128-byte slices. NEON loads permit unaligned addresses.
        let equal = unsafe {
            let mut matches = vdupq_n_u8(u8::MAX);
            for offset in [0, 32, 64, 96] {
                let samples = vld2q_u8(samples.as_ptr().add(offset));
                let lanes = vld2q_u8(lanes.as_ptr().add(offset));
                matches = vandq_u8(matches, vceqq_u8(samples.0, lanes.0));
                matches = vandq_u8(matches, vceqq_u8(samples.0, lanes.1));
            }
            vminvq_u8(matches) == u8::MAX
        };
        if !equal {
            return false;
        }
    }
    for (samples, lanes) in samples
        .remainder()
        .chunks_exact(32)
        .zip(lanes.remainder().chunks_exact(32))
    {
        // SAFETY: both chunks contain exactly 32 bytes, covering every load.
        unsafe {
            let samples = vld2q_u8(samples.as_ptr());
            let lanes = vld2q_u8(lanes.as_ptr());
            if vminvq_u8(vandq_u8(
                vceqq_u8(samples.0, lanes.0),
                vceqq_u8(samples.0, lanes.1),
            )) != u8::MAX
            {
                return false;
            }
        }
    }
    true
}

impl HiddenPixelLanes {
    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    // Scope: Reduce stores zero full blocks compactly; Chops maps retained
    // lanes by clipped rows; Transform may attach empty extents.
    pub(crate) fn constant(lane_count: usize, pixel_count: usize, values: [u8; 2]) -> Option<Self> {
        (1..=2).contains(&lane_count).then_some(Self {
            lane_count,
            pixel_count,
            values: HiddenLaneValues::Constant(values),
        })
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    pub(crate) fn per_pixel(
        lane_count: usize,
        pixel_count: usize,
        values: Vec<u8>,
    ) -> Option<Self> {
        if !(1..=2).contains(&lane_count)
            || pixel_count.checked_mul(lane_count) != Some(values.len())
        {
            return None;
        }
        Some(Self {
            lane_count,
            pixel_count,
            values: HiddenLaneValues::PerPixel(values),
        })
    }

    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub(crate) const fn lane_count(&self) -> usize {
        self.lane_count
    }

    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub(crate) const fn pixel_count(&self) -> usize {
        self.pixel_count
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    pub(crate) fn is_constant(&self) -> bool {
        matches!(&self.values, HiddenLaneValues::Constant(_))
    }

    // VERIFY: source=reviewed@2027-01-02/paste-canonical-lanes; parity=pending; benchmark=pending
    pub(crate) fn constant_values(&self) -> Option<&[u8]> {
        match &self.values {
            HiddenLaneValues::Constant(values) => Some(&values[..self.lane_count]),
            HiddenLaneValues::PerPixel(_) => None,
        }
    }

    // VERIFY: source=reviewed@2027-01-02/paste-canonical-lanes; parity=pending; benchmark=pending
    pub(crate) fn repeats_first_sample(&self, samples: &[u8]) -> bool {
        if self.lane_count != 2 || samples.len() != self.pixel_count.saturating_mul(2) {
            return false;
        }
        match &self.values {
            HiddenLaneValues::Constant(values) => samples.chunks_exact(2).all(|pixel| {
                values[..self.lane_count]
                    .iter()
                    .all(|&value| value == pixel[0])
            }),
            HiddenLaneValues::PerPixel(values) => repeated_luma_lanes(samples, values),
        }
    }

    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub(crate) fn for_pixel(&self, index: usize) -> Option<&[u8]> {
        if index >= self.pixel_count {
            return None;
        }
        match &self.values {
            HiddenLaneValues::Constant(values) => Some(&values[..self.lane_count]),
            HiddenLaneValues::PerPixel(values) => {
                let start = index.checked_mul(self.lane_count)?;
                values.get(start..start.checked_add(self.lane_count)?)
            }
        }
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(crate) fn set_pixel(
        &mut self,
        index: usize,
        values: [u8; 2],
    ) -> Result<Option<()>, PilError> {
        if index >= self.pixel_count {
            return Ok(None);
        }
        let lane_count = self.lane_count;
        let pixel_count = self.pixel_count;
        let Some(start) = index.checked_mul(lane_count) else {
            return Ok(None);
        };
        let Some(end) = start.checked_add(lane_count) else {
            return Ok(None);
        };
        let replacement = match &mut self.values {
            HiddenLaneValues::Constant(current) => {
                if current[..lane_count] == values[..lane_count] {
                    return Ok(Some(()));
                }
                let Some(size) = pixel_count.checked_mul(lane_count) else {
                    return Ok(None);
                };
                let mut per_pixel = Vec::new();
                per_pixel
                    .try_reserve_exact(size)
                    .map_err(|error| PilError::MemoryError(error.to_string()))?;
                for _ in 0..pixel_count {
                    per_pixel.extend_from_slice(&current[..lane_count]);
                }
                let Some(pixel) = per_pixel.get_mut(start..end) else {
                    return Ok(None);
                };
                pixel.copy_from_slice(&values[..lane_count]);
                Some(HiddenLaneValues::PerPixel(per_pixel))
            }
            HiddenLaneValues::PerPixel(per_pixel) => {
                let Some(pixel) = per_pixel.get_mut(start..end) else {
                    return Ok(None);
                };
                pixel.copy_from_slice(&values[..lane_count]);
                None
            }
        };
        if let Some(replacement) = replacement {
            self.values = replacement;
        }
        Ok(Some(()))
    }

    // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
    pub(crate) fn try_clone(&self) -> Result<Self, PilError> {
        let values = match &self.values {
            HiddenLaneValues::Constant(values) => HiddenLaneValues::Constant(*values),
            HiddenLaneValues::PerPixel(values) => {
                let mut copy = Vec::new();
                copy.try_reserve_exact(values.len())
                    .map_err(|error| PilError::MemoryError(error.to_string()))?;
                copy.extend_from_slice(values);
                HiddenLaneValues::PerPixel(copy)
            }
        };
        Ok(Self {
            lane_count: self.lane_count,
            pixel_count: self.pixel_count,
            values,
        })
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(crate) fn try_map_values<F>(&self, mut map: F) -> Result<Self, PilError>
    where
        F: FnMut(u8) -> u8,
    {
        let values = match &self.values {
            HiddenLaneValues::Constant(current) => {
                let mut mapped = *current;
                for value in mapped.iter_mut().take(self.lane_count) {
                    *value = map(*value);
                }
                HiddenLaneValues::Constant(mapped)
            }
            HiddenLaneValues::PerPixel(current) => {
                let mut mapped = Vec::new();
                mapped
                    .try_reserve_exact(current.len())
                    .map_err(|error| PilError::MemoryError(error.to_string()))?;
                mapped.extend(current.iter().copied().map(map));
                HiddenLaneValues::PerPixel(mapped)
            }
        };
        Ok(Self {
            lane_count: self.lane_count,
            pixel_count: self.pixel_count,
            values,
        })
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    pub(crate) fn map_values_in_place<F>(&mut self, mut map: F)
    where
        F: FnMut(u8) -> u8,
    {
        match &mut self.values {
            HiddenLaneValues::Constant(values) => {
                for value in values.iter_mut().take(self.lane_count) {
                    *value = map(*value);
                }
            }
            HiddenLaneValues::PerPixel(values) => {
                for value in values {
                    *value = map(*value);
                }
            }
        }
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    /// Applies a byte operation to matching physical lanes while clipping to
    /// the output extent used by Pillow's two-image Chops operations.
    pub(crate) fn zip_map_clipped<F>(
        &self,
        other: &Self,
        left_dimensions: (usize, usize),
        right_dimensions: (usize, usize),
        output_dimensions: (usize, usize),
        mut map: F,
    ) -> Result<Option<Self>, PilError>
    where
        F: FnMut(u8, u8) -> u8,
    {
        let Some(left_pixel_count) = left_dimensions.0.checked_mul(left_dimensions.1) else {
            return Ok(None);
        };
        let Some(right_pixel_count) = right_dimensions.0.checked_mul(right_dimensions.1) else {
            return Ok(None);
        };
        if self.lane_count != other.lane_count
            || self.pixel_count != left_pixel_count
            || other.pixel_count != right_pixel_count
            || output_dimensions.0 > left_dimensions.0
            || output_dimensions.0 > right_dimensions.0
            || output_dimensions.1 > left_dimensions.1
            || output_dimensions.1 > right_dimensions.1
        {
            return Ok(None);
        }
        let Some(pixel_count) = output_dimensions.0.checked_mul(output_dimensions.1) else {
            return Ok(None);
        };
        if let (HiddenLaneValues::Constant(left), HiddenLaneValues::Constant(right)) =
            (&self.values, &other.values)
        {
            let mut values = [0; 2];
            for lane in 0..self.lane_count {
                values[lane] = map(left[lane], right[lane]);
            }
            return Ok(Self::constant(self.lane_count, pixel_count, values));
        }

        let Some(value_count) = pixel_count.checked_mul(self.lane_count) else {
            return Ok(None);
        };
        let mut values = Vec::new();
        values
            .try_reserve_exact(value_count)
            .map_err(|error| PilError::MemoryError(error.to_string()))?;
        for y in 0..output_dimensions.1 {
            let Some(left_row) = y.checked_mul(left_dimensions.0) else {
                return Ok(None);
            };
            let Some(right_row) = y.checked_mul(right_dimensions.0) else {
                return Ok(None);
            };
            for x in 0..output_dimensions.0 {
                let Some(left_index) = left_row.checked_add(x) else {
                    return Ok(None);
                };
                let Some(right_index) = right_row.checked_add(x) else {
                    return Ok(None);
                };
                let Some(left) = self.for_pixel(left_index) else {
                    return Ok(None);
                };
                let Some(right) = other.for_pixel(right_index) else {
                    return Ok(None);
                };
                for lane in 0..self.lane_count {
                    values.push(map(left[lane], right[lane]));
                }
            }
        }
        Ok(Self::per_pixel(self.lane_count, pixel_count, values))
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(crate) fn remap<F>(
        &self,
        pixel_count: usize,
        mut source_index: F,
    ) -> Result<Option<Self>, PilError>
    where
        F: FnMut(usize) -> usize,
    {
        match &self.values {
            HiddenLaneValues::Constant(values) => {
                Ok(Self::constant(self.lane_count, pixel_count, *values))
            }
            HiddenLaneValues::PerPixel(_) => {
                let Some(size) = pixel_count.checked_mul(self.lane_count) else {
                    return Ok(None);
                };
                let mut values = Vec::new();
                values
                    .try_reserve_exact(size)
                    .map_err(|error| PilError::MemoryError(error.to_string()))?;
                for index in 0..pixel_count {
                    let Some(pixel) = self.for_pixel(source_index(index)) else {
                        return Ok(None);
                    };
                    values.extend_from_slice(pixel);
                }
                Ok(Self::per_pixel(self.lane_count, pixel_count, values))
            }
        }
    }

    /// Copies a rectangular lane region in place using overlap-safe row order.
    // VERIFY: source=reviewed@2026-12-06; allocation=none; parity=pending; benchmark=pending
    pub(crate) fn copy_region_within(
        &mut self,
        image_dimensions: (usize, usize),
        source_origin: (usize, usize),
        destination_origin: (usize, usize),
        region_dimensions: (usize, usize),
    ) -> bool {
        let (image_width, image_height) = image_dimensions;
        let (source_x, source_y) = source_origin;
        let (destination_x, destination_y) = destination_origin;
        let (region_width, region_height) = region_dimensions;
        let Some(pixel_count) = image_width.checked_mul(image_height) else {
            return false;
        };
        let (
            Some(source_right),
            Some(source_bottom),
            Some(destination_right),
            Some(destination_bottom),
        ) = (
            source_x.checked_add(region_width),
            source_y.checked_add(region_height),
            destination_x.checked_add(region_width),
            destination_y.checked_add(region_height),
        )
        else {
            return false;
        };
        if self.pixel_count != pixel_count
            || source_right > image_width
            || source_bottom > image_height
            || destination_right > image_width
            || destination_bottom > image_height
        {
            return false;
        }
        if matches!(&self.values, HiddenLaneValues::Constant(_)) {
            return true;
        }
        let Some(value_count) = pixel_count.checked_mul(self.lane_count) else {
            return false;
        };
        let HiddenLaneValues::PerPixel(values) = &mut self.values else {
            return false;
        };
        if values.len() != value_count {
            return false;
        }
        if region_width == 0 || region_height == 0 {
            return true;
        }
        let Some(row_value_count) = region_width.checked_mul(self.lane_count) else {
            return false;
        };
        let reverse_rows = destination_y > source_y;
        for row_offset in 0..region_height {
            let row = if reverse_rows {
                region_height - 1 - row_offset
            } else {
                row_offset
            };
            let source_start = ((source_y + row) * image_width + source_x) * self.lane_count;
            let destination_start =
                ((destination_y + row) * image_width + destination_x) * self.lane_count;
            let source_end = source_start + row_value_count;
            values.copy_within(source_start..source_end, destination_start);
        }
        true
    }
}
