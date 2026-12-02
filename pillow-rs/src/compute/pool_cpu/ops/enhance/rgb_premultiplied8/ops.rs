//! ImageRgbPremultiplied8 Brightness contract and Default strategy.

use crate::compute::Architecture;
use crate::compute::ExecutionContext;
use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OutputModeRule, StrategyInputs,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode, RgbaImage};

const INPUTS: &[InputContract] = &[InputContract::ExactNativeBytes {
    channels: 4,
    overflow_reason: "Brightness native dimensions overflowed",
    mismatch_reason: "Brightness source bytes did not match its dimensions",
}];

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Brightness,
    Mode::ImageRgbPremultiplied8,
    OutputModeRule::Preserve,
    INPUTS,
    &[],
);

pub(crate) type Strategy<'a> = Prepared<(&'a RgbaImage, f64)>;

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    source: &'a RgbaImage,
    facts: StrategyInputs,
    factor: f64,
    context: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    let selection =
        crate::compute::pool_cpu::ops::enhance::helpers::strategy::select(SUPPORT, facts, context)?;
    Ok(Prepared::new((source, factor), selection))
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute(strategy: Strategy<'_>) -> Result<DynamicImage, PilError> {
    let architecture = strategy.selection().implementation.architecture;
    let (source, factor) = strategy.implementation;
    match architecture {
        Architecture::Default => super::default::brightness_impl::execute(source, factor)
            .map(DynamicImage::ImageRgbPremultiplied8),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Brightness mode {}",
            Mode::ImageRgbPremultiplied8
                .pillow_name()
                .unwrap_or("internal"),
        ))),
    }
}

// Exact ImageRgbPremultiplied8 Sharpness strategy and native output binding.
const SHARPNESS_INPUTS: &[crate::compute::registry::support::InputContract] = &[
    crate::compute::registry::support::InputContract::SharpnessFactor,
    crate::compute::registry::support::InputContract::ExactNativeBytes {
        channels: 4,
        overflow_reason: "Sharpness native dimensions overflowed",
        mismatch_reason: "Sharpness source bytes did not match its dimensions",
    },
];
// Pillow supports RGBa Sharpness through Filter(SMOOTH) followed by Blend.
// Keep this exact-mode direct Rust operation on the CPU Default strategy so
// the Python enhancer retains the constructor-time filtered image.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub(crate) const SHARPNESS_SUPPORT: crate::compute::registry::support::ModeSupport =
    crate::compute::registry::support::ModeSupport::cpu(
        crate::compute::registry::support::OperationId::Sharpness,
        crate::raster::Mode::ImageRgbPremultiplied8,
        crate::compute::registry::support::OutputModeRule::Preserve,
        SHARPNESS_INPUTS,
        &[],
    );

pub(crate) type SharpnessStrategy<'a> =
    crate::compute::pool_cpu::helpers::execution::prepared::Prepared<(
        &'a crate::raster::RgbaImage,
        f64,
    )>;

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn prepare_sharpness<'a>(
    source: &'a crate::raster::RgbaImage,
    facts: crate::compute::registry::support::StrategyInputs,
    factor: f64,
    context: &crate::compute::ExecutionContext,
) -> Result<SharpnessStrategy<'a>, crate::error::PilError> {
    let selection = crate::compute::pool_cpu::ops::enhance::helpers::strategy::select(
        SHARPNESS_SUPPORT,
        facts.with_sharpness(factor),
        context,
    )?;
    Ok(
        crate::compute::pool_cpu::helpers::execution::prepared::Prepared::new(
            (source, factor),
            selection,
        ),
    )
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn execute_sharpness(
    strategy: SharpnessStrategy<'_>,
) -> Result<crate::raster::DynamicImage, crate::error::PilError> {
    let architecture = strategy.selection().implementation.architecture;
    let (source, factor) = strategy.implementation;
    match architecture {
        crate::compute::Architecture::Default => {
            super::default::sharpness_impl::execute(source, factor)
                .map(crate::raster::DynamicImage::ImageRgbPremultiplied8)
        }
        architecture => Err(crate::error::PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Sharpness mode {}",
            crate::raster::Mode::ImageRgbPremultiplied8
                .pillow_name()
                .unwrap_or("internal"),
        ))),
    }
}
