//! Scalar unpremultiplication shared by native premultiplied-alpha strategies.

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod avx512f;

/// Removes byte alpha premultiplication using Pillow's `rgba2rgbA` arithmetic.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[inline]
pub(crate) fn unpremultiply_byte(value: u8, alpha: u8) -> u8 {
    if alpha == 0 || alpha == u8::MAX {
        value
    } else {
        ((u32::from(value) * 255 / u32::from(alpha)).min(255)) as u8
    }
}
