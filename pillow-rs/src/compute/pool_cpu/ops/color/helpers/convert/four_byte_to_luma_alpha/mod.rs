//! Native four-byte-to-LA conversion support.

#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
mod neon;
#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "sse2"
))]
mod sse2;
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
mod wasm_simd128;

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(super) fn straight<const PREMULTIPLIED: bool>(pixel: &[u8]) -> [u8; 3] {
    let mut rgb = [pixel[0], pixel[1], pixel[2]];
    if PREMULTIPLIED {
        for channel in &mut rgb {
            *channel =
                crate::compute::pool_cpu::helpers::alpha::unpremultiply_channel(*channel, pixel[3]);
        }
    }
    rgb
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(super) fn append_tail<const PREMULTIPLIED: bool, const OPAQUE: bool>(
    source: &[u8],
    output: &mut Vec<u8>,
) {
    for pixel in source.chunks_exact(4) {
        let rgb = straight::<PREMULTIPLIED>(pixel);
        let alpha = if PREMULTIPLIED || OPAQUE {
            255
        } else {
            pixel[3]
        };
        output.extend_from_slice(&[crate::color::rgb_to_luma_u8(rgb[0], rgb[1], rgb[2]), alpha]);
    }
}

// VERIFY: source=reviewed@2026-12-31; parity=pending; benchmark=pending
pub(crate) fn append<const PREMULTIPLIED: bool, const OPAQUE: bool>(
    source: &[u8],
    output: &mut Vec<u8>,
) -> u64 {
    #[cfg(all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "sse2"
    ))]
    return sse2::append::<PREMULTIPLIED, OPAQUE>(source, output);
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    return neon::append::<PREMULTIPLIED, OPAQUE>(source, output);
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    return wasm_simd128::append::<PREMULTIPLIED, OPAQUE>(source, output);
    #[cfg(not(any(
        all(
            any(target_arch = "x86", target_arch = "x86_64"),
            target_feature = "sse2"
        ),
        all(target_arch = "aarch64", target_feature = "neon"),
        all(target_arch = "wasm32", target_feature = "simd128")
    )))]
    {
        append_tail::<PREMULTIPLIED, OPAQUE>(source, output);
        0
    }
}
