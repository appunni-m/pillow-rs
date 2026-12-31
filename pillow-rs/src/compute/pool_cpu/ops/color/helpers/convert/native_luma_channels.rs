//! Packed target-channel kernels shared by native luma source modes.

use wide::u8x16;

pub(crate) const LUMA_TO_RGB_0: u8x16 =
    u8x16::new([0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5]);
pub(crate) const LUMA_TO_RGB_1: u8x16 =
    u8x16::new([5, 5, 6, 6, 6, 7, 7, 7, 8, 8, 8, 9, 9, 9, 10, 10]);
pub(crate) const LUMA_TO_RGB_2: u8x16 = u8x16::new([
    10, 11, 11, 11, 12, 12, 12, 13, 13, 13, 14, 14, 14, 15, 15, 15,
]);

const HSV_VALUE_0: u8x16 = u8x16::new([0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0]);
const HSV_VALUE_1: u8x16 = u8x16::new([0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0]);
const HSV_VALUE_2: u8x16 = u8x16::new([255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255]);
const YCBCR_LUMA_0: u8x16 =
    u8x16::new([255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255]);
const YCBCR_CHROMA_0: u8x16 = u8x16::new([
    0, 128, 128, 0, 128, 128, 0, 128, 128, 0, 128, 128, 0, 128, 128, 0,
]);
const YCBCR_LUMA_1: u8x16 = u8x16::new([0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0]);
const YCBCR_CHROMA_1: u8x16 = u8x16::new([
    128, 128, 0, 128, 128, 0, 128, 128, 0, 128, 128, 0, 128, 128, 0, 128,
]);
const YCBCR_LUMA_2: u8x16 = u8x16::new([0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0]);
const YCBCR_CHROMA_2: u8x16 = u8x16::new([
    128, 0, 128, 128, 0, 128, 128, 0, 128, 128, 0, 128, 128, 0, 128, 128,
]);

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
pub(crate) fn to_hsv_block(luma: [u8; 16]) -> [u8; 48] {
    let input = u8x16::new(luma);
    let channels = [
        (input.shuffle(LUMA_TO_RGB_0) & HSV_VALUE_0).to_array(),
        (input.shuffle(LUMA_TO_RGB_1) & HSV_VALUE_1).to_array(),
        (input.shuffle(LUMA_TO_RGB_2) & HSV_VALUE_2).to_array(),
    ];
    flatten_triplets(channels)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
pub(crate) fn to_ycbcr_block(luma: [u8; 16]) -> [u8; 48] {
    let input = u8x16::new(luma);
    let channels = [
        ((input.shuffle(LUMA_TO_RGB_0) & YCBCR_LUMA_0) | YCBCR_CHROMA_0).to_array(),
        ((input.shuffle(LUMA_TO_RGB_1) & YCBCR_LUMA_1) | YCBCR_CHROMA_1).to_array(),
        ((input.shuffle(LUMA_TO_RGB_2) & YCBCR_LUMA_2) | YCBCR_CHROMA_2).to_array(),
    ];
    flatten_triplets(channels)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
fn flatten_triplets(channels: [[u8; 16]; 3]) -> [u8; 48] {
    let mut output = [0u8; 48];
    output[..16].copy_from_slice(&channels[0]);
    output[16..32].copy_from_slice(&channels[1]);
    output[32..].copy_from_slice(&channels[2]);
    output
}
