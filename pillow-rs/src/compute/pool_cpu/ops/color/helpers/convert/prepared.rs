//! Prepared Convert execution and typed child-strategy selection.

use crate::compute::{
    ExecutionContext,
    registry::support::{
        OperationInputs, OperationRouteOutcome, StrategySelection, SupportAssessment,
    },
};
use crate::error::PilError;
use crate::pipeline::{DitherMethod, PipelineOp};
use crate::raster::{DynamicImage, Mode};

use super::super::super as color_ops;
use super::super::super::ops::{CONVERT_SUPPORT, MATRIX_SUPPORT};

/// Raster output plus wrapper-owned palette data for eager palette conversion.
pub(crate) struct PreparedConvertOutput {
    pub(crate) image: DynamicImage,
    pub(crate) palette: Option<Vec<u8>>,
    pub(crate) palette_alpha: Option<Vec<u8>>,
    pub(crate) wrapper_metadata: Option<ConvertWrapperMetadata>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum ConvertWrapperMetadata {
    PreserveSource,
    PreserveSourceLoaded,
    ExifOnly,
    Drop,
}

impl PreparedConvertOutput {
    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    fn raster(image: DynamicImage) -> Self {
        Self {
            image,
            palette: None,
            palette_alpha: None,
            wrapper_metadata: None,
        }
    }
}

pub(crate) struct Prepared<'a> {
    input: OperationInputs<'a>,
    target: Mode,
    matrix: Option<&'a [f64]>,
    dither: Option<DitherMethod>,
    selection: StrategySelection,
}

