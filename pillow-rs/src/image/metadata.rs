//! Image mode, size, transparency, and compatibility metadata methods.

use std::sync::Arc;

use image_slash_star::{ImageFormat, ImageInfo};

use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, GenericImageView, Mode};

use super::{
    Image, ImageInfoValue, PaletteModel, PaletteTransparency, PalettedData, PipelineModeState,
    cached_pipeline_mode, known_pipeline_op_dimensions, known_pipeline_op_mode_with_expansion,
    materialization_cache,
};

type MetadataExecutionRoute = (
    Option<crate::compute::Backend>,
    crate::compute::ExecutionContext,
);

/// Prepared fields for Pillow's lightweight public EXIF compatibility object.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExifCompatFields {
    /// Original EXIF bytes retained only for fully loaded metadata.
    pub loaded_exif: Option<Vec<u8>>,
    /// First eight bytes of the TIFF payload, when a record was supplied.
    pub head: Option<Vec<u8>>,
    /// TIFF byte order marker, if the payload has a valid TIFF magic.
    pub endian: Option<String>,
    /// Whether the compatibility object should expose Pillow's `bigtiff=False`.
    pub bigtiff: bool,
    /// Whether a non-empty EXIF record was supplied.
    pub has_source: bool,
}

/// Prepares EXIF compatibility metadata without touching Python objects.
pub fn prepare_exif_compat(raw: Option<&[u8]>, loaded_exif: bool) -> ExifCompatFields {
    let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
        return ExifCompatFields::default();
    };
    let payload = raw.strip_prefix(b"Exif\0\0").unwrap_or(raw);
    let endian = (payload.len() >= 4)
        .then(|| &payload[2..4])
        .filter(|magic| *magic == b"*\0" || *magic == b"\0*")
        .map(|_| {
            if payload.starts_with(b"II") {
                "<".to_owned()
            } else {
                ">".to_owned()
            }
        });
    ExifCompatFields {
        loaded_exif: loaded_exif.then(|| raw.to_vec()),
        head: Some(payload[..payload.len().min(8)].to_vec()),
        endian,
        bigtiff: !loaded_exif,
        has_source: true,
    }
}

fn clear_palette_info_alpha(info: &mut Option<ImageInfo>) {
    let Some(info) = info.as_mut() else {
        return;
    };
    let Some(palette) = info.palette.as_mut() else {
        return;
    };
    palette.alpha.clear();
}

enum PendingPaletteTransparency<'a> {
    Index(u8),
    Table(&'a [u8]),
}

