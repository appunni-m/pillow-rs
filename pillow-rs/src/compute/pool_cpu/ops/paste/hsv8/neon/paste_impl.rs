use crate::compute::pool_cpu::ops::paste::helpers::{plan::BytePlan, vector};
use crate::error::PilError;
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
use crate::raster::Mode;
use crate::raster::{DynamicImage, RgbImage};

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute<I>(strategy: BytePlan<'_, I>) -> Result<DynamicImage, PilError>
where
    I: std::ops::Deref<Target = DynamicImage>,
{
    let (width, height) = strategy.destination_size;
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    let neon_bytes = match (&*strategy.source, strategy.mask.as_deref()) {
        (DynamicImage::ImageHsv8(source), Some(DynamicImage::ImageLuma8(mask))) => {
            crate::compute::pool_cpu::ops::paste::helpers::rgb_l_mask_neon::try_execute(
                &strategy,
                source,
                mask,
                Mode::ImageHsv8,
            )?
        }
        _ => None,
    };
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    let bytes = match neon_bytes {
        Some(bytes) => bytes,
        None => vector::execute::<3, I>(strategy)?,
    };
    #[cfg(not(all(target_arch = "aarch64", target_feature = "neon")))]
    let bytes = vector::execute::<3, I>(strategy)?;
    let image = RgbImage::from_raw(width, height, bytes).ok_or_else(|| {
        PilError::InternalError("Paste vector output dimensions were invalid".into())
    })?;
    Ok(DynamicImage::ImageHsv8(image))
}
