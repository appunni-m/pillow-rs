//! Channel extraction and alpha mutation methods for [`Image`].
// TODO(pillow-rs#3ptb): verify PutAlpha/PutAlphaData mode, P/PA palette,
// mutation, metadata, and error parity, including integer coercion, exact-mask
// aliasing, callback-observed promotion, and destination changes between band
// selection and write.
// GetChannel parity must also cover
// custom __index__ exceptions and str-subclass comparisons in getbands().index.
// Their operation declarations now
// agree with the wrapper's Pillow-defined rejections. Native-width modes with
// exact implementations are admitted by the Rust API as CoreOnly extensions;
// the lazy output planner records their typed transitions. It no longer
// predicts transitions for rejected YCbCr/HSV descriptors. `putalpha_data`
// validates the destination mode before inspecting the mask, matching
// Pillow's first validation step. If a later mask check fails, the wrapper
// leaves the destination's opaque-alpha promotion visible. Successful calls
// go directly through PutAlphaData, so they do not stage a second raster pass.
// Include GetChannel's One/P/I;16* identity routes and receipt policy, I/F
// rejection order, CoreOnly high-depth outputs, exact selector counts,
// prepared-child selection receipts, and GPU-to-host identity fallback in CPU
// parity. Loaded and Bytes/Pipeline caches successful at call entry report
// `native-identity`; Paletted copies report `native-copy`. None selects an
// architecture. Lazy identity routes preserve source graph receipts before
// the terminal identity receipt. Multiband ExtractBand selection remains
// deferred until child use. PutAlphaData preserves the eagerly materialized
// mask graph receipts while it validates the mask and queues the destination
// operation lazily.
// The operation route declares copy, shared-buffer, eager, and ExtractBand
// child paths per mode. Callback-capable Python putalpha values now see the
// destination's Pillow promotion before coercion; exact built-in integers and
// exact facade Image masks keep direct routes. Value and receipt parity remains
// open.

use std::sync::Arc;

use crate::compute::PipelineOperationTelemetryCapture;

use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OperationModeRoute, OperationRouteGuard,
};
use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, Mode};

use super::Image;

/// Host-neutral selector for `Image.getchannel`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelSelector {
    /// Numeric band index.
    Index(i32),
    /// Pillow band name such as `"R"` or `"A"`.
    Name(String),
    /// A host value that is neither an integer nor a string, retaining its
    /// type name for Pillow's public conversion error.
    Invalid(String),
}

/// Host-neutral input for Pillow's `Image.putalpha` wrapper.
#[derive(Debug, Clone)]
pub enum PutAlphaInput {
    /// An integer value. Pillow clamps this to one byte for values outside
    /// 0..255.
    Integer(i64),
    /// An image mask supplied by the caller.
    Image(Box<Image>),
    /// A value that cannot be interpreted as an integer or image mask.
    Invalid(String),
}

type PutAlphaExecutionRoute = (
    Option<crate::compute::Backend>,
    crate::compute::ExecutionContext,
);

// NO_PILLOW_SUPPORT: the operation declaration includes native high-depth
// alpha routes that extend Pillow's operation contract.
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn validate_putalpha_mode(operation: OperationId, mode: Mode) -> Result<(), PilError> {
    operation.support().for_mode(mode).validate_mode()
}

