//! Byte access for native u16 carriers in Pillow's exact I;16 mode identities.

/// Read one byte from the mode-ordered byte prefix without materializing it.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
#[inline(always)]
pub(crate) fn prefix_byte<const BIG_ENDIAN: bool>(samples: &[u16], byte_index: usize) -> u8 {
    let lane = byte_index & 1;
    let byte_shift = if BIG_ENDIAN {
        (lane ^ 1) << 3
    } else {
        lane << 3
    };
    (samples[byte_index >> 1] >> byte_shift) as u8
}
