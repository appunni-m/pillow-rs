//! Color3DLut support declaration and prepared mode-strategy composition.
//!
//! TODO(pillow-rs#3ptb): expand parity over every declared source/target Mode,
//! channel count, and available Architecture, including the eight-pixel
//! Default fallback, native source/target combinations, and rejected LUT shapes.
//! Source comparison with the archived CPU/SIMD adapters is complete. The
//! public Image method enters this plan through the registry as its CPU
//! execution entry point.
//! TODO(pillow-rs#61zk): reconsider AVX-512F only if the prepared LUT gains a
//! vector-friendly gather layout; the current i16 table is gathered scalarly,
//! so a 16-lane leaf has no source-established advantage. Require exact
//! interpolation parity and complete-call measurements before adding it.
//! Pillow's three-channel LUT copies the fourth physical byte through for
//! compact targets. Default and architecture paths preserve it.

use crate::compute::{
    ExecutionContext,
    registry::support::{
        InputContract, ModeChannelCapacity, ModeSupport, OperationId, OperationInputs,
        OperationSupport, OutputModeRule, RejectionKind,
    },
};
use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, Mode};

const SOURCE_MODE_ERROR: &str = "image has wrong mode";
pub(crate) const TARGET_MODES: &[ModeChannelCapacity] = &[
    ModeChannelCapacity {
        mode: Mode::ImageRgb8,
        channels: 3,
    },
    ModeChannelCapacity {
        mode: Mode::ImageRgba8,
        channels: 4,
    },
    ModeChannelCapacity {
        mode: Mode::ImageCmyk8,
        channels: 4,
    },
    ModeChannelCapacity {
        mode: Mode::ImageRgbPremultiplied8,
        channels: 4,
    },
    ModeChannelCapacity {
        mode: Mode::ImageRgbx8,
        channels: 4,
    },
    ModeChannelCapacity {
        mode: Mode::ImageYCbCr8,
        channels: 3,
    },
    ModeChannelCapacity {
        mode: Mode::ImageLab8,
        channels: 3,
    },
    ModeChannelCapacity {
        mode: Mode::ImageHsv8,
        channels: 3,
    },
];
// Pillow admits a three-channel table into a four-channel target only when
// the source itself has four logical channels.
pub(super) const THREE_CHANNEL_SOURCE_INPUTS: [InputContract; 1] =
    [InputContract::Color3DLutTarget {
        targets: TARGET_MODES,
        three_channel_targets: &[
            Mode::ImageRgb8,
            Mode::ImageYCbCr8,
            Mode::ImageLab8,
            Mode::ImageHsv8,
        ],
    }];
pub(super) const FOUR_CHANNEL_SOURCE_INPUTS: [InputContract; 1] =
    [InputContract::Color3DLutTarget {
        targets: TARGET_MODES,
        three_channel_targets: &[
            Mode::ImageRgb8,
            Mode::ImageRgba8,
            Mode::ImageCmyk8,
            Mode::ImageRgbPremultiplied8,
            Mode::ImageRgbx8,
            Mode::ImageYCbCr8,
            Mode::ImageLab8,
            Mode::ImageHsv8,
        ],
    }];

pub(crate) type PreparedColor3DLut<'a> = super::helpers::strategy::Strategy<'a>;

#[derive(Clone, Copy)]
enum Color3DLutModeStrategy {
    Rgb8,
    Rgba8,
    RgbPremultiplied8,
    Rgbx8,
    Cmyk8,
    Ycbcr8,
    Lab8,
    Hsv8,
}

impl Color3DLutModeStrategy {
    // VERIFY: source=reviewed@2027-01-01/color3dlut-modes; parity=pending; benchmark=pending
    fn for_mode(mode: Mode) -> Option<Self> {
        match mode {
            Mode::ImageRgb8 => Some(Self::Rgb8),
            Mode::ImageRgba8 => Some(Self::Rgba8),
            Mode::ImageRgbPremultiplied8 => Some(Self::RgbPremultiplied8),
            Mode::ImageRgbx8 => Some(Self::Rgbx8),
            Mode::ImageCmyk8 => Some(Self::Cmyk8),
            Mode::ImageYCbCr8 => Some(Self::Ycbcr8),
            Mode::ImageLab8 => Some(Self::Lab8),
            Mode::ImageHsv8 => Some(Self::Hsv8),
            Mode::One
            | Mode::ImageLuma8
            | Mode::ImageLumaA8
            | Mode::ImageLaPremultiplied8
            | Mode::ImagePalette8
            | Mode::ImagePaletteAlpha8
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
            | Mode::ImageRgba32F => None,
        }
    }