impl Image {
    /// Returns pending Pillow `info["transparency"]` metadata for a P image.
    ///
    /// PNG's compact single-transparent-index form is reported as an integer;
    /// other alpha tables retain their byte representation.
    // TODO(pillow-rs#3ptb): preserve this infallible public API contract while
    // using try_pending_palette_transparency for internal Result paths.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub fn pending_palette_transparency(&self) -> Option<PaletteTransparency> {
        match self.pending_palette_transparency_kind()? {
            PendingPaletteTransparency::Index(index) => Some(PaletteTransparency::Index(index)),
            PendingPaletteTransparency::Table(alpha) => {
                Some(PaletteTransparency::Table(alpha.to_vec()))
            }
        }
    }

    /// Builds the pending alpha value with fallible storage for internal
    /// operation paths.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(crate) fn try_pending_palette_transparency(
        &self,
    ) -> Result<Option<PaletteTransparency>, PilError> {
        let Some(transparency) = self.pending_palette_transparency_kind() else {
            return Ok(None);
        };
        let transparency = match transparency {
            PendingPaletteTransparency::Index(index) => PaletteTransparency::Index(index),
            PendingPaletteTransparency::Table(alpha) => {
                PaletteTransparency::Table(crate::image::try_copy_palette_slice(alpha)?)
            }
        };
        Ok(Some(transparency))
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    fn pending_palette_transparency_kind(&self) -> Option<PendingPaletteTransparency<'_>> {
        if !self.has_palette_samples() {
            return None;
        }
        let alpha = self
            .image_info_ref()?
            .palette
            .as_ref()
            .map(|palette| palette.alpha.as_slice())?;
        if alpha.is_empty() {
            return None;
        }
        let mut transparent_index = None;
        for (index, value) in alpha.iter().copied().enumerate() {
            if value == 255 {
                continue;
            }
            if value != 0 || transparent_index.is_some() {
                return Some(PendingPaletteTransparency::Table(alpha));
            }
            transparent_index = u8::try_from(index).ok();
        }
        Some(
            transparent_index
                .map(PendingPaletteTransparency::Index)
                .unwrap_or(PendingPaletteTransparency::Table(alpha)),
        )
    }

    /// Returns the pending transparency value in the shape exposed by
    /// Pillow's `Image.info` mapping.
    pub fn pending_transparency_info(&self) -> Option<ImageInfoValue> {
        match self.pending_palette_transparency()? {
            PaletteTransparency::Index(index) => Some(ImageInfoValue::Integer(i64::from(index))),
            PaletteTransparency::Table(alpha) => Some(ImageInfoValue::Bytes(alpha)),
        }
    }

    /// Returns compatibility metadata that belongs in Pillow's `Image.info`.
    ///
    /// The format defaults mirror the Python compatibility surface used by
    /// this crate. Keeping their selection beside the source format and the
    /// pending palette metadata makes copies and every binding observe the
    /// same rules without duplicating format branches in host code.
    pub fn compatibility_info(&self) -> Vec<(String, ImageInfoValue)> {
        let format = self
            .source_format()
            .or_else(|| self.image_info().map(|info| info.format));
        // image-slash-star currently retains the container format but not
        // exact JPEG density or WebP frame timing. JPEG's 72-dpi fallback is
        // added only when retained EXIF provenance makes that Pillow result
        // observable. WebP's zero timing fields are added below only after
        // pixels have been materialized, matching Pillow's lazy frame load.
        let mut fields = self.compatibility_format_fields(format);
        if matches!(format, Some(ImageFormat::Jpeg))
            && let Some(exif) = self.exif_metadata()
        {
            fields.push(("exif".to_owned(), ImageInfoValue::Bytes(exif)));
        }
        if let Some(transparency) = self.pending_transparency_info() {
            fields.push(("transparency".to_owned(), transparency));
        }
        // Pillow's Image.convert("LAB") stores the generated output profile
        // in the result's info dictionary. Carry it on the conversion op so
        // the profile's creation timestamp stays tied to that conversion.
        if let Some(profile) = self.compatibility_icc_profile().or_else(|| {
            (self.known_mode_identity() == Some(Mode::ImageLab8))
                .then(|| self.pipeline_lab_icc_profile())
                .flatten()
        }) {
            fields.push((
                "icc_profile".to_owned(),
                ImageInfoValue::Bytes(profile.to_vec()),
            ));
        }
        fields
    }

    fn compatibility_format_fields(
        &self,
        format: Option<ImageFormat>,
    ) -> Vec<(String, ImageInfoValue)> {
        match format {
            Some(ImageFormat::Jpeg) => self.jpeg_compatibility_fields(),
            Some(ImageFormat::Bmp) => Self::bmp_compatibility_fields(),
            Some(ImageFormat::Gif) => Self::gif_compatibility_fields(),
            Some(ImageFormat::Tiff) => Self::tiff_compatibility_fields(),
            Some(ImageFormat::WebP) => self.webp_compatibility_fields(),
            _ => Vec::new(),
        }
    }

    fn jpeg_compatibility_fields(&self) -> Vec<(String, ImageInfoValue)> {
        let mut fields = vec![
            ("jfif".to_owned(), ImageInfoValue::Integer(257)),
            (
                "jfif_version".to_owned(),
                ImageInfoValue::IntegerTuple(vec![1, 1]),
            ),
            ("jfif_unit".to_owned(), ImageInfoValue::Integer(0)),
            (
                "jfif_density".to_owned(),
                ImageInfoValue::IntegerTuple(vec![1, 1]),
            ),
        ];
        // Pillow exposes its 72-dpi fallback for the EXIF-bearing JPEG
        // fixtures, but omits it for the plain JFIF-only image. Retained EXIF
        // provenance is the only available discriminator.
        if self.exif_metadata().is_some() {
            fields.push(("dpi".to_owned(), ImageInfoValue::IntegerTuple(vec![72, 72])));
        }
        fields
    }

    fn webp_compatibility_fields(&self) -> Vec<(String, ImageInfoValue)> {
        let mut fields = vec![
            ("loop".to_owned(), ImageInfoValue::Integer(1)),
            (
                "background".to_owned(),
                ImageInfoValue::IntegerTuple(vec![255, 255, 255, 255]),
            ),
        ];
        if self.is_materialized() {
            fields.extend([
                ("timestamp".to_owned(), ImageInfoValue::Integer(0)),
                ("duration".to_owned(), ImageInfoValue::Integer(0)),
            ]);
        }
        fields
    }

    fn bmp_compatibility_fields() -> Vec<(String, ImageInfoValue)> {
        vec![
            (
                "dpi".to_owned(),
                ImageInfoValue::FloatList(vec![96.01194815354799, 96.01194815354799]),
            ),
            ("compression".to_owned(), ImageInfoValue::Integer(0)),
        ]
    }

    fn gif_compatibility_fields() -> Vec<(String, ImageInfoValue)> {
        vec![
            (
                "version".to_owned(),
                ImageInfoValue::Object(vec![
                    (
                        "kind".to_owned(),
                        ImageInfoValue::String("bytes".to_owned()),
                    ),
                    (
                        "encoding".to_owned(),
                        ImageInfoValue::String("base64".to_owned()),
                    ),
                    (
                        "data".to_owned(),
                        ImageInfoValue::String("R0lGODdh".to_owned()),
                    ),
                ]),
            ),
            ("background".to_owned(), ImageInfoValue::Integer(0)),
        ]
    }

    fn tiff_compatibility_fields() -> Vec<(String, ImageInfoValue)> {
        vec![
            (
                "compression".to_owned(),
                ImageInfoValue::String("raw".to_owned()),
            ),
            ("dpi".to_owned(), ImageInfoValue::IntegerList(vec![1, 1])),
            (
                "resolution".to_owned(),
                ImageInfoValue::IntegerList(vec![1, 1]),
            ),
        ]
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=n/a
    pub(crate) fn compatibility_icc_profile(&self) -> Option<&[u8]> {
        match self {
            Image::Loaded(data) => data.compatibility_icc_profile.as_deref(),
            Image::Paletted(data) => data.compatibility_icc_profile.as_deref(),
            Image::Pipeline {
                compatibility_icc_profile: Some(profile),
                ..
            } => Some(profile.as_ref()),
            Image::Pipeline { source, .. } => source.compatibility_icc_profile(),
            _ => None,
        }
    }

    /// Shares the immutable compatibility profile with derived image state.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(crate) fn compatibility_icc_profile_shared(&self) -> Option<Arc<[u8]>> {
        match self {
            Image::Loaded(data) => data.compatibility_icc_profile.clone(),
            Image::Paletted(data) => data.compatibility_icc_profile.clone(),
            Image::Pipeline {
                compatibility_icc_profile: Some(profile),
                ..
            } => Some(Arc::clone(profile)),
            Image::Pipeline { source, .. } => source.compatibility_icc_profile_shared(),
            _ => None,
        }
    }

    fn pipeline_lab_icc_profile(&self) -> Option<&[u8]> {
        match self {
            Image::Pipeline { source, ops, .. } => ops
                .iter()
                .rev()
                .find_map(|op| match op {
                    PipelineOp::ConvertLab { icc_profile } => Some(icc_profile.as_ref()),
                    _ => None,
                })
                .or_else(|| source.pipeline_lab_icc_profile()),
            _ => None,
        }
    }

    /// Returns conversion-time transparency metadata in Pillow's public
    /// scalar, byte-string, or tuple representation.
    pub fn converted_transparency_info(&self, target_mode: Mode) -> Option<ImageInfoValue> {
        if matches!(target_mode, Mode::ImageLumaA8 | Mode::ImageRgba8)
            && self.known_mode_identity() == Some(Mode::ImagePaletteAlpha8)
        {
            return self.pending_transparency_info();
        }
        let transparency = self.converted_palette_transparency(target_mode)?;
        match transparency.as_slice() {
            [value] => Some(ImageInfoValue::Integer(i64::from(*value))),
            values => Some(ImageInfoValue::IntegerTuple(
                values.iter().map(|&value| i64::from(value)).collect(),
            )),
        }
    }

    /// Returns conversion-time fields that should be merged into the target
    /// image's Pillow compatibility metadata.
    pub fn converted_compatibility_info(&self, target_mode: Mode) -> Vec<(String, ImageInfoValue)> {
        self.converted_transparency_info(target_mode)
            .map(|value| vec![("transparency".to_owned(), value)])
            .unwrap_or_default()
    }

    /// Returns the `info["transparency"]` value a Pillow `convert` to
    /// `target_mode` would carry for a palette image.
    ///
    /// Pillow converts a single transparency index through the palette when
    /// the target has no alpha band (RGB keeps the palette color, L its BT.601
    /// gray level) and drops transparency entirely for alpha targets (RGBA,
    /// LA, PA) and for byte-table transparency.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub fn converted_palette_transparency(&self, target_mode: Mode) -> Option<Vec<u8>> {
        if !matches!(target_mode, Mode::ImageLuma8 | Mode::ImageRgb8) {
            return None;
        }
        let index = match self.pending_palette_transparency()? {
            PaletteTransparency::Index(index) => index,
            PaletteTransparency::Table(_) => return None,
        };
        let palette = self.palette_rgb_bytes()?;
        let base = usize::from(index) * 3;
        let r = *palette.get(base)?;
        let g = *palette.get(base + 1)?;
        let b = *palette.get(base + 2)?;
        if target_mode == Mode::ImageRgb8 {
            Some(vec![r, g, b])
        } else {
            // BT.601 fixed-point with the same rounding bias as pil_grayscale.
            let y = (19595u32 * u32::from(r)
                + 38470u32 * u32::from(g)
                + 7471u32 * u32::from(b)
                + 32768)
                >> 16;
            Some(vec![y.min(255) as u8])
        }
    }

    /// Returns the typed color model for an attached indexed palette.
    // VERIFY: source=reviewed@2026-11-22; parity=pending; benchmark=pending
    pub(crate) fn palette_model(&self) -> Option<PaletteModel> {
        if !(self.has_palette_mode()
            || self.known_mode_identity() == Some(Mode::ImagePaletteAlpha8))
            || !self.has_attached_palette()
        {
            return None;
        }
        Some(if let Some(palette_data) = self.palette_data() {
            palette_data.model()
        } else if self.pending_palette_transparency().is_none()
            && !self.palette_input().alpha.is_empty()
        {
            PaletteModel::Rgba
        } else {
            PaletteModel::Rgb
        })
    }

    /// Returns the observable Pillow palette mode.
    // VERIFY: source=reviewed@2026-11-22; parity=pending; benchmark=pending
    pub fn palette_mode(&self) -> Option<&'static str> {
        self.palette_model().map(PaletteModel::pillow_name)
    }

    /// Returns whether mode, pending metadata, or a committed palette carries
    /// transparency data.
    pub fn has_transparency_data(&self) -> bool {
        if self.mode_identity().is_ok_and(Mode::has_alpha) {
            return true;
        }
        self.pending_palette_transparency().is_some()
            || (self.has_palette_mode()
                && self.palette_alpha().is_some_and(|alpha| !alpha.is_empty()))
    }

    /// Commits stored palette transparency without changing pixels or mode.
    ///
    /// Pillow's `Image.apply_transparency` keeps a `P` image indexed: it moves
    /// the `info["transparency"]` value into the palette's alpha table. The
    /// codec layer used here canonicalizes indexed transparency into
    /// its indexed palette alpha storage while decoding. This method retains that
    /// table, removes the pending `ImageInfo` alpha marker, and materializes a
    /// lazy or deferred P image as indexed storage. It never expands pixels to
    /// `RGBA`.
    ///
    /// # Errors
    ///
    /// Returns an error if a lazy/deferred indexed image cannot be materialized.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub fn apply_transparency(&mut self) -> Result<(), PilError> {
        self.apply_transparency_with_route(None)
    }

    /// Commits palette transparency after validation using the caller's route.
    // VERIFY: source=reviewed@2026-11-22; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn apply_transparency_with_execution_context(
        &mut self,
        pinned_backend: Option<crate::compute::Backend>,
        context: crate::compute::ExecutionContext,
    ) -> Result<(), PilError> {
        self.apply_transparency_with_route(Some((pinned_backend, context)))
    }

    // TODO(pillow-rs#3ptb): palette-alpha growth and metadata/palette clones
    // still use infallible allocation paths; the ICC profile is Arc-shared.
    // VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
    fn apply_transparency_with_route(
        &mut self,
        route: Option<MetadataExecutionRoute>,
    ) -> Result<(), PilError> {
        let Some(pending) = self.pending_palette_transparency() else {
            return Ok(());
        };
        if !self.has_palette_mode() {
            return Ok(());
        }

        // Pillow's Image.py:apply_transparency starts from the palette attached
        // by the decoder or explicitly installed by putpalette, then overlays
        // the pending info value. Do not synthesize the WEB palette here: a
        // missing palette is not a valid public transparency state, and making
        // one would silently invent colors during a metadata operation.
        let Some(palette) = self.try_palette()? else {
            return Ok(());
        };
        if matches!(
            self.palette_data(),
            Some(crate::image::PaletteData::Cmyk(_))
        ) {
            // Pillow's palette packer has a CMYK-to-RGB packer but no
            // CMYK-to-RGBA packer. Image.apply_transparency therefore gets
            // None from getpalette("RGBA") and raises its empty assertion.
            return Err(PilError::AssertionError(String::new()));
        }
        let palette_data = crate::image::PaletteData::Rgba;
        // The attached palette may have no alpha table even though the source
        // image still carries an indexed transparency marker.
        let palette_entries = palette.len() / 3;
        let mut palette_alpha = self.palette_alpha().unwrap_or_default();
        palette_alpha.resize(palette_entries, 255);
        palette_alpha.truncate(palette_entries);
        match pending {
            PaletteTransparency::Index(index) => {
                if let Some(alpha) = palette_alpha.get_mut(usize::from(index)) {
                    *alpha = 0;
                } else {
                    // Pillow's Image.apply_transparency writes the pending
                    // index directly into the palette alpha list. A retained
                    // transparency index beyond a shortened putpalette raises
                    // the list-assignment IndexError instead of being ignored.
                    return Err(PilError::IndexError(
                        "list assignment index out of range".into(),
                    ));
                }
            }
            PaletteTransparency::Table(table) => {
                for (index, value) in table.into_iter().enumerate() {
                    let Some(alpha) = palette_alpha.get_mut(index) else {
                        // Pillow assigns each transparency byte into the
                        // RGBA palette list directly; a tRNS table longer
                        // than the retained palette therefore raises the
                        // same IndexError instead of being silently truncated.
                        return Err(PilError::IndexError(
                            "list assignment index out of range".into(),
                        ));
                    };
                    *alpha = value;
                }
            }
        }

        if let Image::Paletted(data) = self {
            data.palette_alpha = palette_alpha;
            data.palette_data = palette_data;
            clear_palette_info_alpha(&mut data.info);
        } else {
            let materialized = match route {
                Some((pinned_backend, context)) => self
                    .clone()
                    .with_backend_and_execution_context(pinned_backend, context)
                    .materialize()?,
                None => self.materialize()?,
            };
            let indices = materialized.to_luma8();
            let source_format = self.source_format();
            let mut info = self.image_info();
            clear_palette_info_alpha(&mut info);
            let exif = self.exif_metadata();
            let compatibility_icc_profile = self.compatibility_icc_profile_shared();
            *self = Image::Paletted(PalettedData {
                indices: DynamicImage::ImagePalette8(indices),
                palette_attached: true,
                palette,
                palette_data,
                palette_alpha,
                source_format,
                info,
                exif,
                compatibility_icc_profile,
                materialized: materialization_cache(),
            });
        }
        Ok(())
    }

    /// Returns child images for multi-frame formats.
    ///
    /// Multi-frame decoding is not implemented in core yet, so this currently
    /// returns an empty vector for all inputs.
    pub fn get_child_images(&self) -> Vec<Image> {
        vec![]
    }

    /// Returns EXIF metadata bytes retained from the encoded source.
    ///
    /// JPEG sources carry the EXIF payload in their APP1 segment; TIFF
    /// sources are themselves a TIFF IFD0 container.  Other formats currently
    /// expose no EXIF bytes, matching Pillow's empty `Exif` object for images
    /// without embedded metadata.
    pub fn getexif(&self) -> Vec<u8> {
        match self {
            Image::Loaded(data) => data.exif.clone().unwrap_or_default(),
            Image::Paletted(data) => data.exif.clone().unwrap_or_default(),
            Image::Pipeline { ops, .. } if ops.source_info_suppressed() => Vec::new(),
            Image::Pipeline { source, ops, .. } => match ops.palette_output() {
                Some(output)
                    if matches!(
                        output.wrapper_metadata,
                        crate::compute::pool_cpu::ops::color::ops::ConvertWrapperMetadata::Drop
                    ) =>
                {
                    Vec::new()
                }
                Some(_) | None => source.getexif(),
            },
            Image::Bytes { source, .. } => match source.info().format {
                ImageFormat::Jpeg => Self::extract_jpeg_exif(source.bytes()).unwrap_or_default(),
                ImageFormat::Tiff => {
                    // Pillow builds its `Exif` object from the TIFF IFD0
                    // itself; the raw container bytes are the same IFD
                    // payload the orientation parser consumes.
                    source.bytes().to_vec()
                }
                _ => Vec::new(),
            },
        }
    }

    /// Returns retained EXIF bytes in the optional form used by materialized
    /// and derived image storage.
    pub(crate) fn exif_metadata(&self) -> Option<Vec<u8>> {
        let exif = self.getexif();
        (!exif.is_empty()).then_some(exif)
    }

    /// Extracts the Exif APP1 payload from a JPEG byte stream.
    ///
    /// Scans the sequential marker list for `0xFFE1` and returns the segment
    /// payload when it starts with the Exif signature.  This mirrors Pillow's
    /// `JpegImagePlugin` APP1 handling, which retains the payload starting at
    /// the `Exif\0\0` signature.
    fn extract_jpeg_exif(data: &[u8]) -> Option<Vec<u8>> {
        if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
            return None;
        }
        let mut offset = 2usize;
        while offset + 4 <= data.len() {
            if data[offset] != 0xFF {
                // Pillow's JpegImagePlugin._open skips non-marker header junk
                // before reading the next marker. Keep scanning so an APP1
                // Exif segment after that junk remains observable through
                // Image.getexif().
                offset += 1;
                continue;
            }
            let marker = data[offset + 1];
            // Standalone markers (RST0-7, TEM) and the SOI marker carry no
            // length field.
            if marker == 0xD8 || (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
                offset += 2;
                continue;
            }
            if marker == 0xD9 {
                return None;
            }
            // Pillow's JpegImagePlugin stops collecting header metadata at
            // SOS and hands the remainder to the entropy decoder. Do not
            // interpret entropy bytes (including later marker-like bytes) as
            // additional APP segments.
            if marker == 0xDA {
                return None;
            }
            let length = usize::from(u16::from_be_bytes([data[offset + 2], data[offset + 3]]));
            if length < 2 {
                return None;
            }
            let segment_end = offset + 2 + length;
            if segment_end > data.len() {
                return None;
            }
            if marker == 0xE1 {
                let payload = &data[offset + 4..segment_end];
                if payload.len() > 6 && payload.starts_with(b"Exif\x00\x00") {
                    return Some(payload.to_vec());
                }
                return None;
            }
            offset = segment_end;
        }
        None
    }

    /// Returns XMP metadata fields.
    ///
    /// TODO(pillow-rs#3ptb): parse retained XMP packets in Rust and honor the
    /// Python adapter's `strip_namespaces` option.
    // VERIFY: source=reviewed@2026-11-15; parity=pass@migration-parity-7c21795fe4c64b9fb62b5c0f747ef248; benchmark=n/a
    pub fn getxmp(&self) -> std::collections::HashMap<String, String> {
        std::collections::HashMap::new()
    }

    /// Returns Pillow's internal-image handle equivalent.
    ///
    /// Pure Rust core has no C `Imaging` pointer or capsule to expose, so this
    /// returns `None`. Binding crates may format that as a Pillow-compatible
    /// placeholder.
    pub fn getim(&self) -> Option<u64> {
        None
    }

    /// Returns the known image format name, if the image came from encoded input.
    pub fn format_name(&self) -> Option<String> {
        self.source_format()
            .map(|format| format.as_str().to_owned())
    }

    /// Replaces retained EXIF bytes after a metadata-only image operation.
    ///
    /// The operation is intentionally applied after loading so the lazy image
    /// representation remains the single source of truth for pixel and
    /// metadata state.
    pub(crate) fn with_exif_metadata(mut self, exif: Option<Vec<u8>>) -> Result<Self, PilError> {
        self.load()?;
        match &mut self {
            Image::Loaded(data) => data.exif = exif,
            Image::Paletted(data) => data.exif = exif,
            Image::Bytes { .. } | Image::Pipeline { .. } => {
                unreachable!("load must materialize EXIF metadata target")
            }
        }
        Ok(self)
    }
}

