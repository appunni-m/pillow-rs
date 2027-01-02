//! Transform operation routing and exhaustive exact-mode support.
//!
//! Public input classification, malformed-method errors, and error ordering
//! were compared with the pre-migration wrapper; those branches are unchanged.
//! The parity matrix must cover sampling, F, all four I;16 identities and byte
//! order behavior, P forced nearest versus filtered L, PA bicubic filtering,
//! concrete architecture selection/unavailability, mode declaration fallback,
//! and alpha/padding behavior. `fill.rs` handles palette index/color
//! normalization and errors. MESH stays record-oriented; ImageI32 and
//! ImageF32 have explicit AVX-512F nearest/bilinear record strategies, while
//! other modes retain their declared Default or F32 target-baseline route.
//! Scalar F32 filtered projective and mesh sampling binds a compile-time
//! arithmetic policy from the selected AArch64, x86, x86_64, Wasm32, or
//! portable strategy. Its explicit AVX-512F projective leaf preserves the x86
//! separate multiply/add order directly. Wasm NaN payload handling and x86
//! arithmetic therefore belong to explicit strategies, not compile-target
//! branches in a shared pixel loop.
//! TODO(pillow-rs#3ptb): verify every mode/method/filter and architecture,
//! including unavailable-architecture and Default fallback receipts; compare
//! public LA/RGBA recursive premultiplied-mode routing, including output and
//! callback/error order; and verify public empty-mesh P/PA palette and pixel
//! retention with non-default source palettes using the dedicated cases that
//! observe output bytes and palette data.
//! TODO(pillow-rs#3ptb): verify the Wasm32 arithmetic strategy against the
//! pinned oracle for NaNs and exceptional arithmetic, including selected and
//! unavailable SIMD fallback receipts.
//! TODO(pillow-rs#3ptb): freeze public zero-width and zero-height Transform
//! cases for affine, extent, perspective, quad, and empty/nonempty mesh across
//! supported modes. Record Pillow's output-versus-error result, fill and
//! palette/info state, callback order, and requested/selected/fallback routes;
//! include the explicit F32 target-baseline strategies.
//! The F bicubic affine material workload uses a dedicated parity case.
//! TODO(pillow-rs#3ptb): verify its complete-call latency on native targets
//! after importing the updated PostgreSQL snapshot.
//! TODO(pillow-rs#61zk): verify all retained AVX-512F Transform candidates:
//! twelve byte modes; ImageI32 affine, Perspective/Quad, and Mesh
//! nearest/bilinear; and ImageF32 affine, Perspective/Quad bilinear plus Mesh
//! nearest/bilinear. Include parity, selection/fallback receipts, native x86
//! execution, and full-call latency against each current route.
//! One/P remain nearest-only. Typed I;16 is a source no-go because its filtered
//! route stages byte planes and AVX-512F lacks byte/word gather. Mesh source
//! candidates now use per-record clipping and mode-specific fill contracts.
//! Rotate's I32/F32 AVX-512F candidates received a source crosswalk on
//! 2026-12-13; their execution, parity, fallback receipts, and latency remain
//! in rotate/ops.rs.
//! `super::helpers::hidden_lanes` composes omitted physical bytes after the selected
//! mode/architecture kernel. Nearest sampling follows that architecture's
//! sampler; filtered LA/La/PA repeats the resulting first band into physical
//! lanes 1 and 2, while filtered three-band modes retain the output fill byte.
// TODO(pillow-rs#3ptb): verify public Image.transform preserves temporary P
// tuple/name fill palettes when no source palette is attached, and lets any
// attached source palette (including an empty table) replace that palette.
// Verify PA palette and palette-alpha metadata across apply/MESH and empty
// results, plus Python palette truthiness/copy overrides. These are source-
// implemented but still lack frozen parity. The contract is public
// Image.transform; do not add a separate ImagingCore.transform parity lane.

