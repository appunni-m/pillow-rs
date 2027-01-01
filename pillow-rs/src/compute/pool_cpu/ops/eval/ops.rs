//! Eval operation contract and exact-mode prepared strategy composition.
//!
//! TODO(pillow-rs#3ptb): expand parity across each exact byte mode, supported
//! architecture, LUT shape, and native-row tail after the CPU source review.
//! Pillow's Point loops write only declared bands into clean output storage;
//! PreparedEval restores the resulting zero values for omitted physical lanes.
//! TODO(pillow-rs#3ptb): move the archived Rayon row path to the later
//! `pool_parallel` owner; do not move its scheduling into this CPU family.
//! TODO(pillow-rs#3ptb): rebuild the L/P-to-One and I-to-L cases, including
//! I32 AVX-512F clamp, LUT-edge, 15/16/17-sample, and fallback routes; run their
//! public-call benchmark guards after Stage 5 source closure.
//! TODO(pillow-rs#3ptb): regenerate and run the fixed-F, I-to-L, and target-band
//! Point length/order cases added to the parity input builder; the active input
//! manifest has not been rebuilt yet.
//! Pillow 13.0 treats an unrecognized `Image.point` mode string as omitted for
//! the output mode; the PyO3 adapter's no-target route preserves that result.
use crate::compute::ExecutionContext;
use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OperationInputs, OperationSupport, OutputModeRule,
    PaletteKnowledge, RejectionKind, RequestFacts, StrategyInputs, StrategySelection,
};
use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, Mode};

/// Direct scalar point support exposed beside the byte-LUT Eval contract.
pub(crate) use super::helpers::scalar_point::SUPPORT as SCALAR_POINT_SUPPORT;

const POINT_FLOAT_ERROR: &str = "point operation not supported for this mode";
const POINT_MODE_OUTPUT_ERROR: &str = "point operation not supported for this mode";

// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
fn classify_float_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::one::ops::FLOAT_LUT_SUPPORT,
        Mode::ImageLuma8 => super::luma8::ops::FLOAT_LUT_SUPPORT,
        Mode::ImagePalette8 => super::palette8::ops::FLOAT_LUT_SUPPORT,
        Mode::ImageLumaA8
        | Mode::ImageLaPremultiplied8
        | Mode::ImagePaletteAlpha8
        | Mode::ImageRgb8
        | Mode::ImageRgba8
        | Mode::ImageRgbPremultiplied8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
        | Mode::ImageYCbCr8
        | Mode::ImageLab8
        | Mode::ImageHsv8
        | Mode::ImageI32
        | Mode::ImageF32
        | Mode::ImageI16
        | Mode::ImageI16L
        | Mode::ImageI16B
        | Mode::ImageI16N
        | Mode::ImageLumaA16
        | Mode::ImageRgb16
        | Mode::ImageRgba16
        | Mode::ImageRgb32F
        | Mode::ImageRgba32F => ModeSupport::Rejected {
            mode,
            reason: POINT_FLOAT_ERROR,
            kind: RejectionKind::ValueError,
        },
    }
}

/// Exact source-mode contract for Pillow's byte-sample to F point LUT.
pub(crate) static POINT_FLOAT_SUPPORT: OperationSupport = OperationSupport::new(
    OperationId::PointFloat,
    super::helpers::strategy::FLOAT_LUT_INPUTS,
    classify_float_mode,
);

// VERIFY: source=reviewed@2027-01-01/point-one-declaration; parity=pending; benchmark=pending
fn classify_point_mode_output(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::helpers::point_gray_output::support(Mode::One, Mode::ImageLuma8)
            .expect("One Point output strategy must be declared"),
        Mode::ImageLuma8 => super::luma8::ops::POINT_ONE_SUPPORT,
        Mode::ImagePalette8 => super::palette8::ops::POINT_ONE_SUPPORT,
        Mode::ImageI32 => super::i32::ops::SUPPORT,
        Mode::ImageLumaA8
        | Mode::ImageLaPremultiplied8
        | Mode::ImagePaletteAlpha8
        | Mode::ImageRgb8
        | Mode::ImageRgba8
        | Mode::ImageRgbPremultiplied8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
        | Mode::ImageYCbCr8
        | Mode::ImageLab8
        | Mode::ImageHsv8
        | Mode::ImageF32
        | Mode::ImageI16
        | Mode::ImageI16L
        | Mode::ImageI16B
        | Mode::ImageI16N
        | Mode::ImageLumaA16
        | Mode::ImageRgb16
        | Mode::ImageRgba16
        | Mode::ImageRgb32F
        | Mode::ImageRgba32F => ModeSupport::Rejected {
            mode,
            reason: POINT_MODE_OUTPUT_ERROR,
            kind: RejectionKind::ValueError,
        },
    }
}

const POINT_MODE_OUTPUT_INPUTS: &[InputContract] = &[InputContract::PointModeOutputLutEntries];

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=n/a
pub(crate) fn execute_point_i32_output(
    image: &DynamicImage,
    lut: &[i32],
    ctx: &ExecutionContext,
) -> Result<(DynamicImage, StrategySelection), PilError> {
    match image {
        DynamicImage::One(input)
        | DynamicImage::ImageLuma8(input)
        | DynamicImage::ImagePalette8(input) => {
            super::helpers::point_gray_output::execute_i32(input, lut, image.mode(), ctx)
        }
        _ => Err(PilError::ValueError(POINT_MODE_OUTPUT_ERROR.into())),
    }
}