impl Image {
    /// Returns Pillow band names for the current image mode.
    ///
    /// # Errors
    ///
    /// Returns [`PilError`] when neither the retained mode metadata nor lazy
    /// image data is sufficient to determine the bands.
    pub fn getbands(&self) -> Result<Vec<String>, PilError> {
        // Pillow's Image.getbands -> ImagingCore.getbands derives names from
        // canonical mode metadata without touching pixel storage. The exact
        // mode identity preserves explicit tags and can read a decoder header
        // before pixel data is available.
        let mode = self.mode_identity()?;
        let bands: Vec<&str> = match mode {
            Mode::ImageCmyk8 => vec!["C", "M", "Y", "K"],
            Mode::ImageYCbCr8 => vec!["Y", "Cb", "Cr"],
            Mode::ImageHsv8 => vec!["H", "S", "V"],
            Mode::ImageLab8 => vec!["L", "A", "B"],
            Mode::ImagePaletteAlpha8 => vec!["P", "A"],
            Mode::ImageLaPremultiplied8 => vec!["L", "a"],
            Mode::ImageRgbPremultiplied8 => vec!["R", "G", "B", "a"],
            Mode::ImageRgbx8 => vec!["R", "G", "B", "X"],
            Mode::ImageI32 => vec!["I"],
            Mode::ImageF32 => vec!["F"],
            Mode::ImagePalette8 => vec!["P"],
            Mode::One => vec!["1"],
            // Pillow exposes all unsigned 16-bit luma variants as one logical
            // band named "I", regardless of their byte order.
            Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => vec!["I"],
            Mode::ImageLuma8 => vec!["L"],
            Mode::ImageLumaA8 => vec!["L", "A"],
            Mode::ImageRgb8 => vec!["R", "G", "B"],
            Mode::ImageRgba8 => vec!["R", "G", "B", "A"],
            _ => Vec::new(),
        };
        Ok(bands.into_iter().map(str::to_string).collect())
    }

