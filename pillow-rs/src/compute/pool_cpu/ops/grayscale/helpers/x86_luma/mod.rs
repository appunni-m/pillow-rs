//! Native RGB luma kernels for statically available x86 strategies.

#[cfg(target_feature = "avx2")]
pub(crate) mod avx2;
pub(crate) mod sse2;
#[cfg(all(target_feature = "ssse3", not(target_feature = "avx2")))]
pub(crate) mod ssse3;

mod common;

#[cfg(target_arch = "x86")]
use std::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64 as arch;
