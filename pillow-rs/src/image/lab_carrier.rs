//! Representation conversion for Pillow LAB bytes and the Rust carrier.

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Applies the LAB raw-byte to logical-channel chroma offset to one sample.
///
/// Adding 128 is its own inverse for an 8-bit sample, so this converts in
/// either direction at a Pillow/Rust representation boundary.
#[inline]
pub(crate) const fn shift_chroma_sample(sample: u8) -> u8 {
    sample.wrapping_add(128)
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
/// Applies the LAB chroma offset to tightly packed three-byte pixels.
pub(crate) fn shift_packed_chroma(bytes: &mut [u8]) {
    for pixel in bytes.chunks_exact_mut(3) {
        pixel[1] = shift_chroma_sample(pixel[1]);
        pixel[2] = shift_chroma_sample(pixel[2]);
    }
}