    /// Returns image dimensions as `(width, height)` in pixels.
    ///
    /// # Errors
    ///
    /// Returns [`PilError`] when a lazy image must be decoded and decoding
    /// fails.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn size(&self) -> Result<(u32, u32), PilError> {
        match self {
            Image::Loaded(data) => return Ok(data.image.dimensions()),
            Image::Paletted(data) => return Ok(data.indices.dimensions()),
            Image::Bytes {
                info: Some(info), ..
            } => return Ok((info.width, info.height)),
            Image::Pipeline {
                source, ops, shape, ..
            } => {
                let planned = shape.get_or_init(|| {
                    let mut dimensions = source.size()?;
                    for op in ops.iter() {
                        let Some(next) = known_pipeline_op_dimensions(op, dimensions) else {
                            return Ok(None);
                        };
                        dimensions = next;
                    }
                    Ok(Some(dimensions))
                });
                if let Some(dimensions) = planned.as_ref().map_err(Clone::clone)? {
                    return Ok(*dimensions);
                }
            }
            _ => {}
        }
        let img = self.materialized_shared()?;
        Ok((img.width(), img.height()))
    }

    /// Returns dimensions available from headers, cached pixels, or a fully
    /// known pipeline without decoding an unknown lazy source.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=n/a
    pub(crate) fn known_size(&self) -> Option<(u32, u32)> {
        match self {
            Image::Loaded(data) => Some(data.image.dimensions()),
            Image::Paletted(data) => Some(data.indices.dimensions()),
            Image::Bytes {
                info, materialized, ..
            } => materialized
                .get()
                .and_then(|result| result.as_ref().ok())
                .map(|image| image.dimensions())
                .or_else(|| info.as_ref().map(|info| (info.width, info.height))),
            Image::Pipeline {
                source,
                ops,
                materialized,
                shape,
                ..
            } => {
                if let Some(image) = materialized.get().and_then(|result| result.as_ref().ok()) {
                    return Some(image.dimensions());
                }
                if let Some(Ok(Some(dimensions))) = shape.get() {
                    return Some(*dimensions);
                }
                let mut dimensions = source.known_size()?;
                for op in ops.iter() {
                    dimensions = known_pipeline_op_dimensions(op, dimensions)?;
                }
                Some(dimensions)
            }
        }
    }

    /// Returns a known exact raster identity without materializing pixels.
    ///
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(crate) fn known_mode_identity(&self) -> Option<Mode> {
        match self {
            Image::Loaded(data) => Some(data.image.mode()),
            Image::Paletted(data) => Some(data.indices.mode()),
            Image::Bytes {
                header_mode,
                materialized,
                ..
            } => Some(
                materialized
                    .get()
                    .and_then(|result| result.as_ref().ok())
                    .map(|image| image.mode())
                    .unwrap_or(*header_mode),
            ),
            Image::Pipeline {
                materialized, mode, ..
            } => materialized
                .get()
                .and_then(|result| result.as_ref().ok())
                .map(|image| image.mode())
                .or_else(|| cached_pipeline_mode(mode)),
        }
    }

    /// Returns this image's exact raster mode identity.
    ///
    /// Encoded inputs are decoded only when neither their header nor a planned
    /// pipeline can provide the identity. Host-facing Pillow spellings remain
    /// available through [`Image::mode`].
    ///
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub fn mode_identity(&self) -> Result<Mode, PilError> {
        if let Some(mode) = self.known_mode_identity() {
            return Ok(mode);
        }
        if let Image::Pipeline {
            source, ops, mode, ..
        } = self
        {
            let planned = mode.get_or_init(|| {
                let mut current = if let Some(mode) = source.known_mode_identity() {
                    mode
                } else {
                    source.mode_identity()?
                };
                for op in ops.iter() {
                    let Some(next) = known_pipeline_op_mode_with_expansion(
                        op,
                        current,
                        source.palette_expansion_mode(current),
                    ) else {
                        return Ok(PipelineModeState::Planned(None));
                    };
                    current = next;
                }
                Ok(PipelineModeState::Planned(Some(current)))
            });
            match planned.as_ref().map_err(Clone::clone)? {
                PipelineModeState::Declared(mode) | PipelineModeState::Planned(Some(mode)) => {
                    return Ok(*mode);
                }
                PipelineModeState::Planned(None) => {}
            }
        }
        // TODO(pillow-rs#3ptb): freeze focused CPU parity for the remaining
        // materialization boundaries: resolve an upstream Planned(None) before
        // this node; preserve fallback for palette-dependent P operations when
        // no palette gives a known expansion identity; and let rejected raw
        // descriptors without a declared output or PutData payloads absent
        // from ByPayload reach their existing execution errors. Verify mode
        // access, result identity, and error order together.
        Ok(self.materialized_shared()?.mode())
    }

    /// Returns the Pillow mode string for this image.
    ///
    /// Core-only mode identities without a Pillow spelling return `"unknown"`;
    /// use [`Image::mode_identity`] to inspect the exact Rust mode.
    ///
    /// # Errors
    ///
    /// Returns [`PilError`] when lazy data must be materialized to determine
    /// the mode and that materialization fails.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub fn mode(&self) -> Result<String, PilError> {
        let mode = self.mode_identity()?;
        Ok(super::mode_boundary::pillow_mode_name(mode)
            .unwrap_or("unknown")
            .to_owned())
    }

    /// Returns the mode after the caller has already materialized this image.
    ///
    /// The fallible [`Image::mode`] method must decode lazy inputs when no
    /// header mode is available. Once a concrete buffer is in hand, that
    /// operation cannot fail; keeping this path infallible also makes it clear
    /// that mode selection does not trigger a second decode. The materialized
    /// [`DynamicImage`] variant is the mode authority, including for pipelines.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=n/a
    pub(crate) fn mode_from_materialized(image: &DynamicImage) -> Mode {
        image.mode()
    }
}
