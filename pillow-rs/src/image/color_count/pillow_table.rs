//! Pillow-compatible open-addressed color-count table.

use super::super::FormattedPixelValue;
use crate::error::PilError;

/// Pillow's `ImagingGetColors` hash-table sizes and associated probing
/// polynomials, indexed by the first table size greater than `maxcolors`.
const PILLOW_COLOR_TABLE_SIZES: &[(u32, u32)] = &[
    (4, 3),
    (8, 3),
    (16, 3),
    (32, 5),
    (64, 3),
    (128, 3),
    (256, 29),
    (512, 17),
    (1024, 9),
    (2048, 5),
    (4096, 83),
    (8192, 27),
    (16384, 43),
    (32768, 3),
    (65536, 45),
    (131072, 9),
    (262144, 39),
    (524288, 39),
    (1048576, 9),
    (2097152, 5),
    (4194304, 3),
    (8388608, 33),
    (16777216, 27),
    (33554432, 9),
    (67108864, 71),
    (134217728, 39),
    (268435456, 9),
    (536870912, 5),
    (1073741824, 83),
];

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) fn pillow_color_table_parameters(maxcolors: u32) -> Option<(u32, u32)> {
    PILLOW_COLOR_TABLE_SIZES
        .iter()
        .find(|(size, _)| *size > maxcolors)
        .map(|(size, polynomial)| (size - 1, *polynomial))
}

pub(in crate::image) const PILLOW_COLOR_DIRECT_TABLE_MAX_BYTES: usize = 8 * 1024 * 1024;

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) fn pillow_color_direct_table_slots(code_mask: u32, pixel_count: usize) -> Option<usize> {
    let slots = usize::try_from(code_mask).ok()?.checked_add(1)?;
    if code_mask <= 1023 {
        return Some(slots);
    }

    let bytes = slots.checked_mul(std::mem::size_of::<u64>())?;
    (bytes <= PILLOW_COLOR_DIRECT_TABLE_MAX_BYTES && slots <= pixel_count.saturating_mul(2))
        .then_some(slots)
}

pub(crate) enum PillowColorCounts {
    Direct(Vec<u64>),
    Sparse(std::collections::HashMap<u32, (u32, u32)>),
}

