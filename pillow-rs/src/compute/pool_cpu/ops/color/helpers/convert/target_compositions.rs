//! Wrapper-owned Convert target compositions declared beside typed support.

use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OperationModeTransition, OperationRouteOutcome,
    OperationRouteStage, OperationTargetComposition, OperationTargetCompositionKind,
    OperationTransitionSource, OutputModeRule, RejectionKind, RequestFacts, SupportScope,
};
use crate::raster::Mode;

use super::super::super::ops::classify_mode;

const TO_P: &[OperationModeTransition] = &[OperationModeTransition {
    operation: OperationId::Convert,
    source: OperationTransitionSource::Input,
    target: Mode::ImagePalette8,
}];
const TO_PA: &[OperationModeTransition] = &[OperationModeTransition {
    operation: OperationId::Convert,
    source: OperationTransitionSource::Input,
    target: Mode::ImagePaletteAlpha8,
}];
const TO_ADAPTIVE_QUANTIZE: &[OperationModeTransition] = &[OperationModeTransition {
    operation: OperationId::Quantize,
    source: OperationTransitionSource::Input,
    target: Mode::ImagePalette8,
}];
const RGBA_TO_PA: &[OperationModeTransition] = &[
    OperationModeTransition {
        operation: OperationId::GetChannel,
        source: OperationTransitionSource::Input,
        target: Mode::ImageLuma8,
    },
    OperationModeTransition {
        operation: OperationId::Convert,
        source: OperationTransitionSource::Input,
        target: Mode::ImageRgb8,
    },
    OperationModeTransition {
        operation: OperationId::Quantize,
        source: OperationTransitionSource::Previous,
        target: Mode::ImagePalette8,
    },
    OperationModeTransition {
        operation: OperationId::Merge,
        source: OperationTransitionSource::Previous,
        target: Mode::ImagePaletteAlpha8,
    },
];
const TO_LAB_DIRECT: &[OperationModeTransition] = &[OperationModeTransition {
    operation: OperationId::ConvertLab,
    source: OperationTransitionSource::Input,
    target: Mode::ImageLab8,
}];
const TO_LAB_VIA_RGBA: &[OperationModeTransition] = &[
    OperationModeTransition {
        operation: OperationId::Convert,
        source: OperationTransitionSource::Input,
        target: Mode::ImageRgba8,
    },
    OperationModeTransition {
        operation: OperationId::ConvertLab,
        source: OperationTransitionSource::Previous,
        target: Mode::ImageLab8,
    },
];
const TO_LAB_PALETTE: &[OperationModeTransition] = &[OperationModeTransition {
    operation: OperationId::Convert,
    source: OperationTransitionSource::Input,
    target: Mode::ImageLab8,
}];

