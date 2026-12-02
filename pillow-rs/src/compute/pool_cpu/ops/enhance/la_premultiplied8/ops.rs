//! ImageLaPremultiplied8 Brightness contract and Default strategy.

use crate::compute::Architecture;
use crate::compute::ExecutionContext;
use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OutputModeRule, StrategyInputs,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayAlphaImage, Mode};

const INPUTS: &[InputContract] = &[InputContract::ExactNativeBytes {
    channels: 2,
    overflow_reason: "Brightness native dimensions overflowed",
    mismatch_reason: "Brightness source bytes did not match its dimensions",
}];

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::Brightness,
    Mode::ImageLaPremultiplied8,
    OutputModeRule::Preserve,
    INPUTS,
    &[],
);

pub(crate) type Strategy<'a> = Prepared<(&'a GrayAlphaImage, f64)>;

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    source: &'a GrayAlphaImage,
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
            .map(DynamicImage::ImageLaPremultiplied8),
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Brightness mode {}",
            Mode::ImageLaPremultiplied8
                .pillow_name()
                .unwrap_or("internal"),
        ))),
    }
}

// Exact ImageLaPremultiplied8 Sharpness strategy and native output binding.
const SHARPNESS_INPUTS: &[crate::compute::registry::support::InputContract] = &[
    crate::compute::registry::support::InputContract::SharpnessFactor,
    crate::compute::registry::support::InputContract::ExactNativeBytes {
        channels: 2,
        overflow_reason: "Sharpness native dimensions overflowed",
        mismatch_reason: "Sharpness source bytes did not match its dimensions",
    },
];
// Pillow's lowercase `a` band is filtered and is not restored as uppercase A.
// TODO(pillow-rs#3ptb): verify La callback, fault, and injected-context behavior
// through the live Pillow cases promoted by the parity runner.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) const SHARPNESS_SUPPORT: crate::compute::registry::support::ModeSupport =
    crate::compute::registry::support::ModeSupport::cpu(
        crate::compute::registry::support::OperationId::Sharpness,
        crate::raster::Mode::ImageLaPremultiplied8,
        crate::compute::registry::support::OutputModeRule::Preserve,
        SHARPNESS_INPUTS,
        &[],
    );

pub(crate) type SharpnessStrategy<'a> =
    crate::compute::pool_cpu::helpers::execution::prepared::Prepared<(
        &'a crate::raster::GrayAlphaImage,
        f64,
    )>;

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn prepare_sharpness<'a>(
    source: &'a crate::raster::GrayAlphaImage,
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
    let mut output = match architecture {
        crate::compute::Architecture::Default => {
            super::default::sharpness_impl::execute(source, factor)
                .map(crate::raster::DynamicImage::ImageLaPremultiplied8)
        }
        architecture => Err(crate::error::PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Sharpness mode {}",
            crate::raster::Mode::ImageLaPremultiplied8
                .pillow_name()
                .unwrap_or("internal"),
        ))),
    }?;
    crate::compute::pool_cpu::ops::enhance::helpers::sharpness::carry_hidden_lanes(
        source,
        &mut output,
        crate::raster::Mode::ImageLaPremultiplied8,
        factor,
    )?;
    Ok(output)
}
