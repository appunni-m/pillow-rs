use crate::compute::Architecture;
use crate::compute::registry::support::StrategySelection;
use crate::error::PilError;
use crate::raster::{Mode, RgbaImage};

use super::super::helpers::get_data::{self as helpers, GetDataOutput, GetDataRequest};
use super::default::get_data_impl;

// VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
pub(crate) fn execute_get_data(
    image: &RgbaImage,
    selection: StrategySelection,
    request: GetDataRequest<'_>,
) -> Result<GetDataOutput, PilError> {
    let architecture =
        helpers::selected_architecture(selection, Mode::ImageRgbPremultiplied8, &request)?;
    match architecture {
        Architecture::Default => match request {
            GetDataRequest::Full => Ok(GetDataOutput::Bytes(get_data_impl::get_data(image)?)),
            GetDataRequest::Band { index, output } => {
                get_data_impl::write_band(image, index, output)?;
                Ok(GetDataOutput::BandWritten)
            }
        },
        architecture => Err(helpers::missing_architecture(
            Mode::ImageRgbPremultiplied8,
            architecture,
        )),
    }
}
crate::compute::pool_cpu::ops::analysis::helpers::bbox_architecture::declare_getbbox_avx512f_owner!(
    rgb_premultiplied8,
    ImageRgbPremultiplied8,
    crate::raster::RgbaImage,
    Pillow,
    true,
);

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::extrema::declare_getextrema_owner!(
    ImageRgbPremultiplied8,
    crate::raster::RgbaImage,
    crate::compute::pool_cpu::ops::analysis::helpers::extrema::bytes,
);

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::histogram_execution::declare_histogram_owner!(
    ImageRgbPremultiplied8,
    crate::raster::RgbaImage,
    crate::compute::pool_cpu::ops::analysis::rgb_premultiplied8::default::histogram_impl::execute,
);
crate::compute::pool_cpu::ops::analysis::helpers::getcolors_execution::declare_getcolors_owner!(
    ImageRgbPremultiplied8,
    crate::raster::RgbaImage,
    crate::compute::pool_cpu::ops::analysis::rgb_premultiplied8::default::getcolors_impl::execute,
);
crate::compute::pool_cpu::ops::analysis::helpers::stat_execution::declare_stat_owner!(
    ImageRgbPremultiplied8,
    crate::raster::RgbaImage,
    crate::compute::pool_cpu::ops::analysis::rgb_premultiplied8::default::stat_impl::execute,
);
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::extrema_bytes_execution::
    declare_getextrema_bytes_owner!(
    ImageRgbPremultiplied8,
    crate::raster::RgbaImage,
    crate::compute::pool_cpu::ops::analysis::rgb_premultiplied8::default::extrema_bytes_impl::execute,
);

pub(crate) const GET_PIXEL_SUPPORT: crate::compute::registry::support::ModeSupport =
    crate::compute::pool_cpu::ops::analysis::helpers::pixel_access::pillow_get_pixel_support(
        crate::raster::Mode::ImageRgbPremultiplied8,
        crate::compute::registry::support::PixelValueShape::U8Components { bands: 4 },
    );

pub(crate) const GET_PIXEL_RGBA_SUPPORT: crate::compute::registry::support::ModeSupport =
    crate::compute::pool_cpu::ops::analysis::helpers::pixel_access::rgba_get_pixel_support(
        crate::raster::Mode::ImageRgbPremultiplied8,
    );

// VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
pub(crate) fn execute_get_pixel(
    image: &crate::raster::RgbaImage,
    x: u32,
    y: u32,
    selection: crate::compute::registry::support::StrategySelection,
) -> Result<crate::image::FormattedPixelValue, crate::error::PilError> {
    super::super::helpers::pixel_access::validate_default_selection(
        selection,
        crate::compute::registry::support::OperationId::GetPixel,
        crate::raster::Mode::ImageRgbPremultiplied8,
    )?;
    super::default::get_pixel_impl::execute(image, x, y)
}
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::getcolors_support::declare_getcolors_support!(
    ImageRgbPremultiplied8,
    pillow,
);
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::extrema_bytes_execution::declare_getextrema_bytes_support!(
    ImageRgbPremultiplied8,
    pillow,
);
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::extrema_execution::declare_getextrema_support!(
    ImageRgbPremultiplied8,
    pillow,
);
// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::histogram_execution::declare_histogram_support!(
    ImageRgbPremultiplied8,
    4,
    pillow,
);
crate::compute::pool_cpu::ops::analysis::helpers::stat_execution::declare_stat_support!(
    ImageRgbPremultiplied8,
    4,
    pillow,
);
crate::compute::pool_cpu::ops::analysis::helpers::split_support::declare_split_support!(
    ImageRgbPremultiplied8,
    pillow,
    Bands,
);
crate::compute::pool_cpu::ops::analysis::helpers::get_channel_support::declare_get_channel_route!(
    ImageRgbPremultiplied8,
    4,
    Pillow,
    Child,
    Luma8,
);

crate::compute::pool_cpu::ops::analysis::helpers::get_data_support::declare_get_data_support!(
    ImageRgbPremultiplied8,
    4,
    Pillow,
    Pillow,
    Pillow,
);

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
crate::compute::pool_cpu::ops::analysis::helpers::projection_support::declare_avx512f_projection_support!(
    ImageRgbPremultiplied8,
    Pillow,
    4,
);

// VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
pub(crate) fn execute_projection(
    image: &crate::raster::RgbaImage,
    selection: crate::compute::registry::support::StrategySelection,
) -> Result<
    crate::compute::pool_cpu::ops::analysis::helpers::projection::ProjectionOutput,
    crate::error::PilError,
> {
    match selection.implementation.architecture {
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        crate::compute::Architecture::Avx512F => {
            super::avx512f::projection_impl::execute(image, &selection)
        }
        crate::compute::Architecture::Default => {
            crate::compute::pool_cpu::ops::analysis::helpers::projection::execute_native_default(
                image.as_raw().as_slice(),
                image.width(),
                image.height(),
                crate::raster::Mode::ImageRgbPremultiplied8,
                4,
                selection,
            )
        }
        architecture => Err(crate::error::PilError::InternalError(format!(
            "GetProjection has no RGBa {architecture:?} strategy"
        ))),
    }
}
