//! Prepared exact-mode adapter for native-byte order-statistic kernels.

use crate::checked_dims::CheckedDims;
use crate::compute::registry::support::{OperationId, StrategyGuard, StrategySelection};
use crate::compute::{Architecture, Backend};
use crate::error::PilError;
use crate::raster::{DynamicImage, Mode};

const LANES: usize = 16;
const MAX_SIZE: u32 = 15;
const MAX_AREA: usize = 225;

/// Executes a declared byte rank strategy for one exact mode and architecture.
// TODO(pillow-rs#3ptb): freeze non-L native-byte MedianFilter/RankFilter
// output and architecture/fallback receipts. L uses its exact-mode owner;
// this shared kernel includes LA and RGB specializations plus native channels.
// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn execute_native_byte_rank(
    image: &DynamicImage,
    request: super::super::ops::FilterRequest,
    mode: Mode,
    channels: u8,
    selection: &StrategySelection,
) -> Result<DynamicImage, PilError> {
    let (size, rank, operation) = match request {
        super::super::ops::FilterRequest::MedianFilter { size } => (
            size,
            size.saturating_mul(size) / 2,
            OperationId::MedianFilter,
        ),
        super::super::ops::FilterRequest::RankFilter { size, rank } => {
            (size, rank, OperationId::RankFilter)
        }
        _ => {
            return Err(PilError::InternalError(
                "byte rank strategy received a different filter request".into(),
            ));
        }
    };
    let implementation = selection.implementation;
    if implementation.operation != operation
        || implementation.mode != mode
        || implementation.backend != Backend::Cpu
        || selection.requested_backend != Backend::Cpu
        || !matches!(
            selection.guard,
            StrategyGuard::FilterNativeByteRankWindow {
                channels: selected_channels
            } if selected_channels == channels
        )
    {
        return Err(PilError::InternalError(
            "byte rank strategy received a mismatched CPU selection".into(),
        ));
    }
    match implementation.architecture {
        Architecture::Avx2
        | Architecture::Avx
        | Architecture::Sse2
        | Architecture::Neon
        | Architecture::WasmSimd128 => (),
        _ => {
            return Err(PilError::InternalError(
                "byte rank strategy received an unsupported architecture".into(),
            ));
        }
    }
    if image.mode() != mode {
        return Err(PilError::InternalError(
            "byte rank strategy received a different raster mode".into(),
        ));
    }
    let output = rank_filter_native_bytes(
        image.as_bytes(),
        image.width(),
        image.height(),
        channels,
        mode,
        size,
        rank,
    )?;
    crate::compute::pool_cpu::helpers::dynamic_image::from_raw_bytes(
        mode,
        image.width(),
        image.height(),
        output,
    )?
    .ok_or_else(|| PilError::InternalError("byte rank output mode shape mismatch".into()))
}

// VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
fn rank_filter_native_bytes(
    raw: &[u8],
    width: u32,
    height: u32,
    channels: u8,
    mode: Mode,
    size: u32,
    rank: u32,
) -> Result<Vec<u8>, PilError> {
    if !(1..=4).contains(&channels) || size == 0 || size.is_multiple_of(2) || size > MAX_SIZE {
        return Err(PilError::InternalError(
            "byte rank request bypassed its prepared window guard".into(),
        ));
    }
    let dimensions = CheckedDims::new(width, height, channels)?;
    let size_usize = size as usize;
    let area = size_usize * size_usize;
    if area > MAX_AREA || rank as usize >= area || raw.len() != dimensions.total_bytes() {
        return Err(PilError::InternalError(
            "byte rank request bypassed its prepared shape guard".into(),
        ));
    }
    if super::native_small_uniform_bytes(
        raw,
        width,
        height,
        usize::from(channels),
        super::SMALL_UNIFORM_BYTE_MAX_PIXELS,
    ) {
        let mut output = dimensions.try_alloc_buffer()?;
        let (blocks, scalar_tail) =
            crate::compute::pool_cpu::helpers::bytes::vector_copy::copy_native_bytes(
                raw,
                &mut output,
            )
            .ok_or_else(|| {
                PilError::InternalError("byte rank identity copy shape mismatch".into())
            })?;
        crate::compute::record_pipeline_operation_path("native-copy");
        crate::compute::record_pipeline_operation_vector_blocks(blocks);
        crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
        return Ok(output);
    }
    let width = width as usize;
    let height = height as usize;
    let channels = usize::from(channels);
    let half = size_usize / 2;
    let row_stride = dimensions.row_stride();
    let mut output = dimensions.try_alloc_buffer()?;
    for y in 0..height {
        let row_start = y * row_stride;
        super::vector::execute_rank_vector_row(
            raw,
            &mut output[row_start..row_start + row_stride],
            row_stride,
            width,
            height,
            channels,
            mode,
            size_usize,
            half,
            area,
            rank as usize,
            y,
        );
    }
    let vector_blocks = width.div_ceil(LANES) as u64 * channels as u64 * height as u64;
    crate::compute::record_pipeline_operation_path("vector");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(0);
    Ok(output)
}
