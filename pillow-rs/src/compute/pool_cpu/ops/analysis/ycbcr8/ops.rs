use crate::compute::Architecture;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{Mode, RgbImage};

use super::super::helpers::get_data::{self as helpers, GetDataOutput, GetDataRequest};
use super::default::get_data_impl;

// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
pub(crate) fn execute_get_data(
    image: &RgbImage,
    selection: StrategySelection,
    request: GetDataRequest<'_>,
) -> Result<GetDataOutput, PilError> {
    let architecture = helpers::selected_architecture(selection, Mode::ImageYCbCr8, &request)?;
    match architecture {
        Architecture::Default => match request {
            GetDataRequest::Full => Ok(GetDataOutput::Bytes(get_data_impl::get_data(image)?)),
            GetDataRequest::Band { index, output } => {
                get_data_impl::write_band(image, index, output)?;
                Ok(GetDataOutput::BandWritten)
            }
        },
        architecture => Err(helpers::missing_architecture(
            Mode::ImageYCbCr8,
            architecture,
        )),
    }
}
crate::compute::pool_cpu::ops::analysis::helpers::bbox_architecture::declare_getbbox_byte_pixels_avx512f_owner!(
    ycbcr8,
    ImageYCbCr8,
    crate::raster::RgbImage,
    Pillow,
    3,
);

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::extrema::declare_getextrema_owner!(
    ImageYCbCr8,
    crate::raster::RgbImage,
    crate::compute::pool_cpu::ops::analysis::helpers::extrema::bytes,
);

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::histogram_execution::declare_histogram_owner!(
    ImageYCbCr8,
    crate::raster::RgbImage,
    crate::compute::pool_cpu::ops::analysis::ycbcr8::default::histogram_impl::execute,
);
crate::compute::pool_cpu::ops::analysis::helpers::getcolors_execution::declare_getcolors_owner!(
    ImageYCbCr8,
    crate::raster::RgbImage,
    crate::compute::pool_cpu::ops::analysis::ycbcr8::default::getcolors_impl::execute,
);
crate::compute::pool_cpu::ops::analysis::helpers::stat_execution::declare_stat_owner!(
    ImageYCbCr8,
    crate::raster::RgbImage,
    crate::compute::pool_cpu::ops::analysis::ycbcr8::default::stat_impl::execute,
);
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::extrema_bytes_execution::declare_getextrema_bytes_owner!(
    ImageYCbCr8,
    crate::raster::RgbImage,
    crate::compute::pool_cpu::ops::analysis::ycbcr8::default::extrema_bytes_impl::execute,
);

pub(crate) const GET_PIXEL_SUPPORT: crate::compute::registry::support::ModeSupport =
    crate::compute::pool_cpu::ops::analysis::helpers::pixel_access::pillow_get_pixel_support(
        crate::raster::Mode::ImageYCbCr8,
        crate::compute::registry::support::PixelValueShape::U8Components { bands: 3 },
    );

pub(crate) const GET_PIXEL_RGBA_SUPPORT: crate::compute::registry::support::ModeSupport =
    crate::compute::pool_cpu::ops::analysis::helpers::pixel_access::rgba_get_pixel_support(
        crate::raster::Mode::ImageYCbCr8,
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
        crate::raster::Mode::ImageYCbCr8,
    )?;
    super::default::get_pixel_impl::execute(image, x, y)
}
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::getcolors_support::declare_getcolors_support!(
    ImageYCbCr8,
    pillow,
);
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::extrema_bytes_execution::declare_getextrema_bytes_support!(
    ImageYCbCr8,
    pillow,
);
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::extrema_execution::declare_getextrema_support!(
    ImageYCbCr8,
    pillow,
);
// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::histogram_execution::declare_histogram_support!(
    ImageYCbCr8,
    3,
    pillow,
);
crate::compute::pool_cpu::ops::analysis::helpers::stat_execution::declare_stat_support!(
    ImageYCbCr8,
    3,
    pillow,
);
crate::compute::pool_cpu::ops::analysis::helpers::split_support::declare_split_support!(
    ImageYCbCr8,
    pillow,
    Bands,
);
crate::compute::pool_cpu::ops::analysis::helpers::get_channel_support::declare_get_channel_route!(
    ImageYCbCr8,
    3,
    Pillow,
    Child,
    Luma8,
);

crate::compute::pool_cpu::ops::analysis::helpers::get_data_support::declare_get_data_support!(
    ImageYCbCr8,
    3,
    Pillow,
    Pillow,
    Pillow,
);

// VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::projection_support::declare_projection_support!(
    ImageYCbCr8,
    Pillow,
);

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute_projection(
    image: &crate::raster::RgbImage,
    selection: crate::compute::registry::support::StrategySelection,
) -> Result<
    crate::compute::pool_cpu::ops::analysis::helpers::projection::ProjectionOutput,
    crate::error::PilError,
> {
    crate::compute::pool_cpu::ops::analysis::helpers::projection::execute_native_default(
        image.as_raw().as_slice(),
        image.width(),
        image.height(),
        crate::raster::Mode::ImageYCbCr8,
        3,
        selection,
    )
}