// VERIFY: source=reviewed@2027-01-02/convert-composition-audit; parity=pending; benchmark=pending
pub(crate) fn classify_target_composition(
    source: Mode,
    target: Mode,
    request: RequestFacts,
) -> Option<OperationTargetComposition> {
    if let RequestFacts::ConvertTarget {
        target_mode,
        adaptive_palette,
        ..
    } = request
    {
        if target_mode != target {
            return None;
        }
        // Pillow ignores the palette option for both RGBA palette destinations.
        if source == Mode::ImageRgba8 && target == Mode::ImagePalette8 {
            return classify_adaptive_quantize_composition(source, target);
        }
        if source == Mode::ImageRgba8 && target == Mode::ImagePaletteAlpha8 {
            return classify_palette_composition(source, target, classify_mode(source));
        }
        if adaptive_palette {
            if target == Mode::ImagePalette8 && source != target {
                return classify_adaptive_quantize_composition(source, target);
            }
            return None;
        }
    }
    let prepared_support = classify_mode(source);
    if source == Mode::ImageLaPremultiplied8
        && !matches!(target, Mode::ImageLaPremultiplied8 | Mode::ImageLumaA8)
        && (target == Mode::ImageLab8 || prepared_support.scope_for_target(target).is_none())
    {
        // Pillow's public LAB conversion first attempts La-to-L, which rejects.
        // The separate typed core Convert-to-LAB extension remains available.
        return Some(classify_convert_guard(source, target, prepared_support));
    }
    if source != Mode::ImageLab8 && target == Mode::ImageLab8 {
        let scope = prepared_support.scope_for_target(target)?;
        let transitions = match source {
            Mode::ImagePalette8 | Mode::ImagePaletteAlpha8 => TO_LAB_PALETTE,
            Mode::ImageRgb8 | Mode::ImageRgba8 | Mode::ImageRgbx8 => TO_LAB_DIRECT,
            _ => TO_LAB_VIA_RGBA,
        };
        return Some(OperationTargetComposition {
            source_mode: source,
            target_mode: target,
            kind: OperationTargetCompositionKind::ConvertLab,
            scope,
            transitions,
            output: OutputModeRule::ByTargetMode,
            outcome: OperationRouteOutcome::Produces,
            prepared_support,
        });
    }
    if source != target && matches!(target, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8) {
        return classify_palette_composition(source, target, prepared_support);
    }
    if is_premultiplied_target(target) {
        return classify_premultiplied_composition(source, target, prepared_support);
    }
    None
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn classify_adaptive_quantize_composition(
    source: Mode,
    target: Mode,
) -> Option<OperationTargetComposition> {
    let prepared_support = OperationId::Quantize.support().for_mode(source);
    let scope = prepared_support.scope()?;
    Some(OperationTargetComposition {
        source_mode: source,
        target_mode: target,
        kind: OperationTargetCompositionKind::ConvertAdaptiveQuantize,
        scope,
        transitions: TO_ADAPTIVE_QUANTIZE,
        output: OutputModeRule::ByTargetMode,
        outcome: OperationRouteOutcome::Produces,
        prepared_support,
    })
}

// VERIFY: source=pending; parity=pending; benchmark=pending
fn classify_palette_composition(
    source: Mode,
    target: Mode,
    prepared_support: ModeSupport,
) -> Option<OperationTargetComposition> {
    let scope = prepared_support.scope_for_target(target)?;
    Some(OperationTargetComposition {
        source_mode: source,
        target_mode: target,
        kind: OperationTargetCompositionKind::ConvertPalette,
        scope,
        transitions: if source == Mode::ImageRgba8 && target == Mode::ImagePaletteAlpha8 {
            RGBA_TO_PA
        } else if target == Mode::ImagePalette8 {
            TO_P
        } else {
            TO_PA
        },
        output: OutputModeRule::ByTargetMode,
        outcome: OperationRouteOutcome::Produces,
        prepared_support,
    })
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn classify_convert_guard(
    source: Mode,
    target: Mode,
    prepared_support: ModeSupport,
) -> OperationTargetComposition {
    rejected_target_composition(
        source,
        target,
        OperationTargetCompositionKind::ConvertGuard,
        prepared_support.scope().unwrap_or(SupportScope::Pillow),
        prepared_support,
        OperationRouteStage::WrapperGuard,
        "conversion from La to L not supported",
        RejectionKind::ValueError,
    )
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn classify_premultiplied_composition(
    source: Mode,
    target: Mode,
    prepared_support: ModeSupport,
) -> Option<OperationTargetComposition> {
    let source_scope = prepared_support.scope().unwrap_or(SupportScope::Pillow);
    if source == Mode::ImagePalette8 {
        return Some(rejected_target_composition(
            source,
            target,
            OperationTargetCompositionKind::ConvertPremultiplied,
            source_scope,
            prepared_support,
            OperationRouteStage::WrapperGuard,
            "conversion not supported",
            RejectionKind::ValueError,
        ));
    }
    if prepared_support.scope_for_target(target).is_some() {
        return None;
    }
    if rejects_luma_to_premultiplied(source) {
        let reason = if target == Mode::ImageLaPremultiplied8 {
            "conversion from L to La not supported"
        } else {
            "conversion from L to RGBa not supported"
        };
        return Some(rejected_target_composition(
            source,
            target,
            OperationTargetCompositionKind::ConvertPremultiplied,
            source_scope,
            prepared_support,
            OperationRouteStage::WrapperGuard,
            reason,
            RejectionKind::ValueError,
        ));
    }
    let (reason, kind) = target_rejection(prepared_support, target)
        .unwrap_or(("image has wrong mode", RejectionKind::ValueError));
    Some(rejected_target_composition(
        source,
        target,
        OperationTargetCompositionKind::ConvertPremultiplied,
        source_scope,
        prepared_support,
        OperationRouteStage::SourceConversion,
        reason,
        kind,
    ))
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn rejected_target_composition(
    source: Mode,
    target: Mode,
    kind: OperationTargetCompositionKind,
    scope: SupportScope,
    prepared_support: ModeSupport,
    stage: OperationRouteStage,
    reason: &'static str,
    rejection_kind: RejectionKind,
) -> OperationTargetComposition {
    OperationTargetComposition {
        source_mode: source,
        target_mode: target,
        kind,
        scope,
        transitions: &[],
        output: OutputModeRule::ByTargetMode,
        outcome: OperationRouteOutcome::Rejects {
            stage,
            reason,
            kind: rejection_kind,
        },
        prepared_support,
    }
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn target_rejection(support: ModeSupport, target: Mode) -> Option<(&'static str, RejectionKind)> {
    match support {
        ModeSupport::Rejected { reason, kind, .. } => Some((reason, kind)),
        ModeSupport::Supported { inputs, .. } => inputs.iter().find_map(|input| match input {
            InputContract::ConvertTarget {
                targets,
                rejection_reason,
                ..
            } if !targets.contains(&target) => Some((*rejection_reason, RejectionKind::ValueError)),
            _ => None,
        }),
    }
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
const fn is_premultiplied_target(mode: Mode) -> bool {
    matches!(
        mode,
        Mode::ImageLaPremultiplied8 | Mode::ImageRgbPremultiplied8
    )
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
const fn rejects_luma_to_premultiplied(mode: Mode) -> bool {
    matches!(
        mode,
        Mode::One
            | Mode::ImageLuma8
            | Mode::ImageLumaA8
            | Mode::ImageI32
            | Mode::ImageF32
            | Mode::ImageI16
            | Mode::ImageI16L
            | Mode::ImageI16B
            | Mode::ImageI16N
    )
}