impl Prepared<'_> {
    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    pub(crate) fn selection(&self) -> &StrategySelection {
        &self.selection
    }

    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    pub(crate) fn composed_selections(&self) -> &[StrategySelection] {
        &[]
    }

    // VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
        let source_mode = self.selection.implementation.mode;
        let identity = self.matrix.is_none() && source_mode == self.target;
        if matches!(self.target, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8)
            && self.target != source_mode
        {
            // The raster-only registry result cannot carry wrapper palette
            // state. Image-facing P/PA conversion uses execute_with_output.
            return Err(PilError::NotImplementedError(
                "palette-target Convert requires the Image wrapper output boundary".into(),
            ));
        }
        let output = self.execute_with_output()?;
        if !identity
            && (output.palette.is_some()
                || output.palette_alpha.is_some()
                || output.wrapper_metadata.is_some())
        {
            return Err(PilError::InternalError(
                "palette-target Convert requires the Image wrapper output boundary".into(),
            ));
        }
        Ok(output.image)
    }

    // VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
    pub(crate) fn execute_with_output(self) -> Result<PreparedConvertOutput, PilError> {
        if self.matrix.is_none() && self.selection.implementation.mode == self.target {
            return self.identity_output();
        }
        if let Some(matrix) = self.matrix {
            return super::matrix::convert_with_matrix(self.input.image, self.target, matrix)
                .map(PreparedConvertOutput::raster);
        }
        if self.target == Mode::One {
            return self.execute_binary().map(PreparedConvertOutput::raster);
        }
        if matches!(self.target, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8) {
            return self.execute_palette_target();
        }
        Self::execute_mode(self.input, self.target, self.selection)
            .map(PreparedConvertOutput::raster)
    }

    // VERIFY: source=reviewed@2026-12-11; allocation=fallible; parity=pending; benchmark=pending
    fn identity_output(self) -> Result<PreparedConvertOutput, PilError> {
        let target = self.target;
        let input = self.input;
        let image = input.image.try_clone_owned()?;
        // NO_PILLOW_SUPPORT: this same-mode identity also admits the five
        // internal high-depth raster identities as a native core extension.
        let (palette, palette_alpha, wrapper_metadata) = match target {
            Mode::ImagePalette8 => (
                None,
                None,
                Some(ConvertWrapperMetadata::PreserveSourceLoaded),
            ),
            Mode::ImagePaletteAlpha8 => {
                let palette = input
                    .palette
                    .rgb
                    .map(crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes)
                    .transpose()?;
                let palette_alpha = if input.palette.alpha.is_empty() {
                    None
                } else {
                    Some(
                        crate::compute::pool_cpu::helpers::bytes::vector_copy::try_copy_bytes(
                            input.palette.alpha,
                        )?,
                    )
                };
                (
                    palette,
                    palette_alpha,
                    Some(ConvertWrapperMetadata::PreserveSource),
                )
            }
            _ => (None, None, None),
        };
        Ok(PreparedConvertOutput {
            image,
            palette,
            palette_alpha,
            wrapper_metadata,
        })
    }

    // VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
    fn execute_palette_target(self) -> Result<PreparedConvertOutput, PilError> {
        let input = self.input;
        let target = self.target;
        let dither = self.dither;
        let selection = self.selection;
        match input.image {
            DynamicImage::One(source) => {
                color_ops::one::ops::execute_palette_target(source, target, selection)
            }
            DynamicImage::ImageLuma8(source) => {
                color_ops::luma8::convert::execute_palette_target(source, target, selection)
            }
            DynamicImage::ImageLumaA8(source) => {
                color_ops::luma_a8::ops::execute_palette_target(source, target, selection)
            }
            DynamicImage::ImagePalette8(source) => {
                color_ops::palette8::convert::execute_palette_target(
                    source,
                    input.palette,
                    target,
                    selection,
                )
            }
            DynamicImage::ImagePaletteAlpha8(source) => {
                color_ops::palette_alpha8::ops::execute_palette_target(source, target, selection)
            }
            DynamicImage::ImageRgb8(source) => {
                color_ops::rgb8::convert::execute_palette_target(source, target, dither, selection)
            }
            DynamicImage::ImageRgba8(source) => {
                color_ops::rgba8::convert::execute_palette_target(source, target, selection)
            }
            DynamicImage::ImageRgbPremultiplied8(source) => {
                color_ops::rgb_premultiplied8::ops::execute_palette_target(
                    source, target, dither, selection,
                )
            }
            DynamicImage::ImageRgbx8(source) => {
                color_ops::rgbx8::convert::execute_palette_target(source, target, dither, selection)
            }
            DynamicImage::ImageCmyk8(source) => {
                color_ops::cmyk8::ops::execute_palette_target(source, target, dither, selection)
            }
            DynamicImage::ImageYCbCr8(source) => {
                color_ops::ycbcr8::ops::execute_palette_target(source, target, dither, selection)
            }
            DynamicImage::ImageHsv8(source) => {
                color_ops::hsv8::ops::execute_palette_target(source, target, dither, selection)
            }
            DynamicImage::ImageLab8(source) => {
                color_ops::lab8::ops::execute_palette_target(source, target, dither, selection)
            }
            DynamicImage::ImageI32(source) => {
                color_ops::i32::ops::execute_palette_target(source, target, selection)
            }
            DynamicImage::ImageF32(source) => {
                color_ops::f32::ops::execute_palette_target(source, target, selection)
            }
            DynamicImage::ImageI16(source) => {
                color_ops::i16::ops::execute_palette_target(source, target, selection)
            }
            DynamicImage::ImageI16L(source) => {
                color_ops::i16l::ops::execute_palette_target(source, target, selection)
            }
            DynamicImage::ImageI16B(source) => {
                color_ops::i16b::ops::execute_palette_target(source, target, selection)
            }
            DynamicImage::ImageI16N(source) => {
                color_ops::i16n::ops::execute_palette_target(source, target, selection)
            }
            DynamicImage::ImageLumaA16(source) => {
                color_ops::luma_a16::ops::execute_palette_target(source, target, dither, selection)
            }
            DynamicImage::ImageRgb16(source) => {
                color_ops::rgb16::ops::execute_palette_target(source, target, dither, selection)
            }
            DynamicImage::ImageRgba16(source) => {
                color_ops::rgba16::ops::execute_palette_target(source, target, dither, selection)
            }
            DynamicImage::ImageRgb32F(source) => {
                color_ops::rgb32f::ops::execute_palette_target(source, target, dither, selection)
            }
            DynamicImage::ImageRgba32F(source) => {
                color_ops::rgba32f::ops::execute_palette_target(source, target, dither, selection)
            }
            DynamicImage::ImageLaPremultiplied8(_) => Err(PilError::InternalError(
                "Convert selected a rejected La palette target strategy".into(),
            )),
        }
    }

    #[allow(
        unsafe_code,
        reason = "the retained strategy selection proves the architecture-specific Convert preconditions"
    )]
    // VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
    fn execute_mode(
        input: OperationInputs<'_>,
        target: Mode,
        selection: StrategySelection,
    ) -> Result<DynamicImage, PilError> {
        match input.image {
            DynamicImage::One(source) => {
                return color_ops::one::ops::execute(source, target, selection);
            }
            DynamicImage::ImageLuma8(source) => {
                return color_ops::luma8::convert::execute(source, target, selection);
            }
            DynamicImage::ImageLumaA8(source) => {
                return color_ops::luma_a8::ops::execute(source, target, selection);
            }
            DynamicImage::ImageRgb8(source) => {
                // SAFETY: prepare retained the exact source, target, and
                // context used to select this declared mode strategy.
                return unsafe { color_ops::rgb8::convert::execute(source, target, selection) };
            }
            DynamicImage::ImageRgba8(source) => {
                // SAFETY: `prepare` computed this selection from the same
                // source mode, target, and injected context retained here.
                return unsafe { color_ops::rgba8::convert::execute(source, target, selection) };
            }
            DynamicImage::ImageRgbPremultiplied8(source) => {
                return color_ops::rgb_premultiplied8::ops::execute(source, target, selection);
            }
            DynamicImage::ImageRgbx8(source) => {
                // SAFETY: prepare selected this strategy from the RGBX
                // contract using the same source, target, and context retained here.
                return unsafe { color_ops::rgbx8::convert::execute(source, target, selection) };
            }
            DynamicImage::ImageI32(source) => {
                return color_ops::i32::ops::execute(source, target, selection);
            }
            DynamicImage::ImageF32(source) => {
                return color_ops::f32::ops::execute(source, target, selection);
            }
            DynamicImage::ImageI16(source) => {
                return color_ops::i16::ops::execute(source, target, selection);
            }
            DynamicImage::ImageI16L(source) => {
                return color_ops::i16l::ops::execute(source, target, selection);
            }
            DynamicImage::ImageI16B(source) => {
                return color_ops::i16b::ops::execute(source, target, selection);
            }
            DynamicImage::ImageI16N(source) => {
                return color_ops::i16n::ops::execute(source, target, selection);
            }
            DynamicImage::ImageLaPremultiplied8(source) => {
                return color_ops::la_premultiplied8::ops::execute(source, target, selection);
            }
            DynamicImage::ImageCmyk8(source) => {
                // SAFETY: prepare selected this strategy from the CMYK
                // contract using the same source, target, and context retained here.
                return unsafe { color_ops::cmyk8::ops::execute(source, target, selection) };
            }
            DynamicImage::ImageYCbCr8(source) => {
                return color_ops::ycbcr8::ops::execute(source, target, selection);
            }
            DynamicImage::ImageHsv8(source) => {
                // SAFETY: preparation selected this exact HSV strategy using
                // the retained source, target, and injected CPU capabilities.
                return unsafe { color_ops::hsv8::ops::execute(source, target, selection) };
            }
            DynamicImage::ImagePalette8(source) => {
                return color_ops::palette8::convert::execute(
                    source,
                    input.palette,
                    target,
                    selection,
                );
            }
            DynamicImage::ImagePaletteAlpha8(source) => {
                return color_ops::palette_alpha8::ops::execute(
                    source,
                    input.palette,
                    target,
                    selection,
                );
            }
            DynamicImage::ImageLab8(source) => {
                return color_ops::lab8::ops::execute(source, target, selection);
            }
            DynamicImage::ImageLumaA16(source) => {
                return color_ops::luma_a16::ops::execute(source, target, selection);
            }
            DynamicImage::ImageRgb16(source) => {
                return color_ops::rgb16::ops::execute(source, target, selection);
            }
            DynamicImage::ImageRgba16(source) => {
                return color_ops::rgba16::ops::execute(source, target, selection);
            }
            DynamicImage::ImageRgb32F(source) => {
                return color_ops::rgb32f::ops::execute(source, target, selection);
            }
            DynamicImage::ImageRgba32F(source) => {
                return color_ops::rgba32f::ops::execute(source, target, selection);
            }
        }
    }

    // VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
    fn execute_binary(self) -> Result<DynamicImage, PilError> {
        let image = self.input.image;
        let palette = self.input.palette;
        let dither = self.dither;
        let selection = self.selection;
        match image {
            DynamicImage::One(source) => {
                color_ops::one::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageLuma8(source) => {
                color_ops::luma8::convert::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageLumaA8(source) => {
                color_ops::luma_a8::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageLaPremultiplied8(_) => Err(PilError::ValueError(
                "conversion from La to L not supported".into(),
            )),
            DynamicImage::ImagePalette8(source) => color_ops::palette8::convert::execute_binary(
                source,
                palette,
                dither.as_ref(),
                selection,
            ),
            DynamicImage::ImagePaletteAlpha8(source) => {
                color_ops::palette_alpha8::ops::execute_binary(
                    source,
                    palette,
                    dither.as_ref(),
                    selection,
                )
            }
            DynamicImage::ImageRgb8(source) => {
                color_ops::rgb8::convert::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageRgba8(source) => {
                color_ops::rgba8::convert::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageRgbPremultiplied8(source) => {
                color_ops::rgb_premultiplied8::ops::execute_binary(
                    source,
                    dither.as_ref(),
                    selection,
                )
            }
            DynamicImage::ImageRgbx8(source) => {
                color_ops::rgbx8::convert::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageCmyk8(source) => {
                color_ops::cmyk8::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageYCbCr8(source) => {
                color_ops::ycbcr8::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageLab8(source) => {
                color_ops::lab8::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageHsv8(source) => {
                color_ops::hsv8::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageI32(source) => {
                color_ops::i32::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageF32(source) => {
                color_ops::f32::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageI16(source) => {
                color_ops::i16::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageI16L(source) => {
                color_ops::i16l::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageI16B(source) => {
                color_ops::i16b::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageI16N(source) => {
                color_ops::i16n::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageLumaA16(source) => {
                color_ops::luma_a16::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageRgb16(source) => {
                color_ops::rgb16::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageRgba16(source) => {
                color_ops::rgba16::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageRgb32F(source) => {
                color_ops::rgb32f::ops::execute_binary(source, dither.as_ref(), selection)
            }
            DynamicImage::ImageRgba32F(source) => {
                color_ops::rgba32f::ops::execute_binary(source, dither.as_ref(), selection)
            }
        }
    }
}

// VERIFY: source=reviewed@2027-01-02/convert-public-guard; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    input: OperationInputs<'a>,
    target: Mode,
    dither: Option<DitherMethod>,
    ctx: &ExecutionContext,
) -> Result<Prepared<'a>, PilError> {
    let source_mode = input.mode();
    if let Some(composition) = CONVERT_SUPPORT.target_composition_for(source_mode, target) {
        // Public wrapper guards can reject a route that still has a native
        // typed core strategy. Only reject here when that strategy is absent.
        if let OperationRouteOutcome::Rejects { reason, kind, .. } = composition.outcome
            && composition
                .prepared_support
                .scope_for_target(target)
                .is_none()
        {
            return Err(kind.into_error(reason));
        }
    }
    let support = CONVERT_SUPPORT.for_mode(source_mode);
    let no_dither = dither
        .as_ref()
        .is_some_and(|method| matches!(method, DitherMethod::None));
    let assessment = support.assess(
        ctx,
        input
            .facts()
            .with_convert_target_and_no_dither(target, no_dither),
    )?;
    let selection = match assessment {
        SupportAssessment::Ready(selection) => selection,
        SupportAssessment::Rejected { reason, kind, .. } => return Err(kind.into_error(reason)),
        SupportAssessment::Deferred { .. } => {
            return Err(PilError::InternalError(
                "Convert target support remained unresolved after typed admission".into(),
            ));
        }
    };
    Ok(Prepared {
        input,
        target,
        matrix: None,
        dither,
        selection,
    })
}

// VERIFY: source=reviewed@2026-12-13; matrix=source-reconciled; parity=pending; benchmark=pending
pub(crate) fn prepare_matrix<'a>(
    input: OperationInputs<'a>,
    target: Mode,
    matrix: &'a [f64],
    ctx: &ExecutionContext,
) -> Result<Prepared<'a>, PilError> {
    let source_mode = input.mode();
    let support = MATRIX_SUPPORT.for_mode(source_mode);
    let assessment =
        support.assess(ctx, input.facts().with_convert_matrix(target, matrix.len()))?;
    let selection = match assessment {
        SupportAssessment::Ready(selection) => selection,
        SupportAssessment::Rejected { reason, kind, .. } => return Err(kind.into_error(reason)),
        SupportAssessment::Deferred { .. } => {
            return Err(PilError::InternalError(
                "matrix Convert strategy required unresolved input facts".into(),
            ));
        }
    };
    Ok(Prepared {
        input,
        target,
        matrix: Some(matrix),
        dither: None,
        selection,
    })
}

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn prepare_pipeline<'a>(
    input: OperationInputs<'a>,
    op: &'a PipelineOp,
    ctx: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::Convert {
        mode,
        matrix,
        dither,
    } = op
    else {
        return Err(PilError::ValueError("expected Convert op".into()));
    };
    // Image-facing cross-mode P/PA conversion consumes this selected plan via
    // `execute_convert_output`, which carries the wrapper palette sidecar.
    // Generic raster-only execution rejects this output before running pixels.
    if let Some(matrix) = matrix {
        return prepare_matrix(input, *mode, matrix, ctx)
            .map(crate::compute::registry::PreparedOperation::from_convert);
    }
    prepare(input, *mode, dither.clone(), ctx)
        .map(crate::compute::registry::PreparedOperation::from_convert)
}
