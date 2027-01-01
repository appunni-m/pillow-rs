//! Shared allocation and scalar tails for x86 grayscale strategies.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(super) fn output_for(source: &[u8], channels: usize) -> Result<Vec<u8>, PilError> {
    if source.len() % channels != 0 {
        return Err(PilError::InternalError(
            "Grayscale source has an incomplete pixel".into(),
        ));
    }
    try_buffer_with_capacity(source.len() / channels)
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(super) fn append_tail(source: &[u8], output: &mut Vec<u8>) {
    output.extend(
        source
            .chunks_exact(4)
            .map(|pixel| crate::color::rgb_to_luma_u8(pixel[0], pixel[1], pixel[2])),
    );
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(super) fn append_rgb_tail(source: &[u8], output: &mut Vec<u8>) {
    output.extend(
        source
            .chunks_exact(3)
            .map(|pixel| crate::color::rgb_to_luma_u8(pixel[0], pixel[1], pixel[2])),
    );
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(super) fn straight_block<'a>(source: &[u8], buffer: &'a mut [u8; 64]) -> &'a [u8] {
    for (pixel, straight) in source.chunks_exact(4).zip(buffer.chunks_exact_mut(4)) {
        let alpha = pixel[3];
        for channel in 0..3 {
            straight[channel] = crate::compute::pool_cpu::helpers::alpha::unpremultiply_channel(
                pixel[channel],
                alpha,
            );
        }
        straight[3] = alpha;
    }
    &buffer[..source.len()]
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(super) fn append_premultiplied_tail(source: &[u8], output: &mut Vec<u8>) {
    output.extend(source.chunks_exact(4).map(|pixel| {
        let alpha = pixel[3];
        let straight = [
            crate::compute::pool_cpu::helpers::alpha::unpremultiply_channel(pixel[0], alpha),
            crate::compute::pool_cpu::helpers::alpha::unpremultiply_channel(pixel[1], alpha),
            crate::compute::pool_cpu::helpers::alpha::unpremultiply_channel(pixel[2], alpha),
        ];
        crate::color::grayscale_rgb_pixel(&straight, 32768)
    }));
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(super) fn append_cmyk_tail(source: &[u8], output: &mut Vec<u8>) {
    use crate::color::grayscale_cmyk_muldiv255_byte;
    output.extend(source.chunks_exact(4).map(|pixel| {
        let ink = 255 - pixel[3];
        let red = ink - grayscale_cmyk_muldiv255_byte(pixel[0], ink);
        let green = ink - grayscale_cmyk_muldiv255_byte(pixel[1], ink);
        let blue = ink - grayscale_cmyk_muldiv255_byte(pixel[2], ink);
        crate::color::rgb_to_luma_u8(red, green, blue)
    }));
}
