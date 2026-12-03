use crate::compute::pool_cpu::ops::imageops::helpers::strategy::declare_invert_architecture;

// VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
declare_invert_architecture!(ImageRgba8, ImageRgba8, super::super::Input, 4, true);
