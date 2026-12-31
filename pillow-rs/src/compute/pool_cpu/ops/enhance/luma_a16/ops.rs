//! ImageLumaA16 Brightness contract and Default strategy.

use crate::compute::Architecture;
use crate::compute::ExecutionContext;
use crate::compute::pool_cpu::helpers::execution::prepared::Prepared;
use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OutputModeRule, StrategyInputs,
};
use crate::error::PilError;
use crate::raster::{DynamicImage, ImageBuffer, Mode};

const INPUTS: &[InputContract] = &[InputContract::ExactNativeBytes {
    channels: 4,
    overflow_reason: "Brightness native dimensions overflowed",
    mismatch_reason: "Brightness source bytes did not match its dimensions",
}];

// NO_PILLOW_SUPPORT: internal high-depth luma-alpha Brightness is a native
// Rust extension with no Pillow mode identity.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu_core_only(
    OperationId::Brightness,
    Mode::ImageLumaA16,
    OutputModeRule::Preserve,
    INPUTS,
    &[],
    "internal high-depth raster support has no Pillow parity contract",
);

pub(crate) type Strategy<'a> =
    Prepared<(&'a ImageBuffer<crate::raster::LumaA<u16>, Vec<u16>>, f64)>;

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    source: &'a ImageBuffer<crate::raster::LumaA<u16>, Vec<u16>>,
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
        Architecture::Default => {
            super::default::brightness_impl::execute(source, factor).map(DynamicImage::ImageLumaA16)
        }
        architecture => Err(PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Brightness mode {}",
            Mode::ImageLumaA16.pillow_name().unwrap_or("internal"),
        ))),
    }
}

// Exact ImageLumaA16 Sharpness strategy and native output binding.
const SHARPNESS_INPUTS: &[crate::compute::registry::support::InputContract] = &[
    crate::compute::registry::support::InputContract::SharpnessFactor,
    crate::compute::registry::support::InputContract::ExactNativeBytes {
        channels: 4,
        overflow_reason: "Sharpness native dimensions overflowed",
        mismatch_reason: "Sharpness source bytes did not match its dimensions",
    },
];
const SHARPNESS_ARCHITECTURES: [crate::compute::registry::support::ImplementationSupport; 1] =
    crate::compute::pool_cpu::ops::enhance::helpers::strategy::sharpness_avx512f_architecture(
        crate::compute::registry::support::OperationId::Sharpness,
        crate::raster::Mode::ImageLumaA16,
        4,
        10,
    );
// NO_PILLOW_SUPPORT: this exact-mode Sharpness route is a native core extension.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) const SHARPNESS_SUPPORT: crate::compute::registry::support::ModeSupport =
    crate::compute::registry::support::ModeSupport::cpu_core_only(
        crate::compute::registry::support::OperationId::Sharpness,
        crate::raster::Mode::ImageLumaA16,
        crate::compute::registry::support::OutputModeRule::Preserve,
        SHARPNESS_INPUTS,
        &SHARPNESS_ARCHITECTURES,
        "native Sharpness extension has no Pillow parity contract",
    );

pub(crate) type SharpnessStrategy<'a> =
    crate::compute::pool_cpu::helpers::execution::prepared::Prepared<(
        &'a crate::raster::ImageBuffer<crate::raster::LumaA<u16>, Vec<u16>>,
        f64,
    )>;

// VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
pub(crate) fn prepare_sharpness<'a>(
    source: &'a crate::raster::ImageBuffer<crate::raster::LumaA<u16>, Vec<u16>>,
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

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute_sharpness(
    strategy: SharpnessStrategy<'_>,
) -> Result<crate::raster::DynamicImage, crate::error::PilError> {
    let selection = *strategy.selection();
    let architecture = selection.implementation.architecture;
    let (source, factor) = strategy.implementation;
    match architecture {
        crate::compute::Architecture::Default => {
            super::default::sharpness_impl::execute(source, factor)
                .map(crate::raster::DynamicImage::ImageLumaA16)
        }
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        crate::compute::Architecture::Avx512F => {
            super::avx512f::sharpness_impl::execute(source, factor, &selection)
                .map(crate::raster::DynamicImage::ImageLumaA16)
        }
        architecture => Err(crate::error::PilError::InternalError(format!(
            "unexpected {architecture:?} architecture selected for Sharpness mode {}",
            crate::raster::Mode::ImageLumaA16
                .pillow_name()
                .unwrap_or("internal"),
        ))),
    }
}