use crate::compute::pool_cpu::ops::transform::helpers::strategy::{self, Strategy};
use crate::compute::registry::support::{
    InputContract, ModeSupport, OperationId, OperationInputs, OperationSupport, RejectionKind,
    RequestFacts, StrategySelection,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::pipeline::{PipelineOp, ResampleFilter, TransformMethod};
use crate::raster::{DynamicImage, Mode};

pub(crate) const TRANSFORM_INPUTS: &[InputContract] = &[InputContract::TransformParameters];

#[derive(Debug, Clone, Copy)]
pub(crate) struct TransformRequest<'a> {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) method: &'a TransformMethod,
    pub(crate) data: &'a [f64],
    pub(crate) filter: ResampleFilter,
    pub(crate) fill: Option<(u8, u8, u8, u8)>,
    pub(crate) fill_is_none: bool,
}

impl TransformRequest<'_> {
    // VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
    fn method_code(self) -> u8 {
        match self.method {
            TransformMethod::Affine => 0,
            TransformMethod::Perspective => 1,
            TransformMethod::Quad => 2,
            TransformMethod::Mesh => 3,
        }
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(super) fn facts(self) -> RequestFacts {
        let (mesh_record_width, mesh_record_height) = self.mesh_record_dimensions();
        RequestFacts::Transform {
            method: self.method_code(),
            data_len: self.data.len(),
            filter: self.filter,
            coefficients_finite: self.data.iter().all(|value| value.is_finite()),
            mesh_record_width,
            mesh_record_height,
            output_width: self.width,
            output_height: self.height,
        }
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
    fn mesh_record_dimensions(self) -> (u32, u32) {
        if !matches!(self.method, TransformMethod::Mesh) || self.data.len() != 12 {
            return (0, 0);
        }
        let Some(left) = clipped_mesh_coordinate(self.data[0], self.width) else {
            return (0, 0);
        };
        let Some(top) = clipped_mesh_coordinate(self.data[1], self.height) else {
            return (0, 0);
        };
        let Some(right) = clipped_mesh_coordinate(self.data[2], self.width) else {
            return (0, 0);
        };
        let Some(bottom) = clipped_mesh_coordinate(self.data[3], self.height) else {
            return (0, 0);
        };
        (right.saturating_sub(left), bottom.saturating_sub(top))
    }

    // VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
    fn from_pipeline(op: &PipelineOp) -> Result<TransformRequest<'_>, PilError> {
        let PipelineOp::Transform {
            w,
            h,
            method,
            data,
            filter,
            fill,
            fill_is_none,
            palette_fill,
        } = op
        else {
            return Err(PilError::ValueError("expected Transform op".into()));
        };
        Ok(TransformRequest {
            width: *w,
            height: *h,
            method,
            data,
            filter: *filter,
            fill: palette_fill.map(|index| (index, 0, 0, 255)).or(*fill),
            fill_is_none: *fill_is_none,
        })
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
fn clipped_mesh_coordinate(value: f64, limit: u32) -> Option<u32> {
    if !value.is_finite() || value.fract() != 0.0 {
        return None;
    }
    Some(if value <= 0.0 {
        0
    } else if value >= f64::from(limit) {
        limit
    } else {
        value as u32
    })
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
fn classify_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One => super::one::ops::SUPPORT,
        Mode::ImageLuma8 => super::luma8::ops::SUPPORT,
        Mode::ImageLumaA8 => super::luma_a8::ops::SUPPORT,
        Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::SUPPORT,
        Mode::ImagePalette8 => super::palette8::ops::SUPPORT,
        Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::SUPPORT,
        Mode::ImageRgb8 => super::rgb8::ops::SUPPORT,
        Mode::ImageRgba8 => super::rgba8::ops::SUPPORT,
        Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::SUPPORT,
        Mode::ImageRgbx8 => super::rgbx8::ops::SUPPORT,
        Mode::ImageCmyk8 => super::cmyk8::ops::SUPPORT,
        Mode::ImageYCbCr8 => super::ycbcr8::ops::SUPPORT,
        Mode::ImageLab8 => super::lab8::ops::SUPPORT,
        Mode::ImageHsv8 => super::hsv8::ops::SUPPORT,
        Mode::ImageI32 => super::i32::ops::SUPPORT,
        Mode::ImageF32 => super::f32::ops::SUPPORT,
        Mode::ImageI16 => super::i16::ops::SUPPORT,
        Mode::ImageI16L => super::i16l::ops::SUPPORT,
        Mode::ImageI16B => super::i16b::ops::SUPPORT,
        Mode::ImageI16N => super::i16n::ops::SUPPORT,
        // NO_PILLOW_SUPPORT: these identities are Rust internal high-depth
        // storage modes without a Pillow Transform contract.
        Mode::ImageLumaA16 => rejected(
            mode,
            "Transform does not support internal 16-bit LA samples",
        ),
        Mode::ImageRgb16 => rejected(
            mode,
            "Transform does not support internal 16-bit RGB samples",
        ),
        Mode::ImageRgba16 => rejected(
            mode,
            "Transform does not support internal 16-bit RGBA samples",
        ),
        Mode::ImageRgb32F => rejected(
            mode,
            "Transform does not support internal 32-bit float RGB samples",
        ),
        Mode::ImageRgba32F => rejected(
            mode,
            "Transform does not support internal 32-bit float RGBA samples",
        ),
    }
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
const fn rejected(mode: Mode, reason: &'static str) -> ModeSupport {
    ModeSupport::Rejected {
        mode,
        reason,
        kind: RejectionKind::NotImplementedError,
    }
}

pub(crate) static SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::Transform, TRANSFORM_INPUTS, classify_mode);

pub(crate) struct PreparedTransform<'a> {
    mode: Mode,
    strategy: Strategy<'a>,
}

