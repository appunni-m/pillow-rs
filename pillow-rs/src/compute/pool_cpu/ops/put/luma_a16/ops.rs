//! `ImageLumaA16` band semantics and context-selected architecture strategies.

// NO_PILLOW_SUPPORT: native ImageLumaA16 band and mutation strategies extend Pillow.
use super::super::helpers::extract_band_strategy::declare_strategies;
use crate::compute::registry::support::BandIndexRule;

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
declare_strategies! {
    ImageLumaA16, BandIndexRule::ClampToNative { channels: 2 };
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"),
        &[crate::compute::Architecture::Avx512F],
        crate::compute::registry::support::StrategyGuard::ExtractBandNativeAvx512F {
            channels: 2, sample_bytes: 2, bands: 2, minimum_pixels: 16,
        }, safe;
}

use super::super::helpers::put_data_strategy::declare_strategies as declare_data_strategies;

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
declare_data_strategies! {
    ImageLumaA16, 0, &[];
}

use super::super::helpers::put_alpha_strategy::declare_strategies as declare_alpha_strategies;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
declare_alpha_strategies! {
    ImageLumaA16, ImageLumaA16, 4, 4;
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"),
        &[crate::compute::Architecture::Avx512F], 16;
}

use super::super::helpers::put_alpha_data_strategy::declare_strategies as declare_alpha_data_strategies;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
declare_alpha_data_strategies! {
    ImageLumaA16, ImageLumaA16, 4, 4;
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"), &[crate::compute::Architecture::Avx512F], 16;
}
// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
super::super::helpers::scalar_write_support::declare_scalar_write_support!(
    ImageLumaA16,
    true,
    false,
    false,
);
