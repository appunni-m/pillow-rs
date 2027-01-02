//! wasm32 scalar arithmetic for exact mode ImageI32.

use super::super::helpers::scalar_transform_strategy;
use crate::compute::pool_cpu::ops::transform::helpers::arithmetic::Wasm32Arithmetic;

scalar_transform_strategy!(Wasm32Arithmetic);