// VERIFY: source=reviewed@2027-01-01/point-review; parity=pending; benchmark=pending
fn point_mode_target(source: Mode, target: Mode) -> Option<ModeSupport> {
    match (source, target) {
        (Mode::ImageLuma8, Mode::One) => Some(super::luma8::ops::POINT_ONE_SUPPORT),
        (Mode::ImageLuma8, Mode::ImageRgb8) => Some(super::luma8::ops::POINT_RGB_SUPPORT),
        (Mode::ImagePalette8, Mode::One) => Some(super::palette8::ops::POINT_ONE_SUPPORT),
        (Mode::ImageI32, Mode::ImageLuma8) => Some(super::i32::ops::SUPPORT),
        _ => super::helpers::point_gray_output::support(source, target),
    }
}

/// Pillow-compatible single-band and integer output-mode routes.
pub(crate) static POINT_MODE_OUTPUT_SUPPORT: OperationSupport = OperationSupport::new(
    OperationId::PointModeOutput,
    POINT_MODE_OUTPUT_INPUTS,
    classify_point_mode_output,
)
.with_mode_targets(point_mode_target);

// VERIFY: source=reviewed@2027-01-01/point-lut-preflight; parity=pending; benchmark=n/a
pub(crate) fn validate_point_mode_lut(
    source: Mode,
    target: Mode,
    entries: usize,
) -> Result<(), PilError> {
    let input = StrategyInputs {
        width: 0,
        height: 0,
        byte_len: None,
        palette: PaletteKnowledge::Unknown,
        request: RequestFacts::Unspecified,
    }
    .with_point_mode_output_lut(source, target, entries);
    POINT_MODE_OUTPUT_SUPPORT.validate_inputs(input)
}

// VERIFY: source=reviewed@2027-01-01/point-lut-preflight; parity=pending; benchmark=pending
pub(crate) fn execute_point_mode_output(
    image: &DynamicImage,
    target: Mode,
    lut: &[u8],
    ctx: &ExecutionContext,
) -> Result<(DynamicImage, StrategySelection), PilError> {
    let source = image.mode();
    validate_point_mode_lut(source, target, lut.len())?;
    let support = POINT_MODE_OUTPUT_SUPPORT
        .mode_support_for_target(source, target)
        .unwrap_or_else(|| POINT_MODE_OUTPUT_SUPPORT.for_mode(source));
    match support {
        ModeSupport::Supported {
            output: OutputModeRule::Fixed(expected),
            ..
        } if target == expected => (),
        ModeSupport::Supported { .. } => {
            return Err(PilError::ValueError(POINT_MODE_OUTPUT_ERROR.into()));
        }
        ModeSupport::Rejected { reason, kind, .. } => return Err(kind.into_error(reason)),
    }

    match (image, source, target) {
        (DynamicImage::ImageLuma8(input), Mode::ImageLuma8, Mode::One) => {
            let strategy = super::luma8::ops::prepare_point_one(input, lut, ctx)?;
            let selection = *strategy.selection();
            Ok((super::luma8::ops::execute_point_one(strategy)?, selection))
        }
        (DynamicImage::ImageLuma8(input), Mode::ImageLuma8, Mode::ImageRgb8) => {
            super::luma8::ops::execute_point_rgb(input, lut, ctx)
        }
        (DynamicImage::ImagePalette8(input), Mode::ImagePalette8, Mode::One) => {
            let strategy = super::palette8::ops::prepare_point_one(input, lut, ctx)?;
            let selection = *strategy.selection();
            Ok((
                super::palette8::ops::execute_point_one(strategy)?,
                selection,
            ))
        }
        (DynamicImage::ImageI32(input), Mode::ImageI32, Mode::ImageLuma8) => {
            super::i32::ops::execute(super::i32::ops::prepare(input, lut, ctx)?, ctx)
        }
        (
            DynamicImage::One(input)
            | DynamicImage::ImageLuma8(input)
            | DynamicImage::ImagePalette8(input),
            _,
            _,
        ) => {
            let support = super::helpers::point_gray_output::support(source, target)
                .ok_or_else(|| PilError::InternalError("missing Point gray strategy".into()))?;
            super::helpers::point_gray_output::execute(input, support, target, lut, ctx)
        }
        _ => Err(PilError::InternalError(
            "PointModeOutput source variant did not match its declared strategy".into(),
        )),
    }
}

