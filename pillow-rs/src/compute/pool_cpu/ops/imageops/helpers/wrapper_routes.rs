//! Wrapper-composition routes shared by ImageOps operations.

use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OperationModeRoute, OperationRouteOutcome,
    OperationRouteStage, OutputModeRule, RejectionKind, SupportScope,
};
use crate::raster::Mode;

pub(crate) const IMAGEOPS_INVERT_CHILDREN: &[OperationId] = &[OperationId::Eval];
pub(crate) const IMAGEOPS_LUT_CHILDREN: &[OperationId] = &[OperationId::Eval];
// Colorize supplies the prepared L-mode contract; the public path uses Convert
// and the separate LUT stage after validation.
pub(crate) const IMAGEOPS_COLORIZE_CHILDREN: &[OperationId] = &[
    OperationId::Convert,
    OperationId::ImageOpsColorizeLut,
    OperationId::Colorize,
];
const IMAGEOPS_COLORIZE_PATH: &[OperationId] =
    &[OperationId::Convert, OperationId::ImageOpsColorizeLut];
pub(crate) const IMAGEOPS_COLORIZE_LUT_CHILDREN: &[OperationId] = &[OperationId::Eval];
const IMAGEOPS_PALETTE_LUT_INPUTS: &[InputContract] = &[InputContract::PaletteMetadata];

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn scope_for_wrapper_mode(mode: Mode) -> SupportScope {
    if mode.is_pillow_mode() {
        SupportScope::Pillow
    } else {
        SupportScope::CoreOnly {
            reason: "this internal raster identity has no Pillow ImageOps route",
        }
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn imageops_lut_mode_support(mode: Mode) -> Option<ModeSupport> {
    match mode {
        Mode::ImageLuma8 | Mode::ImageRgb8 => {
            let support = OperationId::Eval.support().for_mode(mode);
            let scope = match support {
                ModeSupport::Supported { scope, .. } => scope,
                ModeSupport::Rejected { .. } => return Some(support),
            };
            Some(match support {
                ModeSupport::Supported {
                    default,
                    architectures,
                    output,
                    inputs,
                    value_result,
                    ..
                } => ModeSupport::Supported {
                    scope,
                    default,
                    architectures,
                    output,
                    inputs,
                    value_result,
                },
                rejected => rejected,
            })
        }
        Mode::One
        | Mode::ImageLumaA8
        | Mode::ImageLaPremultiplied8
        | Mode::ImagePalette8
        | Mode::ImagePaletteAlpha8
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
        | Mode::ImageRgba32F => None,
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn imageops_lut_wrapper_rejection(mode: Mode) -> Option<(&'static str, RejectionKind)> {
    match mode {
        Mode::ImagePalette8 => Some((
            "mode P support coming soon",
            RejectionKind::NotImplementedError,
        )),
        Mode::One
        | Mode::ImageLuma8
        | Mode::ImageLumaA8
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
        | Mode::ImageRgba32F => None,
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn classify_imageops_lut_route(mode: Mode) -> OperationModeRoute {
    let support_scope = scope_for_wrapper_mode(mode);
    let (support, operations, scope, outcome) =
        match (
            imageops_lut_wrapper_rejection(mode),
            imageops_lut_mode_support(mode),
        ) {
            (Some((reason, kind)), _) => (
                ModeSupport::Rejected { mode, reason, kind },
                &[][..],
                support_scope,
                OperationRouteOutcome::Rejects {
                    stage: OperationRouteStage::WrapperGuard,
                    reason,
                    kind,
                },
            ),
            (None, Some(support @ ModeSupport::Supported { scope, .. })) => (
                support,
                IMAGEOPS_LUT_CHILDREN,
                scope,
                OperationRouteOutcome::Produces,
            ),
            (None, Some(support @ ModeSupport::Rejected { reason, kind, .. })) => (
                support,
                IMAGEOPS_LUT_CHILDREN,
                support_scope,
                OperationRouteOutcome::Rejects {
                    stage: OperationRouteStage::ChildAdmission,
                    reason,
                    kind,
                },
            ),
            (None, None) => {
                let reason = crate::compute::pool_cpu::ops::imageops::helpers::strategy::
                unsupported_mode_reason(mode);
                let kind = RejectionKind::OsError;
                (
                    ModeSupport::Rejected { mode, reason, kind },
                    &[][..],
                    support_scope,
                    OperationRouteOutcome::Rejects {
                        stage: OperationRouteStage::WrapperGuard,
                        reason,
                        kind,
                    },
                )
            }
        };
    OperationModeRoute::ComposedFallback {
        mode,
        intermediate_mode: None,
        scope,
        operations,
        output: OutputModeRule::Preserve,
        outcome,
        prepared_support: support,
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn classify_imageops_palette_lut_route(
    mode: Mode,
    operation: OperationId,
) -> Option<OperationModeRoute> {
    (mode == Mode::ImagePalette8).then(|| OperationModeRoute::ComposedFallback {
        mode,
        intermediate_mode: None,
        scope: SupportScope::Pillow,
        operations: &[],
        output: OutputModeRule::Preserve,
        outcome: OperationRouteOutcome::Produces,
        prepared_support: ModeSupport::serial(operation, mode, IMAGEOPS_PALETTE_LUT_INPUTS),
    })
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn classify_imageops_invert_route(mode: Mode) -> OperationModeRoute {
    if let Some(route) = classify_imageops_palette_lut_route(mode, OperationId::ImageOpsInvert) {
        return route;
    }
    let child_support = OperationId::Eval.support().for_mode(mode);
    let wrapper_rejection = match mode {
        Mode::ImageLumaA8 => Some(("not supported for mode LA", RejectionKind::OsError)),
        Mode::ImageLaPremultiplied8 => Some(("not supported for mode La", RejectionKind::OsError)),
        Mode::ImagePaletteAlpha8 => Some(("not supported for mode PA", RejectionKind::OsError)),
        Mode::ImageRgba8 => Some(("not supported for mode RGBA", RejectionKind::OsError)),
        Mode::ImageRgbPremultiplied8 => {
            Some(("not supported for mode RGBa", RejectionKind::OsError))
        }
        Mode::ImageRgbx8 => Some(("not supported for mode RGBX", RejectionKind::OsError)),
        Mode::ImageCmyk8 => Some(("not supported for mode CMYK", RejectionKind::OsError)),
        Mode::ImageYCbCr8 => Some(("not supported for mode YCbCr", RejectionKind::OsError)),
        Mode::ImageLab8 => Some(("not supported for mode LAB", RejectionKind::OsError)),
        Mode::ImageHsv8 => Some(("not supported for mode HSV", RejectionKind::OsError)),
        Mode::ImageI32 => Some(("not supported for mode I", RejectionKind::OsError)),
        Mode::ImageF32 => Some(("not supported for mode F", RejectionKind::OsError)),
        Mode::ImageI16 => Some(("not supported for mode I;16", RejectionKind::OsError)),
        Mode::ImageI16L => Some(("not supported for mode I;16L", RejectionKind::OsError)),
        Mode::ImageI16B => Some(("not supported for mode I;16B", RejectionKind::OsError)),
        Mode::ImageI16N => Some(("not supported for mode I;16N", RejectionKind::OsError)),
        Mode::ImageLumaA16
        | Mode::ImageRgb16
        | Mode::ImageRgba16
        | Mode::ImageRgb32F
        | Mode::ImageRgba32F => Some((
            "ImageOps.invert is not implemented for this internal mode",
            RejectionKind::NotImplementedError,
        )),
        Mode::One | Mode::ImageLuma8 | Mode::ImagePalette8 | Mode::ImageRgb8 => None,
    };
    let scope = match (wrapper_rejection, child_support) {
        (Some(_), _) if mode.is_pillow_mode() => SupportScope::Pillow,
        (_, ModeSupport::Supported { scope, .. }) => scope,
        (_, ModeSupport::Rejected { .. }) if mode.is_pillow_mode() => SupportScope::Pillow,
        _ => scope_for_wrapper_mode(mode),
    };
    let (support, operations, outcome) = match wrapper_rejection {
        Some((reason, kind)) => (
            ModeSupport::Rejected { mode, reason, kind },
            &[][..],
            OperationRouteOutcome::Rejects {
                stage: OperationRouteStage::WrapperGuard,
                reason,
                kind,
            },
        ),
        None => match child_support {
            ModeSupport::Supported { .. } => (
                child_support,
                IMAGEOPS_INVERT_CHILDREN,
                OperationRouteOutcome::Produces,
            ),
            ModeSupport::Rejected { reason, kind, .. } => (
                child_support,
                IMAGEOPS_INVERT_CHILDREN,
                OperationRouteOutcome::Rejects {
                    stage: OperationRouteStage::ChildAdmission,
                    reason,
                    kind,
                },
            ),
        },
    };
    OperationModeRoute::ComposedFallback {
        mode,
        intermediate_mode: None,
        scope,
        operations,
        output: OutputModeRule::Preserve,
        outcome,
        prepared_support: support,
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn classify_imageops_posterize_route(mode: Mode) -> OperationModeRoute {
    classify_imageops_palette_lut_route(mode, OperationId::ImageOpsPosterize)
        .unwrap_or_else(|| classify_imageops_lut_route(mode))
}

// VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
pub(crate) fn classify_imageops_solarize_route(mode: Mode) -> OperationModeRoute {
    classify_imageops_palette_lut_route(mode, OperationId::ImageOpsSolarize)
        .unwrap_or_else(|| classify_imageops_lut_route(mode))
}

// VERIFY: source=reviewed@2027-01-02/colorize-child-contract; parity=pending; benchmark=pending
pub(crate) fn classify_imageops_colorize_route(mode: Mode) -> OperationModeRoute {
    let scope = scope_for_wrapper_mode(mode);
    match mode {
        Mode::ImageLuma8 => OperationModeRoute::ComposedFallback {
            mode,
            intermediate_mode: Some(Mode::ImageRgb8),
            scope,
            operations: IMAGEOPS_COLORIZE_PATH,
            output: OutputModeRule::Fixed(Mode::ImageRgb8),
            outcome: OperationRouteOutcome::Produces,
            prepared_support: OperationId::Colorize.support().for_mode(mode),
        },
        Mode::One
        | Mode::ImageLumaA8
        | Mode::ImageLaPremultiplied8
        | Mode::ImagePalette8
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
        | Mode::ImageRgba32F => {
            let reason = "mode must be L";
            let kind = RejectionKind::ValueError;
            OperationModeRoute::ComposedFallback {
                mode,
                intermediate_mode: None,
                scope,
                operations: &[],
                output: OutputModeRule::Fixed(Mode::ImageRgb8),
                outcome: OperationRouteOutcome::Rejects {
                    stage: OperationRouteStage::WrapperGuard,
                    reason,
                    kind,
                },
                prepared_support: ModeSupport::Rejected { mode, reason, kind },
            }
        }
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn classify_imageops_colorize_lut_route(mode: Mode) -> OperationModeRoute {
    let scope = scope_for_wrapper_mode(mode);
    let (support, operations, outcome) =
        match mode {
            Mode::ImageLuma8 | Mode::ImageRgb8 => (
                OperationId::Eval.support().for_mode(mode),
                IMAGEOPS_COLORIZE_LUT_CHILDREN,
                OperationRouteOutcome::Produces,
            ),
            Mode::ImagePalette8 => {
                let reason = "mode P support coming soon";
                let kind = RejectionKind::NotImplementedError;
                (
                    ModeSupport::Rejected { mode, reason, kind },
                    &[][..],
                    OperationRouteOutcome::Rejects {
                        stage: OperationRouteStage::WrapperGuard,
                        reason,
                        kind,
                    },
                )
            }
            Mode::One
            | Mode::ImageLumaA8
            | Mode::ImageLaPremultiplied8
            | Mode::ImagePaletteAlpha8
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
            | Mode::ImageRgba32F => {
                let reason = crate::compute::pool_cpu::ops::imageops::helpers::strategy::
                unsupported_mode_reason(mode);
                let kind = RejectionKind::OsError;
                (
                    ModeSupport::Rejected { mode, reason, kind },
                    &[][..],
                    OperationRouteOutcome::Rejects {
                        stage: OperationRouteStage::WrapperGuard,
                        reason,
                        kind,
                    },
                )
            }
        };
    OperationModeRoute::ComposedFallback {
        mode,
        intermediate_mode: None,
        scope,
        operations,
        output: OutputModeRule::Preserve,
        outcome,
        prepared_support: support,
    }
}
