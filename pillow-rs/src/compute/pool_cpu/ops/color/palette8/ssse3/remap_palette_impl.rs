//! SSSE3 strategy wrapper for P-to-P index remapping.

use crate::error::PilError;

/// Runs P remapping with the selected SSSE3 byte-LUT strategy.
///
/// # Safety
///
/// The caller must ensure the current CPU supports SSSE3.
// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
#[allow(unsafe_code)]
pub(crate) unsafe fn execute(source: &[u8], dest_map: &[u8]) -> Result<Vec<u8>, PilError> {
    // SAFETY: forwarded from this function's caller contract.
    unsafe { super::super::super::helpers::remap_palette::ssse3::execute(source, dest_map) }
}
