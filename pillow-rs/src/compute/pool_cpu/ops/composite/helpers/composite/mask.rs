//! Exact luma or alpha sample extraction for Composite masks.

use crate::checked_dims::CheckedDims;
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

#[derive(Clone, Copy)]
pub(super) struct Samples<'a> {
    bytes: &'a [u8],
    channels: usize,
    sample: usize,
    binary: bool,
    premultiplied: bool,
}

impl Samples<'_> {
    // VERIFY: source=reviewed@2027-01-02/composite-i16-mask; parity=pending; benchmark=pending
    pub(super) fn is_binary(self) -> bool {
        self.binary
    }

    // VERIFY: source=reviewed@2027-01-02/composite-i16-mask; parity=pending; benchmark=pending
    pub(super) fn is_premultiplied(self) -> bool {
        self.premultiplied
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    pub(super) fn len(self) -> usize {
        self.bytes.len() / self.channels
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    #[inline]
    pub(super) fn get(self, pixel: usize) -> u8 {
        let value = self.bytes[pixel * self.channels + self.sample];
        if self.binary && value != 0 {
            255
        } else {
            value
        }
    }
}

// VERIFY: source=reviewed@2027-01-02/composite-i16-mask; parity=pending; benchmark=pending
pub(super) fn samples(mask: &DynamicImage, mask_alpha: bool) -> Result<Samples<'_>, PilError> {
    let (channels, sample, binary) = match (mask.mode(), mask_alpha) {
        (Mode::One, false) => (1usize, 0usize, true),
        (Mode::ImageLuma8, false) => (1, 0, false),
        (Mode::ImageLumaA8, true) => (2, 1, false),
        (Mode::ImageRgba8 | Mode::ImageRgbPremultiplied8, true) => (4, 3, false),
        _ => return Err(PilError::ValueError("bad transparency mask".into())),
    };
    let dimensions = CheckedDims::new_allow_empty(mask.width(), mask.height(), channels as u8)?;
    let bytes = mask
        .as_bytes()
        .get(..dimensions.total_bytes())
        .ok_or_else(|| PilError::ValueError("bad transparency mask".into()))?;
    Ok(Samples {
        bytes,
        channels,
        sample,
        binary,
        premultiplied: mask.mode() == Mode::ImageRgbPremultiplied8,
    })
}