impl PreparedTransform<'_> {
    // VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    pub(crate) fn selection(&self) -> &StrategySelection {
        strategy::selection(&self.strategy)
    }

    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
        let source = self.strategy.implementation.image;
        let request = self.strategy.implementation.request;
        let selection = *self.strategy.selection();
        let mut output = match self.mode {
            Mode::One => super::one::ops::execute(self.strategy),
            Mode::ImageLuma8 => super::luma8::ops::execute(self.strategy),
            Mode::ImageLumaA8 => super::luma_a8::ops::execute(self.strategy),
            Mode::ImageLaPremultiplied8 => super::la_premultiplied8::ops::execute(self.strategy),
            Mode::ImagePalette8 => super::palette8::ops::execute(self.strategy),
            Mode::ImagePaletteAlpha8 => super::palette_alpha8::ops::execute(self.strategy),
            Mode::ImageRgb8 => super::rgb8::ops::execute(self.strategy),
            Mode::ImageRgba8 => super::rgba8::ops::execute(self.strategy),
            Mode::ImageRgbPremultiplied8 => super::rgb_premultiplied8::ops::execute(self.strategy),
            Mode::ImageRgbx8 => super::rgbx8::ops::execute(self.strategy),
            Mode::ImageCmyk8 => super::cmyk8::ops::execute(self.strategy),
            Mode::ImageYCbCr8 => super::ycbcr8::ops::execute(self.strategy),
            Mode::ImageLab8 => super::lab8::ops::execute(self.strategy),
            Mode::ImageHsv8 => super::hsv8::ops::execute(self.strategy),
            Mode::ImageI32 => super::i32::ops::execute(self.strategy),
            Mode::ImageF32 => super::f32::ops::execute(self.strategy),
            Mode::ImageI16 => super::i16::ops::execute(self.strategy),
            Mode::ImageI16L => super::i16l::ops::execute(self.strategy),
            Mode::ImageI16B => super::i16b::ops::execute(self.strategy),
            Mode::ImageI16N => super::i16n::ops::execute(self.strategy),
            mode @ (Mode::ImageLumaA16
            | Mode::ImageRgb16
            | Mode::ImageRgba16
            | Mode::ImageRgb32F
            | Mode::ImageRgba32F) => Err(PilError::InternalError(format!(
                "rejected Transform mode {mode:?} reached execution"
            ))),
        }?;
        super::helpers::hidden_lanes::finish(source, &mut output, request, &selection)?;
        Ok(output)
    }

    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub(crate) fn execute_into(self, output: &mut DynamicImage) -> Result<(), PilError> {
        let source = self.strategy.implementation.image;
        let request = self.strategy.implementation.request;
        let selection = *self.strategy.selection();
        match self.mode {
            Mode::One => super::one::ops::execute_into(self.strategy, output),
            Mode::ImageLuma8 => super::luma8::ops::execute_into(self.strategy, output),
            Mode::ImageLumaA8 => super::luma_a8::ops::execute_into(self.strategy, output),
            Mode::ImageLaPremultiplied8 => {
                super::la_premultiplied8::ops::execute_into(self.strategy, output)
            }
            Mode::ImagePalette8 => super::palette8::ops::execute_into(self.strategy, output),
            Mode::ImagePaletteAlpha8 => {
                super::palette_alpha8::ops::execute_into(self.strategy, output)
            }
            Mode::ImageRgb8 => super::rgb8::ops::execute_into(self.strategy, output),
            Mode::ImageRgba8 => super::rgba8::ops::execute_into(self.strategy, output),
            Mode::ImageRgbPremultiplied8 => {
                super::rgb_premultiplied8::ops::execute_into(self.strategy, output)
            }
            Mode::ImageRgbx8 => super::rgbx8::ops::execute_into(self.strategy, output),
            Mode::ImageCmyk8 => super::cmyk8::ops::execute_into(self.strategy, output),
            Mode::ImageYCbCr8 => super::ycbcr8::ops::execute_into(self.strategy, output),
            Mode::ImageLab8 => super::lab8::ops::execute_into(self.strategy, output),
            Mode::ImageHsv8 => super::hsv8::ops::execute_into(self.strategy, output),
            Mode::ImageI32 => super::i32::ops::execute_into(self.strategy, output),
            Mode::ImageF32 => super::f32::ops::execute_into(self.strategy, output),
            Mode::ImageI16 => super::i16::ops::execute_into(self.strategy, output),
            Mode::ImageI16L => super::i16l::ops::execute_into(self.strategy, output),
            Mode::ImageI16B => super::i16b::ops::execute_into(self.strategy, output),
            Mode::ImageI16N => super::i16n::ops::execute_into(self.strategy, output),
            mode @ (Mode::ImageLumaA16
            | Mode::ImageRgb16
            | Mode::ImageRgba16
            | Mode::ImageRgb32F
            | Mode::ImageRgba32F) => Err(PilError::InternalError(format!(
                "rejected Transform mode {mode:?} reached direct destination execution"
            ))),
        }?;
        super::helpers::hidden_lanes::finish(source, output, request, &selection)
    }

    /// Executes the selected native-mode kernel and records source validity
    /// during that same pixel traversal for an in-place ImagingCore write.
    // VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
    pub(crate) fn execute_into_with_validity(
        self,
        output: &mut DynamicImage,
        validity: &mut [u8],
    ) -> Result<(), PilError> {
        let source = self.strategy.implementation.image;
        let request = self.strategy.implementation.request;
        let selection = *self.strategy.selection();
        let expected = (request.width as usize)
            .checked_mul(request.height as usize)
            .ok_or_else(|| PilError::ValueError("image dimensions are too large".into()))?;
        if validity.len() != expected {
            return Err(PilError::InternalError(
                "Transform validity buffer shape mismatch".into(),
            ));
        }
        execute_mode_into_with_validity(self.mode, self.strategy, output, validity)?;
        super::helpers::hidden_lanes::finish(source, output, request, &selection)
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(crate) fn apply_mesh_record(
        &self,
        output: &mut DynamicImage,
        box_coordinates: (i64, i64, i64, i64),
        coefficients: [f64; 8],
        source_scratch: &mut Vec<u8>,
        i16_output_plane: &mut Option<Vec<u8>>,
    ) -> Result<(), PilError> {
        let implementation = &self.strategy.implementation;
        let request = implementation.request;
        if !matches!(request.method, TransformMethod::Mesh) || output.mode() != self.mode {
            return Err(PilError::InternalError(
                "Transform MESH record mode or request mismatch".into(),
            ));
        }
        let selection = *self.selection();
        let architecture = mesh_architecture(self.mode, selection.implementation.architecture)?;
        let input = implementation.image;
        match self.mode {
            Mode::One
            | Mode::ImageLuma8
            | Mode::ImageLumaA8
            | Mode::ImageLaPremultiplied8
            | Mode::ImagePalette8
            | Mode::ImagePaletteAlpha8
            | Mode::ImageRgb8
            | Mode::ImageRgba8
            | Mode::ImageRgbPremultiplied8
            | Mode::ImageRgbx8
            | Mode::ImageCmyk8
            | Mode::ImageYCbCr8
            | Mode::ImageLab8
            | Mode::ImageHsv8 => apply_byte_mesh_record(
                self.mode,
                input,
                output,
                request,
                box_coordinates,
                coefficients,
                source_scratch,
            ),
            Mode::ImageI32 => match (input, output) {
                (DynamicImage::ImageI32(source), DynamicImage::ImageI32(destination)) => {
                    super::i32::ops::apply_mesh_record(
                        architecture,
                        source,
                        destination,
                        request,
                        box_coordinates,
                        coefficients,
                        &selection,
                    )
                }
                _ => Err(mesh_mode_mismatch(self.mode)),
            },
            Mode::ImageF32 => match (input, output) {
                (DynamicImage::ImageF32(source), DynamicImage::ImageF32(destination)) => {
                    super::f32::ops::apply_mesh_record(
                        architecture,
                        source,
                        destination,
                        request,
                        box_coordinates,
                        coefficients,
                        &selection,
                    )
                }
                _ => Err(mesh_mode_mismatch(self.mode)),
            },
            Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N => {
                apply_i16_mesh_record(
                    self.mode,
                    input,
                    output,
                    request,
                    box_coordinates,
                    coefficients,
                    source_scratch,
                    i16_output_plane,
                )
            }
            mode @ (Mode::ImageLumaA16
            | Mode::ImageRgb16
            | Mode::ImageRgba16
            | Mode::ImageRgb32F
            | Mode::ImageRgba32F) => Err(PilError::InternalError(format!(
                "rejected Transform MESH mode {mode:?} reached execution"
            ))),
        }
    }
}

// VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
fn execute_mode_into_with_validity(
    mode: Mode,
    strategy: Strategy<'_>,
    output: &mut DynamicImage,
    validity: &mut [u8],
) -> Result<(), PilError> {
    match mode {
        Mode::One => super::one::ops::execute_into_with_validity(strategy, output, validity),
        Mode::ImageLuma8 => {
            super::luma8::ops::execute_into_with_validity(strategy, output, validity)
        }
        Mode::ImageLumaA8 => {
            super::luma_a8::ops::execute_into_with_validity(strategy, output, validity)
        }
        Mode::ImageLaPremultiplied8 => {
            super::la_premultiplied8::ops::execute_into_with_validity(strategy, output, validity)
        }
        Mode::ImagePalette8 => {
            super::palette8::ops::execute_into_with_validity(strategy, output, validity)
        }
        Mode::ImagePaletteAlpha8 => {
            super::palette_alpha8::ops::execute_into_with_validity(strategy, output, validity)
        }
        Mode::ImageRgb8 => super::rgb8::ops::execute_into_with_validity(strategy, output, validity),
        Mode::ImageRgba8 => {
            super::rgba8::ops::execute_into_with_validity(strategy, output, validity)
        }
        Mode::ImageRgbPremultiplied8 => {
            super::rgb_premultiplied8::ops::execute_into_with_validity(strategy, output, validity)
        }
        Mode::ImageRgbx8 => {
            super::rgbx8::ops::execute_into_with_validity(strategy, output, validity)
        }
        Mode::ImageCmyk8 => {
            super::cmyk8::ops::execute_into_with_validity(strategy, output, validity)
        }
        Mode::ImageYCbCr8 => {
            super::ycbcr8::ops::execute_into_with_validity(strategy, output, validity)
        }
        Mode::ImageLab8 => super::lab8::ops::execute_into_with_validity(strategy, output, validity),
        Mode::ImageHsv8 => super::hsv8::ops::execute_into_with_validity(strategy, output, validity),
        Mode::ImageI32 => super::i32::ops::execute_into_with_validity(strategy, output, validity),
        Mode::ImageF32 => super::f32::ops::execute_into_with_validity(strategy, output, validity),
        Mode::ImageI16 => super::i16::ops::execute_into_with_validity(strategy, output, validity),
        Mode::ImageI16L => super::i16l::ops::execute_into_with_validity(strategy, output, validity),
        Mode::ImageI16B => super::i16b::ops::execute_into_with_validity(strategy, output, validity),
        Mode::ImageI16N => super::i16n::ops::execute_into_with_validity(strategy, output, validity),
        mode @ (Mode::ImageLumaA16
        | Mode::ImageRgb16
        | Mode::ImageRgba16
        | Mode::ImageRgb32F
        | Mode::ImageRgba32F) => Err(PilError::InternalError(format!(
            "rejected Transform mode {mode:?} reached validity execution"
        ))),
    }
}

