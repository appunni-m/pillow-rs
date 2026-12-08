//! Typed request facts and shared declaration guards.

use crate::error::PilError;
use crate::raster::Mode;

mod contracts;
mod facts;
mod guard_assessment;
mod guards;

pub use facts::{
    DrawRequestKind, DrawTextMaskKind, F32RankCompatibility, PixelWriteRunFacts, RequestFacts,
    SecondaryInputFacts, StrategyInputs,
};

/// One mask mode accepted by the native Paste input contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasteMaskRule {
    /// Exact mask raster identity.
    pub mode: Mode,
    /// Whether this mode supplies the mask from its alpha sample.
    pub alpha: bool,
}

/// Exact secondary-image, mask, and compact-source rules for Paste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasteInputRules {
    /// Source identities accepted after public wrapper normalization.
    pub source_modes: &'static [Mode],
    /// Source identities admitted only without a mask, such as RGB into RGBA.
    pub unmasked_only_sources: &'static [Mode],
    /// Source identities allowed to use the 1x1 masked bitmap broadcast form.
    pub compact_sources: &'static [Mode],
    /// Mask identities allowed for the compact broadcast form.
    pub compact_masks: &'static [Mode],
    /// Exact mask identities and alpha selectors accepted for ordinary Paste.
    pub masks: &'static [PasteMaskRule],
    /// Existing source identity or shape mismatch error.
    pub source_rejection: &'static str,
    /// Existing mask identity or selector error.
    pub mask_rejection: &'static str,
}

/// Output channel capacity for one exact operation target mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeChannelCapacity {
    /// Exact output mode identity.
    pub mode: Mode,
    /// Maximum output samples produced per pixel.
    pub channels: u8,
}

/// One exact target and coefficient count accepted by ConvertMatrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConvertMatrixTarget {
    /// Exact output mode identity.
    pub mode: Mode,
    /// Number of coefficients consumed by the declared route.
    pub coefficients: usize,
    /// Present when this target/arity pair is a Rust-only extension.
    pub core_only_reason: Option<&'static str>,
}

/// How one Merge target accepts the identity of its source bands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeBandModeRule {
    /// A single band must have the exact target identity.
    ExactTarget,
    /// Bands after the first are L; the first may use a same-byte One, L, or P carrier.
    /// The variant name is retained for compatibility with the public selector API.
    LumaOrFirstPalette,
}

/// How `ImageOps.expand` interprets numeric fill values for one exact mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpandFillRule {
    /// The wrapper encodes scalar/components into the exact mode's byte carrier.
    ModeEncodedBytes,
    /// P scalars are indices; tuple/name colors resolve against its attached
    /// palette, or an empty RGB palette, and update the result palette.
    PaletteIndexOrColor,
    /// Numeric scalar/components are written as native unsigned 16-bit samples.
    NativeU16,
    /// Numeric scalar/components are written as native 32-bit float samples.
    NativeF32,
}

/// How `ImageOps.pad` interprets numeric and color fills for one exact mode.
// VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadFillRule {
    /// The wrapper encodes values into this mode's existing byte carrier.
    ModeEncodedBytes,
    /// Scalar values are palette indices; P/PA tuple colors use the attached palette.
    PaletteIndexOrColor,
    /// Pillow I;16 identities retain their existing native-sample fill route.
    NativeU16,
    /// Rust-only u16 modes clamp integer fills; omitted alpha is opaque.
    CoreOnlyU16,
    /// Rust-only float modes cast native numeric fills to f32; omitted alpha is 1.0.
    NativeF32,
}

