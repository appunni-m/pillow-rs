//! x86_64 scalar arithmetic for exact mode ImageI32.

use super::super::helpers::scalar_transform_strategy;
use crate::compute::pool_cpu::ops::transform::helpers::arithmetic::X86Arithmetic;

scalar_transform_strategy!(X86Arithmetic);
