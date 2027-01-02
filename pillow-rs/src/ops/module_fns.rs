//! Pillow `Image` module-level functions.
//!
//! These functions mirror surfaces such as `Image.merge`, `Image.blend`,
//! `Image.composite`, `Image.eval`, and synthetic image effects.

use std::sync::Arc;

use crate::compute::ExecutionContext;
use crate::compute::registry::support::{
    InputContract, MergeBandModeRule, ModeSupport, OperationId, PaletteKnowledge, RequestFacts,
    SecondaryInputFacts, StrategyInputs,
};
use crate::error::PilError;
use crate::image::Image;
use crate::pipeline::PipelineOp;
use crate::raster::Mode;

mod point;
pub use point::{
    EvalInputKind, eval, eval_callable, eval_explicit_same_mode,
    eval_explicit_same_mode_with_execution_context, eval_float, eval_float_with_execution_context,
    eval_point_callable, eval_point_i32, eval_point_mode, eval_point_mode_replicated_for_image,
    eval_point_mode_replicated_for_image_with_execution_context,
    eval_point_mode_with_execution_context, eval_point_transform,
    eval_point_transform_with_execution_context, eval_replicated, eval_replicated_for_image,
    eval_replicated_for_image_with_execution_context, eval_validated,
    eval_validated_with_execution_context, make_float_lut, make_lut, validate_eval_input,
    validate_point_lut_length,
};

/// Creates an image from raw bytes using Pillow's supported raw decoder.
///
/// Decoder selection is part of the public operation contract, not a binding
/// concern. Host adapters pass the decoder name through after extracting it.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub fn frombytes(
    mode: Mode,
    size: (u32, u32),
    data: &[u8],
    decoder_name: &str,
) -> Result<Image, PilError> {
    if decoder_name != "raw" {
        return Err(PilError::IOError(format!(
            "decoder {decoder_name} not available"
        )));
    }
    Image::frombytes(mode, size, data)
}

/// Creates an image from an owned raw byte buffer, avoiding a second copy for
/// raw raster modes when the decoder can adopt the supplied allocation.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub fn frombytes_owned(
    mode: Mode,
    size: (u32, u32),
    data: Vec<u8>,
    decoder_name: &str,
) -> Result<Image, PilError> {
    if decoder_name != "raw" {
        return Err(PilError::IOError(format!(
            "decoder {decoder_name} not available"
        )));
    }
    Image::frombytes_owned(mode, size, data)
}

/// Creates an image using a validated raw decoder plan.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub fn frombytes_with_plan(
    size: (u32, u32),
    data: &[u8],
    decoder_name: &str,
    plan: crate::image::RawDecoderPlan,
) -> Result<Image, PilError> {
    if decoder_name != "raw" {
        return Err(PilError::IOError(format!(
            "decoder {decoder_name} not available"
        )));
    }
    plan.decode(size, data)
}

/// Creates an image from an owned buffer using a validated raw decoder plan.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub fn frombytes_owned_with_plan(
    size: (u32, u32),
    data: Vec<u8>,
    decoder_name: &str,
    plan: crate::image::RawDecoderPlan,
) -> Result<Image, PilError> {
    if decoder_name != "raw" {
        return Err(PilError::IOError(format!(
            "decoder {decoder_name} not available"
        )));
    }
    plan.decode_owned(size, data)
}

/// Composites `im2` over `im1` and returns a new image.
// VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
pub fn alpha_composite(im1: &Image, im2: &Image) -> Result<Image, PilError> {
    let (_, context) = im1.cpu_arch_execution_route_advisory();
    alpha_composite_with_execution_context(im1, im2, context)
}

