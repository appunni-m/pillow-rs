//! Pure Rust image processing with a Pillow-compatible core API.
//!
//! `pillow-rs` is the runtime-independent image crate used by the Python and
//! WebAssembly bindings in this workspace. It takes Rust primitives, image
//! buffers, typed raster modes, and font bytes as input; binding crates are
//! responsible for translating Pillow mode strings, Python objects, JavaScript
//! objects, file paths, and host I/O before calling into this crate.
//!
//! # Design Boundary
//!
//! Core modules do not depend on Python or JavaScript runtime types. Public
//! functions model Pillow behavior where practical, but their contracts are
//! expressed in Rust terms: [`Image`] values, [`crate::raster::DynamicImage`]
//! buffers, [`FreeTypeFont`] values, and [`PilError`] failures.
//!
//! # Allocation Safety
//!
//! Image allocation paths validate dimensions before allocating. This prevents
//! zero-sized images, integer overflow, and accidental attacker-controlled large
//! allocations before a pixel buffer is created.
//!
//! # Modes And Layout
//!
//! Rust image APIs use the Pillow-owned [`Mode`] enum, and materialized images
//! carry their exact identity in [`crate::raster::DynamicImage`]. Python and
//! JavaScript bindings parse Pillow mode strings before calling typed core
//! operations. Raw byte APIs return tightly packed pixels in the image's
//! current mode unless a method says otherwise.
//!
//! # Feature Flags
//!
//! - `gpu` enables the wgpu/WebGPU backend where an operation has a shader.
//! - `parallel` opt-in enables Rayon-backed Parallel CPU row and pixel paths;
//!   CPU architecture strategies and GPU execution stay thread-scheduler
//!   independent.
//! - `image-codecs-all` enables all codec features exposed through
//!   `image-slash-star`; individual codec features can be selected instead.
//!
//! CPU execution remains the fallback path. Feature flags should not change the
//! public Pillow-style contract of an operation.
//!
//! # Public API Boundary
//!
//! `pillow-rs/src/lib.rs` is the public API root for this crate. Root symbols
//! are re-exported here; feature-gated test controls live in `test_api.rs`.
//! Implementation modules are private crate internals; downstream callers,
//! including the Python and WebAssembly bindings, must use the exact root
//! symbols re-exported below such as [`Image`], [`FreeTypeFont`], [`Draw`],
//! [`imageops_grayscale`], and [`imagefont_getbbox`].
//!
//! # Quick Start
//!
//! ```
//! use pillow_rs::{Image, Mode};
//!
//! let image = Image::new(4, 4, Mode::ImageRgb8, (0, 128, 255, 255)).unwrap();
//! assert_eq!(image.size().unwrap(), (4, 4));
//! assert_eq!(image.mode().unwrap(), "RGB");
//! ```
//!
//! # Converting Modes
//!
//! ```
//! use pillow_rs::{Image, Mode};
//!
//! let rgb = Image::new(2, 2, Mode::ImageRgb8, (255, 0, 0, 255)).unwrap();
//! let gray = rgb.convert(Mode::ImageLuma8, None, None, None, None).unwrap();
//! assert_eq!(gray.mode().unwrap(), "L");
//! assert_eq!(gray.tobytes().unwrap().len(), 4);
//! ```
//!
// AS PER DESIGN — DO NOT REMOVE:
//   These allows are explicitly deferred. pillow-rs must eventually:
//   1. Replace unwrap() with expect() explaining invariants
//   2. Prefer Result propagation for recoverable failures
//   3. Replace .map().unwrap_or() with .map_or()
//   4. Remove redundant clones
//   5. Replace manual loop indexing with iter()/enumerate()
//   Tracked at docs/ARCHITECTURE.md (existing Clippy allowances). Remove each when addressed.
// The `image` dev dependency is consumed by the comparison benchmark, not this library target.
#![allow(unused_crate_dependencies)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]
#![allow(clippy::unwrap_in_result)]
#![allow(clippy::map_unwrap_or)]
#![allow(clippy::redundant_clone)]
#![allow(clippy::needless_range_loop)]
// PIL API compatibility — many functions have 8+ parameters matching PIL signatures
#![allow(clippy::too_many_arguments)]

#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "avx512f"
))]
compile_error!(
    "build pillow-rs for a baseline x86 target; AVX-512F is dispatched through runtime-checked leaf strategies"
);

#[cfg(feature = "parallel")]
use rayon as _;

/// Validated image dimensions and allocation-size helpers.
mod checked_dims;
/// Pillow-compatible color parsing and color-space conversion.
mod color;
/// CPU operation strategies, including SIMD architecture choices, and GPU dispatch.
mod compute;
/// Pillow-compatible drawing primitives and text rendering.
mod draw;
/// Error types shared by core image, drawing, color, and format operations.
mod error;
/// Pillow-compatible font loading and `_imagingft` adapter behavior.
mod font;
/// Lightweight image format identifiers.
mod format;
/// High-level image object and Pillow-style image methods.
mod image;
/// Rust-owned state for Pillow's host-neutral image-sequence iterator.
mod image_sequence;
/// Shared helpers for converting between image buffers and modes.
mod image_utils;
/// Exact Pillow-compatible RGB-to-LAB byte conversion.
mod lab;
/// Reusable image operation implementations.
mod ops;
#[cfg(feature = "parallel")]
/// Feature-gated Rayon helpers reserved for the later `pool_parallel` executor.
mod par;
/// Two-dimensional vector paths used by drawing APIs.
mod path;
/// Declarative operation pipeline types used by compute backends.
///
/// See [`pipeline::PipelineOp`] for the operation descriptor carried through
/// lazy image pipelines.
mod pipeline;
/// Pillow-owned materialized pixel storage and raster primitives.
mod raster;

/// Test-build-only controls for deterministic target fault contracts.
#[cfg(feature = "test-api")]
mod test_api;

