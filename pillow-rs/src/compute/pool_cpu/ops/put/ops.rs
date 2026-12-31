//! Typed band extraction and native writes with exhaustive source-mode strategies.
//!
//! Pipeline callbacks for PutPixel, PutData, PutAlpha, and PutAlphaData are
//! registered and consumed by the serial CPU batch executor. Consecutive
//! PutPixel runs also compose with the prepared RGB Thumbnail fusion.
//! TODO(pillow-rs#3ptb): CPU parity for PutAlpha/PutAlphaData mode changes,
//! indexed palette retention for P→PA and PA alpha writes, validation/error
//! ordering, callback-observed promotion/destination changes, noncanonical
//! One masks, La scalar/mask output, direct Rust clone-in-place suffix
//! preservation, declared rejections, CoreOnly high-depth outputs, and RGBa
//! alpha values 0, 1, 254, and 255 with constant and mask inputs. Verify
//! ImagingCore SetMode target-pair outputs and unsupported targets, including
//! logical extents, backing suffixes, and RGB padding lanes; verify
//! PutBand/FillBand outputs, error ordering,
//! same-type cross-mode single-band rejection, exact-mode P palette transfer,
//! the distinct single-band/multiband overlong-buffer behavior, compact
//! hidden-lane retention, and serial Default fallback receipts.
//! Wrapper mode validation and transitions now use these prepared declarations;
//! source review found no separate Backend/Architecture selection in the
//! wrappers. Cover callback PutData/PutPixel selection, including La/LAB
//! packed/component lane retention, exact-mode band validation, GetChannel
//! selection receipts, and deferred terminal receipts.
//! Immediate PutData callbacks use their exact-mode support declaration and a
//! sequence-scoped routed CPU context; a missing architecture specialization
//! selects the native Default implementation.
//! GetData's direct output-buffer route uses the prepared ExtractBand strategy.
//! Source review confirmed PutData's cross-carrier conversions are semantic:
//! they construct the requested 1/2/3/4-channel payload carrier through the
//! fallible `ImageBuffer::try_convert` loop before applying the byte prefix.
//! It uses the same `copy_from_color` operation as ConvertBuffer. Same-
//! carrier paths write the exact source carrier directly and preserve its mode.
//! PutAlpha, PutAlphaData, and ExtractBand conversion routes were compared with
//! the archive. ExtractBand has a Default owner for every exact mode, with
//! byte-gather strategies declared by their mode owners. RGBa and La alpha replacement convert to straight alpha before
//! replacing alpha because archived generic carrier routes retained
//! premultiplied samples. One-mask-to-L normalization is fused into exact-mode
//! Default and vector PutAlphaData loops; L mask samples stay borrowed directly.
//! Same-carrier alpha outputs keep their single required result copy,
//! and ExtractBand reads native channels directly. Source review now covers
//! the mode-owned PutAlpha and PutAlphaData routes and injected strategy
//! selection. ExtractBand mode/output/index rules and all declared architecture
//! adapters have a source crosscheck; output/fault parity, fallback receipts,
//! and latency remain pending. PutAlpha output/fault parity, palette retention,
//! callback ordering, and architecture receipts also remain pending.
// SSE2 ExtractBand uses packed shifts and packs for the six two-/four-byte
// layouts on x86 and x86_64. Three-byte RGB-family layouts remain Default or
// SSSE3 because this SSE2 path has no byte-shuffle instruction. Verify both
// architecture selections and output/fault contracts in the pending parity run.
// TODO(pillow-rs#3ptb): verify the high-depth AVX-512F ExtractBand strategies
// for exact outputs/faults, selection/fallback receipts, and complete-call latency.
// NO_PILLOW_SUPPORT: Internal high-depth raster identities have declared
// core-only band, GetChannel, and mutation routes; ExtractBand preserves u16
// and f32 samples in their native scalar output modes.
//!
//! This internal operation retains its original defensive index behavior.
//! The Rust GetChannel route rejects I/F before its own materialization and
//! numeric range check. Public Python calls `load()` first and resolves string
//! selectors through `getbands().index()` before the binding enters that route.
//! The operation-level support entry declares P-mode identity and other
//! wrapper-owned paths.

use crate::compute::{
    ExecutionContext,
    registry::support::{
        InputContract, ModeSupport, OperationId, OperationInputs, OperationSupport, RejectionKind,
        StrategySelection,
    },
};
use crate::error::PilError;
use crate::pipeline::PipelineOp;
use crate::raster::{DynamicImage, Mode};

pub(crate) use super::helpers::imaging_core_set_mode::{
    IMAGING_CORE_SET_MODE_SUPPORT, execute as execute_imaging_core_set_mode,
    select as select_imaging_core_set_mode,
};

