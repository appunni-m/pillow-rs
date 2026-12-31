//! Native-byte ink layout shared by Draw vector writers.

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
#[inline]
pub(in crate::compute::pool_cpu::ops::draw::helpers::simd) fn draw_line_source_byte(
    fill: (u8, u8, u8, u8),
    channels: usize,
    byte: usize,
) -> u8 {
    match channels {
        1 => fill.0,
        2 => match byte % 2 {
            0 => fill.0,
            _ => fill.3,
        },
        3 => match byte % 3 {
            0 => fill.0,
            1 => fill.1,
            _ => fill.2,
        },
        4 => match byte % 4 {
            0 => fill.0,
            1 => fill.1,
            2 => fill.2,
            _ => fill.3,
        },
        _ => 0,
    }
}
