use super::super::{Draw, Image, Mode};
use crate::compute::pool_cpu::ops::draw::TextComposeResult;
use crate::compute::registry::support::PaletteKnowledge;
use crate::error::PilError;
use crate::raster::DynamicImage;

impl Draw {
    /// Replaces the wrapper raster while retaining source Image metadata.
    // VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
    pub(super) fn apply_text_output(
        &mut self,
        mode: Mode,
        palette_state: PaletteKnowledge,
        output: TextComposeResult,
    ) -> Result<(), PilError> {
        match output {
            TextComposeResult::NotApplicable => Err(PilError::ValueError("mode mismatch".into())),
            TextComposeResult::Unchanged => Ok(()),
            TextComposeResult::Updated(image)
                if mode == Mode::ImagePalette8 && palette_state == PaletteKnowledge::Present =>
            {
                self.replace_paletted_text_output(image)
            }
            TextComposeResult::Updated(image) if mode == Mode::ImagePaletteAlpha8 => {
                self.replace_palette_alpha_output(image)
            }
            TextComposeResult::Updated(image) => {
                self.replace_draw_output(image);
                Ok(())
            }
        }
    }

    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    fn replace_paletted_text_output(&mut self, image: DynamicImage) -> Result<(), PilError> {
        let DynamicImage::ImagePalette8(indices) = image else {
            return Err(PilError::InternalError(
                "Draw Text P strategy returned another raster mode".into(),
            ));
        };
        let palette = self
            .image
            .palette()
            .filter(|palette| !palette.is_empty())
            .ok_or_else(|| {
                PilError::InternalError("prepared Draw Text palette disappeared".into())
            })?;
        let palette_alpha = self.image.palette_alpha().unwrap_or_default();
        let palette_data = self
            .image
            .palette_data()
            .cloned()
            .unwrap_or_else(|| crate::image::PaletteData::from_alpha(&palette_alpha));
        let source_format = self.image.source_format();
        let info = self.image.image_info();
        let exif = self.image.exif_metadata();
        let compatibility_icc_profile = self
            .image
            .compatibility_icc_profile()
            .map(std::sync::Arc::from);
        self.image = Image::Paletted(crate::image::PalettedData {
            indices: DynamicImage::ImagePalette8(indices),
            palette_attached: true,
            palette,
            palette_data,
            palette_alpha,
            source_format,
            info,
            exif,
            compatibility_icc_profile,
            materialized: crate::image::materialization_cache(),
        });
        Ok(())
    }
}