#[cfg(feature = "test-api")]
pub use crate::test_api::BackendSupportEntry;
#[cfg(feature = "test-api")]
pub use crate::test_api::arm_fault;
#[cfg(feature = "test-api")]
pub use crate::test_api::audit_cpu_strategy_declarations;
#[cfg(feature = "test-api")]
pub use crate::test_api::backend_cpu_supports;
#[cfg(feature = "test-api")]
pub use crate::test_api::backend_gpu_supports;
#[cfg(feature = "test-api")]
pub use crate::test_api::backend_simd_supports;
#[cfg(feature = "test-api")]
pub use crate::test_api::backend_support_matrix_json;
#[cfg(feature = "test-api")]
pub use crate::test_api::backend_support_registry;
#[cfg(feature = "test-api")]
pub use crate::test_api::clear_fault;
#[cfg(feature = "test-api")]
pub use crate::test_api::set_cpu_architecture as set_migration_test_cpu_architecture;

pub use crate::color::ColorOutputMode;
pub use crate::color::ColorValue;
pub use crate::color::PaletteColorInput;
pub use crate::color::color_has_explicit_alpha;
pub use crate::color::getcolor;
pub use crate::color::palette_getcolor;
pub use crate::color::palette_getcolor_append;
pub use crate::color::palette_getcolor_validate;
pub use crate::color::palette_getcolor_validate_input;
pub use crate::color::palette_to_text;
pub use crate::color::parse_color_str;
pub use crate::color::parse_color_str_unclamped;
pub use crate::color::resolve_new_color;
pub use crate::compute::Architecture;
pub use crate::compute::Backend;
pub use crate::compute::BandIndexRule;
#[cfg(feature = "gpu")]
pub use crate::compute::BatchError;
#[cfg(feature = "gpu")]
pub use crate::compute::BatchErrorKind;
#[cfg(feature = "gpu")]
pub use crate::compute::BatchKey;
#[cfg(feature = "gpu")]
pub use crate::compute::BatchOutput;
#[cfg(feature = "gpu")]
pub use crate::compute::BatchResult;
#[doc(hidden)]
pub use crate::compute::CpuExecutionRoute;
pub use crate::compute::DrawRequestKind;
pub use crate::compute::DrawTextMaskKind;
pub use crate::compute::ExecutionContext;
pub use crate::compute::ExpandFillRule;
pub use crate::compute::F32RankCompatibility;
pub use crate::compute::FallbackReason;
#[cfg(feature = "gpu")]
#[doc(hidden)]
pub use crate::compute::GpuAdapterInfo;
#[cfg(feature = "gpu")]
pub use crate::compute::GpuBatchConfig;
#[cfg(feature = "gpu")]
pub use crate::compute::GpuBatchExecutor;
#[cfg(feature = "gpu")]
pub use crate::compute::GpuBatchStats;
#[cfg(feature = "gpu")]
pub use crate::compute::GpuImage;
pub use crate::compute::ImplementationId;
pub use crate::compute::ImplementationSupport;
pub use crate::compute::InputContract;
pub use crate::compute::MergeBandModeRule;
pub use crate::compute::ModeChannelCapacity;
pub use crate::compute::ModeSupport;
pub use crate::compute::OperationId;
pub use crate::compute::OperationModeRoute;
pub use crate::compute::OperationModeTransition;
pub use crate::compute::OperationRouteGuard;
pub use crate::compute::OperationRouteOutcome;
pub use crate::compute::OperationRoutePath;
pub use crate::compute::OperationRouteStage;
pub use crate::compute::OperationSupport;
pub use crate::compute::OperationTargetComposition;
pub use crate::compute::OperationTargetCompositionKind;
pub use crate::compute::OperationTransitionSource;
pub use crate::compute::OperationValueResult;
pub use crate::compute::OutputModeRule;
pub use crate::compute::PadFillRule;
pub use crate::compute::PaletteKnowledge;
pub use crate::compute::PasteInputRules;
pub use crate::compute::PasteMaskRule;
pub use crate::compute::PayloadOutput;
pub use crate::compute::PipelineOperationTelemetry;
pub use crate::compute::PipelineResourceTelemetry;
pub use crate::compute::PipelineStrategyTelemetry;
#[doc(hidden)]
pub use crate::compute::PipelineTelemetryOrigin;
pub use crate::compute::PipelineTelemetrySample;
pub use crate::compute::PixelValueShape;
pub use crate::compute::PixelWriteRunFacts;
pub use crate::compute::RejectionKind;
pub use crate::compute::RequestFacts;
pub use crate::compute::SecondaryInputFacts;
pub use crate::compute::StrategyGuard;
pub use crate::compute::StrategyInputs;
pub use crate::compute::StrategySelection;
pub use crate::compute::SupportAssessment;
pub use crate::compute::SupportScope;
pub use crate::compute::UnresolvedGuard;
pub use crate::compute::active_backends;
pub use crate::compute::available_backends;
pub use crate::compute::backend_enabled;
pub use crate::compute::disable_backend;
pub use crate::compute::enable_backend;
#[cfg(feature = "gpu")]
#[doc(hidden)]
pub use crate::compute::gpu_adapter_inventory;
#[cfg(feature = "gpu")]
#[doc(hidden)]
pub use crate::compute::selected_gpu_adapter_info;
pub use crate::draw::Draw;
pub use crate::draw::DrawBoxInput;
pub use crate::draw::DrawCircleCenterInput;
pub use crate::draw::DrawColorInput;
#[doc(hidden)]
pub use crate::draw::DrawCurveJointPlan;
pub use crate::draw::DrawPointsInput;
#[doc(hidden)]
pub use crate::draw::DrawTextFillValue;
#[doc(hidden)]
pub use crate::draw::DrawTextLine;
#[doc(hidden)]
pub use crate::draw::DrawTextLinesCallbacks;
#[doc(hidden)]
pub use crate::draw::DrawTextMaskCallbacks;
#[doc(hidden)]
pub use crate::draw::DrawTextMaskPosition;
#[doc(hidden)]
pub use crate::draw::DrawTextRouteCallbacks;
#[doc(hidden)]
pub use crate::draw::DrawTextRouteCheck;
#[doc(hidden)]
pub use crate::draw::FloodFillAccess;
#[doc(hidden)]
pub use crate::draw::FloodFillError;
#[doc(hidden)]
pub use crate::draw::PreparedFloodFill;
pub use crate::draw::RegularPolygonCircle;
pub use crate::draw::RegularPolygonSides;
#[doc(hidden)]
pub use crate::draw::RoundedRectangleBounds;
#[doc(hidden)]
pub use crate::draw::RoundedRectangleColor;
#[doc(hidden)]
pub use crate::draw::RoundedRectangleDrawStep;
#[doc(hidden)]
pub use crate::draw::RoundedRectangleEarlyPath;
#[doc(hidden)]
pub use crate::draw::RoundedRectangleOutlineBorder;
#[doc(hidden)]
pub use crate::draw::RoundedRectangleOutlineCallbacks;
#[doc(hidden)]
pub use crate::draw::RoundedRectanglePreparationCallbacks;
#[doc(hidden)]
pub use crate::draw::RoundedRectanglePreparationError;
#[doc(hidden)]
pub use crate::draw::RoundedRectanglePreparedGeometry;
#[doc(hidden)]
pub use crate::draw::RoundedRectangleProgram;
#[doc(hidden)]
pub use crate::draw::RoundedRectangleProgramCallbacks;
#[doc(hidden)]
pub use crate::draw::RoundedRectangleProgramError;
#[doc(hidden)]
pub use crate::draw::RoundedRectangleProgramResponse;
#[doc(hidden)]
pub use crate::draw::RoundedRectangleProgramStep;
#[doc(hidden)]
pub use crate::draw::draw_custom_font_mask_with_callbacks;
#[doc(hidden)]
pub use crate::draw::draw_text_bbox_font_mode;
#[doc(hidden)]
pub use crate::draw::draw_text_lines_with_callbacks;
#[doc(hidden)]
pub use crate::draw::draw_uses_direct_text_route;
#[doc(hidden)]
pub use crate::draw::execute_floodfill;
pub use crate::draw::normalize_draw_box;
pub use crate::draw::normalize_draw_circle_center;
pub use crate::draw::normalize_draw_width;
pub use crate::draw::normalize_rounded_rectangle_box;
pub use crate::draw::outline_curve_points;
#[doc(hidden)]
pub use crate::draw::prepare_floodfill;
#[doc(hidden)]
pub use crate::draw::prepare_floodfill_with_execution_route;
#[doc(hidden)]
pub use crate::draw::prepare_rounded_rectangle_with_callbacks;
#[doc(hidden)]
pub use crate::draw::rounded_rectangle_outline_bounds_with_callbacks;
pub use crate::error::PilError;
pub use crate::font::FontLengthAndBounds;
pub use crate::font::FontMaskAndBounds;
pub use crate::font::FontMaskAndOffset;
pub use crate::font::FontSizeAndOffset;
pub use crate::font::FontTextBounds;
pub use crate::font::FreeTypeFont;
pub use crate::font::ImageFontBBoxValue;
pub use crate::font::ImageFontFaceInfo;
pub use crate::font::ImageFontLoadOptions;
pub use crate::font::ImageFontSourceInput;
pub use crate::font::ImageFontTextBoundsCallbacks;
pub use crate::font::ImageFontTextInput;
pub use crate::font::ImageFontTextLine;
pub use crate::font::ImageFontTextOptions;
pub use crate::font::ImageFontTextPositionArithmetic;
pub use crate::font::ImageFontTextPositionCallbacks;
pub use crate::font::ImageFontTextPositionComparison;
pub use crate::font::ImageFontTextScaling;
pub use crate::font::ImageFontTextWrapCallbacks;
pub use crate::font::ImageFontTextWrapResult;
pub use crate::font::ImageFontTextWrapWidthCheck;
pub use crate::font::ImageFontVariantOptions;
pub use crate::font::ImageFontVariationAxesInput;
pub use crate::font::ImageFontVariationAxis;
pub use crate::font::ImageFontVariationNameInput;
pub use crate::font::mask_image as imagefont_mask_image;
pub use crate::font::normalize_font_bbox;
pub use crate::font::normalize_layout_engine;
pub use crate::font::pilfont::PilFont;
pub use crate::font::pilfont::PilFontGlyphImage;
pub use crate::font::pilfont::PilFontMask;
pub use crate::font::pilfont::PilFontMode;
pub use crate::font::pilfont::PilFontTextInput;
pub use crate::font::transposed_bbox;
pub use crate::font::validate_transposed_length;
#[doc(hidden)]
pub use crate::image::ArrowExportBuffer;
#[doc(hidden)]
pub use crate::image::ArrowImportLayout;
pub use crate::image::ChannelSelector;
pub use crate::image::ExifCompatFields;
pub use crate::image::FormattedExtrema;
pub use crate::image::FormattedImageData;
pub use crate::image::FormattedPixelValue;
pub use crate::image::Image;
pub use crate::image::ImageInfoValue;
pub use crate::image::ImagingCoreBytesInput;
#[doc(hidden)]
pub use crate::image::ImagingCoreTransparencyKey;
pub use crate::image::NewColorInput;
pub use crate::image::OpenFormatsInput;
pub use crate::image::OpenModeInput;
pub use crate::image::PaletteColorComponent;
pub use crate::image::PaletteModel;
pub use crate::image::PaletteTransparency;
pub use crate::image::PutAlphaInput;
pub use crate::image::PutDataExecutionContext;
pub use crate::image::PutDataInput;
pub use crate::image::PutDataValue;
pub use crate::image::PutDataValueKind;
pub use crate::image::PutPixelValue;
pub use crate::image::RawDecoderPlan;
#[doc(hidden)]
pub use crate::image::validate_arrow_import_size;
pub use crate::path::ImagePath;
// Preserve the original public Rust paths after adopting host-neutral names.
// Remove these aliases only as part of an explicit breaking-release decision.
#[doc(hidden)]
pub use crate::image::NewColorInput as PythonNewColorInput;
#[doc(hidden)]
pub use crate::image::OpenFormatsInput as PythonOpenFormatsInput;
#[doc(hidden)]
pub use crate::image::OpenModeInput as PythonOpenModeInput;
pub use crate::image::StatHistogram;
#[doc(hidden)]
pub use crate::image::StatInteger;
pub use crate::image::StatNumber;
pub use crate::image::StatPropertyRequest;
pub use crate::image::StatResult;
pub use crate::image::StatSeries;
pub use crate::image::StatValue;
pub use crate::image::imaging_core_to_bytes;
pub use crate::image::prepare_exif_compat;
#[doc(hidden)]
pub use crate::image::stat_count_nonnegative_by;
pub use crate::image::stat_from_big_integer_histogram;
pub use crate::image::stat_from_histogram;
pub use crate::image::stat_from_integer_histogram;
pub use crate::image::stat_from_list;
pub use crate::image::stat_histogram_property;
#[doc(hidden)]
pub use crate::image::stat_median_nonnegative_by;
pub use crate::image::validate_open_inputs;
#[doc(hidden)]
pub use crate::image::validate_open_inputs as validate_python_open_inputs;
pub use crate::image::validate_open_source_bytes;
#[doc(hidden)]
pub use crate::image::validate_open_source_bytes as validate_python_open_source_bytes;
pub use crate::image_sequence::ImageSequenceIterator;
pub use crate::ops::analysis::HistogramExtrema;
pub use crate::ops::analysis::ImageAnalysisMask;
pub use crate::ops::analysis::validate_transparency_mask;
pub use crate::ops::array::ArrayLayout;
pub use crate::ops::array::from_resolved_array_interface;
pub use crate::ops::array::resolve_array_layout;
pub use crate::ops::chops::add as chops_add;
pub use crate::ops::chops::add_modulo as chops_add_modulo;
pub use crate::ops::chops::constant as chops_constant;
pub use crate::ops::chops::darker as chops_darker;
pub use crate::ops::chops::difference as chops_difference;
pub use crate::ops::chops::duplicate as chops_duplicate;
pub use crate::ops::chops::hard_light as chops_hard_light;
pub use crate::ops::chops::invert as chops_invert;
pub use crate::ops::chops::lighter as chops_lighter;
pub use crate::ops::chops::logical_and as chops_logical_and;
pub use crate::ops::chops::logical_or as chops_logical_or;
pub use crate::ops::chops::logical_xor as chops_logical_xor;
pub use crate::ops::chops::multiply as chops_multiply;
pub use crate::ops::chops::offset as chops_offset;
pub use crate::ops::chops::offset_with_default as chops_offset_with_default;
pub use crate::ops::chops::overlay as chops_overlay;
pub use crate::ops::chops::screen as chops_screen;
pub use crate::ops::chops::soft_light as chops_soft_light;
pub use crate::ops::chops::subtract as chops_subtract;
pub use crate::ops::chops::subtract_modulo as chops_subtract_modulo;
#[doc(hidden)]
pub use crate::ops::convert::ConvertInputOutput;
#[doc(hidden)]
pub use crate::ops::convert::ConvertInputPlan;
#[doc(hidden)]
pub use crate::ops::convert::ConvertMatrixTruthiness;
pub use crate::ops::convert::ConvertModeInput;
#[doc(hidden)]
pub use crate::ops::convert::ConvertModeInput as PythonConvertModeInput;
#[doc(hidden)]
pub use crate::ops::convert::ConvertPaletteColor;
pub use crate::ops::convert::ConvertPaletteInput;
#[doc(hidden)]
pub use crate::ops::convert::ConvertPaletteInput as PythonConvertPaletteInput;
#[doc(hidden)]
pub use crate::ops::convert::ConvertTransparencyInfoDelta;
#[doc(hidden)]
pub use crate::ops::convert::ConvertTransparencyInputKind;
#[doc(hidden)]
pub use crate::ops::convert::ConvertTransparencyPreflight;
#[doc(hidden)]
pub use crate::ops::convert::ConvertTransparencyValue;
#[doc(hidden)]
pub use crate::ops::convert::ConvertWarning;
pub use crate::ops::convert::DitherInput;
#[doc(hidden)]
pub use crate::ops::convert::DitherInput as PythonDitherInput;
pub use crate::ops::convert::normalize_convert_dither;
#[doc(hidden)]
pub use crate::ops::convert::normalize_convert_dither as normalize_python_convert_dither;
pub use crate::ops::convert::validate_convert_dither;
#[doc(hidden)]
pub use crate::ops::convert::validate_convert_dither as validate_python_convert_dither;
pub use crate::ops::filter::prepare_kernel;
pub use crate::ops::filter::validate_kernel_coefficients;
pub use crate::ops::imageops::CenteringInput;
#[doc(hidden)]
pub use crate::ops::imageops::EXIF_XMP_ATTRIBUTE_PREFIX;
#[doc(hidden)]
pub use crate::ops::imageops::EXIF_XMP_ATTRIBUTE_SUFFIX;
#[doc(hidden)]
pub use crate::ops::imageops::EXIF_XMP_ELEMENT_PREFIX;
#[doc(hidden)]
pub use crate::ops::imageops::EXIF_XMP_ELEMENT_SUFFIX;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsAspectArithmetic;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsAspectCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsAspectComparison;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsAspectOperation;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsAspectRouteCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsAspectSize;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsAutocontrastCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsAutocontrastLoopIndex;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsAutocontrastResultCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsAutocontrastSourceCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsBorderCallbacks;
pub use crate::ops::imageops::ImageOpsColor;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsColorizeCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsCropCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsCropRouteCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsEqualizeCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsExifXmpValue;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsExpandCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsExpandGeometryCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsFitCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsFitConstant;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsFitRouteCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsInvertCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsLutBuildCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsLutCallbacks;
pub use crate::ops::imageops::ImageOpsMask;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsNativeSizeCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsNativeSizeProperty;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsPadAxis;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsPadCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsPadRouteCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsPaletteLutCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsPosterizeCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsScaleCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsScaleRouteCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::ImageOpsSolarizeCallbacks;
#[doc(hidden)]
pub use crate::ops::imageops::PadFillPreflight;
#[doc(hidden)]
pub use crate::ops::imageops::PadGeometryPreflight;
#[doc(hidden)]
pub use crate::ops::imageops::PadPreflight;
#[doc(hidden)]
pub use crate::ops::imageops::PreparedExpandFill;
pub use crate::ops::imageops::SolarizeInput;
#[doc(hidden)]
pub use crate::ops::imageops::aspect_size_with_route_callbacks as imageops_aspect_size_with_route_callbacks;
pub use crate::ops::imageops::autocontrast as imageops_autocontrast;
#[doc(hidden)]
pub use crate::ops::imageops::autocontrast_lut_from_histogram as imageops_autocontrast_lut_from_histogram;
#[doc(hidden)]
pub use crate::ops::imageops::autocontrast_lut_with_callbacks as imageops_autocontrast_lut_with_callbacks;
#[doc(hidden)]
pub use crate::ops::imageops::autocontrast_result_from_lut_with_callbacks as imageops_autocontrast_result_from_lut_with_callbacks;
#[doc(hidden)]
pub use crate::ops::imageops::autocontrast_with_callbacks as imageops_autocontrast_with_callbacks;
pub use crate::ops::imageops::autocontrast_with_mask as imageops_autocontrast_with_mask;
pub use crate::ops::imageops::autocontrast_with_options as imageops_autocontrast_with_options;
pub use crate::ops::imageops::autocontrast_with_options_and_mask as imageops_autocontrast_with_options_and_mask;
pub use crate::ops::imageops::colorize as imageops_colorize;
#[doc(hidden)]
pub use crate::ops::imageops::colorize_with_callbacks as imageops_colorize_with_callbacks;
pub use crate::ops::imageops::contain as imageops_contain;
#[doc(hidden)]
pub use crate::ops::imageops::contain_geometry_preflight as imageops_contain_geometry_preflight;
pub use crate::ops::imageops::contain_with_input as imageops_contain_with_input;
pub use crate::ops::imageops::cover as imageops_cover;
#[doc(hidden)]
pub use crate::ops::imageops::cover_geometry_preflight as imageops_cover_geometry_preflight;
pub use crate::ops::imageops::cover_with_input as imageops_cover_with_input;
pub use crate::ops::imageops::crop as imageops_crop;
#[doc(hidden)]
pub use crate::ops::imageops::crop_box_geometry_preflight as imageops_crop_box_geometry_preflight;
#[doc(hidden)]
pub use crate::ops::imageops::crop_box_with_callbacks as imageops_crop_box_with_callbacks;
#[doc(hidden)]
pub use crate::ops::imageops::crop_box_with_route_callbacks as imageops_crop_box_with_route_callbacks;
pub use crate::ops::imageops::equalize as imageops_equalize;
#[doc(hidden)]
pub use crate::ops::imageops::equalize_lut_from_histogram as imageops_equalize_lut_from_histogram;
#[doc(hidden)]
pub use crate::ops::imageops::equalize_with_callbacks as imageops_equalize_with_callbacks;
pub use crate::ops::imageops::equalize_with_mask as imageops_equalize_with_mask;
pub use crate::ops::imageops::exif_get_orientation;
pub use crate::ops::imageops::exif_remove_orientation;
#[doc(hidden)]
pub use crate::ops::imageops::exif_remove_xmp_orientation;
pub use crate::ops::imageops::exif_transpose as imageops_exif_transpose;
#[doc(hidden)]
pub use crate::ops::imageops::exif_transpose_with_orientation as imageops_exif_transpose_with_orientation;
#[doc(hidden)]
pub use crate::ops::imageops::exif_transpose_with_orientation_and_context as imageops_exif_transpose_with_orientation_and_context;
pub use crate::ops::imageops::expand as imageops_expand;
#[doc(hidden)]
pub use crate::ops::imageops::expand_canvas_with_prepared_fill as imageops_expand_canvas_with_prepared_fill;
#[doc(hidden)]
pub use crate::ops::imageops::expand_with_callbacks as imageops_expand_with_callbacks;
pub use crate::ops::imageops::expand_with_input as imageops_expand_with_input;
pub use crate::ops::imageops::expand_with_margins as imageops_expand_with_margins;
pub use crate::ops::imageops::expand_with_margins_and_input as imageops_expand_with_margins_and_input;
#[doc(hidden)]
pub use crate::ops::imageops::finish_expand_fill_palette_from_host as imageops_finish_expand_fill_palette_from_host;
pub use crate::ops::imageops::fit as imageops_fit;
#[doc(hidden)]
pub use crate::ops::imageops::fit_box_with_callbacks as imageops_fit_box_with_callbacks;
#[doc(hidden)]
pub use crate::ops::imageops::fit_box_with_route_callbacks as imageops_fit_box_with_route_callbacks;
#[doc(hidden)]
pub use crate::ops::imageops::fit_geometry_preflight as imageops_fit_geometry_preflight;
pub use crate::ops::imageops::fit_with_input as imageops_fit_with_input;
pub use crate::ops::imageops::flip as imageops_flip;
pub use crate::ops::imageops::grayscale as imageops_grayscale;
#[doc(hidden)]
pub use crate::ops::imageops::imageops_lut_with_palette_callbacks;
pub use crate::ops::imageops::invert_ops as imageops_invert;
#[doc(hidden)]
pub use crate::ops::imageops::invert_with_callbacks as imageops_invert_with_callbacks;
pub use crate::ops::imageops::mirror as imageops_mirror;
#[doc(hidden)]
pub use crate::ops::imageops::native_size_pair_with_callbacks as imageops_native_size_pair_with_callbacks;
pub use crate::ops::imageops::pad as imageops_pad;
#[doc(hidden)]
pub use crate::ops::imageops::pad_fallback_with_callbacks as imageops_pad_fallback_with_callbacks;
#[doc(hidden)]
pub use crate::ops::imageops::pad_fill_preflight as imageops_pad_fill_preflight;
#[doc(hidden)]
pub use crate::ops::imageops::pad_filter_preflight as imageops_pad_filter_preflight;
#[doc(hidden)]
pub use crate::ops::imageops::pad_geometry_preflight as imageops_pad_geometry_preflight;
#[doc(hidden)]
pub use crate::ops::imageops::pad_preflight_with_input as imageops_pad_preflight_with_input;
pub use crate::ops::imageops::pad_with_input as imageops_pad_with_input;
#[doc(hidden)]
pub use crate::ops::imageops::pad_with_input_and_containment as imageops_pad_with_input_and_containment;
#[doc(hidden)]
pub use crate::ops::imageops::pad_with_preflight as imageops_pad_with_preflight;
#[doc(hidden)]
pub use crate::ops::imageops::pad_with_preflight_and_fill as imageops_pad_with_preflight_and_fill;
#[doc(hidden)]
pub use crate::ops::imageops::pad_with_route_callbacks as imageops_pad_with_route_callbacks;
#[doc(hidden)]
pub use crate::ops::imageops::parse_imageops_filter_input;
pub use crate::ops::imageops::posterize as imageops_posterize;
#[doc(hidden)]
pub use crate::ops::imageops::posterize_with_callbacks as imageops_posterize_with_callbacks;
#[doc(hidden)]
pub use crate::ops::imageops::prepare_expand_fill_for_mode as imageops_prepare_expand_fill_for_mode;
#[doc(hidden)]
pub use crate::ops::imageops::scale_geometry_preflight as imageops_scale_geometry_preflight;
#[doc(hidden)]
pub use crate::ops::imageops::scale_size_with_callbacks as imageops_scale_size_with_callbacks;
pub use crate::ops::imageops::scale_with_input as imageops_scale_with_input;
#[doc(hidden)]
pub use crate::ops::imageops::scale_with_route_callbacks as imageops_scale_with_route_callbacks;
pub use crate::ops::imageops::solarize as imageops_solarize;
#[doc(hidden)]
pub use crate::ops::imageops::solarize_comparison_table as imageops_solarize_comparison_table;
#[doc(hidden)]
pub use crate::ops::imageops::solarize_with_callbacks as imageops_solarize_with_callbacks;
pub use crate::ops::imageops::solarize_with_input as imageops_solarize_with_input;
pub use crate::ops::imageops::validate_colorize_mode as imageops_validate_colorize_mode;
pub use crate::ops::imageops::validate_deform_resample as imageops_validate_deform_resample;
#[doc(hidden)]
pub use crate::ops::imageops::validate_expand_output_size_for_mode as imageops_validate_expand_output_size_for_mode;
#[doc(hidden)]
pub use crate::ops::imageops::validate_prepared_expand_output_size as imageops_validate_prepared_expand_output_size;
pub use crate::ops::module_fns::EvalInputKind;
#[doc(hidden)]
pub use crate::ops::module_fns::MergeCallbackContract;
pub use crate::ops::module_fns::MergeInput;
pub use crate::ops::module_fns::alpha_composite as image_alpha_composite;
pub use crate::ops::module_fns::alpha_composite_with_execution_context as image_alpha_composite_with_execution_context;
pub use crate::ops::module_fns::blend as image_blend;
#[doc(hidden)]
pub use crate::ops::module_fns::blend_eager as image_blend_eager;
pub use crate::ops::module_fns::composite as image_composite;
pub use crate::ops::module_fns::composite_with_execution_context as image_composite_with_execution_context;
pub use crate::ops::module_fns::effect_mandelbrot as image_effect_mandelbrot;
pub use crate::ops::module_fns::effect_mandelbrot_with_extent as image_effect_mandelbrot_with_extent;
pub use crate::ops::module_fns::effect_noise as image_effect_noise;
pub use crate::ops::module_fns::effect_noise_from_size as image_effect_noise_from_size;
pub use crate::ops::module_fns::effect_spread as image_effect_spread;
pub use crate::ops::module_fns::eval as image_eval;
pub use crate::ops::module_fns::eval_callable as image_eval_callable;
pub use crate::ops::module_fns::eval_explicit_same_mode as image_eval_explicit_same_mode;
pub use crate::ops::module_fns::eval_explicit_same_mode_with_execution_context as image_eval_explicit_same_mode_with_execution_context;
pub use crate::ops::module_fns::eval_float as image_eval_float;
#[doc(hidden)]
pub use crate::ops::module_fns::eval_float_with_execution_context as image_eval_float_with_execution_context;
pub use crate::ops::module_fns::eval_point_callable as image_eval_point_callable;
#[doc(hidden)]
pub use crate::ops::module_fns::eval_point_i32 as image_eval_point_i32;
pub use crate::ops::module_fns::eval_point_mode as image_eval_point_mode;
pub use crate::ops::module_fns::eval_point_mode_replicated_for_image as image_eval_point_mode_replicated_for_image;
#[doc(hidden)]
pub use crate::ops::module_fns::eval_point_mode_replicated_for_image_with_execution_context as image_eval_point_mode_replicated_for_image_with_execution_context;
#[doc(hidden)]
pub use crate::ops::module_fns::eval_point_mode_with_execution_context as image_eval_point_mode_with_execution_context;
pub use crate::ops::module_fns::eval_point_transform as image_eval_point_transform;
#[doc(hidden)]
pub use crate::ops::module_fns::eval_point_transform_with_execution_context as image_eval_point_transform_with_execution_context;
pub use crate::ops::module_fns::eval_replicated_for_image as image_eval_replicated_for_image;
#[doc(hidden)]
pub use crate::ops::module_fns::eval_replicated_for_image_with_execution_context as image_eval_replicated_for_image_with_execution_context;
pub use crate::ops::module_fns::eval_validated as image_eval_validated;
#[doc(hidden)]
pub use crate::ops::module_fns::eval_validated_with_execution_context as image_eval_validated_with_execution_context;
pub use crate::ops::module_fns::frombytes as image_frombytes;
pub use crate::ops::module_fns::frombytes_owned as image_frombytes_owned;
pub use crate::ops::module_fns::frombytes_owned_with_plan as image_frombytes_owned_with_plan;
pub use crate::ops::module_fns::frombytes_with_plan as image_frombytes_with_plan;
pub use crate::ops::module_fns::linear_gradient as image_linear_gradient;
#[doc(hidden)]
pub use crate::ops::module_fns::make_float_lut as image_eval_float_lut;
pub use crate::ops::module_fns::make_lut;
pub use crate::ops::module_fns::merge as image_merge;
#[doc(hidden)]
pub use crate::ops::module_fns::merge_callback_contract as image_merge_callback_contract;
pub use crate::ops::module_fns::merge_inputs as image_merge_inputs;
#[doc(hidden)]
pub use crate::ops::module_fns::merge_inputs_eager as image_merge_inputs_eager;
pub use crate::ops::module_fns::radial_gradient as image_radial_gradient;
#[doc(hidden)]
pub use crate::ops::module_fns::try_composite_eager as image_try_composite_eager;
pub use crate::ops::module_fns::validate_eval_input;
#[doc(hidden)]
pub use crate::ops::module_fns::validate_point_lut_length;
pub use crate::ops::param_filters::Color3DLutTable;
pub use crate::ops::param_filters::PreparedColor3DLut;
pub use crate::ops::param_filters::color3dlut_check_size;
pub use crate::ops::param_filters::color3dlut_generate_table;
pub use crate::ops::param_filters::color3dlut_prepare_table;
pub use crate::ops::param_filters::color3dlut_repr;
pub use crate::ops::param_filters::color3dlut_transform_table;
pub use crate::ops::param_filters::prepare_color3dlut;
pub use crate::ops::param_filters::prepare_color3dlut_imaging_core;
pub use crate::ops::paste::AlphaCompositeBox;
#[doc(hidden)]
pub use crate::ops::paste::AlphaCompositeCropPlan;
pub use crate::ops::paste::PasteBoxInput;
#[doc(hidden)]
pub use crate::ops::paste::PasteBoxInput as PythonPasteBox;
#[doc(hidden)]
pub use crate::ops::paste::PasteBoxPlan;
pub use crate::ops::paste::PasteColorComponent;
pub use crate::ops::paste::PasteMaskInput;
#[doc(hidden)]
pub use crate::ops::paste::PasteMaskInput as PythonPasteMask;
pub use crate::ops::paste::PasteSource;
pub use crate::ops::paste::PasteSourceInput;
#[doc(hidden)]
pub use crate::ops::paste::PasteSourceInput as PythonPasteSource;
#[doc(hidden)]
pub use crate::ops::paste::PasteSourcePlan;
pub use crate::ops::quantize::QuantizePalette;
#[doc(hidden)]
pub use crate::ops::resize::ReducingGapCallbackPlan;
#[doc(hidden)]
pub use crate::ops::resize::ReducingGapPlan;
pub use crate::ops::resize::ResampleInput;
#[doc(hidden)]
pub use crate::ops::resize::ResizeBounds;
#[doc(hidden)]
pub use crate::ops::resize::ThumbnailPlan;
pub use crate::ops::resize::parse_resample;
pub use crate::ops::resize::parse_resample_input;
#[doc(hidden)]
pub use crate::ops::resize::resize_reducing_gap_bounds;
#[doc(hidden)]
pub use crate::ops::resize::resize_reducing_gap_filter_support;
#[doc(hidden)]
pub use crate::ops::rotate::PreparedRotate;
pub use crate::ops::rotate::RotateExpandInput;
pub use crate::ops::rotate::RotatePointInput;
pub use crate::ops::rotate::RotateResampleInput;
pub use crate::ops::rotate::normalize_rotate;
#[doc(hidden)]
pub use crate::ops::rotate::normalize_rotate as normalize_python_rotate;
#[doc(hidden)]
pub use crate::ops::transform::PreparedTransformFill;
#[doc(hidden)]
pub use crate::ops::transform::PreparedTransformOutput;
pub use crate::ops::transform::ReduceBox;
pub use crate::ops::transform::ReduceFactor;
pub use crate::ops::transform::TransformData;
pub use crate::ops::transform::TransformFill;
#[doc(hidden)]
pub use crate::ops::transform::TransformMeshAccumulator;
#[doc(hidden)]
pub use crate::ops::transform::TransformPaletteAction;
#[doc(hidden)]
pub use crate::ops::transform::transform_resample_public_error;
pub use crate::ops::transpose::TransposeInput;
pub use crate::ops::transpose::normalize_transpose_input;
pub use crate::ops::transpose::normalize_transposed_font_input;
pub use crate::ops::transpose::transpose_name_from_int;
pub use crate::ops::utils::align_row_to_32;
pub use crate::pipeline::AutocontrastOptions;
pub use crate::pipeline::ColorMode;
pub use crate::pipeline::DitherMethod;
pub use crate::pipeline::ExpandMargins;
pub use crate::pipeline::PasteAliases;
pub use crate::pipeline::PipelineOp;
pub use crate::pipeline::ResampleFilter;
pub use crate::pipeline::TransformMethod;
pub use crate::pipeline::TransposeMethod;
pub use crate::raster::ColorType;
pub use crate::raster::ConvertBuffer;
pub use crate::raster::DynamicImage;
pub use crate::raster::EncodableLayout;
pub use crate::raster::Enlargeable;
pub use crate::raster::EnumeratePixels;
pub use crate::raster::EnumeratePixelsMut;
pub use crate::raster::EnumerateRows;
pub use crate::raster::EnumerateRowsMut;
pub use crate::raster::ExtendedColorType;
pub use crate::raster::FromColor;
pub use crate::raster::FromPrimitive;
pub use crate::raster::GenericImage;
pub use crate::raster::GenericImageView;
pub use crate::raster::GrayAlphaImage;
pub use crate::raster::GrayImage;
pub use crate::raster::ImageBuffer;
pub use crate::raster::Luma;
pub use crate::raster::LumaA;
pub use crate::raster::Mode;
pub use crate::raster::Pixel;
pub use crate::raster::Pixels;
pub use crate::raster::PixelsMut;
pub use crate::raster::Primitive;
pub use crate::raster::RasterError;
pub use crate::raster::Rect;
pub use crate::raster::Rgb;
pub use crate::raster::Rgb32FImage;
pub use crate::raster::RgbImage;
pub use crate::raster::Rgba;
pub use crate::raster::Rgba32FImage;
pub use crate::raster::RgbaImage;
pub use crate::raster::Rows;
pub use crate::raster::RowsMut;

