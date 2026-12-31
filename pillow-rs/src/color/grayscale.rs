use crate::checked_dims::CheckedDims;
use crate::error::PilError;

// TODO(pillow-rs#3ptb): if parallel scheduling is retained, move it into the
// separate `pool_parallel` backend after CPU source closure.

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline]
/// Converts one RGB pixel to a Pillow-compatible `L` value.
///
/// PIL uses: Y = (19595*R + 38470*G + 7471*B + 32768) >> 16
/// This matches PIL pixel-for-pixel. Decimal approximation (299/587/114)
/// differs for ~3/10000 pixels due to rounding in different directions.
pub fn rgb_to_luma_u8(r: u8, g: u8, b: u8) -> u8 {
    (((19595u32 * r as u32 + 38470u32 * g as u32 + 7471u32 * b as u32 + 32768) >> 16) & 0xFF) as u8
}

// The x86 scalar path sums precomputed exact contributions so each pixel uses
// small, cache-resident lookups instead of variable coefficient multiplies.
#[cfg(target_arch = "x86_64")]
const fn grayscale_contribution_table(coefficient: u32) -> [u32; 256] {
    let mut table = [0; 256];
    let mut sample = 0;
    while sample < table.len() {
        table[sample] = sample as u32 * coefficient;
        sample += 1;
    }
    table
}

#[cfg(target_arch = "x86_64")]
const GRAYSCALE_RED_CONTRIBUTIONS: [u32; 256] = grayscale_contribution_table(19595);
#[cfg(target_arch = "x86_64")]
const GRAYSCALE_GREEN_CONTRIBUTIONS: [u32; 256] = grayscale_contribution_table(38470);
#[cfg(target_arch = "x86_64")]
const GRAYSCALE_BLUE_CONTRIBUTIONS: [u32; 256] = grayscale_contribution_table(7471);

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline(always)]
pub(crate) fn grayscale_rgb_pixel(pixel: &[u8], rounding: u32) -> u8 {
    #[cfg(target_arch = "x86_64")]
    {
        grayscale_rgb_pixel_lookup(pixel, rounding)
    }
    #[cfg(target_arch = "aarch64")]
    if rounding == 32768 {
        let red = u16::from(pixel[0]);
        let green = u16::from(pixel[1]);
        let blue = u16::from(pixel[2]);
        // Split the exact Pillow coefficients at bit 8:
        // 19595=77*256-117, 38470=150*256+70, 7471=29*256+47.
        // With the rounding bias, residual is 2,933..62,603; base is at most
        // 65,280 and base plus carry at most 65,524, so u16 is exact.
        let base = red * 77 + green * 150 + blue * 29;
        let residual = green * 70 + blue * 47 + 32768 - red * 117;
        return ((base + (residual >> 8)) >> 8) as u8;
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        ((19595 * u32::from(pixel[0])
            + 38470 * u32::from(pixel[1])
            + 7471 * u32::from(pixel[2])
            + rounding)
            >> 16) as u8
    }
}

#[cfg(target_arch = "x86_64")]
// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
#[inline(always)]
pub(super) fn grayscale_rgb_pixel_lookup(pixel: &[u8], rounding: u32) -> u8 {
    let sum = GRAYSCALE_RED_CONTRIBUTIONS[usize::from(pixel[0])]
        + GRAYSCALE_GREEN_CONTRIBUTIONS[usize::from(pixel[1])]
        + GRAYSCALE_BLUE_CONTRIBUTIONS[usize::from(pixel[2])]
        + rounding;
    (sum >> 16) as u8
}

// VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
/// Converts tightly packed RGB-like pixels to luma using a compile-time lane width.
///
/// Mode-owned RGB, RGBA, and RGBX strategies share this scalar arithmetic; the
/// strategy selects the exact raster mode before calling this helper.
pub(crate) fn grayscale_rgb_bytes<const CHANNELS: usize>(
    source: &[u8],
    dims: CheckedDims,
    rounding: u32,
) -> Result<Vec<u8>, PilError> {
    let expected_pixels = dims.total_pixels();
    let mut gray = crate::checked_dims::try_vec_with_capacity(expected_pixels)?;
    gray.extend(
        source
            .chunks_exact(CHANNELS)
            .take(expected_pixels)
            .map(|pixel| grayscale_rgb_pixel(pixel, rounding)),
    );
    // Valid image buffers yield every pixel and avoid zero-initializing the
    // output before overwriting it. Keep zero-fill behavior for truncated input.
    gray.resize(expected_pixels, 0);
    Ok(gray)
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
#[inline(always)]
pub(crate) fn cmyk_muldiv255_byte(channel: u8, ink: u8) -> u8 {
    // For byte inputs, t <= 65,153 and t + (t >> 8) <= 65,407, so Pillow's
    // exact MULDIV255 identity fits entirely in u16.
    let t = u16::from(channel) * u16::from(ink) + 128;
    (((t >> 8) + t) >> 8) as u8
}
