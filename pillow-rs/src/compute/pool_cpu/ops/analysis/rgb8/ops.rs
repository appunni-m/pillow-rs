use crate::compute::Architecture;
use crate::compute::registry::support::{
    ImplementationSupport, ModeSupport, OperationId, OutputModeRule, StrategyGuard,
    StrategySelection,
};
use crate::error::PilError;
use crate::raster::{Mode, RgbImage};

use super::super::helpers::get_data::{self as get_data_helpers, GetDataOutput, GetDataRequest};
use super::super::ops::ProjectionOutput;
use super::default::get_data_impl;

const SSE2_REQUIRES: &[Architecture] = &[Architecture::Sse2];
const NEON_REQUIRES: &[Architecture] = &[Architecture::Neon];
const WASM_REQUIRES: &[Architecture] = &[Architecture::WasmSimd128];
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
const ARCHITECTURES: &[ImplementationSupport] = &[
    ImplementationSupport::cpu(
        OperationId::GetProjection,
        Mode::ImageRgb8,
        Architecture::Sse2,
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
        SSE2_REQUIRES,
        StrategyGuard::GetProjectionVectorRow {
            bytes_per_pixel: 3,
            minimum_row_bytes: 48,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::GetProjection,
        Mode::ImageRgb8,
        Architecture::Neon,
        cfg!(target_arch = "aarch64"),
        NEON_REQUIRES,
        StrategyGuard::GetProjectionVectorRow {
            bytes_per_pixel: 3,
            minimum_row_bytes: 48,
        },
    ),
    ImplementationSupport::cpu(
        OperationId::GetProjection,
        Mode::ImageRgb8,
        Architecture::WasmSimd128,
        cfg!(all(target_arch = "wasm32", target_feature = "simd128")),
        WASM_REQUIRES,
        StrategyGuard::GetProjectionVectorRow {
            bytes_per_pixel: 3,
            minimum_row_bytes: 48,
        },
    ),
];

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::GetProjection,
    Mode::ImageRgb8,
    OutputModeRule::NoRasterResult,
    &[],
    ARCHITECTURES,
);

// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
pub(crate) fn execute_get_data(
    image: &RgbImage,
    selection: StrategySelection,
    request: GetDataRequest<'_>,
) -> Result<GetDataOutput, PilError> {
    let architecture =
        get_data_helpers::selected_architecture(selection, Mode::ImageRgb8, &request)?;
    match architecture {
        Architecture::Default => match request {
            GetDataRequest::Full => Ok(GetDataOutput::Bytes(get_data_impl::get_data(image)?)),
            GetDataRequest::Band { index, output } => {
                get_data_impl::write_band(image, index, output)?;
                Ok(GetDataOutput::BandWritten)
            }
        },
        architecture => Err(get_data_helpers::missing_architecture(
            Mode::ImageRgb8,
            architecture,
        )),
    }
}

// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn execute(
    image: &RgbImage,
    selection: StrategySelection,
) -> Result<ProjectionOutput, PilError> {
    let architecture = selection.implementation.architecture;
    if architecture != Architecture::Default {
        super::super::helpers::projection::validate_vector_row_selection(
            selection,
            Mode::ImageRgb8,
            image.width(),
            image.height(),
            image.as_raw().len(),
            architecture,
            3,
            48,
        )?;
    }
    let result = match architecture {
        Architecture::Default => {
            return super::default::projection_impl::execute(image).map(ProjectionOutput::serial);
        }
        Architecture::Sse2 => super::sse2::projection_impl::execute(image)?,
        Architecture::Neon => super::neon::projection_impl::execute(image)?,
        Architecture::WasmSimd128 => super::wasm_simd128::projection_impl::execute(image)?,
        architecture => {
            return Err(PilError::InternalError(format!(
                "GetProjection has no RGB8 {architecture:?} strategy"
            )));
        }
    };
    Ok(ProjectionOutput::vector(
        result.axes,
        result.vector_blocks,
        result.scalar_tail,
    ))
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute_projection(
    image: &RgbImage,
    selection: StrategySelection,
) -> Result<ProjectionOutput, PilError> {
    super::super::helpers::projection::validate_projection_selection(selection, Mode::ImageRgb8)?;
    execute(image, selection)
}
crate::compute::pool_cpu::ops::analysis::helpers::bbox_architecture::declare_getbbox_byte_pixels_avx512f_owner!(
    rgb8,
    ImageRgb8,
    crate::raster::RgbImage,
    Pillow,
    3,
);

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::extrema::declare_getextrema_owner!(
    ImageRgb8,
    crate::raster::RgbImage,
    crate::compute::pool_cpu::ops::analysis::helpers::extrema::bytes,
);

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::histogram_execution::declare_histogram_owner!(
    ImageRgb8,
    crate::raster::RgbImage,
    crate::compute::pool_cpu::ops::analysis::rgb8::default::histogram_impl::execute,
);
crate::compute::pool_cpu::ops::analysis::helpers::getcolors_execution::declare_getcolors_owner!(
    ImageRgb8,
    crate::raster::RgbImage,
    crate::compute::pool_cpu::ops::analysis::rgb8::default::getcolors_impl::execute,
);
crate::compute::pool_cpu::ops::analysis::helpers::stat_execution::declare_stat_owner!(
    ImageRgb8,
    crate::raster::RgbImage,
    crate::compute::pool_cpu::ops::analysis::rgb8::default::stat_impl::execute,
);
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::extrema_bytes_execution::declare_getextrema_bytes_owner!(
    ImageRgb8,
    crate::raster::RgbImage,
    crate::compute::pool_cpu::ops::analysis::rgb8::default::extrema_bytes_impl::execute,
);

pub(crate) const GET_PIXEL_SUPPORT: crate::compute::registry::support::ModeSupport =
    crate::compute::pool_cpu::ops::analysis::helpers::pixel_access::pillow_get_pixel_support(
        crate::raster::Mode::ImageRgb8,
        crate::compute::registry::support::PixelValueShape::U8Components { bands: 3 },
    );

pub(crate) const GET_PIXEL_RGBA_SUPPORT: crate::compute::registry::support::ModeSupport =
    crate::compute::pool_cpu::ops::analysis::helpers::pixel_access::rgba_get_pixel_support(
        crate::raster::Mode::ImageRgb8,
    );
// VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
pub(crate) fn execute_get_pixel(
    image: &crate::raster::RgbImage,
    x: u32,
    y: u32,
    selection: crate::compute::registry::support::StrategySelection,
) -> Result<crate::image::FormattedPixelValue, crate::error::PilError> {
    super::super::helpers::pixel_access::validate_default_selection(
        selection,
        crate::compute::registry::support::OperationId::GetPixel,
        crate::raster::Mode::ImageRgb8,
    )?;
    super::default::get_pixel_impl::execute(image, x, y)
}
// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
pub(crate) fn execute_get_pixel_rgb(
    image: &crate::raster::RgbImage,
    x: u32,
    y: u32,
    selection: crate::compute::registry::support::StrategySelection,
) -> Result<[u8; 3], crate::error::PilError> {
    super::super::helpers::pixel_access::validate_default_selection(
        selection,
        crate::compute::registry::support::OperationId::GetPixel,
        crate::raster::Mode::ImageRgb8,
    )?;
    Ok(super::default::get_pixel_impl::rgb_tuple(image, x, y))
}
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::getcolors_support::declare_getcolors_support!(
    ImageRgb8, pillow,
);
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::extrema_bytes_execution::declare_getextrema_bytes_support!(
    ImageRgb8, pillow,
);
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::extrema_execution::declare_getextrema_support!(
    ImageRgb8, pillow,
);
// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::histogram_execution::declare_histogram_support!(
    ImageRgb8, 3, pillow,
);
crate::compute::pool_cpu::ops::analysis::helpers::stat_execution::declare_stat_support!(
    ImageRgb8, 3, pillow,
);
crate::compute::pool_cpu::ops::analysis::helpers::split_support::declare_split_support!(
    ImageRgb8, pillow, Bands,
);
crate::compute::pool_cpu::ops::analysis::helpers::get_channel_support::declare_get_channel_route!(
    ImageRgb8,
    3,
    Pillow,
    EagerOrChild,
    Luma8,
);

// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::get_data_support::declare_get_data_support!(
    ImageRgb8, 3, Pillow, Pillow, Pillow,
);
