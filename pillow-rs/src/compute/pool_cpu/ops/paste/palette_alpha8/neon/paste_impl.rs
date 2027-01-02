use std::ops::Deref;

use crate::compute::pool_cpu::ops::paste::helpers::{
    plan::BytePlan, strategy::l_mask_neon_selected, vector,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage, Mode};

// VERIFY: source=reviewed@2027-01-02; parity=pending; benchmark=pending
pub(crate) fn execute<I>(strategy: BytePlan<'_, I>) -> Result<DynamicImage, PilError>
where
    I: Deref<Target = DynamicImage>,
{
    let (width, height) = strategy.destination_size;
    let bytes = if l_mask_neon_selected(&strategy.selection, Mode::ImagePaletteAlpha8, 2, 1) {
        match (&*strategy.source, strategy.mask.as_deref()) {
            (DynamicImage::ImagePaletteAlpha8(source), Some(DynamicImage::ImageLuma8(mask))) => {
                #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
                let bytes =
                    crate::compute::pool_cpu::ops::paste::helpers::la_l_mask_neon::try_execute(
                        &strategy,
                        source,
                        mask,
                        Mode::ImagePaletteAlpha8,
                        1,
                    )?;
                #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
                if let Some(bytes) = bytes {
                    bytes
                } else {
                    super::pa_row::execute(&strategy, source, mask)?
                }
                #[cfg(not(all(target_arch = "aarch64", target_feature = "neon")))]
                super::pa_row::execute(&strategy, source, mask)?
            }
            _ => {
                return Err(PilError::InternalError(
                    "PA NEON Paste strategy received a different input layout".into(),
                ));
            }
        }
    } else {
        vector::execute::<2, I>(strategy)?
    };
    let image = GrayAlphaImage::from_raw(width, height, bytes).ok_or_else(|| {
        PilError::InternalError("Paste vector output dimensions were invalid".into())
    })?;
    Ok(DynamicImage::ImagePaletteAlpha8(image))
}
