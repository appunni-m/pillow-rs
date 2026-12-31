//! Shared native-byte lookup-table kernels.

/// Minimum native-byte image size admitted to byte-LUT vector strategies.
pub(crate) const MINIMUM_VECTOR_BYTES: usize = 4097;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) mod avx512f;

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
pub(crate) mod avx512f {
    use crate::error::PilError;

    // VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
    pub(crate) fn apply(
        _source: &[u8],
        _lookup: &[u8],
        _channels: usize,
        _selection: &crate::compute::registry::support::StrategySelection,
    ) -> Result<Vec<u8>, PilError> {
        Err(PilError::InternalError(
            "AVX-512F LUT strategy is unavailable on this target".into(),
        ))
    }
}
