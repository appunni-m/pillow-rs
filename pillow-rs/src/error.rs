//! Pillow-compatible error categories for core operations.
//!
//! The Python and JavaScript bindings translate these variants into their host
//! exceptions. Core code should return a specific variant instead of using
//! ad-hoc `String` errors so callers can preserve Pillow-like error categories.

// ============================================================================
// AS PER DESIGN — DO NOT REMOVE OR WEAKEN:
//   - Every error variant serves a specific PIL-compatible error category.
//   - New errors MUST be added as PilError variants, never as String or ad-hoc types.
//   - The `#[from]` impls ensure `?` propagation works seamlessly from
//     image_slash_star::ImageError and std::io::Error.
//   - CI enforces: no `Result<_, String>` anywhere in production code
//     (see scripts/lint.sh and scripts/check_error_types.sh).
// ============================================================================

use std::sync::Arc;

use thiserror::Error;

/// Error type returned by fallible `pillow-rs` core APIs.
///
/// Variants intentionally mirror common Pillow/Python exception categories
/// where the Rust core needs to preserve user-visible behavior through
/// bindings.
#[derive(Error, Debug, Clone)]
pub enum PilError {
    /// Pillow-style I/O error message.
    #[error("{0}")]
    IOError(String),

    /// Operating-system error message.
    #[error("{0}")]
    OsError(String),

    /// AS PER DESIGN: Replaces the old empty AssertionError. Every assertion
    /// error MUST carry a descriptive message explaining what invariant failed.
    #[error("assertion failed: {0}")]
    AssertionError(String),

    /// Index lookup failed, usually for image coordinates, bands, or palette entries.
    #[error("{0}")]
    IndexError(String),

    /// Mapping/key lookup failed, used for Pillow paths that raise `KeyError`.
    #[error("{0}")]
    KeyError(String),

    /// Integer mapping/key lookup failed, preserving the original Python key.
    ///
    /// This is distinct from [`Self::KeyError`] because Python's exception
    /// representation preserves the key's type: `KeyError(0)` serializes as
    /// `0`, while `KeyError("0")` serializes as `'0'`.
    #[error("{0}")]
    KeyErrorInt(i64),

    /// Attribute lookup failed on a host object supplied to a public API.
    #[error("{0}")]
    AttributeError(String),

    /// End-of-sequence error raised when seeking beyond the available frames.
    #[error("{0}")]
    EOFError(String),

    /// Libraqm-dependent text layout options are unsupported in this build.
    ///
    /// Bindings expose this as Pillow's no-libraqm `KeyError` category for
    /// parity, while core code keeps a distinct variant so unsupported RAQM
    /// paths are explicit and auditable.
    #[error("'setting text direction, language or font features is not supported without libraqm'")]
    UnsupportedLibraqm,

    /// Input bytes could not be identified as a supported image format.
    #[error("cannot identify image file '{0}'")]
    UnidentifiedImageError(String),

    /// Input value is syntactically valid Rust but invalid for the Pillow operation.
    #[error("{0}")]
    ValueError(String),

    /// Integer conversion or coordinate arithmetic overflow raised by Pillow.
    #[error("{0}")]
    OverflowError(String),

    /// Image dimensions exceeded Pillow's decompression-bomb limit.
    #[error("{0}")]
    DecompressionBombError(String),

    /// Text could not be encoded using the requested Pillow character set.
    #[error("{message}")]
    UnicodeEncodeError {
        /// Human-readable Python-compatible error text.
        message: String,
        /// Character-set name used for encoding.
        encoding: String,
        /// Original text object supplied by the caller.
        object: String,
        /// Index of the first unencodable character.
        start: usize,
        /// Exclusive index after the unencodable character.
        end: usize,
        /// Encoding failure reason.
        reason: String,
    },

    /// Input bytes do not follow the syntax required by a legacy Pillow format.
    #[error("{0}")]
    SyntaxError(String),

    /// Input type or mode is incompatible with the requested Pillow operation.
    #[error("{0}")]
    TypeError(String),

    /// Arithmetic error raised by Pillow's aspect-ratio paths.
    #[error("{0}")]
    ZeroDivisionError(String),

    /// Pillow-style internal system error surfaced by legacy C extension paths.
    #[error("{0}")]
    SystemError(String),

    /// Error propagated from the underlying image buffer or codec crate.
    #[error("image processing error: {0}")]
    ImageError(#[from] image_slash_star::ImageError),

    /// Pillow-compatible placeholder for APIs that are intentionally incomplete.
    #[error("{0}")]
    NotImplementedError(String),

    /// Image format name or extension is unknown to the format registry.
    #[error("unknown format: {0}")]
    UnknownFormat(String),

    /// Standard library I/O error propagated through core format helpers.
    #[error("IO error: {0}")]
    Io(Arc<std::io::Error>),

    /// Allocation or implementation limit failure reported as Pillow MemoryError.
    #[error("{0}")]
    MemoryError(String),

    // ============================================================================
    // AS PER DESIGN — DO NOT REMOVE:
    //   Below variants were added per the docs/ARCHITECTURE.md audit to eliminate
    //   bare `String` error types and dead error variants. Every domain gets a
    //   named, descriptive variant so callers can match on error kind.
    // ============================================================================
    /// Palette-specific errors (color indexing, palette size mismatches, etc.)
    #[error("palette error: {0}")]
    PaletteError(String),

    /// Internal invariant violation — should never happen in correct usage.
    /// Carries a message explaining which invariant was broken.
    #[error("internal error: {0}")]
    InternalError(String),

    /// Dimension validation failure (overflow, exceeds MAX_PIXELS, zero-dimension).
    /// Always use CheckedDims::new() to produce these — never construct directly.
    #[error("invalid dimensions: {0}")]
    DimensionError(String),
}

impl PilError {
    pub(crate) fn unsupported_libraqm() -> Self {
        Self::UnsupportedLibraqm
    }
}

impl From<std::io::Error> for PilError {
    fn from(error: std::io::Error) -> Self {
        // TODO(pillow-rs#3ptb): this Clone-preserving I/O wrapper needs an
        // infallible Arc control block; `From` cannot return allocation errors.
        // VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
        Self::Io(Arc::new(error))
    }
}
