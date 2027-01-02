use crate::compute::pool_cpu::ops::paste::helpers::{plan::BytePlan, vector};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage};

// VERIFY: source=reviewed@2027-01-02; parity=pending; benchmark=pending
pub(crate) fn execute<I>(strategy: BytePlan<'_, I>) -> Result<DynamicImage, PilError>
where
    I: std::ops::Deref<Target = crate::raster::DynamicImage>,
{
    let (width, height) = strategy.destination_size;
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    let neon_bytes = match (&*strategy.source, strategy.mask.as_deref()) {
        (DynamicImage::ImageLumaA8(source), Some(DynamicImage::ImageLuma8(mask))) => {
            crate::compute::pool_cpu::ops::paste::helpers::la_l_mask_neon::try_execute(
                &strategy,
                source,
                mask,
                crate::raster::Mode::ImageLumaA8,
                8,
            )?
        }
        _ => None,
    };
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    let bytes = match neon_bytes {
        Some(bytes) => bytes,
        None => vector::execute::<2, I>(strategy)?,
    };
    #[cfg(not(all(target_arch = "aarch64", target_feature = "neon")))]
    let bytes = vector::execute::<2, I>(strategy)?;
    let image = GrayAlphaImage::from_raw(width, height, bytes).ok_or_else(|| {
        PilError::InternalError("Paste vector output dimensions were invalid".into())
    })?;
    Ok(DynamicImage::ImageLumaA8(image))
}
