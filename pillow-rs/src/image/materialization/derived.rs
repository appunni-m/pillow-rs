use std::sync::Arc;

use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

use super::{Image, LoadedData, PalettedData, materialization_cache};

impl Image {
    /// Queues an in-place operation while retaining the original container format.
    // VERIFY: source=reviewed@2027-01-02/in-place-format; parity=pass@2027-01-02/native-arm64-mutation-formats; benchmark=n/a
    pub(crate) fn push_mutation_op(source: &Image, op: crate::pipeline::PipelineOp) -> Image {
        let mut result = Self::push_op(source, op);
        result.retain_source_format(source.source_format());
        result
    }

    /// Keeps container provenance when an in-place operation changes storage.
    // VERIFY: source=reviewed@2027-01-02/in-place-format; parity=pass@2027-01-02/native-arm64-mutation-formats; benchmark=n/a
    pub(crate) fn retain_source_format(
        &mut self,
        source_format: Option<image_slash_star::ImageFormat>,
    ) {
        match self {
            Image::Loaded(data) => data.source_format = source_format,
            Image::Paletted(data) => data.source_format = source_format,
            Image::Bytes { format, .. } => *format = source_format,
            Image::Pipeline { format, ops, .. } => {
                *format = source_format;
                if source_format.is_none() {
                    ops.suppress_source_format();
                }
            }
        }
    }

    /// Point copies the native palette even when the output has a non-indexed mode.
    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    pub(crate) fn from_point_dynamic(&self, image: DynamicImage) -> Result<Image, PilError> {
        let mut result = self.from_mode_changed_dynamic(image)?;
        if let Image::Loaded(data) = &mut result {
            data.palette = self.try_palette()?;
            data.palette_data = self.palette_data().cloned();
            data.palette_alpha = self.try_palette_alpha()?;
        }
        Ok(result)
    }

    /// Copies Pillow `_new` metadata onto an already allocated derived image.
    /// The output's mode-specific palette and pixels remain owned by the
    /// destination; source-format provenance is intentionally not copied.
    // TODO(pillow-rs#3ptb): ImageInfo and EXIF clones still allocate through
    // infallible Clone; immutable ICC bytes now share their existing Arc.
    // VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
    pub(crate) fn copy_derived_metadata_to(&self, result: &mut Image) -> Result<(), PilError> {
        let info = self.image_info();
        let exif = self.exif_metadata();
        let compatibility_icc_profile = self.compatibility_icc_profile_shared();
        match result {
            Image::Loaded(data) => {
                data.source_format = None;
                data.info = info;
                data.exif = exif;
                data.compatibility_icc_profile = compatibility_icc_profile;
            }
            Image::Paletted(data) => {
                data.source_format = None;
                data.info = info;
                data.exif = exif;
                data.compatibility_icc_profile = compatibility_icc_profile;
            }
            _ => {
                return Err(PilError::InternalError(
                    "derived metadata target was not materialized".into(),
                ));
            }
        }
        Ok(())
    }

    /// Builds a materialized image from a mode-preserving callback result.
    ///
    /// Callback operations retain palette and wrapper metadata while dropping
    /// the encoded source format, matching Pillow's `Image._new` path.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    pub(crate) fn from_derived_dynamic(&self, image: DynamicImage) -> Result<Image, PilError> {
        let mode = self.mode_identity()?;
        if image.mode() != mode {
            return Err(PilError::InternalError(
                "mode-preserving callback changed its raster identity".into(),
            ));
        }
        self.from_mode_changed_dynamic(image)
    }

    /// Builds a mode-preserving derived result after assigning its declared
    /// carrier identity.
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    pub(crate) fn from_derived_dynamic_with_mode(
        &self,
        image: DynamicImage,
        mode: Mode,
    ) -> Result<Image, PilError> {
        let image = retag_dynamic_image(image, mode)?;
        self.from_derived_dynamic(image)
    }

    /// Builds a materialized result with a new mode and Pillow `_new` metadata.
    /// Preserve `info`, EXIF, and a palette only for indexed P/PA outputs;
    /// operation-created images do not retain the encoded source format.
    // TODO(pillow-rs#3ptb): wrapping newly owned raster storage allocates an
    // infallible Arc control block.
    // VERIFY: source=reviewed@2027-01-02/indexed-derived-alpha; allocation=TODO; parity=pending; benchmark=pending
    pub(crate) fn from_mode_changed_dynamic(&self, image: DynamicImage) -> Result<Image, PilError> {
        let mode = image.mode();
        let info = self.image_info();
        let exif = self.exif_metadata();
        let compatibility_icc_profile = self.compatibility_icc_profile_shared();
        let palette = if matches!(mode, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8) {
            self.try_palette()?
        } else {
            None
        };
        let palette_attached = palette.is_some();
        // Indexed P results retain the source palette's alpha just as PA does.
        let palette_alpha =
            if matches!(mode, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8) && palette_attached {
                Some(self.try_palette_alpha()?.unwrap_or_default())
            } else {
                None
            };
        if mode == Mode::ImagePalette8 {
            let DynamicImage::ImagePalette8(_) = &image else {
                return Err(PilError::InternalError(
                    "mode-changing P result has a non-index carrier".into(),
                ));
            };
            return Ok(Image::Paletted(PalettedData {
                indices: image,
                palette_attached,
                palette: palette.unwrap_or_default(),
                palette_data: self.palette_data().cloned().unwrap_or_else(|| {
                    crate::image::PaletteData::from_alpha(
                        palette_alpha.as_deref().unwrap_or_default(),
                    )
                }),
                palette_alpha: palette_alpha.unwrap_or_default(),
                source_format: None,
                info,
                exif,
                compatibility_icc_profile,
                materialized: materialization_cache(),
            }));
        }
        if mode == Mode::ImagePaletteAlpha8
            && !matches!(&image, DynamicImage::ImagePaletteAlpha8(_))
        {
            return Err(PilError::InternalError(
                "mode-changing PA result has a non-palette carrier".into(),
            ));
        }
        Ok(Image::Loaded(LoadedData {
            image: Arc::new(image),
            known_zero_fill: false,
            palette,
            palette_data: self.palette_data().cloned(),
            palette_alpha,
            source_format: None,
            info,
            exif,
            compatibility_icc_profile,
        }))
    }

    /// Builds a mode-changing derived result after assigning its declared
    /// carrier identity.
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    pub(crate) fn from_mode_changed_dynamic_with_mode(
        &self,
        image: DynamicImage,
        mode: Mode,
    ) -> Result<Image, PilError> {
        self.from_mode_changed_dynamic(retag_dynamic_image(image, mode)?)
    }
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
fn retag_dynamic_image(image: DynamicImage, mode: Mode) -> Result<DynamicImage, PilError> {
    image.with_mode(mode).map_err(|image| {
        PilError::InternalError(format!(
            "dynamic {:?} samples cannot represent requested mode {mode:?}",
            image.mode()
        ))
    })
}
