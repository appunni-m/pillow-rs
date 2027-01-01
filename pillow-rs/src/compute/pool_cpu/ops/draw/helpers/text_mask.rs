//! Native FreeType mask reads shared by direct Draw Text owners.

/// Return the row-major index after widening coordinates before multiplication.
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[inline]
pub(crate) fn pixel_index(width: u32, x: u32, y: u32) -> usize {
    y as usize * width as usize + x as usize
}

/// Read coverage from a mask whose layout was selected before entering the loop.
// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
#[inline]
pub(crate) fn coverage<const RGBA_MASK: bool>(mask: &[u8], pixel_index: usize) -> u8 {
    if RGBA_MASK {
        mask[pixel_index * 4 + 3]
    } else {
        mask[pixel_index]
    }
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
/// Read the mask's RGB ink when present, otherwise use the mode's resolved fill.
#[inline]
pub(crate) fn color<const RGBA_MASK: bool>(
    mask: &[u8],
    pixel_index: usize,
    fill: (u8, u8, u8),
) -> (u8, u8, u8) {
    if RGBA_MASK {
        let offset = pixel_index * 4;
        (mask[offset], mask[offset + 1], mask[offset + 2])
    } else {
        fill
    }
}