pub(crate) use super::helpers::put_pixel::PixelWrite;

// Keep support classification exhaustive while limiting alpha execution
// enums to supported modes; accepted and rejected lists make the image match
// exhaustive so a newly added Mode cannot silently fall through.
macro_rules! declare_modes {
    (
        all { $($mode:ident => $module:ident),+ $(,)? }
        alpha { $($alpha_mode:ident => $alpha_module:ident),+ $(,)? }
        rejected_alpha { $($rejected_mode:ident),+ $(,)? }
    ) => {
        pub(crate) enum PreparedExtractBand<'a> {
            $($mode(super::$module::ops::Strategy<'a>),)+
        }
        pub(crate) enum PreparedPutData<'a> {
            $($mode(
                super::$module::ops::DataStrategy<'a>,
                super::helpers::put_data::HiddenLaneUpdate<'a>,
            ),)+
        }
        pub(crate) enum PreparedPutAlpha<'a> {
            $($alpha_mode(super::$alpha_module::ops::AlphaStrategy<'a>),)+
        }
        pub(crate) enum PreparedPutAlphaData<'a> {
            $($alpha_mode(super::$alpha_module::ops::AlphaDataStrategy<'a>),)+
        }

        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        fn classify_mode(mode: Mode) -> ModeSupport {
            match mode { $(Mode::$mode => super::$module::ops::SUPPORT,)+ }
        }
        // VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
        fn classify_data_mode(mode: Mode) -> ModeSupport {
            match mode { $(Mode::$mode => super::$module::ops::PUT_DATA_SUPPORT,)+ }
        }
        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        fn classify_alpha_mode(mode: Mode) -> ModeSupport {
            match mode { $(Mode::$mode => super::$module::ops::PUT_ALPHA_SUPPORT,)+ }
        }
        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        fn classify_alpha_data_mode(mode: Mode) -> ModeSupport {
            match mode { $(Mode::$mode => super::$module::ops::PUT_ALPHA_DATA_SUPPORT,)+ }
        }
        // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
        fn classify_data_value_at_mode(mode: Mode) -> ModeSupport {
            match mode { $(Mode::$mode => super::$module::ops::PUT_DATA_VALUE_AT_SUPPORT,)+ }
        }
        // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
        fn classify_pixel_value_at_mode(mode: Mode) -> ModeSupport {
            match mode { $(Mode::$mode => super::$module::ops::PUT_PIXEL_VALUE_AT_SUPPORT,)+ }
        }
        // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
        fn classify_put_data_l16_bytes_mode(mode: Mode) -> ModeSupport {
            match mode { $(Mode::$mode => super::$module::ops::PUT_DATA_L16_BYTES_SUPPORT,)+ }
        }


        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        pub(crate) fn prepare<'a>(image: &'a DynamicImage, index: u8, ctx: &ExecutionContext)
            -> Result<PreparedExtractBand<'a>, PilError> {
            match image {
                $(DynamicImage::$mode(input) => super::$module::ops::prepare(input, index, ctx)
                    .map(PreparedExtractBand::$mode),)+
            }
        }


        // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
        pub(crate) fn prepare_put_data<'a>(
            image: &'a DynamicImage,
            data: &'a [u8],
            payload: Mode,
            hidden_lanes: Option<bytes::Bytes>,
            ctx: &ExecutionContext,
        ) -> Result<PreparedPutData<'a>, PilError> {
            let lane_update = super::helpers::put_data::HiddenLaneUpdate::new(
                image,
                payload,
                data.len(),
                hidden_lanes,
            );
            match image {
                $(DynamicImage::$mode(input) =>
                    super::$module::ops::prepare_data(input, data, payload, ctx)
                        .map(|strategy| PreparedPutData::$mode(strategy, lane_update)),)+
            }
        }


        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        pub(crate) fn prepare_put_alpha<'a>(
            image: &'a DynamicImage, alpha: u8, ctx: &ExecutionContext,
        ) -> Result<PreparedPutAlpha<'a>, PilError> {
            match image {
                $(DynamicImage::$alpha_mode(input) => super::$alpha_module::ops::prepare_alpha(input, alpha, ctx)
                    .map(PreparedPutAlpha::$alpha_mode),)+
                $(DynamicImage::$rejected_mode(_) =>
                    Err(rejected_alpha_mode_error(Mode::$rejected_mode)),)+
            }
        }


        // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
        pub(crate) fn prepare_put_alpha_data<'a>(
            image: &'a DynamicImage, mask: &'a DynamicImage, ctx: &ExecutionContext,
        ) -> Result<PreparedPutAlphaData<'a>, PilError> {
            classify_alpha_data_mode(image.mode()).validate_mode()?;
            let mask = super::helpers::alpha_mask::MaskStrategy::new(mask)?;
            match image {
                $(DynamicImage::$alpha_mode(input) => super::$alpha_module::ops::prepare_alpha_data(input, mask, ctx)
                    .map(PreparedPutAlphaData::$alpha_mode),)+
                $(DynamicImage::$rejected_mode(_) =>
                    Err(rejected_alpha_data_mode_error(Mode::$rejected_mode)),)+
            }
        }

        impl PreparedExtractBand<'_> {
            // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
            pub(crate) fn selection(&self) -> &StrategySelection {
                match self { $(Self::$mode(strategy) => strategy.selection(),)+ }
            }

            // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
            pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
                match self { $(Self::$mode(strategy) => super::$module::ops::execute(strategy),)+ }
            }

            /// Writes byte-valued GetDataBand output after the caller validates
            /// the mode's band range.
            /// Returns `None` when the caller must use that mode's other GetData owner.
            // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
            pub(crate) fn execute_into(
                self,
                output: &mut [u8],
            ) -> Result<Option<(u64, u64, &'static str)>, PilError> {
                match self {
                    Self::ImageLumaA8(strategy) => super::luma_a8::ops::execute_into(strategy, output).map(Some),
                    Self::ImagePaletteAlpha8(strategy) =>
                        super::palette_alpha8::ops::execute_into(strategy, output).map(Some),
                    Self::ImageRgb8(strategy) => super::rgb8::ops::execute_into(strategy, output).map(Some),
                    Self::ImageRgba8(strategy) => super::rgba8::ops::execute_into(strategy, output).map(Some),
                    Self::ImageRgbPremultiplied8(strategy) =>
                        super::rgb_premultiplied8::ops::execute_into(strategy, output).map(Some),
                    Self::ImageRgbx8(strategy) => super::rgbx8::ops::execute_into(strategy, output).map(Some),
                    Self::ImageCmyk8(strategy) => super::cmyk8::ops::execute_into(strategy, output).map(Some),
                    Self::ImageHsv8(strategy) => super::hsv8::ops::execute_into(strategy, output).map(Some),
                    Self::ImageYCbCr8(strategy) => super::ycbcr8::ops::execute_into(strategy, output).map(Some),
                    Self::ImageLab8(strategy) => super::lab8::ops::execute_into(strategy, output).map(Some),
                    Self::One(_)
                    | Self::ImageLuma8(_)
                    | Self::ImageLaPremultiplied8(_)
                    | Self::ImagePalette8(_)
                    | Self::ImageI32(_)
                    | Self::ImageF32(_)
                    | Self::ImageI16(_)
                    | Self::ImageI16L(_)
                    | Self::ImageI16B(_)
                    | Self::ImageI16N(_)
                    | Self::ImageLumaA16(_)
                    | Self::ImageRgb16(_)
                    | Self::ImageRgba16(_)
                    | Self::ImageRgb32F(_)
                    | Self::ImageRgba32F(_) => Ok(None),
                }
            }
        }

        impl PreparedPutData<'_> {
            // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
            pub(crate) fn selection(&self) -> &StrategySelection {
                match self { $(Self::$mode(strategy, _) => strategy.selection(),)+ }
            }

            // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
            pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
                match self {
                    $(Self::$mode(strategy, update) => {
                        let mut output = strategy.execute()?;
                        super::helpers::put_data::apply_hidden_lane_update(&mut output, update)?;
                        Ok(output)
                    },)+
                }
            }
        }

        impl PreparedPutAlpha<'_> {
            // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
            pub(crate) fn selection(&self) -> &StrategySelection {
                match self { $(Self::$alpha_mode(strategy) => strategy.selection(),)+ }
            }

            // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
            pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
                match self { $(Self::$alpha_mode(strategy) => strategy.execute(),)+ }
            }
        }

        impl PreparedPutAlphaData<'_> {
            // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
            pub(crate) fn selection(&self) -> &StrategySelection {
                match self { $(Self::$alpha_mode(strategy) => strategy.selection(),)+ }
            }

            // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
            pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
                match self { $(Self::$alpha_mode(strategy) => strategy.execute(),)+ }
            }
        }
    };
}

