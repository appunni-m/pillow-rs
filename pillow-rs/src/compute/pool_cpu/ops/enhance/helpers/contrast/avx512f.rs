//! Exact-mode Contrast adapter for the shared AVX-512F native-byte LUT kernel.

use crate::checked_dims::CheckedDims;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{ImageBuffer, Pixel};

// TODO(pillow-rs#3ptb): rerun Contrast AVX output/fault receipts and native
// full-call latency after moving its gather leaf to the shared CPU LUT helper.
// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
pub(crate) fn execute<P, const CHANNELS: usize>(
    source: &ImageBuffer<P, Vec<u8>>,
    lookup: &[u8],
    selection: &StrategySelection,
) -> Result<ImageBuffer<P, Vec<u8>>, PilError>
where
    P: Pixel<Subpixel = u8>,
{
    if !selection.selects_available_architecture(crate::compute::Architecture::Avx512F) {
        return Err(PilError::InternalError(
            "Contrast AVX-512F strategy is unavailable on this CPU".into(),
        ));
    }
    let channels = u8::try_from(CHANNELS)
        .map_err(|_| PilError::InternalError("Contrast channel count overflowed".into()))?;
    let dimensions = CheckedDims::new_allow_empty(source.width(), source.height(), channels)?;
    let source_bytes = source
        .as_raw()
        .get(..dimensions.total_bytes())
        .ok_or_else(|| {
            PilError::InternalError("Contrast AVX-512F source storage is too short".into())
        })?;
    if !(1..=4).contains(&CHANNELS) || source_bytes.len() < 16 || lookup.len() != CHANNELS * 256 {
        return Err(PilError::InternalError(
            "Contrast AVX-512F received an ineligible native layout".into(),
        ));
    }

    let output = crate::compute::pool_cpu::helpers::bytes::native_lut::avx512f::apply(
        source_bytes,
        lookup,
        CHANNELS,
        selection,
    )?;
    ImageBuffer::from_raw(source.width(), source.height(), output).ok_or_else(|| {
        PilError::InternalError("Contrast AVX-512F output dimensions were invalid".into())
    })
}
