use crate::compute::pool_cpu::ops::imageops::helpers::strategy::declare_invert_architecture_avx512f;

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
declare_invert_architecture_avx512f!(
    ImageRgbPremultiplied8,
    ImageRgba8,
    super::super::Input,
    4,
    true,
);
