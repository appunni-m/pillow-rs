//! `ImageI16N` band semantics and context-selected architecture strategies.

// NO_PILLOW_SUPPORT: native u16-to-LA16 alpha insertion extends Pillow putalpha.
use super::super::helpers::extract_band_strategy::declare_strategies;
use crate::compute::registry::support::BandIndexRule;

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
declare_strategies! {
    ImageI16N, BandIndexRule::LumaWithOpaqueAlpha;
}

use super::super::helpers::put_data_strategy::declare_strategies as declare_data_strategies;

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
declare_data_strategies! {
    ImageI16N, 0, &[];
}

use super::super::helpers::put_alpha_strategy::declare_strategies as declare_alpha_strategies;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
declare_alpha_strategies! {
    ImageI16N, ImageLumaA16, 2, 4;
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"),
        &[crate::compute::Architecture::Avx512F], 16;
}

use super::super::helpers::put_alpha_data_strategy::declare_strategies as declare_alpha_data_strategies;

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
declare_alpha_data_strategies! {
    ImageI16N, ImageLumaA16, 2, 4;
    Avx512F, avx512f, any(target_arch = "x86", target_arch = "x86_64"), &[crate::compute::Architecture::Avx512F], 16;
}
// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
super::super::helpers::scalar_write_support::declare_scalar_write_support!(
    ImageI16N, true, true, true,
);
