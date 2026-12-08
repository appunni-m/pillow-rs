//! Default transparent conversion from normalized bilevel samples.

use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, Mode};

// VERIFY: source=reviewed@2026-12-08; matrix=source-reconciled; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &GrayImage,
    target: Mode,
    key: [u8; 3],
) -> Result<DynamicImage, PilError> {
    // Pillow's bit2rgb maps every nonzero `1` sample to 255 before key matching.
    // TODO(pillow-rs#3ptb): freeze One samples 1 and 254 against scalar keys 1
    // and 255 and RGB keys (1, 0, 0), (255, 255, 255), and (255, 0, 0) for
    // RGBA and LA. Verify RGBa and La remain rejected by this source contract.
    let samples = source
        .as_raw()
        .iter()
        .map(|&sample| if sample == 0 { 0 } else { u8::MAX });
    crate::compute::pool_cpu::ops::color::helpers::convert::transparent::execute_gray_samples(
        source.width(),
        source.height(),
        target,
        key,
        samples,
    )
}
