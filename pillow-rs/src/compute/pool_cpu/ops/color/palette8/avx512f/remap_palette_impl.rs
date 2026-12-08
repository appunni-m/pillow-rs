//! AVX-512F strategy wrapper for P-to-P index remapping.

use crate::error::PilError;

/// Runs P remapping with the selected AVX-512F byte-gather strategy.
///
/// # Safety
///
/// The caller must ensure the current CPU supports AVX-512F.
// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
#[allow(
    unsafe_code,
    reason = "prepared AVX-512F selection validates host support"
)]
pub(crate) unsafe fn execute(source: &[u8], dest_map: &[u8]) -> Result<Vec<u8>, PilError> {
    // SAFETY: forwarded from the prepared strategy's AVX-512F selection.
    unsafe { super::super::super::helpers::remap_palette::avx512f::execute(source, dest_map) }
}
