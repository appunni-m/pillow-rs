use crate::compute::pool_cpu::ops::imageops::helpers::strategy::declare_invert_architecture_avx512f;

// VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
declare_invert_architecture_avx512f!(ImagePalette8, ImageLuma8, super::super::Input, 1, false);