/// Input requirements exposed by an operation's support contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputContract {
    /// Filter3x3 receives its exact kernel coefficients, scale, and offset.
    Filter3x3Parameters,
    /// Filter5x5 receives its exact kernel coefficients, scale, and offset.
    Filter5x5Parameters,
    /// GaussianBlur receives the requested sigma without normalization.
    GaussianBlurSigma,
    /// BoxBlur receives exactly one integer radius.
    BoxBlurParameters,
    /// BoxBlurXY receives independent floating-point radii and a pass count.
    BoxBlurXYParameters,
    /// UnsharpMask receives its Gaussian radius, blend percent, and threshold.
    UnsharpMaskParameters,
    /// Sharpness receives its exact blend factor, including non-finite values.
    SharpnessFactor,
    /// Posterize receives the wrapper-normalized number of retained high bits.
    PosterizeBits,
    /// EffectSpread consumes a maximum native-pixel displacement distance.
    EffectSpreadDistance,
    /// EffectNoise consumes typed f64 sigma and rounds at Pillow's f32 boundary.
    EffectNoiseSigma,
    /// EffectMandelbrot consumes output dimensions, extent, and quality.
    EffectMandelbrotParameters,
    /// Quantize consumes palette size, method, palette mode/entry count, and k-means count.
    QuantizeParameters {
        /// Inclusive minimum palette size.
        min_colors: u32,
        /// Inclusive maximum palette size.
        max_colors: u32,
        /// Method identifiers with defined dispatch outcomes for nonempty input.
        recognized_methods: &'static [u32],
        /// Exact modes whose quantization contract restricts the method set.
        method_restricted_modes: &'static [Mode],
        /// Methods accepted by those mode strategies.
        allowed_methods: &'static [u32],
        /// Exact identity required for a caller-supplied palette image.
        palette_mode: Mode,
        /// Rejection returned when an attached palette contains no entries.
        empty_palette_rejection: &'static str,
        /// Wrapper-visible source modes accepted with a supplied palette.
        palette_sources: &'static [Mode],
        /// Materialized source modes accepted by the native palette mapper.
        palette_carriers: &'static [Mode],
        /// Rejection returned when the materialized carrier cannot map to P.
        palette_carrier_rejection: &'static str,
        /// Methods unavailable when their optional external dependency is disabled.
        unavailable_methods: &'static [u32],
        /// Whether k-means iteration counts must be nonnegative.
        kmeans_nonnegative: bool,
        /// Existing invalid palette-size error.
        colors_rejection: &'static str,
        /// Pillow's error for an unrecognized nonempty quantizer method.
        invalid_method_rejection: &'static str,
        /// Pillow's existing RGBA method error.
        pillow_rgba_method_rejection: &'static str,
        /// Extension error for other method-restricted alpha modes.
        alpha_method_rejection: &'static str,
        /// Existing invalid palette-image-mode error.
        palette_mode_rejection: &'static str,
        /// Existing invalid source-mode error for a supplied palette.
        palette_source_rejection: &'static str,
        /// Existing error for a disabled external quantization dependency.
        unavailable_method_rejection: &'static str,
        /// Existing invalid k-means count error.
        kmeans_rejection: &'static str,
    },
    /// Rotate receives normalized angle, filter, fill, center, and translation facts.
    Rotate,
    /// Transform receives a method, coefficient shape, filter, and finite-input fact.
    TransformParameters,
    /// Eval receives exactly 256 byte-LUT entries for each native band.
    ByteLutEntries {
        /// Number of byte bands in this exact mode's native representation.
        channels: u8,
    },
    /// Point from native signed I32 values to L with one byte entry per clamped sample.
    PointI32LutEntries {
        /// Number of entries covering the clamped `0..=65535` I32 domain.
        entries: usize,
    },
    /// Point mode-output LUT size follows output bands, except I-to-L's 65,536 entries.
    PointModeOutputLutEntries,
    /// PointFloat receives exactly 256 f64 entries for each source band.
    PointFloatLutEntries {
        /// Number of byte bands in this exact mode's native representation.
        channels: u8,
    },
    /// Reduce receives normalized factors; indexed modes may permit identity only.
    ReduceFactors {
        /// Whether this exact mode supports only a no-op reduction.
        identity_only: bool,
    },
    /// Positive output bounds and filter supplied to a materialized Thumbnail.
    Thumbnail,
    /// Contain target dimensions and resampling filter.
    ContainParameters,
    /// Cover target dimensions and resampling filter.
    CoverParameters,
    /// Fit dimensions, filter, bleed, and centering.
    FitParameters,
    /// Pad target dimensions, filter, fill color, and centering.
    PadParameters,
    /// Fill representation used by this exact mode's Pad strategy.
    PadFill(PadFillRule),
    /// Scale factor and resampling filter.
    ScaleParameters,
    /// Source bounds and coordinate subtraction preconditions of a normalized crop.
    NormalizedCrop,
    /// Equal border removal, including Pillow's ordered bounds errors and valid empty output.
    CropBorder,
    /// Existing checked allocation policy for a native byte output.
    CheckedByteDimensions {
        /// Native storage width used by the allocation/stride contract.
        bytes_per_pixel: u8,
        /// Whether this algorithm's existing checked-dimension policy admits empty output.
        allow_empty: bool,
    },
    /// Native source shape and border-expanded allocation for ImageOps.expand,
    /// including the operation's valid empty-output cases.
    ExpandedDimensions {
        /// Number of stored bytes per pixel in this exact mode.
        bytes_per_pixel: u8,
    },
    /// Fill representation used by this exact mode's Expand strategy.
    ExpandFill(ExpandFillRule),
    /// The wrapper supplies palette colors and optional palette alpha separately.
    PaletteMetadata,
    /// A Pillow palette conversion requires an attached palette; unresolved
    /// lazy metadata is deferred, while known absence raises `ValueError`.
    RequiredPaletteMetadata,
    /// ImageOps autocontrast/equalize masks are validated as same-size L/1 images.
    ImageOpsLumaMask,
    /// Autocontrast cutoff pair, ignored bins, and tone-preservation request.
    AutocontrastParameters,
    /// Existing defensive index handling for direct internal band requests.
    ExtractBandIndex(BandIndexRule),
    /// Image.putpixel validates coordinates before constructing the internal write.
    CallerValidatedPixelCoordinates,
    /// Image.putdata validates the flattened pixel index before the direct write.
    CallerValidatedPixelIndex,
    /// Caller checked length and dimensions for Pillow's row-shaped I;16 byte mapping.
    CallerValidatedRawI16ByteRows,
    /// GetData's wrapper validates a logical band against this mode's band count.
    CallerValidatedGetDataBandIndex {
        /// Number of logical bands in this exact mode.
        bands: u8,
    },
    /// Image.getchannel validates its selector against this exact source-mode count.
    CallerValidatedGetChannelIndex {
        /// Number of logical bands in this exact mode.
        bands: u8,
    },
    /// ImagingCore validates the requested band against the exact output mode.
    CallerValidatedBandIndex,
    /// ImagingCore's single-band PutBand path requires same-mode, same-size input.
    CallerValidatedSameModeSameSizeBandImage,
    /// ImagingCore's multiband PutBand path accepts a same-size byte source band.
    CallerValidatedSameSizeByteSingleBandImage,
    /// ImagingCore setmode accepts the same identity plus these exact transitions.
    CallerValidatedSetModeTargets {
        /// Additional target identities accepted by this exact source mode.
        targets: &'static [Mode],
    },
    /// GetBBox inspects alpha alone only for these exact alpha-bearing modes.
    GetBBoxAlphaOnly {
        /// Exact source identities with a logical alpha band.
        alpha_modes: &'static [Mode],
    },
    /// Histogram accepts these optional mask modes for these exact source modes.
    HistogramMask {
        /// Exact source identities whose Histogram accepts a mask.
        source_modes: &'static [Mode],
        /// Existing rejection when the source mode disallows a mask.
        source_rejection: &'static str,
        /// Exact mask identities accepted by the public Histogram wrapper.
        modes: &'static [Mode],
        /// Existing rejection for an unsupported mask identity.
        mode_rejection: &'static str,
        /// Existing rejection for a source/mask size mismatch.
        size_rejection: &'static str,
    },
    /// Histogram or its Entropy composition accepts this range only for exact native I/F modes.
    HistogramExtrema {
        /// Exact source identities whose native histogram uses the supplied range.
        modes: &'static [Mode],
    },
    /// Internal batch execution retains ordered variant/bounds checks and last-write-wins.
    OrderedPixelWrites,
    /// Consume a secondary mask's luma samples through the original zip traversal.
    /// The normalized identity describes sample semantics; the source raster
    /// keeps its exact mode. Public Image.putalpha requires a same-size 1/L mask.
    AlphaMaskLumaPrefix {
        /// Exact mask identities whose original conversion is retained.
        modes: &'static [Mode],
        /// Luma sample interpretation used by the alpha loop.
        normalized: Mode,
    },
    /// Accepted normalized byte payload identities, independently of the source mode.
    ByteDataPayload {
        /// Exhaustive accepted payload identities declared with their executable strategies.
        modes: &'static [Mode],
        /// Rejection for a typed payload outside that declaration.
        rejection_reason: &'static str,
    },
    /// Color3DLut output mode and channel bound supplied before strategy selection.
    Color3DLutTarget {
        /// Exact target identities and their accepted channel capacities.
        targets: &'static [ModeChannelCapacity],
    },
    /// Exact target identities supported by one source mode's Convert strategy.
    ConvertTarget {
        /// Exhaustive accepted target modes for this source-mode declaration.
        targets: &'static [Mode],
        /// Accepted target identities whose source/target pair is a core-only extension.
        core_only_targets: &'static [Mode],
        /// Why the listed target pairs have no Pillow parity contract.
        core_only_reason: Option<&'static str>,
        /// Existing conversion error when the requested pair is not declared.
        rejection_reason: &'static str,
    },
    /// Exact ConvertMatrix output identities and accepted coefficient counts.
    ConvertMatrixTarget {
        /// Supported target/arity pairs, including their Pillow scope.
        targets: &'static [ConvertMatrixTarget],
        /// Existing rejection for a matrix length other than 4 or 12.
        length_rejection_reason: &'static str,
        /// Existing rejection for an unsupported output identity.
        target_rejection_reason: &'static str,
        /// Rejection for a globally valid length unsupported by the target.
        coefficient_rejection_reason: &'static str,
    },
    /// Exact secondary raster identities accepted by a Chops byte strategy.
    ChopsBinaryModes {
        /// Secondary identities with a compatible native byte band count.
        modes: &'static [Mode],
        /// Existing rejection when the secondary identity is incompatible.
        rejection_reason: &'static str,
    },
    /// Secondary raster must use this exact mode and match the source dimensions.
    SameModeSecondaryImage {
        /// Required secondary identity; supplied by the source mode strategy.
        mode: Mode,
        /// Existing rejection for an identity or size mismatch.
        rejection_reason: &'static str,
    },
    /// Draw's bitmap mask and raster/context mode relation.
    DrawInputs {
        /// Exact mask identities accepted by Draw.bitmap.
        bitmap_masks: &'static [Mode],
        /// FreeType mask representations accepted by direct Draw.text.
        text_mask_kinds: &'static [DrawTextMaskKind],
        /// Exact raster identities whose direct Draw path consults palette metadata.
        palette_modes: &'static [Mode],
        /// Whether an RGBA drawing context may target an RGB raster.
        allow_rgba_context_on_rgb: bool,
        /// Exact context modes accepted for embedded-color glyphs.
        embedded_color_modes: &'static [Mode],
        /// Existing drawing-context mismatch rejection.
        mode_rejection: &'static str,
        /// Existing bitmap-mask rejection.
        mask_rejection: &'static str,
        /// Existing embedded-color rejection.
        embedded_color_rejection: &'static str,
    },
    /// FloodFill retains host values and mutates through PixelAccess callbacks.
    /// The host performs Pillow's Python arithmetic and equality protocols;
    /// seed and neighbor reads swallow ValueError/IndexError, while later
    /// comparison and write failures propagate after completed mutations.
    FloodFillInputs,
    /// RemapPalette accepts at most the declared number of destination entries.
    RemapPaletteDestinationMap {
        /// Maximum number of destination indices accepted by the operation.
        max_entries: usize,
        /// Existing rejection when the destination map is too long.
        rejection_reason: &'static str,
    },
    /// Paste's exact source/mask relation, including its compact bitmap form.
    PasteInputs {
        /// Mode-specific source, mask, and size rules bound to execution.
        rules: &'static PasteInputRules,
    },
    /// A semantic source-buffer requirement; failure rejects instead of falling back.
    ExactNativeBytes {
        /// Exact native byte channels required by this implementation.
        channels: u8,
        /// Existing overflow error for computing the expected source length.
        overflow_reason: &'static str,
        /// Existing rejection when the source length is not exact.
        mismatch_reason: &'static str,
    },
    /// Odd, positive square neighborhood used by Pillow rank filters.
    OddRankWindow {
        /// Whether this operation requires a caller-selected rank inside the window.
        rank_required: bool,
    },
    /// Zero or odd positive square neighborhood after direct ModeFilter normalization.
    ModeFilterWindow,
    /// Merge's exact band count, accepted source identities, and size contract.
    MergeBandLayout {
        /// Required number of input bands.
        band_count: usize,
        /// Accepted source band identity rule.
        mode_rule: MergeBandModeRule,
        /// Existing error when the number of bands is wrong.
        count_rejection: &'static str,
        /// Existing error when band zero cannot provide the required first sample.
        first_mode_rejection: &'static str,
        /// Existing error when one or more band identities are wrong.
        mode_rejection: &'static str,
        /// Existing error when band dimensions differ.
        size_rejection: &'static str,
    },
    /// Blend's allowed secondary modes and the existing mode/size errors.
    BlendInputs {
        /// Exact secondary modes accepted by this source-mode family.
        compatible_modes: &'static [Mode],
        /// Secondary modes reported as an unsupported image mode.
        wrong_mode_modes: &'static [Mode],
        /// Existing rejection for an unsupported secondary mode.
        wrong_mode_rejection: &'static str,
        /// Existing rejection for incompatible families or dimensions.
        mismatch_rejection: &'static str,
    },
    /// Composite's exact destination mode, mask selector, and size contract.
    CompositeInputs {
        /// Masks that provide their sample from luma.
        luma_masks: &'static [Mode],
        /// Masks that provide their sample from alpha.
        alpha_masks: &'static [Mode],
        /// Existing rejection for a destination-mode mismatch.
        mode_rejection: &'static str,
        /// Existing rejection for an invalid mask mode or selector.
        mask_rejection: &'static str,
        /// Existing rejection for a source/mask size mismatch.
        size_rejection: &'static str,
    },
}

