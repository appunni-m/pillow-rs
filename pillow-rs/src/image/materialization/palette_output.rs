//! Lazy palette-target Convert output and palette propagation.

use std::sync::Arc;

use crate::compute::PreparedExecution;
use crate::error::PilError;
use crate::image::{Image, PipelinePaletteOutput};
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, Mode};

/// Merge copies the first band's palette, including an empty indexed table.
// VERIFY: source=reviewed@2027-01-02/merge-indexed-palette; parity=pending; benchmark=pending
pub(in crate::image) fn indexed_merge_palette(
    source: &Image,
    op: &PipelineOp,
) -> Option<(
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<crate::image::PaletteData>,
    bool,
)> {
    if !matches!(
        op,
        PipelineOp::Merge {
            mode: Mode::ImagePalette8 | Mode::ImagePaletteAlpha8,
            ..
        }
    ) {
        return None;
    }
    let alpha = source.palette_alpha().unwrap_or_default();
    let data = source
        .palette_data()
        .cloned()
        .unwrap_or_else(|| crate::image::PaletteData::from_alpha(&alpha));
    Some((
        Some(source.palette().unwrap_or_default()),
        Some(alpha),
        Some(data),
        true,
    ))
}

// TODO(pillow-rs#3ptb): freeze direct lazy P/PA output, palette, wrapper
// metadata, CPU architecture/fallback receipts, and fallible result Arc
// ownership in the parity matrix.
// VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
pub(super) fn evaluate_palette_target_convert(
    source: &Image,
    image: &DynamicImage,
    ops: &[PipelineOp],
    prepared: &PreparedExecution,
    palette: Option<&[u8]>,
    palette_alpha: Option<&[u8]>,
    palette_data: Option<&crate::image::PaletteData>,
) -> Result<Option<(Arc<DynamicImage>, PipelinePaletteOutput)>, PilError> {
    let [
        PipelineOp::Convert {
            mode: target @ (Mode::ImagePalette8 | Mode::ImagePaletteAlpha8),
            matrix: None,
            ..
        },
    ] = ops
    else {
        return Ok(None);
    };

    let resolved_palette = palette.or_else(|| source.palette_rgb_bytes());
    let wrapper_palette_alpha = if let Some(alpha) = palette_alpha {
        Some(crate::image::try_copy_palette_slice(alpha)?)
    } else {
        source.try_palette_alpha()?
    };
    let resolved_alpha_owned = if image.mode() == Mode::ImagePalette8 {
        Some(crate::ops::convert::palette_alpha_for_lazy_convert(source)?.unwrap_or_default())
    } else {
        None
    };
    let resolved_alpha = resolved_alpha_owned
        .as_deref()
        .or(wrapper_palette_alpha.as_deref())
        .unwrap_or_default();
    let inputs = crate::compute::registry::support::OperationInputs {
        image,
        palette: crate::compute::registry::support::PaletteInput {
            rgb: resolved_palette,
            alpha: resolved_alpha,
            data: palette_data.or_else(|| source.palette_data()),
        },
    };
    let output =
        crate::compute::execute_prepared_cpu_arch_convert_output(prepared, &ops[0], inputs)?;
    let wrapper_metadata = output.wrapper_metadata.ok_or_else(|| {
        PilError::InternalError("palette-target Convert omitted its wrapper metadata policy".into())
    })?;
    let (output_palette, output_palette_alpha) = if matches!(
        wrapper_metadata,
        crate::compute::pool_cpu::ops::color::ops::ConvertWrapperMetadata::PreserveSourceLoaded
    ) {
        (
            resolved_palette
                .map(crate::image::try_copy_palette_slice)
                .transpose()?,
            wrapper_palette_alpha,
        )
    } else {
        (output.palette, output.palette_alpha)
    };
    let output_palette_data = if matches!(
        wrapper_metadata,
        crate::compute::pool_cpu::ops::color::ops::ConvertWrapperMetadata::PreserveSourceLoaded
    ) || (image.mode() == Mode::ImagePalette8
        && *target == Mode::ImagePaletteAlpha8)
    {
        if let Some(palette_data) = palette_data.or_else(|| source.palette_data()) {
            Some(crate::image::try_clone_palette_data(palette_data)?)
        } else {
            None
        }
    } else {
        output_palette.as_ref().map(|_| {
            crate::image::PaletteData::from_alpha(
                output_palette_alpha.as_deref().unwrap_or_default(),
            )
        })
    };
    Ok(Some((
        Arc::new(output.image),
        PipelinePaletteOutput {
            mode: *target,
            palette: output_palette,
            palette_alpha: output_palette_alpha,
            palette_data: output_palette_data,
            wrapper_metadata,
        },
    )))
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(super) fn retain_preserved_palette_metadata(
    source: &Image,
    result: &DynamicImage,
    palette: Option<&[u8]>,
    palette_alpha: Option<&[u8]>,
    palette_data: Option<&crate::image::PaletteData>,
    preserves_palette: bool,
) -> Result<Option<PipelinePaletteOutput>, PilError> {
    if !preserves_palette
        || !matches!(
            result.mode(),
            Mode::ImagePalette8 | Mode::ImagePaletteAlpha8
        )
    {
        return Ok(None);
    }
    let output_palette = if let Some(palette) = palette {
        Some(crate::image::try_copy_palette_slice(palette)?)
    } else {
        source.try_palette()?
    };
    let output_palette_alpha = if let Some(alpha) = palette_alpha {
        Some(crate::image::try_copy_palette_slice(alpha)?)
    } else {
        source.try_palette_alpha()?
    };
    let output_palette_data =
        if let Some(palette_data) = palette_data.or_else(|| source.palette_data()) {
            Some(crate::image::try_clone_palette_data(palette_data)?)
        } else {
            output_palette.as_ref().map(|_| {
                crate::image::PaletteData::from_alpha(
                    output_palette_alpha.as_deref().unwrap_or_default(),
                )
            })
        };
    let missing_required_palette = result.mode() == Mode::ImagePalette8 && output_palette.is_none();
    if missing_required_palette || (output_palette.is_none() && output_palette_alpha.is_none()) {
        return Ok(None);
    }
    Ok(Some(PipelinePaletteOutput {
        mode: result.mode(),
        palette: output_palette,
        palette_alpha: output_palette_alpha,
        palette_data: output_palette_data,
        wrapper_metadata:
            crate::compute::pool_cpu::ops::color::ops::ConvertWrapperMetadata::PreserveSource,
    }))
}
