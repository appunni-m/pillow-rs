use std::sync::Arc;

use super::input::coordinate;
use super::source::resolve_image_source;
use super::source_plan::PasteSourcePlan;
use super::types::{
    AlphaCompositeBox, PasteBoxInput, PasteMaskInput, PastePlacement, PasteSource,
    PasteSourceInput, ResolvedPasteColor,
};
use crate::checked_dims::CheckedDims;
use crate::compute::CpuExecutionRoute;
use crate::compute::registry::support::{
    ModeSupport, OperationId, PaletteKnowledge, RequestFacts, SecondaryInputFacts, StrategyInputs,
};
use crate::error::PilError;
use crate::image::Image;
use crate::ops::crop::check_crop_extent;
use crate::pipeline::{PasteAliases, PipelineOp};
use crate::raster::Mode;

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn coordinate_overflow() -> PilError {
    PilError::OverflowError("signed integer is greater than maximum".into())
}

/// Normalized box syntax held between Pillow's staged Paste preparation steps.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct PasteBoxPlan {
    input: PasteBoxInput,
    abbreviated_mask: Option<Box<Image>>,
}

struct PreparedPasteSource {
    image: Option<Image>,
    color: Option<ResolvedPasteColor>,
}

impl Image {
    /// Applies the Python `Image.paste` input contract before queuing paste.
    ///
    /// The box is validated before source resolution. Image-source conversion
    /// and solid-color resolution are prepared before the caller realizes the
    /// destination and mask; the final method then validates dimensions and
    /// queues the mode-preserving Paste operation.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn paste_with_input(
        &mut self,
        source: PasteSourceInput,
        box_input: PasteBoxInput,
        mask_input: PasteMaskInput,
    ) -> Result<(), PilError> {
        let has_mask = !matches!(&mask_input, PasteMaskInput::None);
        let position_size_available = matches!(&source, PasteSourceInput::Image(_))
            || matches!(&mask_input, PasteMaskInput::Image(_))
            || matches!(&box_input, PasteBoxInput::Image(_));
        let box_plan = Self::prepare_paste_box(box_input, has_mask, position_size_available)?;
        let source_plan = self.prepare_paste_source(source)?;
        self.paste_prepared(box_plan, source_plan, mask_input)
    }

    /// Validates Paste box syntax before source loading or conversion.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn prepare_paste_box(
        box_input: PasteBoxInput,
        has_mask: bool,
        position_size_available: bool,
    ) -> Result<PasteBoxPlan, PilError> {
        let (input, abbreviated_mask) = match box_input {
            PasteBoxInput::Image(mask) => {
                if has_mask {
                    return Err(PilError::ValueError(
                        "If using second argument as mask, third argument must be None".to_owned(),
                    ));
                }
                (PasteBoxInput::None, Some(mask))
            }
            input => (input, None),
        };
        match &input {
            PasteBoxInput::Values(values) if matches!(values.len(), 2 | 4) => {}
            PasteBoxInput::Values(values) => {
                return Err(PilError::TypeError(format!(
                    "argument 2 must be sequence of length 4, not {}",
                    values.len()
                )));
            }
            PasteBoxInput::Invalid { length, type_name } => {
                return Err(match length {
                    Some(length) => PilError::TypeError(format!(
                        "argument 2 must be sequence of length 4, not {length}"
                    )),
                    None => {
                        PilError::TypeError(format!("object of type '{type_name}' has no len()"))
                    }
                });
            }
            PasteBoxInput::None | PasteBoxInput::Image(_) => {}
        }
        if !position_size_available
            && (matches!(&input, PasteBoxInput::None)
                || matches!(&input, PasteBoxInput::Values(values) if values.len() == 2))
        {
            return Err(PilError::ValueError(
                "cannot determine region size; use 4-item box".to_owned(),
            ));
        }
        Ok(PasteBoxPlan {
            input,
            abbreviated_mask,
        })
    }

    /// Executes a Paste after box/source preparation and destination/mask loads.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn paste_prepared(
        &mut self,
        box_plan: PasteBoxPlan,
        source_plan: PasteSourcePlan,
        mask_input: PasteMaskInput,
    ) -> Result<(), PilError> {
        self.paste_prepared_with_box_mask(box_plan, source_plan, mask_input, None, true)
    }

    /// Queues Paste while retaining a composed caller's execution context.
    /// Source conversion, when owned by Rust, has already run while creating
    /// `source_plan`; pass the composed route to source preparation in that case.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    pub fn paste_prepared_with_execution_context(
        &mut self,
        box_plan: PasteBoxPlan,
        source_plan: PasteSourcePlan,
        mask_input: PasteMaskInput,
        context: crate::compute::ExecutionContext,
    ) -> Result<(), PilError> {
        self.paste_prepared(box_plan, source_plan, mask_input)?;
        *self = self.clone().with_execution_context(context);
        Ok(())
    }

    /// Queues Paste with its complete requested-backend and CPU-context route.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn paste_prepared_with_execution_route(
        &mut self,
        box_plan: PasteBoxPlan,
        mut source_plan: PasteSourcePlan,
        mask_input: PasteMaskInput,
        route: CpuExecutionRoute,
    ) -> Result<(), PilError> {
        source_plan.execution_route = Some(route);
        self.paste_prepared_with_box_mask(box_plan, source_plan, mask_input, None, true)
    }

    /// Applies a staged Paste with the already-loaded abbreviated box mask.
    // VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    #[doc(hidden)]
    // VERIFY: source=reviewed@2027-01-02/paste-loaded-route; parity=pending; benchmark=pending
    pub fn paste_prepared_with_box_mask(
        &mut self,
        box_plan: PasteBoxPlan,
        source_plan: PasteSourcePlan,
        mask_input: PasteMaskInput,
        loaded_box_mask: Option<Box<Image>>,
        use_planned_box_mask: bool,
    ) -> Result<(), PilError> {
        let route = source_plan
            .execution_route
            .unwrap_or_else(|| self.cpu_execution_route_advisory());
        let abbreviated_mask = match (
            box_plan.abbreviated_mask,
            loaded_box_mask,
            use_planned_box_mask,
        ) {
            (Some(mask), None, true) => Some(*mask),
            (Some(_), loaded, false) => loaded.map(|mask| *mask),
            (None, None, _) => None,
            (Some(_), Some(_), true) => {
                return Err(PilError::InternalError(
                    "planned Paste mask cannot be replaced and reused".into(),
                ));
            }
            (None, Some(_), _) => {
                return Err(PilError::InternalError(
                    "loaded abbreviated Paste mask has no box plan".into(),
                ));
            }
        };
        let mask = match (abbreviated_mask, mask_input) {
            (Some(mask), PasteMaskInput::None) => Some(mask),
            (Some(_), _) => {
                return Err(PilError::ValueError(
                    "If using second argument as mask, third argument must be None".to_owned(),
                ));
            }
            (None, PasteMaskInput::None) => None,
            (None, PasteMaskInput::Image(mask)) => Some(*mask),
            (None, PasteMaskInput::Invalid(type_name)) => {
                return Err(PilError::AttributeError(format!(
                    "'{type_name}' object has no attribute 'load'"
                )));
            }
        };
        let placement = match box_plan.input {
            PasteBoxInput::None | PasteBoxInput::Image(_) => PastePlacement::Position(0, 0),
            PasteBoxInput::Values(values) => match values.as_slice() {
                [x, y] => PastePlacement::Position(coordinate(*x)?, coordinate(*y)?),
                [left, top, right, bottom] => PastePlacement::Region(
                    coordinate(*left)?,
                    coordinate(*top)?,
                    coordinate(*right)?,
                    coordinate(*bottom)?,
                ),
                _ => {
                    return Err(PilError::InternalError(
                        "prepared Paste box changed after validation".into(),
                    ));
                }
            },
            PasteBoxInput::Invalid { .. } => {
                return Err(PilError::InternalError(
                    "prepared Paste box changed after validation".into(),
                ));
            }
        };
        self.paste_prepared_source(source_plan, placement, mask.as_ref(), route)?;
        *self = self
            .clone()
            .with_backend_and_execution_context(Some(route.child_backend()), route.context());
        Ok(())
    }

    // TODO(pillow-rs#3ptb): the source and optional mask Arc allocations occur
    // inside an otherwise fallible prepared Paste route.
    // VERIFY: source=reviewed@2027-01-02/paste-full-rgb; parity=pending; benchmark=pending
    fn paste_prepared_source(
        &mut self,
        plan: PasteSourcePlan,
        placement: PastePlacement,
        mask: Option<&Image>,
        route: CpuExecutionRoute,
    ) -> Result<(), PilError> {
        let destination_mode = self.mode_identity()?;
        let source_size = match &plan.source {
            PasteSource::Image(image) => Some(image.size()?),
            _ => None,
        };
        let mask_size = mask.map(Image::size).transpose()?;
        let is_image = matches!(&plan.source, PasteSource::Image(_));
        let Some((x, y, width, height)) =
            resolve_paste_placement(placement, source_size, mask_size, is_image)?
        else {
            return Ok(());
        };
        if source_size.is_some_and(|size| size != (width, height))
            || mask_size.is_some_and(|size| size != (width, height))
        {
            return Err(PilError::ValueError("images do not match".to_owned()));
        }
        if let PasteSource::Image(image) = &plan.source {
            validate_paste_pixel_size(destination_mode, image.mode_identity()?)?;
        }
        if width == 0 || height == 0 {
            // Pillow's low-level image Paste is a no-op for an empty source
            // region. ImageOps.expand relies on this after constructing its
            // filled canvas around a zero-area source.
            return Ok(());
        }
        if !paste_region_intersects_destination((x, y), (width, height), self.size()?) {
            return Ok(());
        }
        let mask_alpha = paste_mask_uses_alpha(destination_mode, mask)?;
        let source_image = match plan.source {
            PasteSource::Image(image) => *image,
            _ => resolve_solid_source(
                plan.resolved_color.ok_or_else(|| {
                    PilError::InternalError("prepared solid Paste lost its color".into())
                })?,
                plan.destination_mode,
                width,
                height,
            )?,
        };
        // TODO(pillow-rs#3ptb): verify clipping/mismatch and callback order,
        // source/destination aliasing, and reentrant palette/image mutation.
        validate_paste_source_contract(
            destination_mode,
            &source_image,
            mask,
            (i64::from(x), i64::from(y)),
            (width, height),
            mask_alpha,
        )?;
        let w = i32::try_from(width)
            .map_err(|_| PilError::ValueError("images do not match".to_owned()))?;
        let h = i32::try_from(height)
            .map_err(|_| PilError::ValueError("images do not match".to_owned()))?;
        if mask.is_none()
            && (x, y) == (0, 0)
            && destination_mode == Mode::ImageRgb8
            && route.context().backend() == crate::compute::Backend::Cpu
            && route.context().architecture() == crate::compute::Architecture::Default
            && route.child_backend() != crate::compute::Backend::Gpu
            && !crate::compute::pipeline_telemetry_enabled()
            && share_full_rgb_paste(self, &source_image, (width, height))
        {
            return Ok(());
        }
        let loaded_inputs = matches!(self, Image::Loaded(_) | Image::Paletted(_))
            && matches!(source_image, Image::Loaded(_) | Image::Paletted(_))
            && mask.is_none_or(|image| matches!(image, Image::Loaded(_) | Image::Paletted(_)));
        let mut new_self = Image::push_op(
            self,
            PipelineOp::Paste {
                source: Arc::new(source_image),
                x,
                y,
                w,
                h,
                mask: mask.map(|image| Arc::new(image.clone())),
                mask_alpha,
                aliases: plan.aliases,
            },
        );
        if loaded_inputs {
            // The new node has no pending children or cached output to reroute.
            if let Image::Pipeline { ops, backend, .. } = &mut new_self {
                *backend = Some(route.child_backend());
                *ops = ops.clone().with_execution_context(route.context());
            }
        }
        *self = new_self;
        Ok(())
    }

    /// Prepares integer source and destination crop geometry for Rust callers.
    ///
    /// Python's public wrapper owns its sequence protocols and arithmetic so
    /// Crop keeps Pillow's host conversion order and subclass callbacks.
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    pub fn alpha_composite_crop_plan(
        source: &Image,
        dest: AlphaCompositeBox,
        source_box: AlphaCompositeBox,
    ) -> Result<super::types::AlphaCompositeCropPlan, PilError> {
        let source_box = match source_box {
            AlphaCompositeBox::Values(values) if matches!(values.len(), 2 | 4) => values,
            AlphaCompositeBox::Values(_) => {
                return Err(PilError::ValueError(
                    "Source must be a sequence of length 2 or 4".into(),
                ));
            }
            AlphaCompositeBox::Invalid => {
                return Err(PilError::ValueError(
                    "Source must be a list or tuple".into(),
                ));
            }
        };
        let destination = match dest {
            AlphaCompositeBox::Values(values) if values.len() == 2 => values,
            AlphaCompositeBox::Values(_) => {
                return Err(PilError::ValueError(
                    "Destination must be a sequence of length 2".into(),
                ));
            }
            AlphaCompositeBox::Invalid => {
                return Err(PilError::ValueError(
                    "Destination must be a list or tuple".into(),
                ));
            }
        };
        if source_box.iter().any(|value| *value < 0) {
            return Err(PilError::ValueError("Source must be non-negative".into()));
        }

        let source_size = source.size()?;
        let source_box = if source_box.len() == 2 {
            (
                source_box[0],
                source_box[1],
                i64::from(source_size.0),
                i64::from(source_size.1),
            )
        } else {
            (source_box[0], source_box[1], source_box[2], source_box[3])
        };
        if source_box.2 < source_box.0 {
            return Err(PilError::ValueError(
                "Coordinate 'right' is less than 'left'".into(),
            ));
        }
        if source_box.3 < source_box.1 {
            return Err(PilError::ValueError(
                "Coordinate 'lower' is less than 'upper'".into(),
            ));
        }
        Ok(super::types::AlphaCompositeCropPlan {
            source_box,
            destination: (destination[0], destination[1]),
            source_size,
        })
    }

    /// Performs Pillow's high-level in-place alpha composite workflow.
    ///
    /// The full-frame alpha-composite primitive requires equal-sized images.
    /// Rust callers can use this method to normalize geometry, crop both
    /// regions, composite them, and paste the result back. The Python
    /// facade keeps host sequence arithmetic and public crop/paste callbacks
    /// at its boundary; this Rust entry is for integer-only callers.
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    pub fn alpha_composite_public(
        &mut self,
        source: &Image,
        dest: AlphaCompositeBox,
        source_box: AlphaCompositeBox,
    ) -> Result<(), PilError> {
        let plan = Self::alpha_composite_crop_plan(source, dest, source_box)?;
        let source_box = plan.source_box;
        let (source_width, source_height) =
            (i64::from(plan.source_size.0), i64::from(plan.source_size.1));
        // Direct Rust callers use the fixed native extent guard. The public
        // Python wrapper executes both crop checks through Image.crop itself.
        check_crop_extent(source_box.2 - source_box.0, source_box.3 - source_box.1)?;
        let source_box = (
            i32::try_from(source_box.0).map_err(|_| coordinate_overflow())?,
            i32::try_from(source_box.1).map_err(|_| coordinate_overflow())?,
            i32::try_from(source_box.2).map_err(|_| coordinate_overflow())?,
            i32::try_from(source_box.3).map_err(|_| coordinate_overflow())?,
        );
        let overlay = if source_box == (0, 0, source_width as i32, source_height as i32) {
            source.clone()
        } else {
            source.crop(Some(source_box))?
        };

        let dest_x = i32::try_from(plan.destination.0).map_err(|_| coordinate_overflow())?;
        let dest_y = i32::try_from(plan.destination.1).map_err(|_| coordinate_overflow())?;
        let (overlay_width, overlay_height) = overlay.size()?;
        let right = dest_x
            .checked_add(i32::try_from(overlay_width).map_err(|_| coordinate_overflow())?)
            .ok_or_else(coordinate_overflow)?;
        let bottom = dest_y
            .checked_add(i32::try_from(overlay_height).map_err(|_| coordinate_overflow())?)
            .ok_or_else(coordinate_overflow)?;
        let box_coords = (dest_x, dest_y, right, bottom);
        // Pillow's high-level method treats an empty cropped overlay as a
        // no-op.  The low-level alpha compositor rejects zero-sized buffers
        // as a mode/size mismatch, so avoid entering that primitive after the
        // public geometry has already been validated.
        if overlay_width == 0 || overlay_height == 0 {
            return Ok(());
        }
        let destination_size = self.size()?;
        if box_coords
            == (
                0,
                0,
                i32::try_from(destination_size.0).map_err(|_| coordinate_overflow())?,
                i32::try_from(destination_size.1).map_err(|_| coordinate_overflow())?,
            )
        {
            // A full-canvas unmasked paste would replace every output byte.
            // After the same geometry/empty checks, queue only its composite;
            // the low-level primitive retains mode and size validation. The
            // immutable source graph still protects shared/copy-on-write data.
            return self.alpha_composite_full_frame(&overlay);
        }
        let background = self.crop(Some(box_coords))?;

        let mut result = background.copy();
        result.alpha_composite_full_frame(&overlay)?;
        self.paste(PasteSource::Image(Box::new(result)), Some(box_coords), None)
    }

    /// Queues a Pillow-style paste into this image.
    ///
    /// Image sources default to pasting at `(0, 0)` when `box_coords` is absent.
    /// Color sources require a four-coordinate box so the fill region has a
    /// defined width and height. `mask`, when present, is carried into the
    /// pipeline for masked paste semantics.
    ///
    /// # Errors
    ///
    /// Returns [`PilError::ValueError`] when a color paste has no valid box.
    /// Returns other [`PilError`] values when source size lookup or color-image
    /// construction fails.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn paste(
        &mut self,
        source: PasteSource,
        box_coords: Option<(i32, i32, i32, i32)>,
        mask: Option<&Image>,
    ) -> Result<(), PilError> {
        let placement = box_coords.map_or(PastePlacement::Position(0, 0), |coords| {
            PastePlacement::Region(coords.0, coords.1, coords.2, coords.3)
        });
        self.paste_impl(source, placement, mask, false, None)
    }

    /// Queues a paste using Pillow's two-coordinate upper-left form.
    ///
    /// Image sources derive the region size from the source image. Solid values
    /// derive it from `mask`, when supplied; without either size source Pillow
    /// reports that a four-item box is required.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Image::paste`].
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub fn paste_at(
        &mut self,
        source: PasteSource,
        position: Option<(i32, i32)>,
        mask: Option<&Image>,
    ) -> Result<(), PilError> {
        let (x, y) = position.unwrap_or((0, 0));
        self.paste_impl(source, PastePlacement::Position(x, y), mask, false, None)
    }

    /// Queues a position Paste with its parent operation route.
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub(crate) fn paste_at_with_execution_route(
        &mut self,
        source: PasteSource,
        position: (i32, i32),
        mask: Option<&Image>,
        route: CpuExecutionRoute,
    ) -> Result<(), PilError> {
        self.paste_impl(
            source,
            PastePlacement::Position(position.0, position.1),
            mask,
            false,
            Some(route),
        )
    }

    /// Queues a compact masked Bitmap Paste with its parent's selected route.
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    pub(crate) fn paste_bitmap_solid_masked_at_with_route(
        &mut self,
        source: PasteSource,
        position: (i32, i32),
        mask: &Image,
        route: CpuExecutionRoute,
    ) -> Result<(), PilError> {
        if !matches!(mask.mode_identity()?, Mode::One | Mode::ImageLuma8) {
            return Err(PilError::ValueError("bad transparency mask".to_owned()));
        }
        self.paste_impl(
            source,
            PastePlacement::Position(position.0, position.1),
            Some(mask),
            true,
            Some(route),
        )
    }

    // TODO(pillow-rs#3ptb): verify selected/fallback receipts and propagate
    // allocation errors from retained Arc operands in queued Paste.
    // VERIFY: source=reviewed@2027-01-02/paste-live-alias; parity=pending; benchmark=pending
    fn paste_impl(
        &mut self,
        source: PasteSource,
        placement: PastePlacement,
        mask: Option<&Image>,
        compact_solid_source: bool,
        route_override: Option<CpuExecutionRoute>,
    ) -> Result<(), PilError> {
        let destination_mode = self.mode_identity()?;
        let source_size = match &source {
            PasteSource::Image(image) => Some(image.size()?),
            _ => None,
        };
        let mask_size = mask.map(Image::size).transpose()?;
        let is_image = matches!(&source, PasteSource::Image(_));
        let Some((x, y, width, height)) =
            resolve_paste_placement(placement, source_size, mask_size, is_image)?
        else {
            return Ok(());
        };

        if source_size.is_some_and(|size| size != (width, height))
            || mask_size.is_some_and(|size| size != (width, height))
        {
            return Err(PilError::ValueError("images do not match".to_owned()));
        }
        let route = route_override.unwrap_or_else(|| self.cpu_execution_route_advisory());

        let source = match source {
            PasteSource::Image(image) => PreparedPasteSource {
                image: Some(resolve_image_source(image, destination_mode, route)?),
                color: None,
            },
            solid => PreparedPasteSource {
                image: None,
                color: Some(solid.solid_color(destination_mode)?),
            },
        };
        if let Some(image) = &source.image {
            if image.size()? != (width, height) {
                return Err(PilError::ValueError("images do not match".to_owned()));
            }
            validate_paste_pixel_size(destination_mode, image.mode_identity()?)?;
        }
        if width == 0 || height == 0 {
            return Ok(());
        }
        if !paste_region_intersects_destination((x, y), (width, height), self.size()?) {
            return Ok(());
        }
        let mask_alpha = paste_mask_uses_alpha(destination_mode, mask)?;
        let (source_width, source_height) = if compact_solid_source {
            (1, 1)
        } else {
            (width, height)
        };
        let source_image = match (source.image, source.color) {
            (Some(image), None) => image,
            (None, Some(color)) => {
                resolve_solid_source(color, destination_mode, source_width, source_height)?
            }
            _ => {
                return Err(PilError::InternalError(
                    "Paste source preparation produced an invalid state".into(),
                ));
            }
        };

        let w = i32::try_from(width)
            .map_err(|_| PilError::ValueError("images do not match".to_owned()))?;
        let h = i32::try_from(height)
            .map_err(|_| PilError::ValueError("images do not match".to_owned()))?;
        let new_self = Image::push_op(
            self,
            PipelineOp::Paste {
                source: Arc::new(source_image),
                x,
                y,
                w,
                h,
                mask: mask.map(|image| Arc::new(image.clone())),
                mask_alpha,
                aliases: PasteAliases::default(),
            },
        );
        *self = new_self
            .with_backend_and_execution_context(Some(route.child_backend()), route.context());
        Ok(())
    }

    /// Queues Pillow-style alpha compositing of `source` over this image.
    ///
    /// `dest` is the destination offset and `src` is the source crop offset.
    /// Regions outside either image are clipped through native crop and paste
    /// operations around the equal-sized alpha-composite kernel.
    ///
    /// # Errors
    ///
    /// Returns [`PilError::ValueError`] when the modes or requested geometry
    /// cannot be composited, or another [`PilError`] when size lookup fails.
    // TODO(pillow-rs#3ptb): verify direct Rust mode/size admission before
    // queueing, deferred clipped-offset execution, and selection/fallback
    // receipts separately from the static wrapper's strict full-frame route.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn alpha_composite(
        &mut self,
        source: &Image,
        dest: (i32, i32),
        src: (i32, i32),
    ) -> Result<(), PilError> {
        let (source_mode, mode_support) = Self::alpha_composite_mode_support(self, source)?;
        if dest == (0, 0) && src == (0, 0) && self.size()? == source.size()? {
            return self.queue_alpha_composite_full_frame(source, source_mode, mode_support);
        }
        let mut dest_box = crate::checked_dims::try_vec_with_capacity(2)?;
        dest_box.extend_from_slice(&[i64::from(dest.0), i64::from(dest.1)]);
        let mut source_box = crate::checked_dims::try_vec_with_capacity(2)?;
        source_box.extend_from_slice(&[i64::from(src.0), i64::from(src.1)]);
        Self::alpha_composite_public(
            self,
            source,
            AlphaCompositeBox::Values(dest_box),
            AlphaCompositeBox::Values(source_box),
        )
    }

    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    pub(crate) fn alpha_composite_full_frame(&mut self, source: &Image) -> Result<(), PilError> {
        let (source_mode, mode_support) = Self::alpha_composite_mode_support(self, source)?;
        self.queue_alpha_composite_full_frame(source, source_mode, mode_support)
    }

    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    fn alpha_composite_mode_support(
        &self,
        source: &Image,
    ) -> Result<(Mode, ModeSupport), PilError> {
        // Pillow 13.0.0 `libImaging/AlphaComposite.c::ImagingAlphaComposite`
        // validates the destination mode first, then requires the source mode
        // and dimensions to match exactly. Public offsets are normalized to
        // equal-sized regions before they reach this primitive.
        let dest_mode = self.mode_identity()?;
        let mode_support = crate::compute::registry::support::OperationId::AlphaComposite
            .support()
            .for_mode(dest_mode);
        mode_support.validate_mode()?;
        let source_mode = source.mode_identity()?;
        let mode_facts = crate::compute::registry::support::StrategyInputs {
            width: 0,
            height: 0,
            byte_len: None,
            palette: crate::compute::registry::support::PaletteKnowledge::Unknown,
            request: crate::compute::registry::support::RequestFacts::Unspecified,
        }
        .with_same_mode_secondary_image(
            crate::compute::registry::support::SecondaryInputFacts {
                mode: source_mode,
                width: 0,
                height: 0,
                byte_len: None,
            },
        );
        mode_support.assess_inputs(mode_facts)?;
        Ok((source_mode, mode_support))
    }

    // TODO(pillow-rs#3ptb): the retained source Arc allocation cannot return
    // through this otherwise fallible queue operation.
    // VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
    fn queue_alpha_composite_full_frame(
        &mut self,
        source: &Image,
        source_mode: Mode,
        mode_support: ModeSupport,
    ) -> Result<(), PilError> {
        let (w1, h1) = self.size()?;
        let (w2, h2) = source.size()?;
        let facts = crate::compute::registry::support::StrategyInputs {
            width: w1,
            height: h1,
            byte_len: None,
            palette: crate::compute::registry::support::PaletteKnowledge::Unknown,
            request: crate::compute::registry::support::RequestFacts::Unspecified,
        }
        .with_same_mode_secondary_image(
            crate::compute::registry::support::SecondaryInputFacts {
                mode: source_mode,
                width: w2,
                height: h2,
                byte_len: None,
            },
        );
        if mode_support.assess_inputs(facts)?.is_some() {
            return Err(PilError::InternalError(
                "AlphaComposite input contract remained unresolved before queuing".into(),
            ));
        }
        let new_self = Image::push_op(
            self,
            PipelineOp::AlphaComposite {
                source: Arc::new(source.clone()),
                dest: (0, 0),
                src: (0, 0),
            },
        );
        *self = new_self;
        Ok(())
    }
}