macro_rules! declare_eval_modes {
    ($($mode:ident => $module:ident),+ $(,)?) => {
        pub(crate) enum PreparedEval<'a> {
            $($mode(super::$module::ops::Strategy<'a>),)+
        }

        // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
        fn classify_mode(mode: Mode) -> ModeSupport {
            match mode {
                $(Mode::$mode => super::$module::ops::SUPPORT,)+
                Mode::ImageI32 | Mode::ImageF32 | Mode::ImageI16 | Mode::ImageI16L
                | Mode::ImageI16B | Mode::ImageI16N | Mode::ImageLumaA16 | Mode::ImageRgb16
                | Mode::ImageRgba16 | Mode::ImageRgb32F | Mode::ImageRgba32F => rejected(mode),
            }
        }


        // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
        fn prepare_image<'a>(
            image: &'a DynamicImage,
            lut: &'a [u8],
            ctx: &ExecutionContext,
        ) -> Result<PreparedEval<'a>, PilError> {
            match image {
                $(DynamicImage::$mode(input) => super::$module::ops::prepare(input, lut, ctx)
                    .map(PreparedEval::$mode),)+
                DynamicImage::ImageI32(_) | DynamicImage::ImageF32(_)
                | DynamicImage::ImageI16(_) | DynamicImage::ImageI16L(_)
                | DynamicImage::ImageI16B(_) | DynamicImage::ImageI16N(_)
                | DynamicImage::ImageLumaA16(_) | DynamicImage::ImageRgb16(_)
                | DynamicImage::ImageRgba16(_) | DynamicImage::ImageRgb32F(_)
                | DynamicImage::ImageRgba32F(_) => Err(eval_mode_error()),
            }
        }

        impl PreparedEval<'_> {
            // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
            pub(crate) fn selection(&self) -> &StrategySelection {
                match self {
                    $(Self::$mode(strategy) => strategy.selection(),)+
                }
            }

            // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
            pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
                let mut output = match self {
                    $(Self::$mode(strategy) => super::$module::ops::execute(strategy)?,)+
                };
                super::helpers::lut::initialize_point_hidden_lanes(&mut output)?;
                Ok(output)
            }
        }
    };
}

declare_eval_modes! {
    One => one,
    ImageLuma8 => luma8,
    ImageLumaA8 => luma_a8,
    ImageLaPremultiplied8 => la_premultiplied8,
    ImagePalette8 => palette8,
    ImagePaletteAlpha8 => palette_alpha8,
    ImageRgb8 => rgb8,
    ImageRgba8 => rgba8,
    ImageRgbPremultiplied8 => rgb_premultiplied8,
    ImageRgbx8 => rgbx8,
    ImageCmyk8 => cmyk8,
    ImageYCbCr8 => ycbcr8,
    ImageLab8 => lab8,
    ImageHsv8 => hsv8,
}

const MODE_ERROR: &str = "point operation not supported for this mode";

// VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
fn rejected(mode: Mode) -> ModeSupport {
    ModeSupport::Rejected {
        mode,
        reason: MODE_ERROR,
        kind: RejectionKind::ValueError,
    }
}

/// Complete support contract for the mode-preserving byte-LUT operation.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) static SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::Eval, &[], classify_mode);

// VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
fn eval_mode_error() -> PilError {
    RejectionKind::ValueError.into_error(MODE_ERROR)
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    image: &'a DynamicImage,
    lut: &'a [u8],
    ctx: &ExecutionContext,
) -> Result<PreparedEval<'a>, PilError> {
    prepare_image(image, lut, ctx)
}

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
pub(crate) fn prepare_pipeline<'a>(
    input: OperationInputs<'a>,
    op: &'a PipelineOp,
    ctx: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::Eval { lut } = op else {
        return Err(PilError::ValueError("expected Eval op".into()));
    };
    let strategy = prepare(input.image, lut, ctx)?;
    Ok(crate::compute::registry::PreparedOperation::from_eval(
        strategy,
    ))
}

/// Applies the declared source-mode float-LUT strategy and retains F output mode.
// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
pub(crate) fn validate_float_lut_length(lut: &[f64]) -> Result<(), PilError> {
    // Mode F has one output band, regardless of the source image's mode.
    let expected = 256;
    if lut.len() != expected {
        return Err(PilError::ValueError("wrong number of lut entries".into()));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
pub(crate) fn execute_float(
    image: &DynamicImage,
    mode: Mode,
    lut: &[f64],
    ctx: &ExecutionContext,
) -> Result<(DynamicImage, StrategySelection), PilError> {
    validate_float_lut_length(lut)?;
    if image.mode() != mode {
        return Err(PilError::InternalError(
            "point float source mode did not match its DynamicImage variant".into(),
        ));
    }
    let (result, selection) = match (image, mode) {
        (DynamicImage::One(input), Mode::One) => {
            super::one::ops::execute_float_lut(input, lut, ctx)?
        }
        (DynamicImage::ImageLuma8(input), Mode::ImageLuma8) => {
            super::luma8::ops::execute_float_lut(input, lut, ctx)?
        }
        (DynamicImage::ImagePalette8(input), Mode::ImagePalette8) => {
            super::palette8::ops::execute_float_lut(input, lut, ctx)?
        }
        (_, _) => return Err(RejectionKind::ValueError.into_error(POINT_FLOAT_ERROR)),
    };
    if result.mode() != Mode::ImageF32 {
        return Err(PilError::InternalError(
            "point float strategy did not produce ImageF32".into(),
        ));
    }
    Ok((result, selection))
}