impl PillowColorCounts {
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
    pub(crate) fn new(
        code_mask: u32,
        sparse_capacity: usize,
        pixel_count: usize,
    ) -> Result<Self, PilError> {
        // Keep large tables sparse for small images or memory-heavy limits.
        // Dense slots avoid a second randomized hash probe per input pixel
        // when a bounded table is well amortized by the scan.
        if let Some(slot_count) = pillow_color_direct_table_slots(code_mask, pixel_count) {
            let mut slots = Vec::new();
            if slots.try_reserve_exact(slot_count).is_ok() {
                slots.extend(std::iter::repeat_n(0, slot_count));
                return Ok(Self::Direct(slots));
            }
        }
        let mut table = std::collections::HashMap::new();
        table
            .try_reserve(sparse_capacity)
            .map_err(|error| PilError::MemoryError(error.to_string()))?;
        Ok(Self::Sparse(table))
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub(crate) fn sparse(capacity: usize) -> Result<Self, PilError> {
        let mut table = std::collections::HashMap::new();
        table
            .try_reserve(capacity)
            .map_err(|error| PilError::MemoryError(error.to_string()))?;
        Ok(Self::Sparse(table))
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
    pub(crate) fn count(
        &mut self,
        colors: &mut usize,
        pixel: u32,
        maxcolors: usize,
        code_mask: u32,
        code_polynomial: u32,
    ) -> Result<bool, PilError> {
        match self {
            Self::Direct(slots) => Ok(count_pillow_color_direct(
                slots,
                colors,
                pixel,
                maxcolors,
                code_mask,
                code_polynomial,
            )),
            Self::Sparse(table) => count_pillow_color_sparse(
                table,
                colors,
                pixel,
                maxcolors,
                code_mask,
                code_polynomial,
            ),
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
    pub(crate) fn count_repeated(
        &mut self,
        colors: &mut usize,
        pixel: u32,
        repetitions: usize,
        maxcolors: usize,
        code_mask: u32,
        code_polynomial: u32,
    ) -> Result<Option<bool>, PilError> {
        if repetitions <= 1 {
            return self
                .count(colors, pixel, maxcolors, code_mask, code_polynomial)
                .map(Some);
        }
        let Ok(repetitions) = u32::try_from(repetitions) else {
            return Ok(None);
        };
        match self {
            Self::Direct(slots) => Ok(count_pillow_color_direct_repeated(
                slots,
                colors,
                pixel,
                repetitions,
                maxcolors,
                code_mask,
                code_polynomial,
            )),
            Self::Sparse(table) => count_pillow_color_sparse_repeated(
                table,
                colors,
                pixel,
                repetitions,
                maxcolors,
                code_mask,
                code_polynomial,
            ),
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
    pub(crate) fn into_slot_order(
        self,
        distinct_colors: usize,
    ) -> Result<Vec<(u32, (u32, u32))>, PilError> {
        match self {
            Self::Direct(slots) => {
                let mut result = Vec::new();
                result
                    .try_reserve_exact(distinct_colors)
                    .map_err(|error| PilError::MemoryError(error.to_string()))?;
                result.extend(slots.into_iter().enumerate().filter_map(|(slot, packed)| {
                    (packed != 0).then_some((slot as u32, (packed as u32, (packed >> 32) as u32)))
                }));
                Ok(result)
            }
            Self::Sparse(table) => {
                let mut result = Vec::new();
                result
                    .try_reserve_exact(table.len())
                    .map_err(|error| PilError::MemoryError(error.to_string()))?;
                result.extend(table);
                result.sort_unstable_by_key(|(slot, _)| *slot);
                Ok(result)
            }
        }
    }
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
/// Insert one Pillow-packed pixel using the exact probe sequence used by
/// `ImagingGetColors` in a directly indexed small table.
fn count_pillow_color_direct(
    slots: &mut [u64],
    colors: &mut usize,
    pixel: u32,
    maxcolors: usize,
    code_mask: u32,
    code_polynomial: u32,
) -> bool {
    let mut slot = (!pixel) & code_mask;
    let mut increment = 0u32;
    let mut first_conflict = true;

    loop {
        let entry = &mut slots[slot as usize];
        if *entry == 0 {
            if *colors == maxcolors {
                return false;
            }
            *entry = (1u64 << 32) | u64::from(pixel);
            *colors += 1;
            return true;
        }
        if *entry as u32 == pixel {
            let count = (*entry >> 32) as u32 + 1;
            *entry = (u64::from(count) << 32) | u64::from(pixel);
            return true;
        }

        if first_conflict {
            increment = (pixel ^ (pixel >> 3)) & code_mask;
            if increment == 0 {
                increment = code_mask;
            }
            first_conflict = false;
        } else {
            increment <<= 1;
            if increment > code_mask {
                increment ^= code_polynomial;
            }
        }
        slot = (slot + increment) & code_mask;
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Insert one Pillow-packed pixel using the exact probe sequence used by
/// `ImagingGetColors`. Sparse storage avoids allocations proportional to
/// large `maxcolors` values.
fn count_pillow_color_sparse(
    table: &mut std::collections::HashMap<u32, (u32, u32)>,
    colors: &mut usize,
    pixel: u32,
    maxcolors: usize,
    code_mask: u32,
    code_polynomial: u32,
) -> Result<bool, PilError> {
    let mut slot = (!pixel) & code_mask;
    let mut increment = 0u32;
    let mut first_conflict = true;

    loop {
        match table.get_mut(&slot) {
            Some((stored_pixel, count)) if *stored_pixel == pixel => {
                *count += 1;
                return Ok(true);
            }
            Some(_) => {}
            None => {
                if *colors == maxcolors {
                    return Ok(false);
                }
                // Reserve before insertion so allocation failure is returned
                // through the GetColors Result instead of aborting in HashMap.
                table
                    .try_reserve(1)
                    .map_err(|error| PilError::MemoryError(error.to_string()))?;
                table.insert(slot, (pixel, 1));
                *colors += 1;
                return Ok(true);
            }
        }

        if first_conflict {
            increment = (pixel ^ (pixel >> 3)) & code_mask;
            if increment == 0 {
                increment = code_mask;
            }
            first_conflict = false;
        } else {
            increment <<= 1;
            if increment > code_mask {
                increment ^= code_polynomial;
            }
        }
        slot = (slot + increment) & code_mask;
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Count scalar pixels after the prefix check has ruled out adjacent runs.
/// Match the storage representation once instead of redispatching through the
/// enum for every sample.
pub(crate) fn count_pillow_color_scalar_samples(
    counts: &mut PillowColorCounts,
    colors: &mut usize,
    bytes: &[u8],
    maxcolors: usize,
    code_mask: u32,
    code_polynomial: u32,
) -> Result<bool, PilError> {
    match counts {
        PillowColorCounts::Direct(slots) => {
            for sample in bytes.chunks_exact(4) {
                let pixel = u32::from_ne_bytes([sample[0], sample[1], sample[2], sample[3]]);
                if !count_pillow_color_direct(
                    slots,
                    colors,
                    pixel,
                    maxcolors,
                    code_mask,
                    code_polynomial,
                ) {
                    return Ok(false);
                }
            }
        }
        PillowColorCounts::Sparse(table) => {
            for sample in bytes.chunks_exact(4) {
                let pixel = u32::from_ne_bytes([sample[0], sample[1], sample[2], sample[3]]);
                if !count_pillow_color_sparse(
                    table,
                    colors,
                    pixel,
                    maxcolors,
                    code_mask,
                    code_polynomial,
                )? {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
/// Count an adjacent run with the same Pillow probe sequence as scalar inserts.
/// `None` asks the caller to replay the run through `count`, preserving the
/// scalar counter-overflow behavior.
fn count_pillow_color_direct_repeated(
    slots: &mut [u64],
    colors: &mut usize,
    pixel: u32,
    repetitions: u32,
    maxcolors: usize,
    code_mask: u32,
    code_polynomial: u32,
) -> Option<bool> {
    let mut slot = (!pixel) & code_mask;
    let mut increment = 0u32;
    let mut first_conflict = true;

    loop {
        let entry = &mut slots[slot as usize];
        if *entry == 0 {
            if *colors == maxcolors {
                return Some(false);
            }
            *entry = (u64::from(repetitions) << 32) | u64::from(pixel);
            *colors += 1;
            return Some(true);
        }
        if *entry as u32 == pixel {
            let count = (*entry >> 32) as u32;
            let count = count.checked_add(repetitions)?;
            *entry = (u64::from(count) << 32) | u64::from(pixel);
            return Some(true);
        }

        if first_conflict {
            increment = (pixel ^ (pixel >> 3)) & code_mask;
            if increment == 0 {
                increment = code_mask;
            }
            first_conflict = false;
        } else {
            increment <<= 1;
            if increment > code_mask {
                increment ^= code_polynomial;
            }
        }
        slot = (slot + increment) & code_mask;
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-propagated; parity=pending; benchmark=pending
/// Count an adjacent run in sparse Pillow slots without changing slot order.
/// `None` asks the caller to replay the run through `count` on counter overflow.
fn count_pillow_color_sparse_repeated(
    table: &mut std::collections::HashMap<u32, (u32, u32)>,
    colors: &mut usize,
    pixel: u32,
    repetitions: u32,
    maxcolors: usize,
    code_mask: u32,
    code_polynomial: u32,
) -> Result<Option<bool>, PilError> {
    let mut slot = (!pixel) & code_mask;
    let mut increment = 0u32;
    let mut first_conflict = true;

    loop {
        match table.get_mut(&slot) {
            Some((stored_pixel, count)) if *stored_pixel == pixel => {
                let Some(next_count) = count.checked_add(repetitions) else {
                    return Ok(None);
                };
                *count = next_count;
                return Ok(Some(true));
            }
            Some(_) => {}
            None => {
                if *colors == maxcolors {
                    return Ok(Some(false));
                }
                table
                    .try_reserve(1)
                    .map_err(|error| PilError::MemoryError(error.to_string()))?;
                table.insert(slot, (pixel, repetitions));
                *colors += 1;
                return Ok(Some(true));
            }
        }

        if first_conflict {
            increment = (pixel ^ (pixel >> 3)) & code_mask;
            if increment == 0 {
                increment = code_mask;
            }
            first_conflict = false;
        } else {
            increment <<= 1;
            if increment > code_mask {
                increment ^= code_polynomial;
            }
        }
        slot = (slot + increment) & code_mask;
    }
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) fn pillow_color_components(pixel: u32, bands: usize) -> FormattedPixelValue {
    let bytes = pixel.to_ne_bytes();
    match bands {
        // Pillow's four-byte LA storage places alpha in the final byte.
        2 => FormattedPixelValue::InlineComponents {
            bytes: [bytes[0], bytes[3], 0, 0],
            bands: 2,
        },
        3 => FormattedPixelValue::InlineComponents {
            bytes: [bytes[0], bytes[1], bytes[2], 0],
            bands: 3,
        },
        4 => FormattedPixelValue::InlineComponents { bytes, bands: 4 },
        _ => unreachable!("getcolors only supports one through four bands"),
    }
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub(crate) fn pillow_color_pixel(components: &[u8]) -> u32 {
    let mut bytes = [0u8; 4];
    match components {
        [luma, alpha] => {
            bytes[0] = *luma;
            // Pillow expands L into the three color bytes of its internal
            // 32-bit LA pixel before placing alpha in the final byte.
            bytes[1] = *luma;
            bytes[2] = *luma;
            bytes[3] = *alpha;
        }
        [first, second, third] => bytes[..3].copy_from_slice(&[*first, *second, *third]),
        [first, second, third, fourth] => {
            bytes.copy_from_slice(&[*first, *second, *third, *fourth])
        }
        _ => unreachable!("getcolors only supports one through four bands"),
    }
    u32::from_ne_bytes(bytes)
}