/// Shares an immutable full-canvas RGB source while retaining destination metadata.
// VERIFY: source=reviewed@2027-01-02/paste-full-rgb; parity=pending; benchmark=pending
fn share_full_rgb_paste(destination: &mut Image, source: &Image, size: (u32, u32)) -> bool {
    let (Image::Loaded(destination), Image::Loaded(source)) = (destination, source) else {
        return false;
    };
    if destination.image.mode() != Mode::ImageRgb8
        || source.image.mode() != Mode::ImageRgb8
        || (destination.image.width(), destination.image.height()) != size
        || (source.image.width(), source.image.height()) != size
    {
        return false;
    }
    destination.image = Arc::clone(&source.image);
    destination.known_zero_fill = source.known_zero_fill;
    // A materialized Paste pipeline clears the source container format.
    destination.source_format = None;
    true
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn resolve_paste_placement(
    placement: PastePlacement,
    source_size: Option<(u32, u32)>,
    mask_size: Option<(u32, u32)>,
    is_image: bool,
) -> Result<Option<(i32, i32, u32, u32)>, PilError> {
    match placement {
        PastePlacement::Position(x, y) => {
            let (width, height) = source_size.or(mask_size).ok_or_else(|| {
                PilError::ValueError("cannot determine region size; use 4-item box".to_owned())
            })?;
            Ok(Some((x, y, width, height)))
        }
        PastePlacement::Region(left, top, right, bottom) => {
            let raw_width = right
                .checked_sub(left)
                .and_then(|value| u32::try_from(value).ok());
            let raw_height = bottom
                .checked_sub(top)
                .and_then(|value| u32::try_from(value).ok());
            if let Some((source_width, source_height)) = source_size
                && (source_width == 0 || source_height == 0)
                && raw_width == Some(source_width)
                && raw_height == Some(source_height)
            {
                // Pillow's ImageOps.expand pastes the original image into its
                // filled canvas. Paste.c treats that exact empty source region
                // as a no-op, including when only one source dimension is 0.
                return Ok(Some((left, top, source_width, source_height)));
            }
            let degenerate = raw_width.is_none_or(|value| value == 0)
                || raw_height.is_none_or(|value| value == 0);
            // Pillow Paste.c no-ops a degenerate solid fill; image pastes still
            // report the size mismatch.
            if degenerate && !is_image {
                return Ok(None);
            }
            let width = raw_width
                .filter(|value| *value != 0)
                .ok_or_else(|| PilError::ValueError("images do not match".to_owned()))?;
            let height = raw_height
                .filter(|value| *value != 0)
                .ok_or_else(|| PilError::ValueError("images do not match".to_owned()))?;
            Ok(Some((left, top, width, height)))
        }
    }
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn paste_mask_uses_alpha(destination_mode: Mode, mask: Option<&Image>) -> Result<bool, PilError> {
    let Some(mask_image) = mask else {
        return Ok(false);
    };
    OperationId::Paste
        .support()
        .for_mode(destination_mode)
        .paste_mask_uses_alpha(mask_image.mode_identity()?)
}

/// Validate resolved Python sources before lazy pipeline queuing.
/// Prepared execution applies this same mode declaration after materialization.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn validate_paste_source_contract(
    destination_mode: Mode,
    source: &Image,
    mask: Option<&Image>,
    position: (i64, i64),
    region: (u32, u32),
    mask_alpha: bool,
) -> Result<(), PilError> {
    let source_size = source.size()?;
    let source = SecondaryInputFacts {
        mode: source.mode_identity()?,
        width: source_size.0,
        height: source_size.1,
        byte_len: None,
    };
    let mask = match mask {
        Some(image) => {
            let size = image.size()?;
            Some(SecondaryInputFacts {
                mode: image.mode_identity()?,
                width: size.0,
                height: size.1,
                byte_len: None,
            })
        }
        None => None,
    };
    let facts = StrategyInputs {
        width: 0,
        height: 0,
        byte_len: None,
        palette: PaletteKnowledge::Unknown,
        request: RequestFacts::Unspecified,
    }
    .with_paste(source, mask, position, region, mask_alpha);
    let support = OperationId::Paste.support().for_mode(destination_mode);
    if support.assess_inputs(facts)?.is_some() {
        return Err(PilError::InternalError(
            "Paste wrapper left a declared input guard unresolved".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn validate_paste_pixel_size(destination_mode: Mode, source_mode: Mode) -> Result<(), PilError> {
    if let (Some(destination), Some(source)) = (
        destination_mode.pillow_pixel_size(),
        source_mode.pillow_pixel_size(),
    ) && destination != source
    {
        return Err(PilError::ValueError("images do not match".to_owned()));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn paste_region_intersects_destination(
    position: (i32, i32),
    region_size: (u32, u32),
    destination_size: (u32, u32),
) -> bool {
    let left = i64::from(position.0);
    let top = i64::from(position.1);
    let right = left + i64::from(region_size.0);
    let bottom = top + i64::from(region_size.1);
    let clipped_left = left.max(0);
    let clipped_top = top.max(0);
    let clipped_right = right.min(i64::from(destination_size.0));
    let clipped_bottom = bottom.min(i64::from(destination_size.1));
    clipped_left < clipped_right && clipped_top < clipped_bottom
}

// VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
fn resolve_solid_source(
    color: ResolvedPasteColor,
    destination_mode: Mode,
    width: u32,
    height: u32,
) -> Result<Image, PilError> {
    match color {
        ResolvedPasteColor::Bytes(color) if destination_mode == Mode::ImagePalette8 => {
            let dims = CheckedDims::new(width, height, 1)?;
            let mut indices = dims.try_alloc_buffer()?;
            indices.fill(color.0);
            Image::frombytes(
                crate::raster::Mode::ImagePalette8,
                (width, height),
                &indices,
            )
        }
        ResolvedPasteColor::Bytes(color) if destination_mode == Mode::ImagePaletteAlpha8 => {
            // PA uses the LA physical layout while retaining its palette tag.
            Image::new(width, height, Mode::ImagePaletteAlpha8, color)
        }
        ResolvedPasteColor::Integer(value) => {
            let bytes = value.to_le_bytes();
            Image::new(
                width,
                height,
                crate::raster::Mode::ImageI32,
                (bytes[0], bytes[1], bytes[2], bytes[3]),
            )
        }
        ResolvedPasteColor::Float(value) => {
            let bytes = value.to_le_bytes();
            Image::new(
                width,
                height,
                crate::raster::Mode::ImageF32,
                (bytes[0], bytes[1], bytes[2], bytes[3]),
            )
        }
        ResolvedPasteColor::Luma16(sample) => {
            let pixels = crate::raster::ImageBuffer::try_from_pixel(
                width,
                height,
                crate::raster::Luma([sample]),
            )?;
            Image::from_dynamic_with_mode(
                crate::raster::DynamicImage::ImageI16(pixels),
                Some(destination_mode),
            )
        }
        ResolvedPasteColor::Bytes(color) => Image::new(width, height, destination_mode, color),
    }
}