/// Composites under a route captured by a composed public caller.
// VERIFY: source=reviewed@2027-01-02/borrow-loaded-alpha; parity=pass@2027-01-02/native-arm64-alpha-composite; benchmark=fail@2027-01-02/native-arm64-alpha-composite-latency
#[doc(hidden)]
pub fn alpha_composite_with_execution_context(
    im1: &Image,
    im2: &Image,
    context: crate::compute::ExecutionContext,
) -> Result<Image, PilError> {
    // Loaded images have no graph to bind and load is a no-op. Borrow them
    // directly so their retained metadata does not need to be cloned.
    let loaded_inputs = matches!(im1, Image::Loaded(_)) && matches!(im2, Image::Loaded(_));
    if loaded_inputs {
        if let Some(result) = try_eager_cpu_alpha_composite(im1, im2, context)? {
            return Ok(result);
        }
    }
    let mut background = im1.clone().with_execution_context(context);
    background.load()?;
    let mut overlay = im2.clone().with_execution_context(context);
    overlay.load()?;
    if !loaded_inputs {
        if let Some(result) = try_eager_cpu_alpha_composite(&background, &overlay, context)? {
            return Ok(result);
        }
    }
    let mut result = background.copy();
    result.alpha_composite_full_frame(&overlay)?;
    result.load_with_execution_context(context)?;
    Ok(result.with_execution_context(context))
}

/// Executes the same full-frame CPU strategy without constructing a second
/// lazy graph for the already loaded operands. Other routes retain normal
/// pipeline admission and error ordering.
// VERIFY: source=reviewed@2027-01-02/alpha-composite-eager; parity=pending; benchmark=pending
fn try_eager_cpu_alpha_composite(
    background: &Image,
    overlay: &Image,
    context: ExecutionContext,
) -> Result<Option<Image>, PilError> {
    use crate::compute::registry::support::OperationInputs;
    use crate::compute::{Backend, preferred_active_backend};

    if context.backend() != Backend::Cpu
        || !matches!(
            preferred_active_backend(),
            Ok(Some((Backend::Cpu | Backend::Simd, _)))
        )
    {
        return Ok(None);
    }
    let mode = background.mode_identity()?;
    if !matches!(mode, Mode::ImageLumaA8 | Mode::ImageRgba8) || overlay.mode_identity()? != mode {
        return Ok(None);
    }
    let destination = background.materialized_shared_for_ops()?;
    let source = overlay.materialized_shared_for_ops()?;
    let input = OperationInputs {
        image: destination.as_ref(),
        palette: background.palette_input(),
    };
    let output = crate::compute::execute_eager_cpu_arch_image_operation_with_context(
        "AlphaComposite",
        destination.as_ref(),
        context,
        None,
        None,
        |context| {
            let prepared = crate::compute::pool_cpu::ops::composite::ops::prepare(
                input,
                source,
                (0, 0),
                (0, 0),
                context,
            )?;
            let selection = *prepared.selection();
            Ok((prepared.execute()?, selection))
        },
    )?;
    background.from_derived_dynamic(output).map(Some)
}

