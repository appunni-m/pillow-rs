//! StrategyGuard evaluation grouped by execution family.

use super::{GuardAssessment, StrategyGuard, StrategyInputs, guards};
use crate::raster::Mode;

impl StrategyGuard {
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(in crate::compute::registry::support) fn assess(
        self,
        input: StrategyInputs,
    ) -> GuardAssessment {
        match self {
            Self::Always => GuardAssessment::Satisfied,
            Self::DrawNativeSpans => guards::draw_native_spans_guard(input),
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
            | Self::ColorSaturationVector { .. }
            | Self::ColorSaturationAvx512F { .. }
            | Self::ChopsEqualDimensions { .. }
            | Self::ChopsAddSubtractVector { .. }
            | Self::ChopsOffsetNativeBytes { .. }
            | Self::ChopsOffsetNativeI16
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
            | Self::RotateVectorBytes { .. }
            | Self::TransformByteKernels { .. }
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
            | Self::PutDataNative { .. }
            | Self::EffectSpreadBytes { .. }
            | Self::EffectNoiseVector
            | Self::EffectMandelbrotVector
            | Self::NativeBytes { .. }
            | Self::ExpandVector { .. }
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

    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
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
            Self::ChopsOffsetNativeI16 => guards::chops_offset_native_i16_guard(input),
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

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    fn assess_mode_and_geometry(self, input: StrategyInputs) -> GuardAssessment {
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
            Self::RotateVectorBytes {
                channels,
                force_nearest,
                bilinear,
            } => guards::rotate_vector_bytes_guard(input, channels, force_nearest, bilinear),
            Self::TransformByteKernels {
                channels,
                affine_nearest,
                affine_bilinear,
                projective_nearest,
            } => guards::transform_byte_kernels_guard(
                input,
                channels,
                affine_nearest,
                affine_bilinear,
                projective_nearest,
            ),
            Self::TransformI16Affine { nearest, bilinear } => {
                guards::transform_i16_affine_guard(input, nearest, bilinear)
            }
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
            _ => unreachable!("mode or geometry assessment received another guard"),
        }
    }

    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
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
            Self::PutDataNative { channels, payloads } => {
                guards::put_data_native_guard(input, channels, payloads)
            }
            Self::EffectSpreadBytes { channels } => {
                guards::effect_spread_bytes_guard(input, channels)
            }
            Self::EffectNoiseVector => guards::effect_noise_vector_guard(input),
            Self::EffectMandelbrotVector => guards::effect_mandelbrot_vector_guard(input),
            Self::NativeBytes { channels } => guards::native_bytes_guard(input, channels),
            Self::ExpandVector { channels } => guards::expand_vector_guard(input, channels),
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

    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(in crate::compute::registry::support) fn assess_for_mode(
        self,
        input: StrategyInputs,
        source_mode: Mode,
    ) -> GuardAssessment {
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
            | Self::ConvertRgb24Avx512F { target_mode } => Some(target_mode),
            _ => None,
        };
        if convert_target == Some(source_mode) {
            return GuardAssessment::Ineligible;
        }
        self.assess(input)
    }
}
