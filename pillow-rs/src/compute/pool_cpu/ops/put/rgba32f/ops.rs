//! `ImageRgba32F` band semantics and context-selected architecture strategies.

// NO_PILLOW_SUPPORT: native ImageRgba32F band and mutation strategies extend Pillow.
use super::super::helpers::extract_band_strategy::declare_strategies;
use crate::compute::registry::support::BandIndexRule;

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
declare_strategies! {
    ImageRgba32F, BandIndexRule::ClampToNative { channels: 4 };
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"),
        &[crate::compute::Architecture::Avx512F],
        crate::compute::registry::support::StrategyGuard::ExtractBandNativeAvx512F {
            channels: 4, sample_bytes: 4, bands: 4, minimum_pixels: 16,
        }, safe;
}

use super::super::helpers::put_data_strategy::declare_strategies as declare_data_strategies;

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
declare_data_strategies! {
    ImageRgba32F, 0, &[];
}

use super::super::helpers::put_alpha_strategy::declare_strategies as declare_alpha_strategies;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
declare_alpha_strategies! {
    ImageRgba32F, ImageRgba32F, 16, 4;
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"),
        &[crate::compute::Architecture::Avx512F], 4;
}

use super::super::helpers::put_alpha_data_strategy::declare_strategies as declare_alpha_data_strategies;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
declare_alpha_data_strategies! {
    ImageRgba32F, ImageRgba32F, 16, 4;
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"), &[crate::compute::Architecture::Avx512F], 4;
}
// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
super::super::helpers::scalar_write_support::declare_scalar_write_support!(
    ImageRgba32F,
    true,
    false,
    false,
);
