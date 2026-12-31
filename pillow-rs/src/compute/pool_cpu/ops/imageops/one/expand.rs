//! ImageOps.expand strategy for exact One storage.

#[path = "default/expand_impl.rs"]
mod default;

use crate::compute::pool_cpu::ops::imageops::helpers::expand_strategy::declare_expand_byte_mode;

declare_expand_byte_mode!(One, 1);