// VERIFY: source=reviewed@2027-01-02/transform-i32-architecture; parity=pending; benchmark=pending
fn mesh_architecture(mode: Mode, architecture: Architecture) -> Result<Architecture, PilError> {
    let typed_baseline = matches!(mode, Mode::ImageI32 | Mode::ImageF32)
        && matches!(
            architecture,
            Architecture::Aarch64 | Architecture::X86 | Architecture::X86_64 | Architecture::Wasm32
        );
    let avx512f_typed = matches!(
        (mode, architecture),
        (Mode::ImageI32 | Mode::ImageF32, Architecture::Avx512F)
    );
    if architecture != Architecture::Default && !typed_baseline && !avx512f_typed {
        return Err(PilError::InternalError(
            "Transform MESH selected an unavailable architecture kernel".into(),
        ));
    }
    Ok(architecture)
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn mesh_mode_mismatch(mode: Mode) -> PilError {
    PilError::InternalError(format!(
        "Transform MESH source and destination raster identity mismatch for {mode:?}"
    ))
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn apply_byte_mesh_record(
    mode: Mode,
    input: &DynamicImage,
    output: &mut DynamicImage,
    request: TransformRequest<'_>,
    box_coordinates: (i64, i64, i64, i64),
    coefficients: [f64; 8],
    source_scratch: &mut Vec<u8>,
) -> Result<(), PilError> {
    macro_rules! apply_mode {
        ($variant:ident, $module:ident) => {{
            let (DynamicImage::$variant(source), DynamicImage::$variant(destination)) =
                (input, output)
            else {
                return Err(mesh_mode_mismatch(mode));
            };
            super::$module::default::transform_impl::apply_mesh_record(
                source,
                destination,
                request,
                box_coordinates,
                coefficients,
                source_scratch,
            )
        }};
    }

    match mode {
        Mode::One => apply_mode!(One, one),
        Mode::ImageLuma8 => apply_mode!(ImageLuma8, luma8),
        Mode::ImageLumaA8 => apply_mode!(ImageLumaA8, luma_a8),
        Mode::ImageLaPremultiplied8 => apply_mode!(ImageLaPremultiplied8, la_premultiplied8),
        Mode::ImagePalette8 => apply_mode!(ImagePalette8, palette8),
        Mode::ImagePaletteAlpha8 => apply_mode!(ImagePaletteAlpha8, palette_alpha8),
        Mode::ImageRgb8 => apply_mode!(ImageRgb8, rgb8),
        Mode::ImageRgba8 => apply_mode!(ImageRgba8, rgba8),
        Mode::ImageRgbPremultiplied8 => apply_mode!(ImageRgbPremultiplied8, rgb_premultiplied8),
        Mode::ImageRgbx8 => apply_mode!(ImageRgbx8, rgbx8),
        Mode::ImageCmyk8 => apply_mode!(ImageCmyk8, cmyk8),
        Mode::ImageYCbCr8 => apply_mode!(ImageYCbCr8, ycbcr8),
        Mode::ImageLab8 => apply_mode!(ImageLab8, lab8),
        Mode::ImageHsv8 => apply_mode!(ImageHsv8, hsv8),
        _ => Err(mesh_mode_mismatch(mode)),
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn apply_i16_mesh_record(
    mode: Mode,
    input: &DynamicImage,
    output: &mut DynamicImage,
    request: TransformRequest<'_>,
    box_coordinates: (i64, i64, i64, i64),
    coefficients: [f64; 8],
    source_scratch: &mut Vec<u8>,
    output_plane: &mut Option<Vec<u8>>,
) -> Result<(), PilError> {
    match (mode, input, output) {
        (Mode::ImageI16, DynamicImage::ImageI16(source), DynamicImage::ImageI16(destination)) => {
            super::i16::default::transform_impl::apply_mesh_record(
                source,
                destination,
                request,
                box_coordinates,
                coefficients,
                source_scratch,
                output_plane,
            )
        }
        (
            Mode::ImageI16L,
            DynamicImage::ImageI16L(source),
            DynamicImage::ImageI16L(destination),
        ) => super::i16l::default::transform_impl::apply_mesh_record(
            source,
            destination,
            request,
            box_coordinates,
            coefficients,
            source_scratch,
            output_plane,
        ),
        (
            Mode::ImageI16B,
            DynamicImage::ImageI16B(source),
            DynamicImage::ImageI16B(destination),
        ) => super::i16b::default::transform_impl::apply_mesh_record(
            source,
            destination,
            request,
            box_coordinates,
            coefficients,
            source_scratch,
            output_plane,
        ),
        (
            Mode::ImageI16N,
            DynamicImage::ImageI16N(source),
            DynamicImage::ImageI16N(destination),
        ) => super::i16n::default::transform_impl::apply_mesh_record(
            source,
            destination,
            request,
            box_coordinates,
            coefficients,
            source_scratch,
            output_plane,
        ),
        _ => Err(mesh_mode_mismatch(mode)),
    }
}

// VERIFY: source=reviewed@2026-12-04; support=25-modes; parity=pending; benchmark=pending
fn prepare_mode<'a>(
    image: &'a DynamicImage,
    request: TransformRequest<'a>,
    context: &ExecutionContext,
) -> Result<Strategy<'a>, PilError> {
    match image {
        DynamicImage::One(_) => super::one::ops::prepare(image, request, context),
        DynamicImage::ImageLuma8(_) => super::luma8::ops::prepare(image, request, context),
        DynamicImage::ImageLumaA8(_) => super::luma_a8::ops::prepare(image, request, context),
        DynamicImage::ImageLaPremultiplied8(_) => {
            super::la_premultiplied8::ops::prepare(image, request, context)
        }
        DynamicImage::ImagePalette8(_) => super::palette8::ops::prepare(image, request, context),
        DynamicImage::ImagePaletteAlpha8(_) => {
            super::palette_alpha8::ops::prepare(image, request, context)
        }
        DynamicImage::ImageRgb8(_) => super::rgb8::ops::prepare(image, request, context),
        DynamicImage::ImageRgba8(_) => super::rgba8::ops::prepare(image, request, context),
        DynamicImage::ImageRgbPremultiplied8(_) => {
            super::rgb_premultiplied8::ops::prepare(image, request, context)
        }
        DynamicImage::ImageRgbx8(_) => super::rgbx8::ops::prepare(image, request, context),
        DynamicImage::ImageCmyk8(_) => super::cmyk8::ops::prepare(image, request, context),
        DynamicImage::ImageYCbCr8(_) => super::ycbcr8::ops::prepare(image, request, context),
        DynamicImage::ImageLab8(_) => super::lab8::ops::prepare(image, request, context),
        DynamicImage::ImageHsv8(_) => super::hsv8::ops::prepare(image, request, context),
        DynamicImage::ImageI32(_) => super::i32::ops::prepare(image, request, context),
        DynamicImage::ImageF32(_) => super::f32::ops::prepare(image, request, context),
        DynamicImage::ImageI16(_) => super::i16::ops::prepare(image, request, context),
        DynamicImage::ImageI16L(_) => super::i16l::ops::prepare(image, request, context),
        DynamicImage::ImageI16B(_) => super::i16b::ops::prepare(image, request, context),
        DynamicImage::ImageI16N(_) => super::i16n::ops::prepare(image, request, context),
        DynamicImage::ImageLumaA16(_) => reject_mode(Mode::ImageLumaA16),
        DynamicImage::ImageRgb16(_) => reject_mode(Mode::ImageRgb16),
        DynamicImage::ImageRgba16(_) => reject_mode(Mode::ImageRgba16),
        DynamicImage::ImageRgb32F(_) => reject_mode(Mode::ImageRgb32F),
        DynamicImage::ImageRgba32F(_) => reject_mode(Mode::ImageRgba32F),
    }
}

// VERIFY: source=reviewed@2026-12-04; support=rejected-mode; parity=pending; benchmark=pending
fn reject_mode<'a>(mode: Mode) -> Result<Strategy<'a>, PilError> {
    match SUPPORT.for_mode(mode) {
        ModeSupport::Rejected { reason, kind, .. } => Err(kind.into_error(reason)),
        ModeSupport::Supported { .. } => Err(PilError::InternalError(
            "Transform rejection router received a supported mode".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    image: &'a DynamicImage,
    request: TransformRequest<'a>,
    context: &ExecutionContext,
) -> Result<PreparedTransform<'a>, PilError> {
    crate::ops::transform::validate_transform_resample_filter(request.filter)?;
    let mode = image.mode();
    let strategy = prepare_mode(image, request, context)?;
    Ok(PreparedTransform { mode, strategy })
}

// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn prepare_pipeline<'a>(
    input: OperationInputs<'a>,
    op: &'a PipelineOp,
    context: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let request = TransformRequest::from_pipeline(op)?;
    prepare(input.image, request, context)
        .map(crate::compute::registry::PreparedOperation::from_transform)
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn finish_mesh_records(
    mode: Mode,
    output: &mut DynamicImage,
    output_plane: Option<&[u8]>,
) -> Result<(), PilError> {
    macro_rules! finish_i16 {
        ($variant:ident, $mode_name:literal, $module:ident) => {{
            let DynamicImage::$variant(destination) = output else {
                return Err(PilError::InternalError(
                    concat!("Transform ", $mode_name, " MESH output mismatch").into(),
                ));
            };
            super::$module::default::transform_impl::finish_mesh(destination, output_plane)
        }};
    }

    match mode {
        Mode::ImageI16 => finish_i16!(ImageI16, "I;16", i16),
        Mode::ImageI16L => finish_i16!(ImageI16L, "I;16L", i16l),
        Mode::ImageI16B => finish_i16!(ImageI16B, "I;16B", i16b),
        Mode::ImageI16N => finish_i16!(ImageI16N, "I;16N", i16n),
        Mode::One
        | Mode::ImageLuma8
        | Mode::ImageLumaA8
        | Mode::ImageLaPremultiplied8
        | Mode::ImagePalette8
        | Mode::ImagePaletteAlpha8
        | Mode::ImageRgb8
        | Mode::ImageRgba8
        | Mode::ImageRgbPremultiplied8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
        | Mode::ImageYCbCr8
        | Mode::ImageLab8
        | Mode::ImageHsv8
        | Mode::ImageI32
        | Mode::ImageF32
        | Mode::ImageLumaA16
        | Mode::ImageRgb16
        | Mode::ImageRgba16
        | Mode::ImageRgb32F
        | Mode::ImageRgba32F => Ok(()),
    }
}
