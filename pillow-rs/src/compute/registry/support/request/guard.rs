//! Exact admission guards for architecture and mode strategies.

use crate::raster::Mode;

/// Existing native-layout eligibility condition for a specialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrategyGuard {
    /// No additional request condition.
    Always,
    /// The exact mode's Draw batch has native-byte SIMD span work.
    DrawNativeSpans,
    /// The exact mode's Draw batch has AVX-512F span work.
    DrawAvx512Spans,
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
    /// Sharpness with a complete AVX-512F interior block for its native carrier.
    SharpnessAvx512F {
        /// Physical bytes per exact-mode pixel.
        channels: u8,
        /// Minimum row width required by this implementation's vector block.
        minimum_width: u32,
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
    /// Native-byte pointwise kernel has one complete AVX-512F block available.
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
    /// Exact Convert target and packed source layout contain a full AVX-512F block.
    ConvertTargetPixelsAvx512F {
        /// Exact output identity selected by the mode-owned declaration.
        target_mode: Mode,
        /// Native source bytes stored per pixel.
        source_bytes_per_pixel: u8,
        /// Minimum complete source pixels required by this kernel.
        minimum_pixels: usize,
    },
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
    /// Exact typed I32/F32 Rotate path with at least one full AVX-512F gather block.
    RotateTypedAvx512F {
        /// Physical bytes in each native sample.
        channels: u8,
    },
    /// Declared native-byte Transform kernels with exact source and output layouts.
    TransformByteKernels {
        /// Physical number of bytes in each exact mode sample.
        channels: u8,
        /// Minimum output width needed before a declared kernel processes a SIMD block.
        minimum_output_width: u32,
        /// Whether this exact mode has an affine-nearest implementation.
        affine_nearest: bool,
        /// Whether this exact mode has an affine-bilinear implementation.
        affine_bilinear: bool,
        /// Whether this exact mode has a projective/quad-nearest implementation.
        projective_nearest: bool,
    },
    /// ImageF32 affine-bilinear work with checked four-byte pixels and a full
    /// AVX-512F output block.
    TransformF32AffineBilinear {
        /// Minimum output width needed before the strategy processes a block.
        minimum_output_width: u32,
    },
    /// ImageF32 bilinear Perspective or Quad work with checked four-byte pixels.
    TransformF32ProjectiveBilinear {
        /// Minimum output width needed before the strategy processes a block.
        minimum_output_width: u32,
    },
    /// ImageF32 MESH bilinear records wide enough to fill an AVX-512F block.
    TransformF32MeshBilinear {
        /// Minimum clipped record width needed before the strategy processes a block.
        minimum_record_width: u32,
    },
    /// ImageF32 MESH nearest records sampled through AVX-512F dword gathers.
    TransformF32MeshNearest {
        /// Minimum clipped record width needed before the strategy processes a block.
        minimum_record_width: u32,
    },
    /// Exact I32 affine-bilinear path using AVX-512F dword gathers.
    TransformI32AffineBilinear {
        /// Minimum output width needed before the strategy processes a block.
        minimum_output_width: u32,
    },
    /// Exact I32 affine-nearest path using AVX-512F dword gathers.
    TransformI32AffineNearest {
        /// Minimum output width needed before the strategy processes a block.
        minimum_output_width: u32,
    },
    /// Exact I32 Perspective/Quad bilinear sampling through dword gathers.
    TransformI32ProjectiveBilinear {
        /// Minimum output width needed before the strategy processes a block.
        minimum_output_width: u32,
    },
    /// Exact I32 Perspective/Quad nearest sampling through dword gathers.
    TransformI32ProjectiveNearest {
        /// Minimum output width needed before the strategy processes a block.
        minimum_output_width: u32,
    },
    /// Exact I32 MESH bilinear records sampled through dword gathers.
    TransformI32MeshBilinear {
        /// Minimum clipped record width needed before the strategy processes a block.
        minimum_record_width: u32,
    },
    /// Exact I32 MESH nearest records sampled through dword gathers.
    TransformI32MeshNearest {
        /// Minimum clipped record width needed before the strategy processes a block.
        minimum_record_width: u32,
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
    /// AVX-512F dword fill/copy for supported native byte expansion layouts.
    ExpandAvx512F {
        /// Physical byte channels in this exact mode's implementation.
        channels: u8,
        /// Minimum expanded output size needed to amortize vector setup.
        minimum_output_bytes: usize,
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
    /// A GetProjection vector strategy has its complete minimum block per row.
    GetProjectionVectorRow {
        /// Physical bytes stored by one native pixel.
        bytes_per_pixel: u8,
        /// Minimum native row width required by this vector strategy.
        minimum_row_bytes: u8,
    },
    /// GetBBox AVX-512F dword scan has exact four-byte rows and a full vector.
    GetBBoxDwordAvx512F {
        /// Exact native bytes stored per pixel.
        bytes_per_pixel: u8,
        /// Minimum row width needed for one complete AVX-512F block.
        minimum_row_bytes: u8,
    },
    /// Native-u16 GetBBox has complete sample groups in each AVX-512F block.
    GetBBoxU16Avx512F {
        /// Native u16 samples stored in each pixel.
        channels: u8,
        /// Minimum row width needed for one complete AVX-512F block.
        minimum_row_bytes: u8,
    },
    /// Core-only f32 GetBBox has complete native pixels in each AVX-512F block.
    GetBBoxF32Avx512F {
        /// Native f32 samples stored in each pixel.
        channels: u8,
        /// Minimum row width needed for one complete AVX-512F block.
        minimum_row_bytes: u8,
    },
    /// Two-byte GetBBox scans have exact pairs and a full AVX-512F block.
    GetBBoxU8PairAvx512F {
        /// Minimum row width needed for one complete AVX-512F block.
        minimum_row_bytes: u8,
    },
    /// Byte-pixel GetBBox scans have exact pixels and a full AVX-512F block.
    GetBBoxBytePixelsAvx512F {
        /// Native bytes stored by one pixel (one or three).
        bytes_per_pixel: u8,
        /// Minimum row width needed for one complete AVX-512F block.
        minimum_row_bytes: u8,
    },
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
    /// Native u16/f32 ExtractBand gather with complete AVX-512F blocks.
    ExtractBandNativeAvx512F {
        /// Native samples stored in each source pixel.
        channels: u8,
        /// Byte width of each native source sample.
        sample_bytes: u8,
        /// Logical bands accepted by this mode, including an opaque RGB band.
        bands: u8,
        /// Minimum pixel count for the AVX-512F gather path.
        minimum_pixels: u64,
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
    /// Native-byte row wide enough to guarantee a complete AVX-512F copy block.
    ChopsOffsetAvx512FBytes {
        /// Native bytes consumed per pixel by the exact mode strategy.
        channels: u8,
    },
    /// Archived byte-oriented Chops Offset over an exact I;16 identity.
    ChopsOffsetNativeI16,
    /// Native I;16 row wide enough to guarantee a complete AVX-512F copy block.
    ChopsOffsetAvx512FI16,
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
    /// Native PutData bytes with a partial prefix at least as large as the strategy block.
    PutDataNativeAtLeast {
        /// Fixed byte width of this mode's native copy implementation.
        channels: u8,
        /// Compatible payloads from the same declaration that constructs payload strategies.
        payloads: &'static [Mode],
        /// Minimum payload prefix processed by this architecture strategy.
        minimum_data_bytes: usize,
    },
}