/// Defensive indexing of the internal ExtractBand operation, after public validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandIndexRule {
    /// Indices zero through two copy luma; higher indices produce opaque alpha.
    LumaWithOpaqueAlpha,
    /// Indices zero through two select RGB; higher indices produce opaque alpha.
    RgbWithOpaqueAlpha,
    /// Clamp to the final native channel, preserving LA/PA and four-byte carriers.
    ClampToNative {
        /// Number of native channels in this mode's existing implementation.
        channels: u8,
    },
}

/// Whether palette metadata has been resolved, independently of its contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteKnowledge {
    /// A lazy input has not supplied its palette state yet.
    Unknown,
    /// Palette resolution completed and no palette is attached.
    Absent,
    /// Palette resolution completed and supplies palette colors.
    Present,
}

/// Existing native-layout eligibility condition for a specialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrategyGuard {
    /// No additional request condition.
    Always,
    /// The exact mode's Draw batch has native-byte SIMD span work.
    DrawNativeSpans,
    /// Filtered Resize has work for the scalar x86 FMA implementation; exact
    /// boxed identity and crop paths remain on Default.
    ResizeFilteredFma,
    /// Unboxed filtered ImageF32 Resize has eight-output AVX-512F work.
    ResizeFilteredAvx512F,
    /// ImageF32 Resize has nonempty, checked native storage and valid geometry.
    ResizeF32Vector,
    /// Nearest Resize has checked four-byte storage and enough output for an
    /// AVX-512F gather block.
    ResizeAvx512Nearest,
    /// ImageI32 Thumbnail can stream one even 2x2 reducing-gap pass.
    ThumbnailI32Stream2x2,
    /// I32 Thumbnail can process a full 16-sample AVX-512F reduction block.
    ThumbnailI32Avx512F,
    /// Unboxed I;16 Resize has exact two-byte samples and safe vector dimensions.
    ResizeLuma16Vector,
    /// Native-byte nearest Resize has exact storage and safe vector dimensions.
    ResizeByteNearestVector {
        /// Physical byte channels in the exact mode's storage.
        channels: u8,
    },
    /// Exact mode's declared native-byte Resize strategies for this architecture.
    ResizeByteNativeVector {
        /// Physical byte channels in the exact mode's storage.
        channels: u8,
    },
    /// Boxed native-byte Resize has valid bounds, dimensions, and coefficients;
    /// exact crop paths use the mode's Default shortcut.
    ResizeByteBoxedVector {
        /// Physical byte channels in the exact mode's storage.
        channels: u8,
        /// Whether filtered straight alpha prevents an integer-crop shortcut.
        straight_alpha: bool,
    },
    /// Boxed native-byte nearest Resize with valid bounds and dimensions;
    /// exact crop paths use the mode's Default shortcut.
    ResizeByteBoxedNearestVector {
        /// Physical byte channels in the exact mode's storage.
        channels: u8,
    },
    /// Unboxed I32 Resize has exact four-byte samples and safe NEON dimensions.
    ResizeI32Neon,
    /// Native byte Brightness kernel with a finite factor and exact storage.
    BrightnessVector {
        /// Physical byte channels in this exact mode's stored pixel.
        channels: u8,
    },
    /// Native-byte Contrast LUT kernel with a finite factor and exact storage.
    ContrastNativeBytesVectorizable {
        /// Physical byte channels in this exact mode's stored pixel.
        channels: u8,
    },
    /// Native-byte Contrast LUT with a complete AVX-512F gather block.
    ContrastAvx512F {
        /// Physical byte channels in this exact mode's stored pixel.
        channels: u8,
    },
    /// Native-byte Sharpness with a finite factor and an exact 3x3 layout.
    SharpnessNativeBytesVectorizable {
        /// Physical byte channels in this exact mode's stored pixel.
        channels: u8,
    },
    /// Native float32 ColorSaturation kernel with an exact byte layout.
    ColorSaturationVector {
        /// Physical byte channels in this exact mode's stored pixel.
        channels: u8,
    },
    /// Native byte ColorSaturation expanded to sixteen AVX-512F float lanes.
    ColorSaturationAvx512F {
        /// Physical byte channels in this exact mode's stored pixel.
        channels: u8,
    },
    /// Native-byte Posterize has a complete AVX-512F block in its checked storage.
    NativeByteAvx512Pointwise {
        /// Physical byte channels in this exact mode's stored pixel.
        channels: u8,
    },
    /// Native-byte Filter3x3 parameters and shape accepted by a vector kernel.
    Filter3x3NativeBytesVectorizable {
        /// Physical byte channels in this exact mode's storage.
        channels: u8,
    },
    /// Native-byte Filter5x5 convolution with one complete interior block.
    Filter5x5NativeBytesVectorizable {
        /// Physical byte channels in this exact mode's storage.
        channels: u8,
    },
    /// I32 Filter5x5's exact normalized binomial kernel, safe for scalar AVX/FMA.
    Filter5x5I32BinomialFma,
    /// I32 Filter5x5 has exact storage and an interior accepted by the AVX2 kernel.
    Filter5x5I32Vectorizable,
    /// Native-byte BoxBlur, BoxBlurXY, or GaussianBlur with an exact mode layout.
    FilterNativeByteBlur {
        /// Physical byte channels in this exact mode's storage.
        channels: u8,
    },
    /// RGBA GaussianBlur radius-seven architecture path with checked nonempty storage.
    FilterRgbaGaussianBlurRadiusSeven,
    /// RGBA GaussianBlur AVX-512F middle-block path with 16-pixel rows on both axes.
    FilterRgbaGaussianBlurRadiusSevenAvx512F,
    /// L-mode rank filter window accepted by the byte selector.
    FilterLumaRankWindow,
    /// Native-byte MaxFilter or MinFilter window accepted by vector extrema kernels.
    FilterNativeByteExtrema {
        /// Number of interleaved native bytes in the exact mode's pixel.
        channels: u8,
    },
    /// Native-byte order-statistic window supported by the vector selector.
    FilterNativeByteRankWindow {
        /// Number of interleaved native bytes in the exact mode's pixel.
        channels: u8,
    },
    /// F-mode vector rank window with exact samples and order-compatible contents.
    FilterF32RankWindow {
        /// Largest window implemented by this operation's vector sorter.
        max_size: u32,
    },
    /// F-mode AVX-512F rank window with complete 16-lane blocks and safe gather indices.
    FilterF32Avx512RankWindow {
        /// Largest window implemented by this operation's vector sorter.
        max_size: u32,
        /// Minimum row width that amortizes the AVX-512F path.
        minimum_width: u32,
        /// Maximum pixel count representable by its signed 32-bit gather indices.
        max_pixels: u64,
    },
    /// I-mode AVX-512F rank window with complete 16-lane blocks and safe gather indices.
    FilterI32Avx512RankWindow {
        /// Largest window implemented by this operation's vector sorter.
        max_size: u32,
        /// Minimum row width that amortizes the AVX-512F path.
        minimum_width: u32,
        /// Maximum pixel count representable by its signed 32-bit gather indices.
        max_pixels: u64,
    },
    /// Native RGB 150% UnsharpMask blend with one complete vector block.
    FilterUnsharpRgb150,
    /// I32 AVX2/FMA Filter3x3's finite kernel and complete vector block.
    Filter3x3I32Vectorizable {
        /// Native byte channels in this exact mode's storage.
        channels: u8,
    },
    /// I-mode Filter3x3 with one complete sixteen-pixel AVX-512F interior block.
    Filter3x3I32Avx512F,
    /// I-mode Filter5x5 with one complete sixteen-pixel AVX-512F interior block.
    Filter5x5I32Avx512F,
    /// One exact target identity different from the source selects this implementation.
    ConvertTargetMode(Mode),
    /// Non-dithered conversion to expanded bilevel output with exact F storage.
    ConvertBinaryAvx512F {
        /// Source bytes per pixel for the mode-owned threshold kernel.
        source_bytes_per_pixel: u8,
    },
    /// F32 sample projection to an exact target with one AVX-512F block.
    ConvertF32ByteProjectionAvx512F {
        /// Exact output identity selected by the operation's mode declaration.
        target_mode: Mode,
    },
    /// F32 grayscale projection to LAB through its cached packed lookup table.
    ConvertF32LabAvx512F,
    /// F32 conversion to an exact two-byte target with one complete AVX-512F block.
    ConvertF32Packed16Avx512F {
        /// Exact output identity selected by the operation's mode declaration.
        target_mode: Mode,
    },
    /// I;16 Convert target with one complete AVX-512F sample block.
    ConvertI16Avx512F {
        /// Exact output identity selected by the operation's mode declaration.
        target_mode: Mode,
    },
    /// Convert to one exact four-byte target with a complete AVX-512F block.
    ConvertFourByteAvx512F {
        /// Exact output identity selected by the operation's mode declaration.
        target_mode: Mode,
        /// Source bytes per pixel for the mode-owned conversion kernel.
        source_bytes_per_pixel: u8,
    },
    /// RGB24 conversion into an exact target with one complete AVX-512F block.
    ConvertRgb24Avx512F {
        /// Exact output identity selected by the operation.
        target_mode: Mode,
    },
    /// One exact non-identity target selects a vector route only for nonempty images.
    ConvertTargetModeNonEmpty(Mode),
    /// Exact native byte storage with at least one original alpha vector group.
    PutAlphaBytes {
        /// Byte width selected by this mode's concrete implementation.
        channels: u8,
        /// Original operation-specific minimum vector group.
        minimum_pixels: usize,
    },
    /// Original native alpha-mask vector admission, including its L-only mask.
    PutAlphaMaskBytes {
        /// Native source byte width selected by this mode strategy.
        channels: u8,
        /// Original minimum number of pixels for a vector group.
        minimum_pixels: usize,
    },
    /// One complete tightly packed native byte sample per pixel.
    NativeBytes {
        /// Physical number of byte channels in this particular implementation.
        channels: u8,
    },
    /// NEON's exact-mode L-mask Paste subkernel for nonbroadcast clipped rows.
    PasteLMaskNeon {
        /// Destination mode owned by the specialized row kernel.
        mode: Mode,
        /// Native source and destination bytes per pixel.
        channels: u8,
        /// Minimum width of the clipped destination row, in pixels.
        minimum_clipped_width: u32,
    },
    /// AlphaComposite's eight-pixel vector kernel over exact native LA or RGBA bytes.
    AlphaCompositeVector {
        /// Physical number of byte channels in the exact mode's stored pixel.
        channels: u8,
    },
    /// Exact AVX-512F AlphaComposite blocks with scalar tails.
    AlphaCompositeAvx512F {
        /// Physical number of byte channels in the exact mode's stored pixel.
        channels: u8,
        /// Minimum admitted pixels to amortize AVX-512F block setup.
        minimum_pixels: u32,
    },
    /// Native-byte Blend pairs admitted by the fused architecture kernel.
    BlendNativeVector {
        /// Number of bytes stored per source pixel.
        channels: u8,
        /// Exact secondary identities with byte arithmetic matching this kernel.
        compatible_modes: &'static [Mode],
    },
    /// Blend bytes in complete 64-byte AVX-512F blocks.
    BlendNativeAvx512F {
        /// Number of bytes stored per source pixel.
        channels: u8,
        /// Exact secondary identities with byte arithmetic matching this kernel.
        compatible_modes: &'static [Mode],
    },
    /// Native-byte Composite layout and mask contract for the portable vector kernel.
    CompositeNativeByteVector {
        /// Exact destination/source mode owned by this strategy.
        mode: Mode,
        /// Number of bytes stored per image pixel.
        channels: u8,
    },
    /// Composite's exact-mode NEON row kernel reused from the Paste strategy.
    CompositeLMaskNeon {
        /// Exact destination/source mode owned by this strategy.
        mode: Mode,
        /// Number of bytes stored per image pixel.
        channels: u8,
        /// Minimum clipped row width required by the specialized kernel.
        minimum_clipped_width: u32,
    },
    /// RGB Merge's sixteen-pixel native L/P plane interleaver.
    MergeRgbInterleave,
    /// Portable native L/P plane interleave, including scalar-tail-only inputs.
    MergeNativeInterleave {
        /// Exact output mode owned by this strategy.
        target_mode: Mode,
        /// Native output channels and number of input bands.
        channels: u8,
    },
    /// AVX-512F widening interleave for exact two- or four-byte target modes.
    MergeAvx512FInterleave {
        /// Exact output mode owned by this strategy.
        target_mode: Mode,
        /// Native output channels and number of input bands.
        channels: u8,
        /// Minimum pixels required to enter the sixteen-pixel AVX-512F block.
        minimum_pixels: u32,
    },
    /// Native-byte Rotate strategy for eligible identity, right-angle, nearest,
    /// or bilinear requests over an exact byte layout.
    RotateVectorBytes {
        /// Physical number of bytes in this exact mode's stored pixel.
        channels: u8,
        /// Whether the exact mode forces nearest sampling (for example, `1` or `P`).
        force_nearest: bool,
        /// Whether this mode's architecture strategy also implements bilinear sampling.
        bilinear: bool,
    },
    /// Declared native-byte Transform kernels with exact source and output layouts.
    TransformByteKernels {
        /// Physical number of bytes in each exact mode sample.
        channels: u8,
        /// Whether this exact mode has an affine-nearest implementation.
        affine_nearest: bool,
        /// Whether this exact mode has an affine-bilinear implementation.
        affine_bilinear: bool,
        /// Whether this exact mode has a projective/quad-nearest implementation.
        projective_nearest: bool,
    },
    /// Native typed I;16 affine sampling with the archived nearest/byte-filter contract.
    TransformI16Affine {
        /// Whether this exact I;16 identity has an affine-nearest kernel.
        nearest: bool,
        /// Whether this exact I;16 identity has an affine-bilinear kernel.
        bilinear: bool,
    },
    /// SIMD Expand layout used by the archived byte-fill/copy strategy.
    ///
    /// One- and two-byte layouts vectorize every non-identity expansion. The
    /// three- and four-byte layouts use this strategy only for border-zero
    /// identity copies, matching the operations that contain actual vector
    /// work in the archived adapter.
    ExpandVector {
        /// Physical byte channels in this exact mode's implementation.
        channels: u8,
    },
    /// Native u16 crop region and exact source bytes for the archived vector copy.
    NativeCropBytes {
        /// Physical bytes moved per source pixel.
        channels: u8,
    },
    /// Exact native source bytes and nonempty CropBorder result for I;16 copying.
    NativeCropBorderBytes {
        /// Physical bytes moved per source pixel.
        channels: u8,
    },
    /// Native byte rows are present; trailing storage is retained but not transformed.
    NativeBytePrefix {
        /// Physical number of byte channels in this particular implementation.
        channels: u8,
    },
    /// Native byte Invert rows contain at least one full AVX-512F block.
    NativeByteAvx512Invert {
        /// Physical number of byte channels in this particular implementation.
        channels: u8,
    },
    /// Exact Pad input and output fill buffer reaches one AVX-512F block.
    PadAvx512F {
        /// Physical sample channels in this exact mode's implementation.
        channels: u8,
        /// Native bytes stored by each sample (`1`, `2`, or `4`).
        sample_bytes: u8,
    },
    /// Exact typed sample storage contains complete AVX-512F blocks.
    NativeTypedAvx512Invert {
        /// Physical bytes stored per pixel in this exact mode.
        bytes_per_pixel: u8,
        /// Bytes stored by one native sample (`2` for u16, `4` for f32).
        sample_bytes: u8,
    },
    /// Nonempty rows with enough native bytes for the horizontal mirror kernel.
    NativeMirrorRows {
        /// Physical number of byte channels in this particular implementation.
        channels: u8,
    },
    /// Nonempty, exact native bytes for a same-mode byte-wise point operation.
    NativePointwiseBytes {
        /// Physical number of byte channels in this particular implementation.
        channels: u8,
    },
    /// Exact native byte rows whose buffer reaches the strategy's minimum size.
    NativePointwiseBytesAtLeast {
        /// Physical number of byte channels in this particular implementation.
        channels: u8,
        /// Minimum complete native buffer length admitted to this strategy.
        minimum_bytes: usize,
    },
    /// Exact native pointwise bytes, including empty images.
    NativePointwiseBytesIncludingEmpty {
        /// Physical number of byte channels in this particular implementation.
        channels: u8,
    },
    /// Nonempty, exact native byte rows for opaque sample-preserving movement.
    ExactNativeRows {
        /// Physical number of bytes in each sample pixel.
        channels: u8,
    },
    /// ImageI32 GetExtrema has one complete AVX-512F block of native samples.
    GetExtremaI32Avx512F,
    /// The native byte allocation also satisfies the nonempty checked-dimension policy.
    CheckedNativeBytes {
        /// Physical number of byte channels in this particular implementation.
        channels: u8,
    },
    /// Nonempty exact native storage and an index inside that native layout.
    ExtractBandBytes {
        /// Channels addressed by this concrete byte-movement implementation.
        channels: u8,
    },
    /// Native byte storage used by EffectSpread's architecture implementation.
    EffectSpreadBytes {
        /// Physical byte channels in this exact mode's representation.
        channels: u8,
    },
    /// Nonempty image dimensions and finite sigma for EffectNoise's vector data plane.
    EffectNoiseVector,
    /// Eight-lane Mandelbrot generation with at least one complete vector per row.
    EffectMandelbrotVector,
    /// Equal primary and secondary dimensions plus exact primary bytes for native Chops vectors.
    ChopsEqualDimensions {
        /// Native bytes consumed per pixel by the exact mode strategy.
        channels: u8,
    },
    /// Chops Add/Sub request admitted by the native byte-vector kernel.
    ChopsAddSubtractVector {
        /// Native bytes consumed per pixel by the exact mode strategy.
        channels: u8,
    },
    /// Archived Chops Offset over a byte-addressed native mode.
    ChopsOffsetNativeBytes {
        /// Native bytes consumed per pixel by the exact mode strategy.
        channels: u8,
    },
    /// Archived byte-oriented Chops Offset over an exact I;16 identity.
    ChopsOffsetNativeI16,
    /// One in-bounds byte write over the mode's native raster, allowing trailing storage.
    PutPixelSpan {
        /// Native byte stride fixed by this mode implementation.
        channels: u8,
    },
    /// At least two admitted writes over an exact RGBA raster with one complete vector.
    RgbaPixelWriteRun,
    /// RGBA axis-swap method with a complete logical byte prefix and dimensions for AVX2 tiles.
    TransposeRgbaAvx2,
    /// x86_64 packed-word Rotate270 request admitted by its exact tiling shape.
    TransposeRgbaX86_64Tiled {
        /// Minimum width and height for tiled work.
        tile_min_dimension: u32,
        /// Minimum pixel count for tiled work.
        minimum_pixels: usize,
        /// Required dimension multiple for complete packed blocks.
        block_size: u32,
    },
    /// Native 32-bit pixel-axis permutation with AVX-512F gathers.
    TransposeAvx512FNative32 {
        /// Minimum width and height needed for a full vector block.
        minimum_dimension: u32,
        /// Maximum pixel count representable by signed 32-bit gather indices.
        max_pixels: u64,
    },
    /// Native byte transpose over the logical source prefix.
    TransposeNativeBytes {
        /// Physical bytes moved together for one source pixel.
        channels: u8,
        /// Whether this mode's archived architecture route admits an exact empty raster.
        allow_empty: bool,
    },
    /// Eight-lane Color3DLut interpolation over an exact native byte source.
    Color3DLutVector {
        /// Physical number of bytes in each input pixel.
        source_channels: u8,
    },
    /// Exact native byte layout and bounded lane sums for AVX2 Reduce.
    ReduceNativeByteVector {
        /// Physical number of bytes in this exact mode's stored pixel.
        channels: u8,
    },
    /// Exact four-byte storage and complete 2x2 blocks for AVX-512F Reduce.
    ReduceAvx512Byte2x2 {
        /// Physical number of bytes in this exact mode's stored pixel.
        channels: u8,
    },
    /// Exact F-mode float samples, a non-identity Reduce request, and lane width.
    ReduceF32Vector {
        /// Output pixels processed by one architecture vector block.
        lanes: u8,
    },
    /// Exact I-mode signed samples, a non-identity 2x2 Reduce, and lane width.
    ReduceI32Vector {
        /// Output pixels processed by one architecture vector block.
        lanes: u8,
    },
    /// Exact native source bytes and a payload with the same byte width.
    PutDataNative {
        /// Fixed byte width of this mode's native copy implementation.
        channels: u8,
        /// Compatible payloads from the same declaration that constructs payload strategies.
        payloads: &'static [Mode],
    },
}

pub(super) enum GuardAssessment {
    Satisfied,
    Ineligible,
    Deferred,
}

/// The next unresolved fact required by an operation's declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnresolvedGuard {
    /// A concrete specialization needs materialized layout facts.
    Implementation(StrategyGuard),
    /// Palette presence or absence has not yet been resolved by the wrapper.
    PaletteMetadata,
    /// A semantic input requirement needs materialized source facts.
    InputContract(Box<InputContract>),
}

impl InputContract {
    pub(crate) fn validate_materialized(self, input: StrategyInputs) -> Result<(), PilError> {
        if self.assess(input)?.is_some() {
            return Err(PilError::InternalError(
                "materialized input has unresolved contract facts".into(),
            ));
        }
        Ok(())
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    pub(crate) fn assess(self, input: StrategyInputs) -> Result<Option<UnresolvedGuard>, PilError> {
        contracts::assess(self, input)
    }
}
