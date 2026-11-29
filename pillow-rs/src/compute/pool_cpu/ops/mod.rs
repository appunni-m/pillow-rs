//! Exact-mode operation families for serial CPU execution.
// TODO(pillow-rs#3ptb): finish the remaining Stage 5 source audit. The 26-file
// explicit-instruction sweep has source crosswalks for support entries, target
// gates, prepared selection, and execution arms; this does not prove compiler
// reachability or emitted instructions. Native AVX-512F leaves cover F32/I32
// and four-byte Reduce, exact four-byte nearest Resize strategies, native-byte
// Invert, F32/I32 rank filters, and raw four-byte axis-swapping Transpose.
// The family-by-family suitability review is recorded in the plan matrix;
// add a strategy only with an exact-mode kernel, guard, parity input, and
// benchmark workload. RGB Merge's three-byte packing and native-byte Filter
// operations have no direct F-only candidate in the current source: their
// active paths depend on byte shuffle/min/max, while promote-and-compact routes
// need full-call evidence before admission. Rotate and Transform were also
// source-reviewed: their shared vector paths calculate coordinates and gather
// or pack pixels lane by lane, so a wider wrapper alone has no established
// full-call gain. F32 Rotate's eight-lane f64 interpolation is already shared
// across current architectures. Chops byte arithmetic/Offset and general
// Eval/ImageOps LUT paths were reviewed too: their existing 16-byte/16-word
// kernels rely on byte/word operations or nibble shuffles, and F-only widening
// plus compaction or gathers has no established full-call gain. Posterize is
// tracked separately because its bit-mask leaf already maps directly to F.
// Effects' Spread/Noise/gradient paths are dominated by RNG order, scalar
// rejection sampling, or byte fills; Crop/Geometry/Paste/Put are copy, fill,
// alpha-byte, or callback-order paths without an established F-only gain.
// `pillow-rs#fvsp` tracks the review.
// AVX-512BW/VBMI-only kernels are not AVX-512F strategies.
// AVX-512F leaves use function-level
// target features; crate-wide `+avx512f` is rejected. Cross-target builds,
// runtime receipts, parity, and latency remain open in
// docs/CPU_REFACTOR_PLAN.md and docs/CPU_REFACTOR_INVENTORY.md.

pub(crate) mod analysis;
pub(crate) mod chops;
pub(crate) mod color;
pub(crate) mod color3dlut;
pub(crate) mod composite;
pub(crate) mod crop;
pub(crate) mod draw;
pub(crate) mod effects;
pub(crate) mod enhance;
pub(crate) mod eval;
pub(crate) mod filter;
pub(crate) mod geometry;
pub(crate) mod grayscale;
pub(crate) mod imageops;
pub(crate) mod paste;
pub(crate) mod put;
pub(crate) mod reduce;
pub(crate) mod resize;
pub(crate) mod rotate;
pub(crate) mod thumbnail;
pub(crate) mod transform;
pub(crate) mod transpose;