declare_modes! {
    all {
        One => one,
        ImageLuma8 => luma8,
        ImageLumaA8 => luma_a8,
        ImageLaPremultiplied8 => la_premultiplied8,
        ImagePalette8 => palette8,
        ImagePaletteAlpha8 => palette_alpha8,
        ImageRgb8 => rgb8,
        ImageRgba8 => rgba8,
        ImageRgbPremultiplied8 => rgb_premultiplied8,
        ImageRgbx8 => rgbx8,
        ImageCmyk8 => cmyk8,
        ImageYCbCr8 => ycbcr8,
        ImageLab8 => lab8,
        ImageHsv8 => hsv8,
        ImageI32 => i32,
        ImageF32 => f32,
        ImageI16 => i16,
        ImageI16L => i16l,
        ImageI16B => i16b,
        ImageI16N => i16n,
        ImageLumaA16 => luma_a16,
        ImageRgb16 => rgb16,
        ImageRgba16 => rgba16,
        ImageRgb32F => rgb32f,
        ImageRgba32F => rgba32f,
    }
    alpha {
        One => one,
        ImageLuma8 => luma8,
        ImageLumaA8 => luma_a8,
        ImageLaPremultiplied8 => la_premultiplied8,
        ImagePalette8 => palette8,
        ImagePaletteAlpha8 => palette_alpha8,
        ImageRgb8 => rgb8,
        ImageRgba8 => rgba8,
        ImageRgbPremultiplied8 => rgb_premultiplied8,
        ImageRgbx8 => rgbx8,
        ImageCmyk8 => cmyk8,
        ImageI16 => i16,
        ImageI16L => i16l,
        ImageI16B => i16b,
        ImageI16N => i16n,
        ImageLumaA16 => luma_a16,
        ImageRgb16 => rgb16,
        ImageRgba16 => rgba16,
        ImageRgb32F => rgb32f,
        ImageRgba32F => rgba32f,
    }
    // These five rejections are declared by put_alpha_strategy::support.
    rejected_alpha {
        ImageYCbCr8,
        ImageLab8,
        ImageHsv8,
        ImageI32,
        ImageF32,
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn rejected_alpha_mode_error(mode: Mode) -> PilError {
    classify_alpha_mode(mode)
        .validate_mode()
        .err()
        .unwrap_or_else(|| PilError::InternalError("PutAlpha support has no mode strategy".into()))
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn rejected_alpha_data_mode_error(mode: Mode) -> PilError {
    classify_alpha_data_mode(mode)
        .validate_mode()
        .err()
        .unwrap_or_else(|| {
            PilError::InternalError("PutAlphaData support has no mode strategy".into())
        })
}

pub(crate) static EXTRACT_BAND_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::ExtractBand, &[], classify_mode);

pub(crate) static PUT_DATA_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::PutData, &[], classify_data_mode);

pub(crate) static PUT_DATA_L16_BYTES_SUPPORT: OperationSupport = OperationSupport::new(
    OperationId::PutDataL16Bytes,
    &[],
    classify_put_data_l16_bytes_mode,
);

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn select_put_data_l16_bytes(
    mode: Mode,
    context: &ExecutionContext,
) -> Result<StrategySelection, PilError> {
    PUT_DATA_L16_BYTES_SUPPORT
        .for_mode(mode)
        .select_serial(context)
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute_put_data_l16_bytes(
    image: &mut DynamicImage,
    data: &[u8],
    entry_count: usize,
    scale: f64,
    offset: f64,
    selection: StrategySelection,
) -> Result<(), PilError> {
    let mode = image.mode();
    if selection.implementation.operation != OperationId::PutDataL16Bytes
        || selection.implementation.mode != mode
    {
        return Err(PilError::InternalError(
            "putdata I;16 storage mismatch".into(),
        ));
    }
    if selection.implementation.architecture != crate::compute::Architecture::Default {
        return Err(PilError::InternalError(
            "unbound putdata I;16 bytes architecture".into(),
        ));
    }
    match (selection.implementation.mode, image) {
        (Mode::ImageI16, DynamicImage::ImageI16(image)) => {
            super::i16::default::put_data_impl::execute_l16_bytes(
                image,
                data,
                entry_count,
                scale,
                offset,
            )
        }
        (Mode::ImageI16L, DynamicImage::ImageI16L(image)) => {
            super::i16l::default::put_data_impl::execute_l16_bytes(
                image,
                data,
                entry_count,
                scale,
                offset,
            )
        }
        (Mode::ImageI16B, DynamicImage::ImageI16B(image)) => {
            super::i16b::default::put_data_impl::execute_l16_bytes(
                image,
                data,
                entry_count,
                scale,
                offset,
            )
        }
        (Mode::ImageI16N, DynamicImage::ImageI16N(image)) => {
            super::i16n::default::put_data_impl::execute_l16_bytes(
                image,
                data,
                entry_count,
                scale,
                offset,
            )
        }
        _ => Err(PilError::InternalError(
            "putdata I;16 storage mismatch".into(),
        )),
    }
}

pub(crate) static PUT_DATA_VALUE_AT_SUPPORT: OperationSupport = OperationSupport::new(
    OperationId::PutDataValueAt,
    &[],
    classify_data_value_at_mode,
);

pub(crate) static PUT_PIXEL_VALUE_AT_SUPPORT: OperationSupport = OperationSupport::new(
    OperationId::PutPixelValueAt,
    &[],
    classify_pixel_value_at_mode,
);

// Pillow's single-band PutBand checks native type/dimensions first, then
// ImagingCopy2 rejects a cross-mode source. Exact-mode P copies also replace
// attached destination palette metadata when the source has a palette; the
// ImagingCore wrapper now carries that metadata after the native pixel copy.
// TODO(pillow-rs#3ptb): verify these output and fault contracts in CPU parity.
const PUT_BAND_SINGLE_INPUTS: &[InputContract] = &[
    InputContract::CallerValidatedBandIndex,
    InputContract::CallerValidatedSameModeSameSizeBandImage,
];
const PUT_BAND_MULTI_INPUTS: &[InputContract] = &[
    InputContract::CallerValidatedBandIndex,
    InputContract::CallerValidatedSameSizeByteSingleBandImage,
];
const FILL_BAND_INPUTS: &[InputContract] = &[InputContract::CallerValidatedBandIndex];
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn classify_put_band_mode(mode: Mode) -> ModeSupport {
    match mode {
        Mode::One
        | Mode::ImageLuma8
        | Mode::ImagePalette8
        | Mode::ImageI32
        | Mode::ImageF32
        | Mode::ImageI16
        | Mode::ImageI16L
        | Mode::ImageI16B
        | Mode::ImageI16N => {
            ModeSupport::serial(OperationId::PutBand, mode, PUT_BAND_SINGLE_INPUTS)
        }
        Mode::ImageLumaA8
        | Mode::ImageLaPremultiplied8
        | Mode::ImagePaletteAlpha8
        | Mode::ImageRgb8
        | Mode::ImageRgba8
        | Mode::ImageRgbPremultiplied8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
        | Mode::ImageYCbCr8
        | Mode::ImageLab8
        | Mode::ImageHsv8 => ModeSupport::serial(OperationId::PutBand, mode, PUT_BAND_MULTI_INPUTS),
        Mode::ImageLumaA16
        | Mode::ImageRgb16
        | Mode::ImageRgba16
        | Mode::ImageRgb32F
        | Mode::ImageRgba32F => ModeSupport::Rejected {
            mode,
            reason: "image has wrong mode",
            kind: RejectionKind::ValueError,
        },
    }
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn classify_fill_band_mode(mode: Mode) -> ModeSupport {
    match mode {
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
        | Mode::ImageHsv8 => ModeSupport::serial(OperationId::FillBand, mode, FILL_BAND_INPUTS),
        Mode::ImageI32
        | Mode::ImageF32
        | Mode::ImageI16
        | Mode::ImageI16L
        | Mode::ImageI16B
        | Mode::ImageI16N
        | Mode::ImageLumaA16
        | Mode::ImageRgb16
        | Mode::ImageRgba16
        | Mode::ImageRgb32F
        | Mode::ImageRgba32F => ModeSupport::Rejected {
            mode,
            reason: "image has wrong mode",
            kind: RejectionKind::ValueError,
        },
    }
}

pub(crate) static PUT_BAND_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::PutBand, &[], classify_put_band_mode);

pub(crate) static FILL_BAND_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::FillBand, &[], classify_fill_band_mode);

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn select_put_band(
    mode: Mode,
    context: &ExecutionContext,
) -> Result<StrategySelection, PilError> {
    PUT_BAND_SUPPORT.for_mode(mode).select_serial(context)
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn select_fill_band(
    mode: Mode,
    context: &ExecutionContext,
) -> Result<StrategySelection, PilError> {
    FILL_BAND_SUPPORT.for_mode(mode).select_serial(context)
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute_put_band(
    destination: &mut DynamicImage,
    source: &DynamicImage,
    band: usize,
    selection: StrategySelection,
) -> Result<(), PilError> {
    validate_band_selection(selection, OperationId::PutBand, destination.mode())?;
    super::helpers::imaging_core_band::put_band(destination, source, band)
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn execute_fill_band(
    image: &mut DynamicImage,
    band: usize,
    value: u8,
    selection: StrategySelection,
) -> Result<(), PilError> {
    validate_band_selection(selection, OperationId::FillBand, image.mode())?;
    super::helpers::imaging_core_band::fill_band(image, band, value)
}

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn validate_band_selection(
    selection: StrategySelection,
    operation: OperationId,
    mode: Mode,
) -> Result<(), PilError> {
    if selection.implementation.operation != operation
        || selection.implementation.mode != mode
        || selection.implementation.architecture != crate::compute::Architecture::Default
    {
        return Err(PilError::InternalError(
            "ImagingCore band strategy did not match its raster".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
pub(crate) fn select_put_pixel_value_at(
    mode: Mode,
    context: &ExecutionContext,
) -> Result<StrategySelection, PilError> {
    PUT_PIXEL_VALUE_AT_SUPPORT
        .for_mode(mode)
        .select_serial(context)
}

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
pub(crate) fn execute_put_pixel_value_at(
    image: &mut DynamicImage,
    pixel_index: usize,
    input: PutPixelValueAtInput,
    selection: StrategySelection,
) -> Result<(), PilError> {
    if selection.implementation.operation != OperationId::PutPixelValueAt {
        return Err(PilError::InternalError(
            "putpixel value-at strategy does not match its raster mode".into(),
        ));
    }
    let mode = selection.implementation.mode;
    if image.mode() != mode {
        let is_l16 = matches!(
            mode,
            Mode::ImageI16 | Mode::ImageI16L | Mode::ImageI16B | Mode::ImageI16N
        );
        let error = if is_l16 {
            "putpixel I;16 storage mismatch"
        } else {
            "putdata RGBA storage mismatch"
        };
        return Err(PilError::InternalError(error.into()));
    }
    if selection.implementation.architecture != crate::compute::Architecture::Default {
        return Err(PilError::InternalError(
            "unbound putpixel value-at architecture".into(),
        ));
    }
    match (mode, image, input) {
        (
            Mode::ImageI32,
            DynamicImage::ImageI32(image),
            PutPixelValueAtInput::NumericBytes(bytes),
        ) => super::i32::default::put_pixel_impl::execute_value_at(image, pixel_index, bytes),
        (
            Mode::ImageF32,
            DynamicImage::ImageF32(image),
            PutPixelValueAtInput::NumericBytes(bytes),
        ) => super::f32::default::put_pixel_impl::execute_value_at(image, pixel_index, bytes),
        (Mode::ImageI16, DynamicImage::ImageI16(image), PutPixelValueAtInput::Luma16(sample)) => {
            super::i16::default::put_pixel_impl::execute_value_at(image, pixel_index, sample)
        }
        (Mode::ImageI16L, DynamicImage::ImageI16L(image), PutPixelValueAtInput::Luma16(sample)) => {
            super::i16l::default::put_pixel_impl::execute_value_at(image, pixel_index, sample)
        }
        (Mode::ImageI16B, DynamicImage::ImageI16B(image), PutPixelValueAtInput::Luma16(sample)) => {
            super::i16b::default::put_pixel_impl::execute_value_at(image, pixel_index, sample)
        }
        (Mode::ImageI16N, DynamicImage::ImageI16N(image), PutPixelValueAtInput::Luma16(sample)) => {
            super::i16n::default::put_pixel_impl::execute_value_at(image, pixel_index, sample)
        }
        _ => Err(PilError::InternalError(
            "putpixel value-at input does not match its raster mode".into(),
        )),
    }
}

pub(crate) enum PutPixelValueAtInput {
    NumericBytes([u8; 4]),
    Luma16(u16),
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn select_put_data_value_at(
    mode: Mode,
    context: &ExecutionContext,
) -> Result<StrategySelection, PilError> {
    PUT_DATA_VALUE_AT_SUPPORT
        .for_mode(mode)
        .select_serial(context)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute_put_data_value_at(
    image: &mut DynamicImage,
    pixel_index: usize,
    input: super::helpers::put_data_value_at::ValueAtInput,
    selection: StrategySelection,
) -> Result<(), PilError> {
    if selection.implementation.operation != OperationId::PutDataValueAt {
        return Err(PilError::InternalError(
            "putdata value-at strategy does not match its raster mode".into(),
        ));
    }
    if selection.implementation.architecture != crate::compute::Architecture::Default {
        return Err(PilError::InternalError(
            "unbound putdata value-at architecture".into(),
        ));
    }
    let mode = selection.implementation.mode;
    super::helpers::value_at::execute_selected_value_at(mode, image, pixel_index, input)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn execute_core_only_put_data_values(
    image: &mut DynamicImage,
    values: &[crate::image::PutDataValue],
    first: super::helpers::put_data_value_at::ValueAtInput,
    selection: StrategySelection,
    completed: &mut usize,
) -> Result<(), PilError> {
    if selection.implementation.operation != OperationId::PutDataValueAt
        || selection.implementation.architecture != crate::compute::Architecture::Default
    {
        return Err(PilError::InternalError(
            "putdata native bulk strategy does not match its CPU implementation".into(),
        ));
    }
    if !is_core_only_native_mode(selection.implementation.mode) {
        return Err(PilError::InternalError(
            "putdata native bulk strategy does not match its raster mode".into(),
        ));
    }
    super::helpers::value_at::execute_core_only_values(
        selection.implementation.mode,
        image,
        values,
        first,
        completed,
    )
}

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
fn is_core_only_native_mode(mode: Mode) -> bool {
    matches!(
        mode,
        Mode::ImageLumaA16
            | Mode::ImageRgb16
            | Mode::ImageRgba16
            | Mode::ImageRgb32F
            | Mode::ImageRgba32F
    )
}

pub(crate) static PUT_ALPHA_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::PutAlpha, &[], classify_alpha_mode);
pub(crate) static PUT_ALPHA_DATA_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::PutAlphaData, &[], classify_alpha_data_mode);

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
pub(crate) fn prepare_alpha_pipeline<'a>(
    input: OperationInputs<'a>,
    op: &'a PipelineOp,
    ctx: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::PutAlpha { alpha, mode } = op else {
        return Err(PilError::ValueError("expected PutAlpha op".into()));
    };
    if input.image.mode() != *mode {
        return Err(PilError::InternalError(
            "PutAlpha source mode does not match its DynamicImage".into(),
        ));
    }
    prepare_put_alpha(input.image, *alpha, ctx)
        .map(crate::compute::registry::PreparedOperation::from_put_alpha)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn prepare_alpha_data_pipeline<'a>(
    input: OperationInputs<'a>,
    op: &'a PipelineOp,
    ctx: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::PutAlphaData { mask, mode } = op else {
        return Err(PilError::ValueError("expected PutAlphaData op".into()));
    };
    if input.image.mode() != *mode {
        return Err(PilError::InternalError(
            "PutAlphaData source mode does not match its DynamicImage".into(),
        ));
    }
    prepare_put_alpha_data(input.image, mask.as_ref(), ctx)
        .map(crate::compute::registry::PreparedOperation::from_put_alpha_data)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(crate) fn prepare_pipeline<'a>(
    input: OperationInputs<'a>,
    op: &'a PipelineOp,
    ctx: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::ExtractBand { index } = op else {
        return Err(PilError::ValueError("expected ExtractBand op".into()));
    };
    prepare(input.image, *index, ctx)
        .map(crate::compute::registry::PreparedOperation::from_extract_band)
}

const WRITE_REJECTION_REASON: &str = "putpixel not supported for this image type";
const WRITE_REJECTION_KIND: crate::compute::registry::support::RejectionKind =
    crate::compute::registry::support::RejectionKind::NotImplementedError;

// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
fn rejected_write(mode: Mode) -> ModeSupport {
    ModeSupport::Rejected {
        mode,
        reason: WRITE_REJECTION_REASON,
        kind: WRITE_REJECTION_KIND,
    }
}

// TODO(pillow-rs#3ptb): verify public outputs, fault order, palette mutation,
// hidden-lane results, and architecture/fallback receipts for PutPixel and
// PutPixelBatch; measure the single-write SIMD path against Default.
macro_rules! declare_write_modes {
    (supported { $($mode:ident => $module:ident),+ $(,)? }
        rejected { $($rejected:ident),+ $(,)? }
    ) => {
        pub(crate) enum PreparedPutPixel<'a> {
            $($mode(super::$module::ops::PixelStrategy<'a>),)+
        }
        pub(crate) enum PreparedPutPixelBatch<'a> {
            $($mode(super::$module::ops::BatchStrategy<'a>),)+
        }

        // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
        fn classify_pixel_mode(mode: Mode) -> ModeSupport {
            match mode {
                $(Mode::$mode => super::$module::ops::PUT_PIXEL_SUPPORT,)+
                $(Mode::$rejected => rejected_write(mode),)+
            }
        }

        // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
        fn classify_pixel_batch_mode(mode: Mode) -> ModeSupport {
            match mode {
                $(Mode::$mode => super::$module::ops::PUT_PIXEL_BATCH_SUPPORT,)+
                $(Mode::$rejected => rejected_write(mode),)+
            }
        }



        // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
        pub(crate) fn prepare_put_pixel<'a>(
            image: &'a DynamicImage, write: PixelWrite, ctx: &ExecutionContext,
        ) -> Result<PreparedPutPixel<'a>, PilError> {
            match image {
                $(DynamicImage::$mode(input) =>
                    super::$module::ops::prepare_pixel(input, write, ctx)
                        .map(PreparedPutPixel::$mode),)+
                $(DynamicImage::$rejected(_) =>
                    Err(WRITE_REJECTION_KIND.into_error(WRITE_REJECTION_REASON)),)+
            }
        }

        // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
        pub(crate) fn prepare_put_pixel_batch<'a>(
            image: &'a DynamicImage, ops: &'a [PipelineOp], ctx: &ExecutionContext,
        ) -> Result<PreparedPutPixelBatch<'a>, PilError> {
            match image {
                $(DynamicImage::$mode(input) =>
                    super::$module::ops::prepare_pixel_batch(input, ops, ctx)
                        .map(PreparedPutPixelBatch::$mode),)+
                $(DynamicImage::$rejected(_) =>
                    Err(WRITE_REJECTION_KIND.into_error(WRITE_REJECTION_REASON)),)+
            }
        }

        impl PreparedPutPixel<'_> {
            // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
            pub(crate) fn selection(&self) -> &StrategySelection {
                match self { $(Self::$mode(strategy) => strategy.selection(),)+ }
            }

            // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
            pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
                match self { $(Self::$mode(strategy) => strategy.execute(),)+ }
            }
        }

        impl PreparedPutPixelBatch<'_> {
            // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
            pub(crate) fn selection(&self) -> &StrategySelection {
                match self { $(Self::$mode(strategy) => strategy.selection(),)+ }
            }

            // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
            pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
                match self { $(Self::$mode(strategy) => strategy.execute(),)+ }
            }
        }
    };
}

declare_write_modes! {
    supported {
        One => one,
        ImageLuma8 => luma8,
        ImageLumaA8 => luma_a8,
        ImageLaPremultiplied8 => la_premultiplied8,
        ImagePalette8 => palette8,
        ImagePaletteAlpha8 => palette_alpha8,
        ImageRgb8 => rgb8,
        ImageRgba8 => rgba8,
        ImageRgbPremultiplied8 => rgb_premultiplied8,
        ImageRgbx8 => rgbx8,
        ImageCmyk8 => cmyk8,
        ImageYCbCr8 => ycbcr8,
        ImageLab8 => lab8,
        ImageHsv8 => hsv8,
        ImageI32 => i32,
        ImageF32 => f32,
    }
    rejected {
        ImageI16, ImageI16L, ImageI16B, ImageI16N,
        ImageLumaA16, ImageRgb16, ImageRgba16, ImageRgb32F, ImageRgba32F,
    }
}

/// Execute one prepared CPU PutPixel write for GPU host-control calculations.
// VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
#[cfg(feature = "gpu")]
pub(crate) fn execute_put_pixel(
    image: &DynamicImage,
    write: PixelWrite,
    context: &ExecutionContext,
) -> Result<DynamicImage, PilError> {
    prepare_put_pixel(image, write, context)?.execute()
}

pub(crate) static PUT_PIXEL_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::PutPixel, &[], classify_pixel_mode);
pub(crate) static PUT_PIXEL_BATCH_SUPPORT: OperationSupport =
    OperationSupport::new(OperationId::PutPixelBatch, &[], classify_pixel_batch_mode);

// VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
pub(crate) fn prepare_pixel_pipeline<'a>(
    input: OperationInputs<'a>,
    op: &'a PipelineOp,
    ctx: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::PutPixel { x, y, color, .. } = op else {
        return Err(PilError::ValueError("expected PutPixel op".into()));
    };
    prepare_put_pixel(
        input.image,
        PixelWrite {
            x: *x,
            y: *y,
            color: *color,
        },
        ctx,
    )
    .map(crate::compute::registry::PreparedOperation::from_put_pixel)
}

// VERIFY: source=reviewed@2026-12-10; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn prepare_data_pipeline<'a>(
    input: OperationInputs<'a>,
    op: &'a PipelineOp,
    ctx: &ExecutionContext,
) -> Result<crate::compute::registry::PreparedOperation<'a>, PilError> {
    let PipelineOp::PutData {
        data,
        hidden_lanes,
        payload_mode,
    } = op
    else {
        return Err(PilError::ValueError("expected PutData op".into()));
    };
    let hidden_lanes = hidden_lanes.clone();
    prepare_put_data(input.image, data, *payload_mode, hidden_lanes, ctx)
        .map(crate::compute::registry::PreparedOperation::from_put_data)
}