    // VERIFY: source=reviewed@2027-01-01/color3dlut-support; parity=pending; benchmark=pending
    fn support(self) -> ModeSupport {
        match self {
            Self::Rgb8 => super::rgb8::ops::SUPPORT,
            Self::Rgba8 => super::rgba8::ops::SUPPORT,
            Self::RgbPremultiplied8 => super::rgb_premultiplied8::ops::SUPPORT,
            Self::Rgbx8 => super::rgbx8::ops::SUPPORT,
            Self::Cmyk8 => super::cmyk8::ops::SUPPORT,
            Self::Ycbcr8 => super::ycbcr8::ops::SUPPORT,
            Self::Lab8 => super::lab8::ops::SUPPORT,
            Self::Hsv8 => super::hsv8::ops::SUPPORT,
        }
    }

    // VERIFY: source=reviewed@2027-01-01/color3dlut-prepare; parity=pending; benchmark=pending
    fn prepare<'a>(
        self,
        image: &'a DynamicImage,
        size: (u32, u32, u32),
        table: &'a [f64],
        channels: u32,
        target_mode: Mode,
        ctx: &ExecutionContext,
    ) -> Result<PreparedColor3DLut<'a>, PilError> {
        match self {
            Self::Rgb8 => super::rgb8::ops::prepare(image, size, table, channels, target_mode, ctx),
            Self::Rgba8 => {
                super::rgba8::ops::prepare(image, size, table, channels, target_mode, ctx)
            }
            Self::RgbPremultiplied8 => super::rgb_premultiplied8::ops::prepare(
                image,
                size,
                table,
                channels,
                target_mode,
                ctx,
            ),
            Self::Rgbx8 => {
                super::rgbx8::ops::prepare(image, size, table, channels, target_mode, ctx)
            }
            Self::Cmyk8 => {
                super::cmyk8::ops::prepare(image, size, table, channels, target_mode, ctx)
            }
            Self::Ycbcr8 => {
                super::ycbcr8::ops::prepare(image, size, table, channels, target_mode, ctx)
            }
            Self::Lab8 => super::lab8::ops::prepare(image, size, table, channels, target_mode, ctx),
            Self::Hsv8 => super::hsv8::ops::prepare(image, size, table, channels, target_mode, ctx),
        }
    }
}

// VERIFY: source=reviewed@2027-01-01/color3dlut-classify; parity=pending; benchmark=pending
fn classify_mode(mode: Mode) -> ModeSupport {
    match Color3DLutModeStrategy::for_mode(mode) {
        Some(strategy) => strategy.support(),
        None => ModeSupport::Rejected {
            mode,
            reason: SOURCE_MODE_ERROR,
            kind: RejectionKind::ValueError,
        },
    }
}

pub(crate) static SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::Color3DLut, &[], classify_mode)
        .with_rejected_output(OutputModeRule::ByTargetMode);

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    mode: Mode,
    image: &'a DynamicImage,
    size: (u32, u32, u32),
    table: &'a [f64],
    channels: u32,
    target_mode: Mode,
    ctx: &ExecutionContext,
) -> Result<PreparedColor3DLut<'a>, PilError> {
    match Color3DLutModeStrategy::for_mode(mode) {
        Some(strategy) => strategy.prepare(image, size, table, channels, target_mode, ctx),
        None => match classify_mode(mode) {
            ModeSupport::Rejected { reason, kind, .. } => Err(kind.into_error(reason)),
            ModeSupport::Supported { .. } => {
                unreachable!("supported Color3DLut mode missed dispatch")
            }
        },
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn prepare_pipeline<'a>(
    input: OperationInputs<'a>,
    op: &'a PipelineOp,
    ctx: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::Color3DLut {
        size,
        table,
        channels,
        source_mode,
        target_mode,
    } = op
    else {
        return Err(PilError::ValueError("expected Color3DLut op".into()));
    };
    let mode = input.mode();
    if *source_mode != mode {
        return Err(PilError::InternalError(
            "Color3DLut source mode did not match the materialized image".into(),
        ));
    }
    let plan = prepare(
        mode,
        input.image,
        *size,
        table,
        *channels,
        *target_mode,
        ctx,
    )?;
    Ok(crate::compute::registry::PreparedOperation::from_color3dlut(plan))
}