type MergeLayoutContract = (
    usize,
    MergeBandModeRule,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

/// Python-visible callback order derived from Merge's typed support contract.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct MergeCallbackContract {
    /// Number of input bands required by the requested output mode.
    pub expected_band_count: usize,
    /// Mode required for bands after the first, when the Pillow wrapper checks one.
    pub subsequent_band_mode: Option<Mode>,
    /// Error text for an incorrect band count.
    pub count_rejection: &'static str,
    /// Error text for an invalid later-band mode.
    pub mode_rejection: &'static str,
    /// Error text for a band whose dimensions differ from band zero.
    pub size_rejection: &'static str,
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
fn merge_layout_contract(mode: Mode) -> Result<MergeLayoutContract, PilError> {
    let mode_support = OperationId::Merge.support().for_mode(mode);
    mode_support.validate_mode()?;
    let ModeSupport::Supported { inputs, .. } = mode_support else {
        unreachable!("validated Merge mode support was rejected")
    };
    for contract in inputs {
        if let InputContract::MergeBandLayout {
            band_count,
            mode_rule,
            count_rejection,
            first_mode_rejection,
            mode_rejection,
            size_rejection,
        } = *contract
        {
            return Ok((
                band_count,
                mode_rule,
                count_rejection,
                first_mode_rejection,
                mode_rejection,
                size_rejection,
            ));
        }
    }
    Err(PilError::InternalError(
        "Merge support omitted its band layout contract".into(),
    ))
}

/// Returns host callback constraints from the same declaration used by Merge.
///
/// Python adapters use this to preserve `Image.merge`'s observable order while
/// keeping all mode and arity rules in the core support contract.
#[doc(hidden)]
// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub fn merge_callback_contract(mode: Mode) -> Result<MergeCallbackContract, PilError> {
    let (
        expected_band_count,
        mode_rule,
        count_rejection,
        _first_mode_rejection,
        mode_rejection,
        size_rejection,
    ) = merge_layout_contract(mode)?;
    let subsequent_band_mode = match mode_rule {
        MergeBandModeRule::ExactTarget if expected_band_count > 1 => Some(mode),
        MergeBandModeRule::ExactTarget => None,
        MergeBandModeRule::LumaOrFirstPalette => Some(Mode::ImageLuma8),
    };
    Ok(MergeCallbackContract {
        expected_band_count,
        subsequent_band_mode,
        count_rejection,
        mode_rejection,
        size_rejection,
    })
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
fn validate_merge_shape(mode: Mode, band_count: usize) -> Result<(), PilError> {
    let (expected, _, count_rejection, _, _, _) = merge_layout_contract(mode)?;
    if band_count != expected {
        return Err(PilError::ValueError(count_rejection.into()));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
fn validate_merge_bands(mode: Mode, bands: &[Image]) -> Result<(), PilError> {
    let (_, mode_rule, _, first_mode_rejection, mode_rejection, size_rejection) =
        merge_layout_contract(mode)?;
    match mode_rule {
        MergeBandModeRule::ExactTarget => {
            if bands[0].mode_identity()? != mode {
                return Err(PilError::ValueError(first_mode_rejection.into()));
            }
        }
        MergeBandModeRule::LumaOrFirstPalette => {
            for band in bands.iter().skip(1) {
                // Pillow checks each later band's mode before its size, then
                // leaves band zero's native storage check to ImagingMerge.
                if band.mode_identity()? != Mode::ImageLuma8 {
                    return Err(PilError::ValueError(mode_rejection.into()));
                }
                let band_size = band.size()?;
                let first_size = bands[0].size()?;
                if band_size != first_size {
                    return Err(PilError::ValueError(size_rejection.into()));
                }
            }
            if !matches!(
                bands[0].mode_identity()?,
                Mode::One | Mode::ImageLuma8 | Mode::ImagePalette8
            ) {
                return Err(PilError::ValueError(first_mode_rejection.into()));
            }
        }
    }
    Ok(())
}

/// Host-neutral input classification for `Image.merge` bands.
#[derive(Debug, Clone)]
pub enum MergeInput {
    /// A Rust image extracted by a binding.
    Image(Box<Image>),
    /// A non-image host value, retaining only its type name for the
    /// Pillow-compatible attribute error raised by the merge implementation.
    Invalid(String),
}

/// Merges single-band images into a multi-band image.
///
/// `mode` determines the required band count. Pillow's byte layouts include
/// `L`, `La`, `PA`, `RGB`, `RGBX`, `RGBA`, `RGBa`, `YCbCr`, `HSV`, `LAB`, and
/// `CMYK`; the typed scalar layouts `1`, `I`, `F`, `P`, and `I;16*` are also
/// accepted.
///
/// # Errors
///
/// Returns [`PilError::ValueError`] when `mode` is unsupported or `bands` has
/// the wrong length.
// TODO(pillow-rs#3ptb): add fallible Image cloning for retained merge inputs;
// constructing the pipeline-owned `Arc<[Image]>` cannot currently report MemoryError.
// VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
pub fn merge(mode: Mode, bands: &[Image]) -> Result<Image, PilError> {
    validate_merge_shape(mode, bands.len())?;
    validate_merge_bands(mode, bands)?;

    Ok(Image::push_op(
        &bands[0],
        PipelineOp::Merge {
            mode,
            bands: bands.to_vec().into(),
        },
    ))
}

/// Merges host-extracted band inputs while keeping invalid-item handling in
/// the core contract.
///
/// Binding layers may only classify a host value as an image or retain its
/// type name. They must not decide whether a missing item means a mode error,
/// an arity error, or an invalid band. Preserve that ordering here and let the
/// existing mode/arity validation remain the single source of truth.
// TODO(pillow-rs#3ptb): add fallible Image cloning and retained merge-input
// construction so both temporary and pipeline-owned copies report errors.
// VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
pub fn merge_inputs(mode: Mode, bands: &[MergeInput]) -> Result<Image, PilError> {
    validate_merge_shape(mode, bands.len())?;
    let mut images = Vec::with_capacity(bands.len());
    for band in bands {
        match band {
            MergeInput::Image(image) => images.push((**image).clone()),
            MergeInput::Invalid(type_name) => {
                return Err(PilError::AttributeError(format!(
                    "'{type_name}' object has no attribute 'load'"
                )));
            }
        }
    }
    merge(mode, &images)
}

/// Executes a host Merge at its eager boundary using the existing CPU strategy.
// VERIFY: source=reviewed@2027-01-02/merge-eager-boundary; parity=pending; benchmark=pending
#[doc(hidden)]
pub fn merge_inputs_eager(
    mode: Mode,
    bands: Vec<MergeInput>,
    route: Option<crate::compute::CpuExecutionRoute>,
) -> Result<Image, PilError> {
    use crate::compute::registry::support::OperationInputs;
    use crate::compute::{Backend, preferred_active_backend};

    validate_merge_shape(mode, bands.len())?;
    let mut images = Vec::with_capacity(bands.len());
    for band in bands {
        match band {
            MergeInput::Image(image) => images.push(*image),
            MergeInput::Invalid(type_name) => {
                return Err(PilError::AttributeError(format!(
                    "'{type_name}' object has no attribute 'load'"
                )));
            }
        }
    }
    validate_merge_bands(mode, &images)?;
    let context = route
        .map(|route| route.context())
        .unwrap_or_else(|| images[0].cpu_arch_execution_route_advisory().1);
    let backend = route
        .map(|route| route.requested_backend())
        .unwrap_or_else(|| images[0].backend());
    if matches!(
        mode,
        Mode::ImageLumaA8 | Mode::ImageRgb8 | Mode::ImageRgba8 | Mode::ImageCmyk8
    ) && images.iter().all(|image| matches!(image, Image::Loaded(_)))
        && images[0].known_mode_identity() == Some(Mode::ImageLuma8)
        && context.backend() == Backend::Cpu
        && !matches!(backend, Some(Backend::Gpu))
        && !matches!(
            route.and_then(|route| route.pinned_backend()),
            Some(Backend::Gpu)
        )
        && matches!(
            preferred_active_backend(),
            Ok(Some((Backend::Cpu | Backend::Simd, _)))
        )
    {
        let source = images[0].materialized_shared_for_ops()?;
        let input = OperationInputs {
            image: source.as_ref(),
            palette: images[0].palette_input(),
        };
        let output = crate::compute::execute_eager_cpu_arch_image_operation_with_context(
            "Merge",
            source.as_ref(),
            context,
            backend,
            None,
            |context| {
                let prepared = crate::compute::pool_cpu::ops::composite::ops::prepare_merge(
                    input, mode, &images, context,
                )?;
                let selection = *prepared.selection();
                Ok((prepared.execute()?, selection))
            },
        )?;
        return images[0].from_mode_changed_dynamic(output);
    }
    let mut result = merge(mode, &images)?;
    if let Some(backend) = route.and_then(|route| route.pinned_backend()) {
        result = result.use_backend(backend);
    }
    result.load_with_execution_context(context)?;
    Ok(result)
}

/// Blends two same-sized images by linear interpolation.
///
/// `alpha` may extrapolate outside `0.0..=1.0`. Each sample is blended
/// with fused float32 arithmetic, then clipped to the byte range and truncated.
///
/// # Errors
///
/// Returns [`PilError::ValueError`] for incompatible modes or unequal dimensions, or
/// another [`PilError`] when metadata lookup fails.
// TODO(pillow-rs#3ptb): verify direct Blend outputs, same-object alias behavior,
// mode/size fault order, route receipts, and retained Arc allocation failure.
// VERIFY: source=reviewed@2027-01-02/blend-eager-boundary; allocation=TODO; parity=pending; benchmark=pending
pub fn blend(image1: &Image, image2: &Image, alpha: f64) -> Result<Image, PilError> {
    validate_blend(image1, image2, alpha)?;
    // Pillow Blend copies the source when both Imaging operands are identical,
    // before evaluating alpha. Preserve that result for an aliased Rust input.
    if std::ptr::eq(image1, image2) {
        return Ok(image1.clone());
    }
    let backend = image1.backend().or(image2.backend());
    let output = Image::push_op(
        image1,
        PipelineOp::BlendModule {
            other: Arc::new(image2.clone()),
            alpha,
        },
    );
    // Stateful enhancers can materialize their base before blending. In that
    // case the original source is the only operand that still carries the
    // caller's explicit backend selection.
    Ok(match backend {
        Some(backend) => output.use_backend(backend),
        None => output,
    })
}

// VERIFY: source=reviewed@2027-01-02/blend-eager-boundary; parity=pending; benchmark=pending
fn validate_blend(image1: &Image, image2: &Image, alpha: f64) -> Result<(), PilError> {
    let mode1 = image1.mode_identity()?;
    let mode2 = image2.mode_identity()?;
    let support = OperationId::BlendModule.support();
    let mode_support = support.for_mode(mode1);
    mode_support.validate_blend_input_mode(mode2)?;
    let (w1, h1) = image1.size()?;
    let (w2, h2) = image2.size()?;
    let facts = StrategyInputs {
        width: w1,
        height: h1,
        byte_len: None,
        palette: PaletteKnowledge::Unknown,
        request: RequestFacts::Unspecified,
    }
    .with_blend_inputs(
        SecondaryInputFacts {
            mode: mode2,
            width: w2,
            height: h2,
            byte_len: None,
        },
        alpha,
    );
    if mode_support.assess_inputs(facts)?.is_some() {
        return Err(PilError::InternalError(
            "Blend wrapper did not resolve all declared input facts".into(),
        ));
    }
    Ok(())
}

/// Executes the public eager Blend boundary while keeping [`blend`] lazy.
/// Loaded CPU operands use the same prepared strategy as pipeline execution.
// VERIFY: source=reviewed@2027-01-02/blend-loaded-validation; parity=pass@2027-01-02/blend-boundaries-arm64; benchmark=pass@2027-01-02/blend-default-cohort
#[doc(hidden)]
pub fn blend_eager(
    image1: &Image,
    image2: &Image,
    alpha: f64,
    route: Option<crate::compute::CpuExecutionRoute>,
) -> Result<Image, PilError> {
    use crate::compute::registry::support::OperationInputs;
    use crate::compute::{Backend, preferred_active_backend};

    let backend = route
        .map(|route| route.requested_backend())
        .unwrap_or_else(|| image1.backend().or(image2.backend()));
    let context = route
        .map(|route| route.context())
        .unwrap_or_else(|| image1.cpu_arch_execution_route_advisory().1);
    if !std::ptr::eq(image1, image2)
        && matches!((image1, image2), (Image::Loaded(_), Image::Loaded(_)))
        && image1.known_mode_identity() == image2.known_mode_identity()
        && matches!(
            image1.known_mode_identity(),
            Some(Mode::ImageLuma8 | Mode::ImageLumaA8 | Mode::ImageRgb8 | Mode::ImageRgba8)
        )
        && image1.palette_input().rgb.is_none()
        && context.backend() == Backend::Cpu
        && !matches!(
            route.and_then(|route| route.pinned_backend()),
            Some(Backend::Gpu)
        )
        && !matches!(backend, Some(Backend::Gpu))
        && matches!(
            preferred_active_backend(),
            Ok(Some((Backend::Cpu | Backend::Simd, _)))
        )
    {
        // Both operands are loaded. The prepared strategy validates the same
        // mode and size contract using their materialized facts.
        let source = image1.materialized_shared_for_ops()?;
        let other = image2.materialized_shared_for_ops()?;
        let input = OperationInputs {
            image: source.as_ref(),
            palette: image1.palette_input(),
        };
        let output = crate::compute::execute_eager_cpu_arch_image_operation_with_context(
            "BlendModule",
            source.as_ref(),
            context,
            backend,
            None,
            |context| {
                let prepared = crate::compute::pool_cpu::ops::composite::ops::prepare_blend_module(
                    input, other, alpha, context,
                )?;
                let selection = *prepared.selection();
                Ok((prepared.execute()?, selection))
            },
        )?;
        return image1.from_mode_changed_dynamic(output);
    }
    let mut result = blend(image1, image2, alpha)?;
    if let Some(backend) = route.and_then(|route| route.pinned_backend()) {
        result = result.use_backend(backend);
    }
    result.load_with_execution_context(context)?;
    Ok(result)
}

/// Composites `image1` over `image2` using `mask`.
///
/// The destination image owns the output mode and default execution route.
/// Python's public wrapper retains its copy-plus-Paste callbacks separately.
///
/// # Errors
///
/// Returns [`PilError::ValueError`] when `image1` and `mask` dimensions differ,
/// or another [`PilError`] when size lookup fails.
// VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
pub fn composite(image1: &Image, image2: &Image, mask: &Image) -> Result<Image, PilError> {
    let (_, context) = image2.cpu_arch_execution_route_advisory();
    composite_with_execution_context(image1, image2, mask, context)
}

/// Runs the same prepared CPU Composite strategy for already loaded operands.
/// Returns `None` when the public copy-and-paste path must handle the request.
// VERIFY: source=reviewed@2027-01-02/composite-eager-boundary; parity=pending; benchmark=pending
#[doc(hidden)]
pub fn try_composite_eager(
    source: &Image,
    destination: &Image,
    mask: &Image,
    route: crate::compute::CpuExecutionRoute,
) -> Result<Option<Image>, PilError> {
    use crate::compute::registry::support::OperationInputs;
    use crate::compute::{Backend, preferred_active_backend};

    let context = route.context();
    if context.backend() != Backend::Cpu
        || matches!(route.requested_backend(), Some(Backend::Gpu))
        || matches!(route.pinned_backend(), Some(Backend::Gpu))
        || !matches!(
            preferred_active_backend(),
            Ok(Some((Backend::Cpu | Backend::Simd, _)))
        )
        || !matches!(
            (source, destination, mask),
            (Image::Loaded(_), Image::Loaded(_), Image::Loaded(_))
        )
        || !matches!(
            destination.known_mode_identity(),
            Some(Mode::ImageLuma8 | Mode::ImageLumaA8 | Mode::ImageRgb8 | Mode::ImageRgba8)
        )
        || source.known_mode_identity() != destination.known_mode_identity()
        || mask.known_mode_identity() != Some(Mode::ImageLuma8)
        || source.size()? != mask.size()?
    {
        return Ok(None);
    }
    let source_pixels = source.materialized_shared_for_ops()?;
    let destination_pixels = destination.materialized_shared_for_ops()?;
    let mask_pixels = mask.materialized_shared_for_ops()?;
    let input = OperationInputs {
        image: source_pixels.as_ref(),
        palette: source.palette_input(),
    };
    let output = crate::compute::execute_eager_cpu_arch_image_operation_with_context(
        "CompositeModule",
        source_pixels.as_ref(),
        context,
        route.requested_backend(),
        None,
        |context| {
            let prepared = crate::compute::pool_cpu::ops::composite::ops::prepare_composite_module(
                input,
                destination_pixels,
                mask_pixels,
                false,
                context,
            )?;
            let selection = *prepared.selection();
            Ok((prepared.execute()?, selection))
        },
    )?;
    destination.from_derived_dynamic(output).map(Some)
}

/// Composites with the context selected by the public caller.
// TODO(pillow-rs#3ptb): verify CompositeModule pixels, palette metadata,
// context propagation, fault/route receipts, and retained Arc allocations.
// VERIFY: source=reviewed@2027-01-02/composite-preflight-order; allocation=TODO; parity=pending; benchmark=pending
pub fn composite_with_execution_context(
    image1: &Image,
    image2: &Image,
    mask: &Image,
    context: ExecutionContext,
) -> Result<Image, PilError> {
    let image1 = image1.clone().with_execution_context(context);
    let image2 = image2.clone().with_execution_context(context);
    let mask = mask.clone().with_execution_context(context);
    // Cross-mode composition follows Paste's conversion and physical-pixel
    // rules, including its RGB destination shortcut and destination metadata.
    if image1.mode_identity()? != image2.mode_identity()? {
        let route = image2.cpu_execution_route_advisory();
        let mut result = image2.clone();
        let box_plan =
            Image::prepare_paste_box(crate::ops::paste::PasteBoxInput::None, true, true)?;
        let source_plan = Image::prepare_paste_source_for_mode_with_execution_route(
            image2.mode_identity()?,
            crate::ops::paste::PasteSourceInput::Image(Box::new(image1)),
            route,
        )?;
        result.paste_prepared_with_execution_route(
            box_plan,
            source_plan,
            crate::ops::paste::PasteMaskInput::Image(Box::new(mask)),
            route,
        )?;
        return Ok(result.with_execution_context(context));
    }
    // PIL.composite = image2.copy() followed by image2.paste(image1, None, mask)
    // The output matches image2's size; smaller images are pasted at (0,0).
    // PIL requires image1 and mask to have the same size (via paste).
    // image2 can be a different size (it's the background canvas).
    let (w1, h1) = image1.size()?;
    let (wm, hm) = mask.size()?;
    crate::compute::pool_cpu::ops::composite::ops::validate_composite_wrapper_dimensions(
        (w1, h1),
        (wm, hm),
    )?;
    let mask_alpha = crate::compute::pool_cpu::ops::composite::ops::composite_wrapper_mask_alpha(
        mask.mode_identity()?,
    )?;
    let output_mode = image2.mode_identity()?;
    // The nested pipeline selects its concrete strategy at materialization;
    // reject unsupported output modes now using that same operation contract.
    OperationId::CompositeModule
        .support()
        .for_mode(output_mode)
        .validate_mode()?;
    let mut result = Image::push_op(
        &image1,
        PipelineOp::CompositeModule {
            other: Arc::new(image2.clone()),
            mask: Arc::new(mask),
            mask_alpha,
        },
    );
    if let Image::Pipeline {
        ref mut palette,
        ref mut palette_alpha,
        ref mut palette_data,
        ..
    } = result
    {
        if output_mode == Mode::ImagePalette8 {
            // The output begins as image2.copy(), so palette ownership follows
            // image2 even when image1 was converted to P for the paste.
            *palette = Some(image2.try_palette()?.unwrap_or_default());
            *palette_alpha = image2.palette_alpha();
            *palette_data = Some(image2.palette_data().cloned().unwrap_or_else(|| {
                if image2.palette_model() == Some(crate::image::PaletteModel::Rgba) {
                    crate::image::PaletteData::Rgba
                } else {
                    crate::image::PaletteData::Rgb
                }
            }));
        } else if output_mode == Mode::ImagePaletteAlpha8 {
            // Image.composite starts with image2.copy(); Pillow preserves the
            // destination PA image's palette on that newly allocated result.
            *palette = image2.try_palette()?;
            *palette_alpha = image2.palette_alpha();
            *palette_data = image2.palette_data().cloned().or_else(|| {
                palette.as_ref().map(|_| {
                    if image2.palette_model() == Some(crate::image::PaletteModel::Rgba) {
                        crate::image::PaletteData::Rgba
                    } else {
                        crate::image::PaletteData::Rgb
                    }
                })
            });
        } else {
            *palette = None;
            *palette_alpha = None;
            *palette_data = None;
        }
    }
    Ok(result.with_execution_context(context))
}

/// Generates Gaussian noise using the source image dimensions.
///
/// # Errors
///
/// Currently returns `Ok(Image)`; deferred pipeline execution reports later
/// materialization failures.
// TODO(pillow-rs#3ptb): verify EffectNoise selected/fallback receipts across
// the frozen CPU architecture matrix.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub fn effect_noise(image: &Image, sigma: f64) -> Result<Image, PilError> {
    let (_, context) = image.cpu_arch_execution_route_advisory();
    Ok(Image::push_op(image, PipelineOp::EffectNoise { sigma }).with_execution_context(context))
}

/// Generates a Gaussian-noise `L` image for Pillow's module-level effect.
// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub fn effect_noise_from_size(size: (u32, u32), sigma: f64) -> Result<Image, PilError> {
    let source = Image::new(size.0, size.1, Mode::ImageLuma8, (0, 0, 0, 255))?;
    effect_noise(&source, sigma)
}

/// Spreads pixels outward by up to `distance` pixels.
///
/// # Errors
///
/// Currently returns `Ok(Image)`; deferred pipeline execution reports later
/// materialization failures.
pub fn effect_spread(image: &Image, distance: u32) -> Result<Image, PilError> {
    Ok(Image::push_op(image, PipelineOp::EffectSpread { distance }))
}

/// Generates a 256 by 256 linear gradient.
///
/// Single-channel modes increase from black at the top to white at the bottom.
/// Supported modes are `"1"`, `"L"`, `"P"`, `"I"`, and `"F"`.
///
/// # Errors
///
/// Returns [`PilError::ValueError`] when `mode` is unsupported, or another
/// [`PilError`] when raw image construction fails.
// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
pub fn linear_gradient(mode: Mode) -> Result<Image, PilError> {
    let generated = crate::compute::execute_eager_cpu_linear_gradient(mode)?;
    Image::from_generated_dynamic(generated, mode)
}

/// Generates a 256 by 256 radial gradient.
///
/// Supported modes are `"1"`, `"L"`, `"P"`, `"I"`, and `"F"`. Pixel values
/// follow Pillow's radial distance formula.
///
/// # Errors
///
/// Returns [`PilError::ValueError`] when `mode` is unsupported, or another
/// [`PilError`] when raw image construction fails.
// VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
pub fn radial_gradient(mode: Mode) -> Result<Image, PilError> {
    let generated = crate::compute::execute_eager_cpu_radial_gradient(mode)?;
    Image::from_generated_dynamic(generated, mode)
}

/// Generates a Mandelbrot effect image.
///
/// `size` is output dimensions, `extent` is `(x0, y0, x1, y1)` in the complex
/// plane, and `quality` controls iteration count.
///
/// # Errors
///
/// Returns [`PilError::ValueError`] for negative extent dimensions or
/// `quality < 2`. Zero-sized outputs are empty images. Returns
/// [`PilError::DimensionError`] when allocation checks fail.
// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
pub fn effect_mandelbrot(
    size: (u32, u32),
    extent: (f64, f64, f64, f64),
    quality: i32,
) -> Result<Image, PilError> {
    let (width, height) = size;
    if width == 0 || height == 0 {
        crate::compute::pool_cpu::ops::effects::ops::validate_mandelbrot_request(
            size, extent, quality,
        )?;
        crate::checked_dims::CheckedDims::new_allow_empty(width, height, 1)?;
        return Image::new_empty_with_mode(width, height, Mode::ImageLuma8);
    }

    let generated = crate::compute::execute_eager_cpu_mandelbrot(size, extent, quality)?;
    Image::from_generated_dynamic(generated, Mode::ImageLuma8)
}

/// Validates a host-provided Mandelbrot extent and delegates to the typed
/// Rust implementation. The host type name is metadata used only to preserve
/// Pillow's diagnostic for non-four-item sequences.
pub fn effect_mandelbrot_with_extent(
    size: (u32, u32),
    extent: Option<&[f64]>,
    extent_type: &str,
    quality: i32,
) -> Result<Image, PilError> {
    let Some(extent) = extent else {
        return Err(PilError::TypeError(format!(
            "argument 2 must be 4-item sequence, not {extent_type}"
        )));
    };
    if extent.len() != 4 {
        // Pillow's argument parser reports the observed sequence arity before
        // it falls back to the host type name used for non-sequences.
        return Err(PilError::TypeError(format!(
            "argument 2 must be sequence of length 4, not {}",
            extent.len()
        )));
    }
    effect_mandelbrot(size, (extent[0], extent[1], extent[2], extent[3]), quality)
}