// Pillow 13.0 promotes RGB/RGBX with setalpha and modes outside LA/PA/RGBA via
// getmodebase(mode) + "A" before it inspects or converts the alpha input. This
// converts La/RGBa to straight-alpha LA/RGBA before the callback-visible mode
// change; RGBX replaces its fourth lane during its separate setalpha route.
// VERIFY: source=reviewed@2027-01-02/in-place-format; parity=pending; benchmark=pending
fn promote_putalpha_destination(
    image: &mut Image,
    mode: Mode,
    route: Option<PutAlphaExecutionRoute>,
) -> Result<(), PilError> {
    let straight_mode = match mode {
        Mode::ImageLaPremultiplied8 => Some(Mode::ImageLumaA8),
        Mode::ImageRgbPremultiplied8 => Some(Mode::ImageRgba8),
        _ => None,
    };
    if let Some(target) = straight_mode {
        // Conversion preserves the original alpha if a later mask or scalar
        // fails. Replacing it with opaque alpha here changes the visible state.
        let source_format = image.source_format();
        *image = match route {
            Some((backend, context)) => image.convert_with_execution_route(
                target,
                None,
                None,
                crate::compute::CpuExecutionRoute::new(backend, context),
            )?,
            None => image.convert(target, None, None, None, None)?,
        };
        image.retain_source_format(source_format);
        return Ok(());
    }
    if !matches!(
        mode,
        Mode::ImageLumaA8 | Mode::ImagePaletteAlpha8 | Mode::ImageRgba8
    ) {
        image.putalpha(255)?;
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
fn validated_putalpha_mask(image: &Image, mask: &Image) -> Result<DynamicImage, PilError> {
    let mask_mode = mask.mode_identity()?;
    if !crate::compute::registry::support::PUT_ALPHA_DATA_MASK_MODES.contains(&mask_mode) {
        return Err(PilError::ValueError("illegal image mode".into()));
    }
    let mask_image = mask.materialize()?;
    if !crate::compute::registry::support::PUT_ALPHA_DATA_MASK_MODES.contains(&mask_image.mode()) {
        return Err(PilError::ValueError("illegal image mode".into()));
    }
    if (mask_image.width(), mask_image.height()) != image.size()? {
        return Err(PilError::ValueError("images do not match".into()));
    }
    Ok(mask_image)
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn getchannel_band_count(support: ModeSupport) -> usize {
    let ModeSupport::Supported { inputs, .. } = support else {
        unreachable!("GetChannel mode is validated before reading its band contract")
    };
    inputs
        .iter()
        .find_map(|contract| match contract {
            InputContract::CallerValidatedGetChannelIndex { bands } => Some(usize::from(*bands)),
            _ => None,
        })
        .expect("GetChannel support must declare the exact source-mode band count")
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
#[inline(always)]
fn eager_getchannel_tiny_rgb(
    image: &DynamicImage,
    channel: u8,
    backend: crate::compute::Backend,
    context: crate::compute::ExecutionContext,
    operation_receipts: &mut crate::compute::PipelineOperationTelemetryCapture,
) -> Result<Option<DynamicImage>, PilError> {
    let operation = PipelineOp::ExtractBand { index: channel };
    match backend {
        crate::compute::Backend::Cpu | crate::compute::Backend::Simd => {
            crate::compute::execute_eager_cpu_arch_image_operation_with_context_and_receipts(
                "ExtractBand",
                image,
                context,
                Some(backend),
                None,
                operation_receipts,
                |ctx| {
                    let prepared = crate::compute::registry::prepare_cpu(
                        &operation,
                        crate::compute::registry::support::OperationInputs {
                            image,
                            palette: crate::compute::registry::support::PaletteInput::default(),
                        },
                        ctx,
                    )?;
                    let selection = *prepared.selection();
                    prepared.execute().map(|result| (result, selection))
                },
            )
            .map(Some)
        }
        crate::compute::Backend::Gpu => Ok(None),
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn eager_getchannel_identity_copy(
    image: &Image,
    channel: i32,
    bands: usize,
) -> Result<Image, PilError> {
    let mut operation_receipts = crate::compute::PipelineOperationTelemetryCapture::begin();
    let pixels = image.materialized_shared()?;
    operation_receipts.capture();
    let channel = checked_channel_index(channel, bands)?;
    let _ = u8::try_from(channel).expect("image channel count fits in a byte-sized index");
    let requested_backend = crate::compute::Backend::pipeline_telemetry_enabled()
        .then(|| image.cpu_arch_execution_route_advisory().0)
        .flatten();
    crate::compute::execute_eager_native_identity_result_with_receipts(
        "ExtractBand",
        pixels.as_ref(),
        requested_backend,
        operation_receipts,
        || Ok(image.copy()),
    )
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn checked_channel_index(channel: i32, bands: usize) -> Result<usize, PilError> {
    usize::try_from(channel)
        .ok()
        .filter(|&channel| channel < bands)
        .ok_or_else(|| PilError::ValueError("band index out of range".into()))
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn eager_getchannel_shared_buffer_identity(
    image: &Image,
    route: OperationModeRoute,
    pixels: &DynamicImage,
) -> Result<Option<Image>, PilError> {
    let Some(guards) = route.shared_buffer_identity_guards() else {
        return Ok(None);
    };
    let dimensions =
        crate::checked_dims::CheckedDims::new_allow_empty(pixels.width(), pixels.height(), 1)?;
    let pixel_count = u64::try_from(dimensions.total_pixels())
        .map_err(|_| PilError::DimensionError("GetChannel pixel count overflow".into()))?;
    let byte_length = pixels.as_bytes().len();
    let loaded_image = matches!(image, Image::Loaded(_));
    if !eager_route_guards_pass(guards, loaded_image, None, pixel_count, byte_length, false) {
        return Ok(None);
    }
    let requested_backend = image.requested_backend_route()?;
    if !eager_route_guards_pass(
        guards,
        loaded_image,
        requested_backend,
        pixel_count,
        byte_length,
        true,
    ) {
        return Ok(None);
    }
    crate::compute::execute_eager_native_identity_result(
        "ExtractBand",
        pixels,
        requested_backend,
        || Ok(image.copy()),
    )
    .map(Some)
}

// TODO(pillow-rs#3ptb): ImageInfo and EXIF clones remain infallible while the
// immutable ICC profile is now shared without copying.
// VERIFY: source=reviewed@2026-12-15; allocation=TODO; parity=pending; benchmark=pending
fn eager_getchannel_tiny_rgb_child(
    image: &Image,
    route: OperationModeRoute,
    pixels: &DynamicImage,
    channel: u8,
    context_override: Option<crate::compute::ExecutionContext>,
    operation_receipts: &mut crate::compute::PipelineOperationTelemetryCapture,
) -> Result<Option<Image>, PilError> {
    let Some(guards) = route.eager_child_guards(OperationId::ExtractBand) else {
        return Ok(None);
    };
    let pixel_count = u64::from(pixels.width()) * u64::from(pixels.height());
    let loaded_image = matches!(image, Image::Loaded(_));
    if !eager_route_guards_pass(
        guards,
        loaded_image,
        None,
        pixel_count,
        pixels.as_bytes().len(),
        false,
    ) {
        return image
            .queue_getchannel_child(route, channel, context_override)
            .map(Some);
    }
    let (requested_backend, routed_context) = image.cpu_arch_execution_route()?;
    let context = context_override.unwrap_or(routed_context);
    if !eager_route_guards_pass(
        guards,
        loaded_image,
        requested_backend,
        pixel_count,
        pixels.as_bytes().len(),
        true,
    ) {
        return Ok(None);
    }
    let backend = requested_backend.expect("satisfied backend guard must be present");
    let extracted =
        eager_getchannel_tiny_rgb(pixels, channel, backend, context, operation_receipts)?;
    let Some(extracted) = extracted else {
        return Ok(None);
    };
    let mut result = Image::from_dynamic(extracted);
    if let Image::Loaded(data) = &mut result {
        data.info = image.image_info();
        data.exif = image.exif_metadata();
        data.compatibility_icc_profile = image.compatibility_icc_profile_shared();
    }
    Ok(Some(result))
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn concrete_identity_source(image: &Image, cached_at_entry: bool) -> Option<(&DynamicImage, bool)> {
    match image {
        Image::Loaded(data) => Some((data.image.as_ref(), true)),
        Image::Paletted(data) => Some((&data.indices, false)),
        Image::Bytes { materialized, .. } | Image::Pipeline { materialized, .. }
            if cached_at_entry =>
        {
            let image = materialized.get()?.as_ref().ok()?;
            Some((image.as_ref(), true))
        }
        Image::Bytes { .. } | Image::Pipeline { .. } => None,
    }
}

// VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
fn eager_route_guards_pass(
    guards: &[OperationRouteGuard],
    loaded_image: bool,
    requested_backend: Option<crate::compute::Backend>,
    pixel_count: u64,
    byte_length: usize,
    backend_resolved: bool,
) -> bool {
    guards.iter().all(|guard| match guard {
        OperationRouteGuard::LoadedImage => loaded_image,
        OperationRouteGuard::RequestedBackendIn(backends) => {
            !backend_resolved
                || requested_backend.is_some_and(|backend| backends.contains(&backend))
        }
        // Channel extraction routes do not consume Draw's injected architecture
        // predicate, so an eager GetChannel child cannot satisfy this guard.
        OperationRouteGuard::CpuArchitectureSelected => false,
        OperationRouteGuard::NonEmptyInput => pixel_count != 0,
        // Channel extraction never has Draw context/mask facts, so it cannot
        // take a Draw-only wrapper route.
        OperationRouteGuard::DrawBitmapRouteIn(_) => false,
        OperationRouteGuard::DrawEmbeddedColorTextPaste => false,
        OperationRouteGuard::PixelCountAtMost(limit) => pixel_count <= *limit,
        OperationRouteGuard::ReducingGapPreReductionSelected => false,
        OperationRouteGuard::ReducingGapFusedResizeSelected => false,
        OperationRouteGuard::ByteStorageLengthMatchesPixelCount => {
            usize::try_from(pixel_count).ok() == Some(byte_length)
        }
    })
}

impl Image {
    /// Validates Pillow's public PutAlpha mode before the adapter inspects alpha.
    ///
    /// Native 16-bit strategies remain available to Rust callers.
    #[doc(hidden)]
    // VERIFY: source=pending; parity=pending; benchmark=pending
    pub fn validate_pillow_putalpha_destination(&self) -> Result<(), PilError> {
        let mode = self.mode_identity()?;
        if mode == Mode::ImageLab8 {
            return Err(PilError::ValueError(
                "conversion from LAB to RGBA not supported".into(),
            ));
        }
        if matches!(
            mode,
            Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N
        ) {
            return Err(PilError::ValueError(format!(
                "conversion from {} to LA not supported",
                mode.pillow_name().unwrap_or("unknown")
            )));
        }
        Ok(())
    }
    /// Extracts one channel while preserving single-band identity and native scalar width.
    ///
    /// # Errors
    ///
    /// Returns [`PilError::ValueError`] when `channel` is out of range, or
    /// another [`PilError`] when materialization fails.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub fn getchannel(&self, channel: i32) -> Result<Image, PilError> {
        self.getchannel_with_context_inner(channel, None)
    }

    /// Extracts a channel using a context captured by a composed operation.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub(crate) fn getchannel_with_context(
        &self,
        channel: i32,
        context: crate::compute::ExecutionContext,
    ) -> Result<Image, PilError> {
        // Bind pending parent work to the same route as extraction, but reuse
        // any successful materialization already visible at call entry.
        let source = if self.is_materialized() {
            self.clone()
        } else {
            self.clone().with_execution_context(context)
        };
        source.getchannel_with_context_inner(channel, Some(context))
    }

    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    fn getchannel_with_context_inner(
        &self,
        channel: i32,
        context: Option<crate::compute::ExecutionContext>,
    ) -> Result<Image, PilError> {
        let cached_at_entry = self.is_materialized();
        let mode = self.mode_identity()?;
        let route = OperationId::GetChannel.support().route_for_mode(mode);
        let support = route.prepared_support();
        // The Rust core validates I/F support before its own materialization
        // and numeric range check. Public Python has already called load() and,
        // for strings, resolved getbands().index() before reaching this route.
        support.validate_mode()?;
        let bands = getchannel_band_count(support);
        // Pillow's core copies any one-band UINT8 source directly, preserving
        // mode `1`; its P copy also retains the palette. Rust extends the same
        // native identity contract to I;16* modes, which Pillow rejects. The
        // mode support declaration identifies these exact wrapper-owned routes.
        if route.has_copy_path() {
            return self.getchannel_identity_copy(channel, bands, cached_at_entry);
        }
        self.getchannel_materialized_child(route, channel, bands, context)
    }

    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    fn getchannel_identity_copy(
        &self,
        channel: i32,
        bands: usize,
        cached_at_entry: bool,
    ) -> Result<Image, PilError> {
        if let Some((input, shares_pixels)) = concrete_identity_source(self, cached_at_entry) {
            let _ = checked_channel_index(channel, bands)?;
            let requested_backend = crate::compute::Backend::pipeline_telemetry_enabled()
                .then(|| self.cpu_arch_execution_route_advisory().0)
                .flatten();
            let copy = || Ok(self.copy());
            return if shares_pixels {
                crate::compute::execute_eager_native_identity_result(
                    "ExtractBand",
                    input,
                    requested_backend,
                    copy,
                )
            } else {
                crate::compute::execute_eager_native_copy_result(
                    "ExtractBand",
                    input,
                    requested_backend,
                    copy,
                )
            };
        }
        eager_getchannel_identity_copy(self, channel, bands)
    }

    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    fn getchannel_materialized_child(
        &self,
        route: OperationModeRoute,
        channel: i32,
        bands: usize,
        context: Option<crate::compute::ExecutionContext>,
    ) -> Result<Image, PilError> {
        // Keep lazy decode and pipeline errors ahead of index validation for
        // sources without a successful cached materialization.
        let mut operation_receipts = crate::compute::PipelineOperationTelemetryCapture::begin();
        let img = self.materialized_shared()?;
        operation_receipts.capture();
        let ch = checked_channel_index(channel, bands)?;
        let backend_channel =
            u8::try_from(ch).expect("image channel count fits in a byte-sized index");
        // The operation declaration owns the exact-size loaded-L identity
        // route. Resolve only the backend request for this no-kernel path;
        // architecture selection belongs to the child implementation path.
        if let Some(result) = eager_getchannel_shared_buffer_identity(self, route, img.as_ref())? {
            return Ok(result);
        }
        // Tiny RGB images can extract their band directly instead of paying
        // for a one-operation pipeline and its later materialization. Keep
        // full-frame work on the pipeline path, and retain lazy execution for
        // pending graphs and routes without an eager implementation.
        if let Some(result) = eager_getchannel_tiny_rgb_child(
            self,
            route,
            img.as_ref(),
            backend_channel,
            context,
            &mut operation_receipts,
        )? {
            return Ok(result);
        }
        // The validation above has already materialized a pending pipeline.
        // Branch from those resolved pixels so extracting multiple channels
        // does not replay a mode-changing parent pipeline for every band.
        self.queue_getchannel_child(route, backend_channel, context)
    }

    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    fn queue_getchannel_child(
        &self,
        route: OperationModeRoute,
        channel: u8,
        context: Option<crate::compute::ExecutionContext>,
    ) -> Result<Image, PilError> {
        let child = route.pipeline_child().ok_or_else(|| {
            PilError::InternalError("GetChannel route omitted its pipeline child".into())
        })?;
        let operation = match child {
            OperationId::ExtractBand => PipelineOp::ExtractBand { index: channel },
            _ => {
                return Err(PilError::InternalError(
                    "GetChannel route declared an unsupported pipeline child".into(),
                ));
            }
        };
        let extraction_source =
            if matches!(self, Image::Pipeline { .. }) && !self.has_palette_samples() {
                self.materialized_branch()?
            } else {
                self.clone()
            };
        let extracted = Image::push_op(&extraction_source, operation);
        let extracted = match self.backend() {
            Some(backend) => extracted.use_backend(backend),
            None => extracted,
        };
        Ok(match context {
            Some(context) => extracted.with_execution_context(context),
            None => extracted,
        })
    }

    /// Resolves a numeric or named public channel selector before extraction.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub fn getchannel_selector(&self, selector: ChannelSelector) -> Result<Image, PilError> {
        self.getchannel(self.getchannel_selector_index(selector)?)
    }

    /// Resolves a channel selector and retains a composed caller's CPU route.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn getchannel_selector_with_context(
        &self,
        selector: ChannelSelector,
        context: crate::compute::ExecutionContext,
    ) -> Result<Image, PilError> {
        self.getchannel_with_context(self.getchannel_selector_index(selector)?, context)
    }

    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    fn getchannel_selector_index(&self, selector: ChannelSelector) -> Result<i32, PilError> {
        match selector {
            ChannelSelector::Index(channel) => Ok(channel),
            ChannelSelector::Name(name) => {
                let bands = self.getbands()?;
                bands.iter().position(|band| band == &name).map_or_else(
                    || {
                        Err(PilError::ValueError(format!(
                            "The image has no channel \"{name}\""
                        )))
                    },
                    |index| Ok(index as i32),
                )
            }
            ChannelSelector::Invalid(type_name) => {
                return Err(PilError::TypeError(format!(
                    "'{type_name}' object cannot be interpreted as an integer"
                )));
            }
        }
    }

    /// Queues replacement of the alpha channel.
    ///
    /// Materialization preserves Pillow-style mode intent: `L` becomes `LA`,
    /// premultiplied `La` becomes straight `LA`, `RGB` becomes `RGBA`, and
    /// existing `LA`/`RGBA` alpha bytes are replaced.
    /// Native-width Rust modes with declared CoreOnly strategies remain
    /// available as a Rust extension without a Pillow parity claim.
    ///
    /// # Errors
    ///
    /// Returns an error when the source mode has no declared PutAlpha
    /// strategy. Deferred pixel-execution errors are reported on materialize.
    // VERIFY: source=reviewed@2027-01-02/in-place-format; parity=pending; benchmark=pending
    pub fn putalpha(&mut self, alpha: u8) -> Result<(), PilError> {
        let image_mode = self.mode_identity()?;
        validate_putalpha_mode(OperationId::PutAlpha, image_mode)?;
        let new_self = Image::push_mutation_op(
            self,
            PipelineOp::PutAlpha {
                alpha,
                mode: image_mode,
            },
        );
        *self = new_self;
        Ok(())
    }

    /// Validates whether this image can accept image-backed alpha insertion.
    ///
    /// The Python adapter uses this before loading an exact Image mask, because
    /// Pillow rejects unsupported destination modes before it loads the mask.
    /// This check leaves the image and its pending operations unchanged.
    ///
    /// # Errors
    ///
    /// Returns the operation's declared mode rejection for unsupported images.
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    pub fn validate_putalpha_data_destination(&self) -> Result<(), PilError> {
        let mode = self.mode_identity()?;
        validate_putalpha_mode(OperationId::PutAlphaData, mode)
    }

    /// Applies the opaque-alpha promotion for the image-mask PutAlpha route.
    ///
    /// The Python adapter uses this before validating a self-alias mask and
    /// after a mask-load failure whose destination promotion must persist.
    ///
    /// # Errors
    ///
    /// Returns the operation's declared mode rejection or promotion error.
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    pub fn prepare_putalpha_data_input(&mut self) -> Result<(), PilError> {
        self.prepare_putalpha_data_input_with_route(None)
    }

    /// Prepares PutAlphaData after mode validation under the caller's route.
    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn prepare_putalpha_data_input_with_execution_route(
        &mut self,
        pinned_backend: Option<crate::compute::Backend>,
        context: crate::compute::ExecutionContext,
    ) -> Result<(), PilError> {
        self.prepare_putalpha_data_input_with_route(Some((pinned_backend, context)))
    }

    // VERIFY: source=reviewed@2027-01-01/putalpha-route; parity=pending; benchmark=pending
    fn prepare_putalpha_data_input_with_route(
        &mut self,
        route: Option<PutAlphaExecutionRoute>,
    ) -> Result<(), PilError> {
        let mode = self.mode_identity()?;
        validate_putalpha_mode(OperationId::PutAlphaData, mode)?;
        promote_putalpha_destination(self, mode, route)?;
        self.apply_putalpha_execution_route(route);
        Ok(())
    }

    /// Prepares PutAlphaData while retaining a host-captured CPU route.
    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn prepare_putalpha_data_input_with_context(
        &mut self,
        context: crate::compute::ExecutionContext,
    ) -> Result<(), PilError> {
        self.prepare_putalpha_data_input_with_execution_route(None, context)
    }

    /// Prepares Pillow's destination mode before a host callback converts an
    /// alpha value. The Python binding calls this only for values whose
    /// coercion can execute user code; ordinary scalar and exact image inputs
    /// retain their direct single-operation routes.
    ///
    /// # Errors
    ///
    /// Returns an error when the current mode has no declared PutAlpha
    /// strategy or its promotion cannot be planned.
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    pub fn prepare_putalpha_input(&mut self) -> Result<(), PilError> {
        self.prepare_putalpha_input_with_route(None)
    }

    /// Prepares PutAlpha after mode validation under the caller's route.
    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn prepare_putalpha_input_with_execution_route(
        &mut self,
        pinned_backend: Option<crate::compute::Backend>,
        context: crate::compute::ExecutionContext,
    ) -> Result<(), PilError> {
        self.prepare_putalpha_input_with_route(Some((pinned_backend, context)))
    }

    // VERIFY: source=reviewed@2027-01-01/putalpha-route; parity=pending; benchmark=pending
    fn prepare_putalpha_input_with_route(
        &mut self,
        route: Option<PutAlphaExecutionRoute>,
    ) -> Result<(), PilError> {
        let mode = self.mode_identity()?;
        validate_putalpha_mode(OperationId::PutAlpha, mode)?;
        promote_putalpha_destination(self, mode, route)?;
        self.apply_putalpha_execution_route(route);
        Ok(())
    }

    /// Prepares PutAlpha while retaining a host-captured CPU route.
    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn prepare_putalpha_input_with_context(
        &mut self,
        context: crate::compute::ExecutionContext,
    ) -> Result<(), PilError> {
        self.prepare_putalpha_input_with_execution_route(None, context)
    }

    /// Applies the Python-facing scalar-or-mask `putalpha` contract.
    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    pub fn putalpha_with_input(&mut self, input: PutAlphaInput) -> Result<(), PilError> {
        self.putalpha_with_input_and_route(input, None)
    }

    /// Applies PutAlpha under a host-captured backend and architecture route.
    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn putalpha_with_input_and_execution_route(
        &mut self,
        input: PutAlphaInput,
        pinned_backend: Option<crate::compute::Backend>,
        context: crate::compute::ExecutionContext,
    ) -> Result<(), PilError> {
        self.putalpha_with_input_and_route(input, Some((pinned_backend, context)))
    }

    // VERIFY: source=reviewed@2027-01-01/putalpha-route; parity=pending; benchmark=pending
    fn putalpha_with_input_and_route(
        &mut self,
        input: PutAlphaInput,
        route: Option<PutAlphaExecutionRoute>,
    ) -> Result<(), PilError> {
        match input {
            PutAlphaInput::Integer(value) => {
                let mode = self.mode_identity()?;
                validate_putalpha_mode(OperationId::PutAlpha, mode)?;
                self.putalpha(value.clamp(0, 255) as u8)?;
                self.apply_putalpha_execution_route(route);
                Ok(())
            }
            PutAlphaInput::Image(mask) => self.putalpha_data_with_route(&mask, route),
            PutAlphaInput::Invalid(type_name) => {
                let mode = self.mode_identity()?;
                validate_putalpha_mode(OperationId::PutAlpha, mode)?;
                promote_putalpha_destination(self, mode, route)?;
                self.apply_putalpha_execution_route(route);
                Err(PilError::TypeError(format!(
                    "'{type_name}' object cannot be interpreted as an integer"
                )))
            }
        }
    }

    /// Applies PutAlpha under a route captured by a host wrapper.
    // VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn putalpha_with_input_and_context(
        &mut self,
        input: PutAlphaInput,
        context: crate::compute::ExecutionContext,
    ) -> Result<(), PilError> {
        self.putalpha_with_input_and_execution_route(input, None, context)
    }

    /// Replaces the alpha channel from a `1` or `L` mask image, matching Pillow's
    /// image-backed ``Image.putalpha``. Native-width Rust modes use their
    /// declared CoreOnly strategies without a Pillow parity claim.
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub fn putalpha_data(&mut self, mask: &Image) -> Result<(), PilError> {
        self.putalpha_data_with_route(mask, None)
    }

    // TODO(pillow-rs#3ptb): retained mask Arc allocation is infallible before
    // the lazy PutAlphaData node is queued.
    // VERIFY: source=reviewed@2027-01-02/in-place-format; allocation=TODO; parity=pending; benchmark=pending
    fn putalpha_data_with_route(
        &mut self,
        mask: &Image,
        route: Option<PutAlphaExecutionRoute>,
    ) -> Result<(), PilError> {
        let image_mode = self.mode_identity()?;
        validate_putalpha_mode(OperationId::PutAlphaData, image_mode)?;
        let routed_mask = match route {
            Some((pinned_backend, context)) => mask
                .clone()
                .with_backend_and_execution_context(pinned_backend, context),
            None => mask.clone(),
        };

        // The Python adapter promotes before invoking mask-mode/load callbacks.
        // Direct Rust callers have no intervening host callback, so successful
        // calls can use the exact source-mode PutAlphaData strategy directly;
        // retain the promotion when validation fails.
        let mut operation_receipts = PipelineOperationTelemetryCapture::begin_preserving_current();
        let mask_img = match validated_putalpha_mask(self, &routed_mask) {
            Ok(mask) => mask,
            Err(error) => {
                promote_putalpha_destination(self, image_mode, route)?;
                self.apply_putalpha_execution_route(route);
                return Err(error);
            }
        };
        operation_receipts.restore();
        let operation = PipelineOp::PutAlphaData {
            mask: Arc::new(mask_img),
            mode: image_mode,
        };
        let new_self = Image::push_mutation_op(self, operation);
        *self = match route {
            Some((pinned_backend, context)) => {
                new_self.with_backend_and_execution_context(pinned_backend, context)
            }
            None => new_self,
        };
        Ok(())
    }

    // VERIFY: source=reviewed@2027-01-02/owned-route-binding; parity=pass@2027-01-02/native-arm64-alpha; benchmark=fail@2027-01-02/native-arm64-public-call
    fn apply_putalpha_execution_route(&mut self, route: Option<PutAlphaExecutionRoute>) {
        if let Some((pinned_backend, context)) = route {
            self.bind_backend_and_execution_context(pinned_backend, context);
        }
    }
}