pub use crate::font::public_api::imagefont_font_format;
pub use crate::font::public_api::imagefont_from_bytes;
pub use crate::font::public_api::imagefont_from_bytes_with_options;
pub use crate::font::public_api::imagefont_from_source;
pub use crate::font::public_api::imagefont_get_transposed_mask;
pub use crate::font::public_api::imagefont_get_transposed_mask_input;
pub use crate::font::public_api::imagefont_get_variation_axes;
pub use crate::font::public_api::imagefont_get_variation_names;
pub use crate::font::public_api::imagefont_getbbox;
#[cfg(feature = "test-api")]
pub use crate::font::public_api::imagefont_getbbox_binary;
#[cfg(feature = "test-api")]
pub use crate::font::public_api::imagefont_getbbox_binary_bytes;
pub use crate::font::public_api::imagefont_getbbox_bytes;
pub use crate::font::public_api::imagefont_getbbox_bytes_with_options;
pub use crate::font::public_api::imagefont_getbbox_input_with_options;
pub use crate::font::public_api::imagefont_getbbox_with_optional_font;
pub use crate::font::public_api::imagefont_getbbox_with_options;
pub use crate::font::public_api::imagefont_getlength;
pub use crate::font::public_api::imagefont_getlength_bytes;
pub use crate::font::public_api::imagefont_getlength_bytes_with_options;
pub use crate::font::public_api::imagefont_getlength_input_with_options;
pub use crate::font::public_api::imagefont_getlength_with_optional_font;
pub use crate::font::public_api::imagefont_getlength_with_optional_font_input;
pub use crate::font::public_api::imagefont_getlength_with_options;
pub use crate::font::public_api::imagefont_getmask;
pub use crate::font::public_api::imagefont_getmask_bytes;
pub use crate::font::public_api::imagefont_getmask_bytes_with_options;
pub use crate::font::public_api::imagefont_getmask_input_with_options;
pub use crate::font::public_api::imagefont_getmask_with_options;
pub use crate::font::public_api::imagefont_getmask2;
pub use crate::font::public_api::imagefont_getmask2_bytes;
pub use crate::font::public_api::imagefont_getmask2_bytes_with_options;
pub use crate::font::public_api::imagefont_getmask2_bytes_with_start;
pub use crate::font::public_api::imagefont_getmask2_input_with_options;
pub use crate::font::public_api::imagefont_getmask2_with_options;
pub use crate::font::public_api::imagefont_getmask2_with_start;
pub use crate::font::public_api::imagefont_getmetrics;
pub use crate::font::public_api::imagefont_getname;
pub use crate::font::public_api::imagefont_getname_optional;
pub use crate::font::public_api::imagefont_has_variations;
pub use crate::font::public_api::imagefont_is_scalable;
pub use crate::font::public_api::imagefont_load_default;
pub use crate::font::public_api::imagefont_multiline_textbbox;
pub use crate::font::public_api::imagefont_multiline_textbbox_with_optional_font;
pub use crate::font::public_api::imagefont_multiline_textbbox_with_optional_font_input;
pub use crate::font::public_api::imagefont_native_face_attrs;
pub use crate::font::public_api::imagefont_native_face_info;
pub use crate::font::public_api::imagefont_native_getlength_26dot6;
pub use crate::font::public_api::imagefont_native_getlength_26dot6_input;
pub use crate::font::public_api::imagefont_native_getsize;
pub use crate::font::public_api::imagefont_native_getsize_input;
pub use crate::font::public_api::imagefont_native_getvaraxes;
pub use crate::font::public_api::imagefont_native_getvarnames;
pub use crate::font::public_api::imagefont_native_render;
pub use crate::font::public_api::imagefont_native_render_input;
pub use crate::font::public_api::imagefont_native_setvaraxes;
pub use crate::font::public_api::imagefont_native_setvarname;
#[cfg(feature = "test-api")]
pub use crate::font::public_api::imagefont_render_text_binary;
pub use crate::font::public_api::imagefont_set_variation_by_axes;
pub use crate::font::public_api::imagefont_set_variation_by_axes_input;
pub use crate::font::public_api::imagefont_set_variation_by_name;
pub use crate::font::public_api::imagefont_set_variation_by_name_input;
pub use crate::font::public_api::imagefont_size;
pub use crate::font::public_api::imagefont_text_bbox;
pub use crate::font::public_api::imagefont_text_bbox_bytes;
#[doc(hidden)]
pub use crate::font::public_api::imagefont_text_font_mode;
#[doc(hidden)]
pub use crate::font::public_api::imagefont_text_layout_bbox;
#[doc(hidden)]
pub use crate::font::public_api::imagefont_text_layout_bbox_input;
#[doc(hidden)]
pub use crate::font::public_api::imagefont_text_layout_bbox_with_callbacks;
#[doc(hidden)]
pub use crate::font::public_api::imagefont_text_length;
#[doc(hidden)]
pub use crate::font::public_api::imagefont_text_scaling;
#[doc(hidden)]
pub use crate::font::public_api::imagefont_text_split_positions;
#[doc(hidden)]
pub use crate::font::public_api::imagefont_text_split_positions_input;
#[doc(hidden)]
pub use crate::font::public_api::imagefont_text_split_with_callbacks;
#[doc(hidden)]
pub use crate::font::public_api::imagefont_text_wrap;
#[doc(hidden)]
pub use crate::font::public_api::imagefont_text_wrap_scaled;
#[doc(hidden)]
pub use crate::font::public_api::imagefont_text_wrap_with_callbacks;
pub use crate::font::public_api::imagefont_textbbox_at_with_optional_font;
pub use crate::font::public_api::imagefont_textbbox_at_with_optional_font_input;
pub use crate::font::public_api::imagefont_variant;
pub use crate::font::public_api::imagefont_variant_with_options;
