//! Default transparent conversion from native unsigned I;16 samples.

use crate::error::PilError;
use crate::raster::{DynamicImage, ImageBuffer, Luma, Mode};

type Samples = ImageBuffer<Luma<u16>, Vec<u16>>;

// VERIFY: source=reviewed@2026-12-11; matrix=source-reconciled; parity=pending; benchmark=pending
pub(crate) fn execute(
    source: &Samples,
    target: Mode,
    key: [u8; 3],
) -> Result<DynamicImage, PilError> {
    // Pillow's I16_RGB projects native u16 values to L with saturation before
    // comparing the transparency key against the converted RGB byte lanes.
    let samples = source
        .pixels()
        .map(|pixel| pixel[0].min(u16::from(u8::MAX)) as u8);
    crate::compute::pool_cpu::ops::color::helpers::convert::transparent::execute_gray_samples(
        source.width(),
        source.height(),
        target,
        key,
        samples,
    )
}
