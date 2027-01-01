use std::sync::Arc;

use super::input::ConvertInputPlan;

use crate::compute::Backend;
use crate::compute::CpuExecutionRoute;
use crate::compute::registry::support::{OperationInputs, PaletteInput};
use crate::error::PilError;
use crate::image::{Image, LoadedData, PipelineOps};
use crate::raster::{DynamicImage, Mode};

impl ConvertInputPlan {
    /// Reports whether Pillow compares the palette with ADAPTIVE after creating
    /// an ordinary indexed output. Quantized and transparent returns bypass it.
    // VERIFY: source=reviewed@2027-01-01/convert-palette-comparison; parity=pending; benchmark=n/a
    pub const fn compares_output_palette(&self) -> bool {
        matches!(
            self,
            Self::Convert {
                target_mode: Mode::ImagePalette8 | Mode::ImagePaletteAlpha8,
                ..
            }
        )
    }
}

/// Per-entry alpha table Pillow applies when converting a palette image to an
/// alpha band: a single transparent index becomes 0 with everything else 255,
/// a PNG `tRNS` table is used verbatim.
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(super) fn palette_alpha_for_convert(img: &Image) -> Result<Option<Vec<u8>>, PilError> {
    if let Some(transparency) = img.try_pending_palette_transparency()? {
        return match transparency {
            crate::image::PaletteTransparency::Index(index) => {
                let mut table = crate::image::try_palette_buffer(256)?;
                table.resize(256, 255);
                table[usize::from(index)] = 0;
                Ok(Some(table))
            }
            crate::image::PaletteTransparency::Table(alpha) => Ok(Some(alpha)),
        };
    }
    // `putpalette(..., rawmode="RGBA")` stores attached alpha on the
    // committed palette rather than in pending `info["transparency"]`.
    // Pillow's P->PA conversion consumes both representations.
    Ok(img.try_palette_alpha()?.filter(|alpha| !alpha.is_empty()))
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
pub(super) fn convert_prepared_palette(
    image: &Image,
    source_mode: Mode,
    target: Mode,
    dither: Option<&str>,
    context_override: Option<crate::compute::ExecutionContext>,
    route_override: Option<CpuExecutionRoute>,
) -> Result<Image, PilError> {
    let is_scalar_source = matches!(source_mode, Mode::ImageI32 | Mode::ImageF32);
    let should_parse_dither =
        !(source_mode == Mode::ImagePaletteAlpha8 && target == Mode::ImagePalette8);
    let source_normalizes_before_palette = is_scalar_source
        || (target == Mode::ImagePalette8
            && matches!(
                source_mode,
                Mode::ImageCmyk8 | Mode::ImageHsv8 | Mode::ImageYCbCr8
            ));
    let parse_before_materialize = should_parse_dither
        && (target == Mode::ImagePaletteAlpha8 || !source_normalizes_before_palette);
    let mut prepared_dither = if parse_before_materialize {
        super::input::parse_dither(dither)?
    } else {
        None
    };
    let (source, mut operation_receipts) = image.materialized_shared_for_ops_with_receipts()?;
    if should_parse_dither && !parse_before_materialize {
        // Scalar I/F and nonstandard-to-P conversions normalized their source
        // before parsing dither; retain that validation order in the prepared route.
        prepared_dither = super::input::parse_dither(dither)?;
    }
    let source_palette = if matches!(source_mode, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8) {
        image.try_palette()?
    } else {
        None
    };
    let palette_alpha = match source_mode {
        Mode::ImagePalette8 => palette_alpha_for_convert(image)?.unwrap_or_default(),
        Mode::ImagePaletteAlpha8 => image.try_palette_alpha()?.unwrap_or_default(),
        _ => Vec::new(),
    };
    let input = OperationInputs {
        image: source.as_ref(),
        palette: PaletteInput {
            rgb: source_palette.as_deref(),
            alpha: &palette_alpha,
            data: image.palette_data(),
        },
    };
    let operation = crate::pipeline::PipelineOp::Convert {
        mode: target,
        matrix: None,
        dither: prepared_dither,
    };
    let (selected_backend, routed_context) = match route_override {
        Some(route) => (route.requested_backend(), route.context()),
        None => image.cpu_arch_execution_route()?,
    };
    let context = context_override.unwrap_or(routed_context);
    let fallback_reason = (selected_backend == Some(Backend::Gpu)).then(|| {
        format!(
            "Convert palette metadata is produced by the CPU wrapper route; used CPU {:?}",
            context.architecture()
        )
    });
    let mut palette_output = None;
    let raster = crate::compute::execute_eager_cpu_arch_image_operation_with_context_and_receipts(
        "Convert",
        source.as_ref(),
        context,
        selected_backend,
        fallback_reason,
        &mut operation_receipts,
        |context| {
            let prepared = crate::compute::registry::prepare_cpu(&operation, input, context)?;
            let selection = *prepared.selection();
            let output = prepared.execute_convert_output()?;
            palette_output = Some((
                output.palette,
                output.palette_alpha,
                output.wrapper_metadata,
            ));
            Ok((output.image, selection))
        },
    )?;
    let (palette, palette_alpha, wrapper_metadata) = palette_output.ok_or_else(|| {
        PilError::InternalError("prepared palette conversion omitted its result metadata".into())
    })?;
    let wrapper_metadata = wrapper_metadata.ok_or_else(|| {
        PilError::InternalError(
            "prepared palette conversion omitted wrapper metadata policy".into(),
        )
    })?;
    let output = wrap_prepared_palette(
        image,
        target,
        raster,
        palette,
        palette_alpha,
        wrapper_metadata,
    )?;
    Ok(with_prepared_palette_route(
        output,
        image,
        route_override,
        context,
    ))
}

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
fn with_prepared_palette_route(
    output: Image,
    source: &Image,
    route: Option<CpuExecutionRoute>,
    context: crate::compute::ExecutionContext,
) -> Image {
    let backend = route
        .map(CpuExecutionRoute::child_backend)
        .or_else(|| source.backend());
    match backend {
        Some(backend) => output.with_backend_and_execution_context(Some(backend), context),
        None => output.with_execution_context(context),
    }
}

// TODO(pillow-rs#3ptb): palette conversion wraps raster results and lazy P
// sources in infallible Arc control blocks.
// VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
fn wrap_prepared_palette(
    image: &Image,
    target: Mode,
    raster: DynamicImage,
    palette: Option<Vec<u8>>,
    palette_alpha: Option<Vec<u8>>,
    metadata: crate::compute::pool_cpu::ops::color::ops::ConvertWrapperMetadata,
) -> Result<Image, PilError> {
    let (source_format, info, exif) = match metadata {
        crate::compute::pool_cpu::ops::color::ops::ConvertWrapperMetadata::PreserveSource
        | crate::compute::pool_cpu::ops::color::ops::ConvertWrapperMetadata::PreserveSourceLoaded => {
            (
                image.source_format(),
                image.image_info(),
                image.exif_metadata(),
            )
        }
        crate::compute::pool_cpu::ops::color::ops::ConvertWrapperMetadata::ExifOnly => {
            (None, None, image.exif_metadata())
        }
        crate::compute::pool_cpu::ops::color::ops::ConvertWrapperMetadata::Drop => {
            (None, None, None)
        }
    };
    let source_preserves_palette_data = image.known_mode_identity() == Some(Mode::ImagePalette8);
    match target {
        Mode::ImagePalette8 => {
            if matches!(
                metadata,
                crate::compute::pool_cpu::ops::color::ops::ConvertWrapperMetadata::PreserveSourceLoaded
            ) {
                return Ok(Image::Loaded(LoadedData {
                    image: Arc::new(raster),
                    known_zero_fill: false,
                    palette: image.try_palette()?,
                    palette_data: image.palette_data().cloned(),
                    palette_alpha: image.palette_alpha(),
                    source_format,
                    info,
                    exif,
                    compatibility_icc_profile: image.compatibility_icc_profile_shared(),
                }));
            }
            let palette = palette.ok_or_else(|| {
                PilError::InternalError("prepared P conversion omitted RGB entries".into())
            })?;
            let palette_data = Some(crate::image::PaletteData::from_alpha(
                palette_alpha.as_deref().unwrap_or_default(),
            ));
            let source = LoadedData {
                image: Arc::new(raster),
                known_zero_fill: false,
                palette: None,
                palette_data: None,
                palette_alpha: None,
                source_format,
                info,
                exif,
                compatibility_icc_profile: None,
            };
            Ok(Image::Pipeline {
                source: Arc::new(Image::Loaded(source)),
                ops: PipelineOps::empty(),
                format: None,
                backend: None,
                palette: Some(palette),
                palette_alpha,
                palette_data,
                compatibility_icc_profile: image.compatibility_icc_profile_shared(),
                materialized: crate::image::materialization_cache(),
                shape: crate::image::pipeline_shape_cache(),
                mode: crate::image::pipeline_mode_cache_for(Some(Mode::ImagePalette8)),
            })
        }
        Mode::ImagePaletteAlpha8 => {
            let palette_data = palette.as_ref().map(|_| {
                if source_preserves_palette_data {
                    image.palette_data().cloned().unwrap_or_else(|| {
                        crate::image::PaletteData::from_alpha(
                            palette_alpha.as_deref().unwrap_or_default(),
                        )
                    })
                } else {
                    crate::image::PaletteData::from_alpha(
                        palette_alpha.as_deref().unwrap_or_default(),
                    )
                }
            });
            Ok(Image::Loaded(LoadedData {
                image: Arc::new(raster),
                known_zero_fill: false,
                palette,
                palette_data,
                palette_alpha,
                // Pillow Image._new creates a derived Image with format=None.
                source_format: None,
                info,
                exif,
                compatibility_icc_profile: image.compatibility_icc_profile_shared(),
            }))
        }
        _ => Err(PilError::InternalError(
            "prepared palette wrapper received a non-palette target".into(),
        )),
    }
}
