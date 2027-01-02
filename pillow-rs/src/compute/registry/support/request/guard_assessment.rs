//! StrategyGuard evaluation grouped by execution family.

use super::{GuardAssessment, StrategyGuard, StrategyInputs, guards};
use crate::raster::Mode;

impl StrategyGuard {
    // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
    pub(in crate::compute::registry::support) fn assess(
        self,
        input: StrategyInputs,
    ) -> GuardAssessment {
        match self {
            Self::Always => GuardAssessment::Satisfied,
            Self::DrawNativeSpans => guards::draw_native_spans_guard(input),
            Self::DrawAvx512Spans => guards::draw_avx512_spans_guard(input),
            Self::ConvertTargetPixelsAvx512F {
                target_mode,
                source_bytes_per_pixel,
                minimum_pixels,
            } => guards::convert_target_pixels_avx512f_guard(
                input,
                target_mode,
                source_bytes_per_pixel,
                minimum_pixels,
            ),
            guard => guard.assess_grouped(input),
        }
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    fn assess_grouped(self, input: StrategyInputs) -> GuardAssessment {
        match self {
            Self::Always | Self::DrawNativeSpans | Self::DrawAvx512Spans => {
                unreachable!("handled by assess")
            }
            Self::ConvertTargetPixelsAvx512F { .. } => unreachable!("handled by assess"),
            Self::ResizeFilteredFma
            | Self::ResizeFilteredAvx512F
            | Self::ResizeF32Vector
            | Self::ResizeAvx512Nearest
            | Self::ThumbnailI32Stream2x2
            | Self::ThumbnailI32Avx512F
            | Self::ResizeLuma16Vector
            | Self::ResizeByteNearestVector { .. }
            | Self::ResizeByteNativeVector { .. }
            | Self::ResizeByteBoxedVector { .. }
            | Self::ResizeByteBoxedNearestVector { .. }
            | Self::ResizeI32Neon => self.assess_resize(input),
            Self::BrightnessVector { .. }
            | Self::ContrastNativeBytesVectorizable { .. }
            | Self::ContrastAvx512F { .. }
            | Self::SharpnessNativeBytesVectorizable { .. }
            | Self::SharpnessAvx512F { .. }
            | Self::ColorSaturationVector { .. }
            | Self::ColorSaturationAvx512F { .. }
            | Self::ChopsEqualDimensions { .. }
            | Self::ChopsAddSubtractVector { .. }
            | Self::ChopsOffsetNativeBytes { .. }
            | Self::ChopsOffsetAvx512FBytes { .. }
            | Self::ChopsOffsetNativeI16
            | Self::ChopsOffsetAvx512FI16
            | Self::Color3DLutVector { .. }
            | Self::BlendNativeAvx512F { .. } => self.assess_pointwise(input),
            Self::Filter3x3NativeBytesVectorizable { .. }
            | Self::Filter5x5NativeBytesVectorizable { .. }
            | Self::Filter5x5I32BinomialFma
            | Self::Filter5x5I32Vectorizable
            | Self::FilterNativeByteBlur { .. }
            | Self::FilterRgbaGaussianBlurRadiusSeven
            | Self::FilterRgbaGaussianBlurRadiusSevenAvx512F
            | Self::FilterLumaRankWindow
            | Self::FilterNativeByteExtrema { .. }
            | Self::FilterNativeByteRankWindow { .. }
            | Self::FilterF32RankWindow { .. }
            | Self::FilterF32Avx512RankWindow { .. }
            | Self::FilterI32Avx512RankWindow { .. }
            | Self::FilterUnsharpRgb150
            | Self::Filter3x3I32Vectorizable { .. }
            | Self::Filter3x3I32Avx512F
            | Self::Filter5x5I32Avx512F => self.assess_filter(input),
            guard => guard.assess_remaining(input),
        }
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    fn assess_remaining(self, input: StrategyInputs) -> GuardAssessment {
        match self {
            Self::ConvertTargetMode(_)
            | Self::ConvertTargetModeNonEmpty(_)
            | Self::ConvertBinaryAvx512F { .. }
            | Self::ConvertF32ByteProjectionAvx512F { .. }
            | Self::ConvertF32LabAvx512F
            | Self::ConvertF32Packed16Avx512F { .. }
            | Self::ConvertI16Avx512F { .. }
            | Self::ConvertFourByteAvx512F { .. }
            | Self::ConvertRgb24Avx512F { .. }
            | Self::PutAlphaMaskBytes { .. }
            | Self::PutAlphaBytes { .. }
            | Self::ExtractBandBytes { .. }
            | Self::ExtractBandNativeAvx512F { .. }
            | Self::GetBBoxDwordAvx512F { .. }
            | Self::GetBBoxU16Avx512F { .. }
            | Self::GetBBoxF32Avx512F { .. }
            | Self::GetBBoxU8PairAvx512F { .. }
            | Self::GetBBoxBytePixelsAvx512F { .. }
            | Self::RotateVectorBytes { .. }
            | Self::RotateTypedAvx512F { .. }
            | Self::TransformByteKernels { .. }
            | Self::TransformF32AffineBilinear { .. }
            | Self::TransformF32ProjectiveBilinear { .. }
            | Self::TransformF32MeshBilinear { .. }
            | Self::TransformF32MeshNearest { .. }
            | Self::TransformI32AffineBilinear { .. }
            | Self::TransformI32AffineNearest { .. }
            | Self::TransformI32ProjectiveBilinear { .. }
            | Self::TransformI32ProjectiveNearest { .. }
            | Self::TransformI32MeshBilinear { .. }
            | Self::TransformI32MeshNearest { .. }
            | Self::TransformI16Affine { .. }
            | Self::PutPixelSpan { .. }
            | Self::RgbaPixelWriteRun
            | Self::TransposeRgbaAvx2
            | Self::TransposeRgbaX86_64Tiled { .. }
            | Self::TransposeAvx512FNative32 { .. }
            | Self::TransposeNativeBytes { .. } => self.assess_mode_and_geometry(input),
            Self::ReduceNativeByteVector { .. }
            | Self::ReduceAvx512Byte2x2 { .. }
            | Self::ReduceF32Vector { .. }
            | Self::ReduceI32Vector { .. }
            | Self::NativeBytePrefix { .. }
            | Self::NativeByteAvx512Invert { .. }
            | Self::PadAvx512F { .. }
            | Self::NativeTypedAvx512Invert { .. }
            | Self::NativeMirrorRows { .. }
            | Self::NativePointwiseBytes { .. }
            | Self::NativePointwiseBytesAtLeast { .. }
            | Self::NativePointwiseBytesIncludingEmpty { .. }
            | Self::NativeByteAvx512Pointwise { .. }
            | Self::NativeCropBytes { .. }
            | Self::NativeCropBorderBytes { .. }
            | Self::ExactNativeRows { .. }
            | Self::GetExtremaI32Avx512F
            | Self::GetProjectionVectorRow { .. }
            | Self::PutDataNative { .. }
            | Self::PutDataNativeAtLeast { .. }
            | Self::EffectSpreadBytes { .. }
            | Self::EffectNoiseVector
            | Self::EffectMandelbrotVector
            | Self::NativeBytes { .. }
            | Self::ExpandVector { .. }
            | Self::ExpandAvx512F { .. }
            | Self::CheckedNativeBytes { .. } => self.assess_native(input),
            Self::PasteLMaskNeon { .. }
            | Self::AlphaCompositeVector { .. }
            | Self::AlphaCompositeAvx512F { .. }
            | Self::MergeRgbInterleave
            | Self::MergeNativeInterleave { .. }
            | Self::MergeAvx512FInterleave { .. }
            | Self::BlendNativeVector { .. }
            | Self::CompositeNativeByteVector { .. }
            | Self::CompositeLMaskNeon { .. } => self.assess_composite(input),
            _ => unreachable!("strategy guard was already assessed by another family"),
        }
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn assess_resize(self, input: StrategyInputs) -> GuardAssessment {
        match self {
            Self::ResizeFilteredFma => guards::resize_filtered_fma_guard(input),
            Self::ResizeFilteredAvx512F => guards::resize_avx512f_filtered_guard(input),
            Self::ResizeF32Vector => guards::resize_f32_vector_guard(input),
            Self::ResizeAvx512Nearest => guards::resize_avx512_nearest_guard(input),
            Self::ThumbnailI32Stream2x2 => guards::thumbnail_i32_stream_guard(input),
            Self::ThumbnailI32Avx512F => guards::thumbnail_i32_avx512f_guard(input),
            Self::ResizeLuma16Vector => guards::resize_luma16_vector_guard(input),
            Self::ResizeByteNearestVector { channels } => {
                guards::resize_byte_nearest_vector_guard(input, channels)
            }
            Self::ResizeByteNativeVector { channels } => {
                guards::resize_byte_native_vector_guard(input, channels)
            }
            Self::ResizeByteBoxedVector {
                channels,
                straight_alpha,
            } => guards::resize_byte_boxed_vector_guard(input, channels, straight_alpha),
            Self::ResizeByteBoxedNearestVector { channels } => {
                guards::resize_byte_boxed_nearest_vector_guard(input, channels)
            }
            Self::ResizeI32Neon => guards::resize_i32_neon_guard(input),
            _ => unreachable!("resize assessment received another guard"),
        }
    }

    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    fn assess_pointwise(self, input: StrategyInputs) -> GuardAssessment {
        match self {
            Self::BrightnessVector { channels } => guards::brightness_vector_guard(input, channels),
            Self::ContrastNativeBytesVectorizable { channels } => {
                guards::contrast_vector_guard(input, channels)
            }
            Self::ContrastAvx512F { channels } => guards::contrast_avx512f_guard(input, channels),
            Self::SharpnessNativeBytesVectorizable { channels } => {
                guards::sharpness_vector_guard(input, channels)
            }
            Self::SharpnessAvx512F {
                channels,
                minimum_width,
            } => guards::sharpness_avx512f_guard(input, channels, minimum_width),
            Self::ColorSaturationVector { channels } => {
                guards::color_saturation_vector_guard(input, channels)
            }
            Self::ColorSaturationAvx512F { channels } => {
                guards::color_saturation_avx512f_guard(input, channels)
            }
            Self::ChopsEqualDimensions { channels } => {
                guards::chops_equal_dimensions_guard(input, channels)
            }
            Self::ChopsAddSubtractVector { channels } => {
                guards::chops_add_subtract_guard(input, channels)
            }
            Self::ChopsOffsetNativeBytes { channels } => {
                guards::chops_offset_native_bytes_guard(input, channels)
            }
            Self::ChopsOffsetAvx512FBytes { channels } => {
                guards::chops_offset_avx512f_bytes_guard(input, channels)
            }
            Self::ChopsOffsetNativeI16 => guards::chops_offset_native_i16_guard(input),
            Self::ChopsOffsetAvx512FI16 => guards::chops_offset_avx512f_i16_guard(input),
            Self::Color3DLutVector { source_channels } => {
                guards::color3dlut_guard(input, source_channels)
            }
            Self::BlendNativeAvx512F {
                channels,
                compatible_modes,
            } => guards::blend_native_avx512f_guard(input, channels, compatible_modes),
            _ => unreachable!("pointwise assessment received another guard"),
        }
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn assess_filter(self, input: StrategyInputs) -> GuardAssessment {
        match self {
            Self::Filter3x3NativeBytesVectorizable { channels } => {
                guards::filter3x3_native_bytes_vectorizable_guard(input, channels)
            }
            Self::Filter5x5NativeBytesVectorizable { channels } => {
                guards::filter5x5_native_bytes_vectorizable_guard(input, channels)
            }
            Self::Filter5x5I32BinomialFma => guards::filter5x5_i32_binomial_fma_guard(input),
            Self::Filter5x5I32Vectorizable => guards::filter5x5_i32_vectorizable_guard(input),
            Self::FilterNativeByteBlur { channels } => {
                guards::filter_native_byte_blur_guard(input, channels)
            }
            Self::FilterRgbaGaussianBlurRadiusSeven => {
                guards::filter_rgba_gaussian_blur_radius_seven_guard(input)
            }
            Self::FilterRgbaGaussianBlurRadiusSevenAvx512F => {
                guards::filter_rgba_gaussian_blur_radius_seven_avx512f_guard(input)
            }
            Self::FilterLumaRankWindow => guards::filter_luma_rank_window_guard(input),
            Self::FilterNativeByteExtrema { channels } => {
                guards::filter_native_byte_extrema_guard(input, channels)
            }
            Self::FilterNativeByteRankWindow { channels } => {
                guards::filter_native_byte_rank_window_guard(input, channels)
            }
            Self::FilterF32RankWindow { max_size } => {
                guards::filter_f32_rank_window_guard(input, max_size)
            }
            Self::FilterF32Avx512RankWindow {
                max_size,
                minimum_width,
                max_pixels,
            } => guards::filter_f32_avx512_rank_window_guard(
                input,
                max_size,
                minimum_width,
                max_pixels,
            ),
            Self::FilterI32Avx512RankWindow {
                max_size,
                minimum_width,
                max_pixels,
            } => guards::filter_i32_avx512_rank_window_guard(
                input,
                max_size,
                minimum_width,
                max_pixels,
            ),
            Self::FilterUnsharpRgb150 => guards::filter_unsharp_rgb150_guard(input),
            Self::Filter3x3I32Vectorizable { channels } => {
                guards::filter3x3_i32_vectorizable_guard(input, channels)
            }
            Self::Filter3x3I32Avx512F => guards::filter3x3_i32_avx512f_guard(input),
            Self::Filter5x5I32Avx512F => guards::filter5x5_i32_avx512f_guard(input),
            _ => unreachable!("filter assessment received another guard"),
        }
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    fn assess_mode_and_geometry(self, input: StrategyInputs) -> GuardAssessment {
        match self {
            Self::ConvertTargetMode(_)
            | Self::ConvertTargetModeNonEmpty(_)
            | Self::ConvertBinaryAvx512F { .. }
            | Self::ConvertF32ByteProjectionAvx512F { .. }
            | Self::ConvertF32LabAvx512F
            | Self::ConvertF32Packed16Avx512F { .. }
            | Self::ConvertI16Avx512F { .. }
            | Self::ConvertFourByteAvx512F { .. }
            | Self::ConvertRgb24Avx512F { .. }
            | Self::PutAlphaMaskBytes { .. }
            | Self::PutAlphaBytes { .. }
            | Self::ExtractBandBytes { .. }
            | Self::ExtractBandNativeAvx512F { .. } => self.assess_convert_and_extract(input),
            Self::GetBBoxDwordAvx512F { .. }
            | Self::GetBBoxU16Avx512F { .. }
            | Self::GetBBoxF32Avx512F { .. }
            | Self::GetBBoxU8PairAvx512F { .. }
            | Self::GetBBoxBytePixelsAvx512F { .. }
            | Self::RotateVectorBytes { .. }
            | Self::RotateTypedAvx512F { .. } => self.assess_bbox_and_rotate(input),
            Self::TransformByteKernels { .. }
            | Self::TransformF32AffineBilinear { .. }
            | Self::TransformF32ProjectiveBilinear { .. }
            | Self::TransformF32MeshBilinear { .. }
            | Self::TransformF32MeshNearest { .. }
            | Self::TransformI32AffineBilinear { .. }
            | Self::TransformI32AffineNearest { .. }
            | Self::TransformI32ProjectiveBilinear { .. }
            | Self::TransformI32ProjectiveNearest { .. }
            | Self::TransformI32MeshBilinear { .. }
            | Self::TransformI32MeshNearest { .. }
            | Self::TransformI16Affine { .. } => self.assess_transform(input),
            Self::PutPixelSpan { .. }
            | Self::RgbaPixelWriteRun
            | Self::TransposeRgbaAvx2
            | Self::TransposeRgbaX86_64Tiled { .. }
            | Self::TransposeAvx512FNative32 { .. }
            | Self::TransposeNativeBytes { .. } => self.assess_pixel_and_transpose(input),
            _ => unreachable!("mode or geometry assessment received another guard"),
        }
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    fn assess_convert_and_extract(self, input: StrategyInputs) -> GuardAssessment {
        match self {
            Self::ConvertTargetMode(target) => guards::convert_target_guard(input, target, false),
            Self::ConvertTargetModeNonEmpty(target) => {
                guards::convert_target_guard(input, target, true)
            }
            Self::ConvertBinaryAvx512F {
                source_bytes_per_pixel,
            } => guards::convert_binary_avx512f_guard(input, source_bytes_per_pixel),
            Self::ConvertF32ByteProjectionAvx512F { target_mode } => {
                guards::convert_f32_byte_projection_avx512f_guard(input, target_mode)
            }
            Self::ConvertF32LabAvx512F => guards::convert_f32_lab_avx512f_guard(input),
            Self::ConvertF32Packed16Avx512F { target_mode } => {
                guards::convert_f32_packed16_avx512f_guard(input, target_mode)
            }
            Self::ConvertI16Avx512F { target_mode } => {
                guards::convert_i16_avx512f_guard(input, target_mode)
            }
            Self::ConvertFourByteAvx512F {
                target_mode,
                source_bytes_per_pixel,
            } => {
                guards::convert_four_byte_avx512f_guard(input, target_mode, source_bytes_per_pixel)
            }
            Self::ConvertRgb24Avx512F { target_mode } => {
                guards::convert_rgb24_avx512f_guard(input, target_mode)
            }
            Self::PutAlphaMaskBytes {
                channels,
                minimum_pixels,
            } => guards::alpha_mask_guard(input, channels, minimum_pixels),
            Self::PutAlphaBytes {
                channels,
                minimum_pixels,
            } => guards::put_alpha_bytes_guard(input, channels, minimum_pixels),
            Self::ExtractBandBytes { channels } => {
                guards::extract_band_bytes_guard(input, channels)
            }
            Self::ExtractBandNativeAvx512F {
                channels,
                sample_bytes,
                bands,
                minimum_pixels,
            } => guards::extract_band_native_avx512f_guard(
                input,
                channels,
                sample_bytes,
                bands,
                minimum_pixels,
            ),
            _ => unreachable!("convert and extraction assessment received another guard"),
        }
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    fn assess_bbox_and_rotate(self, input: StrategyInputs) -> GuardAssessment {
        match self {
            Self::GetBBoxDwordAvx512F {
                bytes_per_pixel,
                minimum_row_bytes,
            } => guards::get_bbox_dword_avx512f_guard(input, bytes_per_pixel, minimum_row_bytes),
            Self::GetBBoxU16Avx512F {
                channels,
                minimum_row_bytes,
            } => guards::get_bbox_u16_avx512f_guard(input, channels, minimum_row_bytes),
            Self::GetBBoxF32Avx512F {
                channels,
                minimum_row_bytes,
            } => guards::get_bbox_f32_avx512f_guard(input, channels, minimum_row_bytes),
            Self::GetBBoxU8PairAvx512F { minimum_row_bytes } => {
                guards::get_bbox_u8_pair_avx512f_guard(input, minimum_row_bytes)
            }
            Self::GetBBoxBytePixelsAvx512F {
                bytes_per_pixel,
                minimum_row_bytes,
            } => guards::get_bbox_byte_pixels_avx512f_guard(
                input,
                bytes_per_pixel,
                minimum_row_bytes,
            ),
            Self::RotateVectorBytes {
                channels,
                force_nearest,
                bilinear,
            } => guards::rotate_vector_bytes_guard(input, channels, force_nearest, bilinear),
            Self::RotateTypedAvx512F { channels } => {
                guards::rotate_typed_avx512f_guard(input, channels)
            }
            _ => unreachable!("bounding-box and rotation assessment received another guard"),
        }
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    fn assess_pixel_and_transpose(self, input: StrategyInputs) -> GuardAssessment {
        match self {
            Self::PutPixelSpan { channels } => guards::pixel_span_guard(input, channels),
            Self::RgbaPixelWriteRun => guards::pixel_write_run_guard(input),
            Self::TransposeRgbaAvx2 => guards::rgba_transpose_avx2_guard(input),
            Self::TransposeRgbaX86_64Tiled {
                tile_min_dimension,
                minimum_pixels,
                block_size,
            } => guards::rgba_transpose_x86_64_tiled_guard(
                input,
                tile_min_dimension,
                minimum_pixels,
                block_size,
            ),
            Self::TransposeAvx512FNative32 {
                minimum_dimension,
                max_pixels,
            } => guards::transpose_avx512f_native32_guard(input, minimum_dimension, max_pixels),
            Self::TransposeNativeBytes {
                channels,
                allow_empty,
            } => guards::native_transpose_bytes_guard(input, channels, allow_empty),
            _ => unreachable!("pixel and transpose assessment received another guard"),
        }
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    fn assess_transform(self, input: StrategyInputs) -> GuardAssessment {
        match self {
            Self::TransformByteKernels {
                channels,
                minimum_output_width,
                affine_nearest,
                affine_bilinear,
                projective_nearest,
            } => guards::transform_byte_kernels_guard(
                input,
                channels,
                minimum_output_width,
                affine_nearest,
                affine_bilinear,
                projective_nearest,
            ),
            Self::TransformF32AffineBilinear {
                minimum_output_width,
            } => guards::transform_f32_affine_bilinear_guard(input, minimum_output_width),
            Self::TransformF32ProjectiveBilinear {
                minimum_output_width,
            } => guards::transform_f32_projective_bilinear_guard(input, minimum_output_width),
            Self::TransformF32MeshBilinear {
                minimum_record_width,
            } => guards::transform_f32_mesh_bilinear_guard(input, minimum_record_width),
            Self::TransformF32MeshNearest {
                minimum_record_width,
            } => guards::transform_f32_mesh_nearest_guard(input, minimum_record_width),
            Self::TransformI32AffineBilinear {
                minimum_output_width,
            } => guards::transform_i32_affine_bilinear_guard(input, minimum_output_width),
            Self::TransformI32AffineNearest {
                minimum_output_width,
            } => guards::transform_i32_affine_nearest_guard(input, minimum_output_width),
            Self::TransformI32ProjectiveBilinear {
                minimum_output_width,
            } => guards::transform_i32_projective_bilinear_guard(input, minimum_output_width),
            Self::TransformI32ProjectiveNearest {
                minimum_output_width,
            } => guards::transform_i32_projective_nearest_guard(input, minimum_output_width),
            Self::TransformI32MeshBilinear {
                minimum_record_width,
            } => guards::transform_i32_mesh_bilinear_guard(input, minimum_record_width),
            Self::TransformI32MeshNearest {
                minimum_record_width,
            } => guards::transform_i32_mesh_nearest_guard(input, minimum_record_width),
            Self::TransformI16Affine { nearest, bilinear } => {
                guards::transform_i16_affine_guard(input, nearest, bilinear)
            }
            _ => unreachable!("Transform assessment received another guard"),
        }
    }

    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    fn assess_native(self, input: StrategyInputs) -> GuardAssessment {
        match self {
            Self::ReduceNativeByteVector { channels } => {
                guards::reduce_native_byte_vector_guard(input, channels)
            }
            Self::ReduceAvx512Byte2x2 { channels } => {
                guards::reduce_avx512_byte_2x2_guard(input, channels)
            }
            Self::ReduceF32Vector { lanes } => guards::reduce_f32_vector_guard(input, lanes),
            Self::ReduceI32Vector { lanes } => guards::reduce_i32_vector_guard(input, lanes),
            Self::NativeBytePrefix { channels } => {
                guards::native_byte_prefix_guard(input, channels)
            }
            Self::NativeByteAvx512Invert { channels } => {
                guards::native_byte_avx512_invert_guard(input, channels)
            }
            Self::PadAvx512F {
                channels,
                sample_bytes,
            } => guards::pad_avx512f_guard(input, channels, sample_bytes),
            Self::NativeTypedAvx512Invert {
                bytes_per_pixel,
                sample_bytes,
            } => guards::native_typed_avx512_invert_guard(input, bytes_per_pixel, sample_bytes),
            Self::NativeMirrorRows { channels } => {
                guards::native_mirror_rows_guard(input, channels)
            }
            Self::NativePointwiseBytes { channels } => {
                guards::native_pointwise_bytes_guard(input, channels)
            }
            Self::NativePointwiseBytesAtLeast {
                channels,
                minimum_bytes,
            } => guards::native_pointwise_bytes_at_least_guard(input, channels, minimum_bytes),
            Self::NativeByteAvx512Pointwise { channels } => {
                guards::native_byte_avx512_pointwise_guard(input, channels)
            }
            Self::NativePointwiseBytesIncludingEmpty { channels } => {
                guards::native_pointwise_bytes_including_empty_guard(input, channels)
            }
            Self::NativeCropBytes { channels } => guards::native_crop_bytes_guard(input, channels),
            Self::NativeCropBorderBytes { channels } => {
                guards::native_crop_border_bytes_guard(input, channels)
            }
            Self::ExactNativeRows { channels } => guards::exact_native_rows_guard(input, channels),
            Self::GetExtremaI32Avx512F => guards::get_extrema_i32_avx512f_guard(input),
            Self::GetProjectionVectorRow {
                bytes_per_pixel,
                minimum_row_bytes,
            } => guards::get_projection_vector_row_guard(input, bytes_per_pixel, minimum_row_bytes),
            Self::PutDataNative { channels, payloads } => {
                guards::put_data_native_guard(input, channels, payloads)
            }
            Self::PutDataNativeAtLeast {
                channels,
                payloads,
                minimum_data_bytes,
            } => guards::put_data_native_at_least_guard(
                input,
                channels,
                payloads,
                minimum_data_bytes,
            ),
            Self::EffectSpreadBytes { channels } => {
                guards::effect_spread_bytes_guard(input, channels)
            }
            Self::EffectNoiseVector => guards::effect_noise_vector_guard(input),
            Self::EffectMandelbrotVector => guards::effect_mandelbrot_vector_guard(input),
            Self::NativeBytes { channels } => guards::native_bytes_guard(input, channels),
            Self::ExpandVector { channels } => guards::expand_vector_guard(input, channels),
            Self::ExpandAvx512F {
                channels,
                minimum_output_bytes,
            } => guards::expand_avx512f_guard(input, channels, minimum_output_bytes),
            Self::CheckedNativeBytes { channels } => {
                guards::checked_native_bytes_guard(input, channels)
            }
            _ => unreachable!("native assessment received another guard"),
        }
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn assess_composite(self, input: StrategyInputs) -> GuardAssessment {
        match self {
            Self::PasteLMaskNeon {
                mode,
                channels,
                minimum_clipped_width,
            } => guards::paste_l_mask_neon_guard(input, mode, channels, minimum_clipped_width),
            Self::AlphaCompositeVector { channels } => {
                guards::alpha_composite_vector_guard(input, channels)
            }
            Self::AlphaCompositeAvx512F {
                channels,
                minimum_pixels,
            } => guards::alpha_composite_avx512f_guard(input, channels, minimum_pixels),
            Self::MergeRgbInterleave => guards::merge_rgb_interleave_guard(input),
            Self::MergeNativeInterleave {
                target_mode,
                channels,
            } => guards::merge_native_interleave_guard(input, target_mode, channels),
            Self::MergeAvx512FInterleave {
                target_mode,
                channels,
                minimum_pixels,
            } => {
                guards::merge_avx512f_interleave_guard(input, target_mode, channels, minimum_pixels)
            }
            Self::BlendNativeVector {
                channels,
                compatible_modes,
            } => guards::blend_native_vector_guard(input, channels, compatible_modes),
            Self::CompositeNativeByteVector { mode, channels } => {
                guards::composite_native_byte_vector_guard(input, mode, channels)
            }
            Self::CompositeLMaskNeon {
                mode,
                channels,
                minimum_clipped_width,
            } => guards::composite_l_mask_neon_guard(input, mode, channels, minimum_clipped_width),
            _ => unreachable!("composition assessment received another guard"),
        }
    }

    // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
    // VERIFY: source=reviewed@2027-01-02/la-gaussian-performance-guard; parity=pending; benchmark=pending
    pub(in crate::compute::registry::support) fn assess_for_mode(
        self,
        input: StrategyInputs,
        source_mode: Mode,
    ) -> GuardAssessment {
        // NOTE: The LA radius-one vector implementation measured slower than
        // the fused serial path on the 1024×768 public workload. Keep large
        // requests on the same-mode Default strategy until it is optimized.
        if cfg!(target_arch = "aarch64")
            && source_mode == Mode::ImageLumaA8
            && matches!(self, Self::FilterNativeByteBlur { channels: 2 })
            && let crate::compute::registry::support::RequestFacts::GaussianBlur { sigma_bits } =
                input.request
        {
            let sigma = f32::from_bits(sigma_bits).abs();
            let radius = crate::compute::helpers::filters::gaussian_blur_three_pass_radius(sigma);
            if sigma.is_finite()
                && (1.0..2.0).contains(&radius)
                && u64::from(input.width) * u64::from(input.height) >= 1024 * 768
            {
                return GuardAssessment::Ineligible;
            }
        }
        // Prepared Convert returns a typed source identity before reaching a
        // target kernel, so every target-specific route must reject identity.
        let convert_target = match self {
            Self::ConvertTargetMode(target) | Self::ConvertTargetModeNonEmpty(target) => {
                Some(target)
            }
            Self::ConvertBinaryAvx512F { .. } => Some(Mode::One),
            Self::ConvertF32LabAvx512F => Some(Mode::ImageLab8),
            Self::ConvertF32ByteProjectionAvx512F { target_mode }
            | Self::ConvertF32Packed16Avx512F { target_mode }
            | Self::ConvertI16Avx512F { target_mode }
            | Self::ConvertFourByteAvx512F { target_mode, .. }
            | Self::ConvertRgb24Avx512F { target_mode }
            | Self::ConvertTargetPixelsAvx512F { target_mode, .. } => Some(target_mode),
            _ => None,
        };
        if convert_target == Some(source_mode) {
            return GuardAssessment::Ineligible;
        }
        self.assess(input)
    }
}
