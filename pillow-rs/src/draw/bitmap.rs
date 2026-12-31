use std::sync::Arc;

use super::Draw;
use crate::compute::pool_cpu::ops::draw::BitmapMask;
use crate::compute::registry::support::{
    ModeSupport, OperationId, OperationRouteInputs, StrategySelection,
};
use crate::compute::{CpuExecutionRoute, ExecutionContext};
use crate::error::PilError;
use crate::image::Image;
use crate::ops::paste::PasteSource;
use crate::raster::{DynamicImage, Mode};
use image_slash_star::{ImageFormat, ImageInfo};

type PalettedBitmapMetadata = (
    Vec<u8>,
    Vec<u8>,
    crate::image::PaletteData,
    Option<ImageFormat>,
    Option<ImageInfo>,
    Option<Vec<u8>>,
    Option<Arc<[u8]>>,
);

#[derive(Clone, Copy)]
enum BitmapDispatch {
    QueueWithBoundaryContext,
    ExecuteWithParentContext {
        requested_backend: Option<crate::compute::Backend>,
        context: ExecutionContext,
    },
}

impl Draw {
    /// Draws a bitmap mask at `(x, y)` using `fill`.
    ///
    /// Accepted mask modes are `1`, `L`, `RGBA`, and `RGBa`. Coverage and
    /// destination writes retain their mode-specific native raster paths.
    ///
    /// # Errors
    ///
    /// Returns [`PilError::ValueError`] when the bitmap mode is not a valid
    /// mask mode, and propagates mode, size, or pixel-data errors.
    // VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
    pub fn bitmap(
        &mut self,
        x: i32,
        y: i32,
        bitmap: &Image,
        fill: Option<(u8, u8, u8, u8)>,
    ) -> Result<(), PilError> {
        self.bitmap_with_route(x, y, bitmap, fill, BitmapDispatch::QueueWithBoundaryContext)
    }

    /// Draw a Bitmap child using the route selected by its parent operation.
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub fn bitmap_with_context(
        &mut self,
        x: i32,
        y: i32,
        bitmap: &Image,
        fill: Option<(u8, u8, u8, u8)>,
        requested_backend: Option<crate::compute::Backend>,
        context: &ExecutionContext,
    ) -> Result<(), PilError> {
        self.bitmap_with_route(
            x,
            y,
            bitmap,
            fill,
            BitmapDispatch::ExecuteWithParentContext {
                requested_backend,
                context: *context,
            },
        )
    }

    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    fn bitmap_with_route(
        &mut self,
        x: i32,
        y: i32,
        bitmap: &Image,
        fill: Option<(u8, u8, u8, u8)>,
        paste_dispatch: BitmapDispatch,
    ) -> Result<(), PilError> {
        let bmp_mode = bitmap.mode_identity()?;
        crate::compute::pool_cpu::ops::draw::ops::validate_bitmap_mask_mode(bmp_mode)?;
        let (bmp_w, bmp_h) = bitmap.size()?;
        let mode = self.effective_mode()?;
        let color = fill.unwrap_or_else(|| Draw::default_draw_ink_for_mode(mode));
        // Pending Image pipelines keep their exact output mode on the wrapper.
        let raster_mode = self.image.mode_identity()?;
        let (requested_backend, context) = match paste_dispatch {
            BitmapDispatch::QueueWithBoundaryContext => self.cpu_execution_context()?,
            BitmapDispatch::ExecuteWithParentContext {
                requested_backend,
                context,
            } => (requested_backend, context),
        };
        let route_inputs = OperationRouteInputs {
            requested_backend,
            architecture: Some(context.architecture()),
            width: bmp_w,
            height: bmp_h,
            loaded_image: None,
            byte_storage_length_matches_pixel_count: None,
            reducing_gap_pre_reduction_selected: None,
            reducing_gap_fused_resize_selected: None,
            draw_context_mode: Some(mode),
            bitmap_mask_mode: Some(bmp_mode),
            draw_embedded_color: None,
            draw_text_stroke_width_zero: None,
        };
        let paste_route = crate::compute::pool_cpu::ops::draw::ops::SUPPORT
            .conditional_pipeline_child(raster_mode, route_inputs);
        if paste_route == Some(OperationId::Paste) {
            // A constant-color bitmap with a compatible mask has the same
            // byte operation contract as masked Paste for these native modes. Reuse the
            // existing selected-backend kernels instead of running this
            // destination loop on the host under a non-Default CPU architecture
            // or GPU profile.
            // The recorded 16x16 L compatibility-SIMD benchmark remains about
            // 2 us slower end-to-end than CPU Default because fixed pipeline
            // and terminal-observation costs dominate such a small blend. Keep
            // the requested backend and architecture context on the Paste path.
            let source = match mode {
                Mode::One | Mode::ImageLuma8 | Mode::ImagePalette8 => PasteSource::Scalar(color.0),
                Mode::ImageLumaA8 => PasteSource::LumaAlpha(color.0, color.3),
                _ => PasteSource::Rgba(color.0, color.1, color.2, color.3),
            };
            match paste_dispatch {
                BitmapDispatch::QueueWithBoundaryContext => {
                    // Route assessment used this captured policy; do not let
                    // queued Paste rediscover a different active context.
                    self.image.paste_bitmap_solid_masked_at_with_route(
                        source,
                        (x, y),
                        bitmap,
                        CpuExecutionRoute::new(requested_backend, context)
                            .with_pinned_backend(self.pinned_backend),
                    )?;
                }
                BitmapDispatch::ExecuteWithParentContext { .. } => {
                    if let Some(output) = self.image.execute_bitmap_paste_at_with_context(
                        source,
                        (x, y),
                        bitmap,
                        requested_backend,
                        self.pinned_backend,
                        context,
                    )? {
                        self.replace_draw_output(output)?;
                    }
                }
            }
            return Ok(());
        }

        let telemetry =
            crate::compute::begin_eager_cpu_operation_telemetry("DrawBitmap", requested_backend);
        let mut operation_receipts =
            crate::compute::PipelineOperationTelemetryCapture::begin_preserving_current();
        let result = self.bitmap_cpu(
            x,
            y,
            bitmap,
            bmp_mode,
            bmp_w,
            bmp_h,
            color,
            mode,
            raster_mode,
            &context,
        );
        let output_bytes = if result.is_ok() {
            self.image
                .materialized_shared()
                .map_or(0, |image| image.as_bytes().len())
        } else {
            0
        };
        operation_receipts.capture();
        operation_receipts.restore();
        match result {
            Ok(selection) => {
                crate::compute::finish_eager_cpu_operation_telemetry_with_selection(
                    telemetry,
                    output_bytes,
                    "DrawBitmap",
                    selection,
                );
                Ok(())
            }
            Err(error) => {
                crate::compute::cancel_eager_cpu_operation_telemetry(telemetry);
                Err(error)
            }
        }
    }

    // VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
    fn bitmap_cpu(
        &mut self,
        x: i32,
        y: i32,
        bitmap: &Image,
        bmp_mode: Mode,
        bmp_w: u32,
        bmp_h: u32,
        color: (u8, u8, u8, u8),
        mode: Mode,
        raster_mode: Mode,
        context: &ExecutionContext,
    ) -> Result<StrategySelection, PilError> {
        let palette = if matches!(raster_mode, Mode::ImagePalette8 | Mode::ImagePaletteAlpha8)
            && self.image.has_nonempty_palette()
        {
            crate::compute::registry::support::PaletteKnowledge::Present
        } else {
            crate::compute::registry::support::PaletteKnowledge::Absent
        };
        let support = crate::compute::pool_cpu::ops::draw::ops::SUPPORT.for_mode(raster_mode);
        let mut selection = match support {
            ModeSupport::Supported { .. } => Some(
                crate::compute::pool_cpu::ops::draw::ops::select_bitmap_strategy(
                    support,
                    context,
                    raster_mode,
                    mode,
                    bmp_mode,
                    palette,
                )?,
            ),
            ModeSupport::Rejected { .. } => None,
        };
        if let Some(prepared) = selection {
            crate::compute::pool_cpu::ops::draw::ops::validate_direct_selection(
                prepared,
                raster_mode,
            )?;
        }
        if self.try_native_rgb_bitmap(
            selection.as_ref(),
            x,
            y,
            bitmap,
            bmp_mode,
            bmp_w,
            bmp_h,
            color,
            mode,
            raster_mode,
        )? {
            return selection.ok_or_else(|| {
                PilError::InternalError(
                    "Draw Bitmap fast path executed without a supported mode strategy".into(),
                )
            });
        }
        if self.try_native_cmyk_l_bitmap(
            selection.as_ref(),
            x,
            y,
            bitmap,
            bmp_mode,
            bmp_w,
            bmp_h,
            color,
            raster_mode,
        )? {
            return selection.ok_or_else(|| {
                PilError::InternalError(
                    "Draw Bitmap fast path executed without a supported mode strategy".into(),
                )
            });
        }
        let mask_image = bitmap.materialized_shared()?;
        let mask = BitmapMask::new(bmp_mode, bmp_w, mask_image.as_bytes());
        if selection.is_none() {
            selection = Some(
                crate::compute::pool_cpu::ops::draw::ops::select_bitmap_strategy(
                    support,
                    context,
                    raster_mode,
                    mode,
                    bmp_mode,
                    palette,
                )?,
            );
        }
        let prepared = selection.ok_or_else(|| {
            PilError::InternalError("Draw Bitmap mode did not prepare a strategy".into())
        })?;
        crate::compute::pool_cpu::ops::draw::ops::validate_direct_selection(prepared, raster_mode)?;
        self.apply_prepared_bitmap(prepared, x, y, bmp_w, bmp_h, &mask, color)?;
        Ok(prepared)
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    fn apply_prepared_bitmap(
        &mut self,
        prepared: StrategySelection,
        x: i32,
        y: i32,
        bmp_w: u32,
        bmp_h: u32,
        mask: &BitmapMask<'_>,
        color: (u8, u8, u8, u8),
    ) -> Result<(), PilError> {
        let selected_mode = prepared.implementation.mode;
        let paletted = if selected_mode == Mode::ImagePalette8 {
            self.image
                .try_palette()?
                .filter(|palette| !palette.is_empty())
                .map(|palette| {
                    let palette_alpha = self.image.palette_alpha().unwrap_or_default();
                    let palette_data =
                        self.image.palette_data().cloned().unwrap_or_else(|| {
                            crate::image::PaletteData::from_alpha(&palette_alpha)
                        });
                    (
                        palette,
                        palette_alpha,
                        palette_data,
                        self.image.source_format(),
                        self.image.image_info(),
                        self.image.exif_metadata(),
                        self.image.compatibility_icc_profile_shared(),
                    )
                })
        } else {
            None
        };
        let image = self.image.materialize()?;
        let output = crate::compute::pool_cpu::ops::draw::ops::apply_bitmap(
            prepared, image, x, y, bmp_w, bmp_h, mask, color,
        )?;
        self.install_bitmap_output(selected_mode, output, paletted)?;
        Ok(())
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    fn install_bitmap_output(
        &mut self,
        selected_mode: Mode,
        output: DynamicImage,
        paletted: Option<PalettedBitmapMetadata>,
    ) -> Result<(), PilError> {
        if selected_mode == Mode::ImagePaletteAlpha8 {
            self.replace_palette_alpha_output(output)?;
        } else if let Some((
            palette,
            palette_alpha,
            palette_data,
            source_format,
            info,
            exif,
            compatibility_icc_profile,
        )) = paletted
        {
            let DynamicImage::ImagePalette8(indices) = output else {
                return Err(PilError::InternalError(
                    "Draw Bitmap P strategy returned another raster mode".into(),
                ));
            };
            self.image = Image::Paletted(crate::image::PalettedData {
                indices: DynamicImage::ImagePalette8(indices),
                palette_attached: true,
                palette,
                palette_data,
                palette_alpha,
                source_format,
                info,
                exif,
                compatibility_icc_profile,
                materialized: crate::image::materialization_cache(),
            });
        } else {
            self.replace_draw_output(output)?;
        }
        Ok(())
    }
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    fn try_native_rgb_bitmap(
        &mut self,
        selection: Option<&StrategySelection>,
        x: i32,
        y: i32,
        bitmap: &Image,
        bmp_mode: Mode,
        bmp_w: u32,
        bmp_h: u32,
        color: (u8, u8, u8, u8),
        mode: Mode,
        raster_mode: Mode,
    ) -> Result<bool, PilError> {
        // Ordinary RGB context and explicit RGBA context over RGB storage
        // both blend visible channels using mask coverage. The RGBA context's
        // ink alpha separately updates RGB's retained hidden physical lane.
        let rgb_target = raster_mode == Mode::ImageRgb8
            && (mode == Mode::ImageRgb8 || (mode == Mode::ImageRgba8 && self.alpha_blend_rgb()?));
        if !rgb_target {
            return Ok(false);
        }
        let selection = selection.ok_or_else(|| {
            PilError::InternalError("Draw RGB Bitmap fast path has no prepared selection".into())
        })?;
        let image = self.image.materialized_shared()?;
        let mask = bitmap.materialized_shared()?;
        let Some(output) = crate::compute::pool_cpu::ops::draw::rgb8::ops::try_native_bitmap(
            selection,
            image.as_ref(),
            mask.as_ref(),
            bmp_mode,
            bmp_w,
            bmp_h,
            x,
            y,
            color,
        )?
        else {
            return Ok(false);
        };
        self.replace_draw_output(output)?;
        Ok(true)
    }

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    fn try_native_cmyk_l_bitmap(
        &mut self,
        selection: Option<&StrategySelection>,
        x: i32,
        y: i32,
        bitmap: &Image,
        bmp_mode: Mode,
        bmp_w: u32,
        bmp_h: u32,
        color: (u8, u8, u8, u8),
        raster_mode: Mode,
    ) -> Result<bool, PilError> {
        // CMYK pixels use the same four-byte carrier as RGBA in this image
        // model. Keep those bytes in place while drawing: materializing an
        // owned image and then calling `to_rgba8()` makes two full-frame
        // copies even though this path performs no color conversion.
        if raster_mode == Mode::ImageCmyk8 && bmp_mode == Mode::ImageLuma8 {
            let selection = selection.ok_or_else(|| {
                PilError::InternalError(
                    "Draw CMYK Bitmap fast path has no prepared selection".into(),
                )
            })?;
            let img = self.image.materialized_shared()?;
            let mask = bitmap.materialized_shared()?;
            if let Some(output) = crate::compute::pool_cpu::ops::draw::cmyk8::ops::apply_luma_mask(
                selection,
                img.as_ref(),
                mask.as_ref(),
                x,
                y,
                bmp_w,
                bmp_h,
                color,
            )? {
                self.replace_draw_output(output)?;
                return Ok(true);
            }
        }
        Ok(false)
    }
}
