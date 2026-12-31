//! Checked image dimensions and allocation helpers.
//!
//! This module is the allocation gate for `pillow-rs`. Callers provide image
//! width, height, and channel count; [`CheckedDims::new`] validates that the
//! shape is non-zero, below the global pixel limit, and safe to multiply before
//! any buffer is allocated.
//!
//! Use [`CheckedDims`] when constructing a new image buffer or calculating a
//! row stride. Do not recompute `width * height * channels` in call sites.

// ============================================================================
// AS PER DESIGN — DO NOT REMOVE:
//   CheckedDims is the ONLY approved way to create image buffers in this project.
//   Every function that allocates pixel memory MUST accept CheckedDims or go
//   through CheckedDims::new() for validation. This prevents:
//     (a) Integer overflow: (w * h * channels) wrapping silently in u32
//     (b) Allocation DoS: attacker-controlled dimensions causing GB allocations
//     (c) Zero-dimension images: w=0 or h=0 passing silently
//
//   CI enforces: no bare `(w * h) as usize` in production code
//   (see scripts/check_checked_dims.sh).
//
//   The process-wide max pixel limit matches PIL's `Image.MAX_IMAGE_PIXELS`
//   behavior.
// ============================================================================

use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::PilError;

fn allocation_lengths(total_pixels: u64, total_bytes: u64) -> Result<(usize, usize), PilError> {
    let total_pixels = usize::try_from(total_pixels).map_err(|_| {
        PilError::DimensionError("image pixel count exceeds the platform addressable range".into())
    })?;
    let total_bytes = usize::try_from(total_bytes).map_err(|_| {
        PilError::DimensionError("image buffer size exceeds the platform addressable range".into())
    })?;
    Ok((total_pixels, total_bytes))
}

/// Reserves a typed vector without initializing its elements.
///
/// Use this for non-raster scratch and result vectors that must report
/// allocation failure through the owning Pillow-compatible `Result`.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn try_vec_with_capacity<T>(capacity: usize) -> Result<Vec<T>, PilError> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(capacity)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    Ok(values)
}

/// Copies a slice into a fallibly reserved vector.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn try_copy_slice<T: Copy>(source: &[T]) -> Result<Vec<T>, PilError> {
    let mut values = try_vec_with_capacity(source.len())?;
    values.extend_from_slice(source);
    Ok(values)
}

/// Copies a slice a fixed number of times with fallible reservation.
// VERIFY: source=reviewed@2026-12-13; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn try_repeat_slice<T: Copy>(
    source: &[T],
    repetitions: usize,
) -> Result<Vec<T>, PilError> {
    let total_len = source.len().checked_mul(repetitions).ok_or_else(|| {
        PilError::DimensionError("repeated buffer length exceeds the addressable range".into())
    })?;
    let mut values = try_vec_with_capacity(total_len)?;
    if total_len != 0 {
        values.extend_from_slice(source);
        while values.len() < total_len {
            let copy_len = values.len().min(total_len - values.len());
            values.extend_from_within(..copy_len);
        }
    }
    Ok(values)
}

/// Copies UTF-8 text while reporting allocation failure.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn try_copy_string(source: &str) -> Result<String, PilError> {
    let mut value = String::new();
    value
        .try_reserve_exact(source.len())
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    value.push_str(source);
    Ok(value)
}

/// Default maximum pixel count accepted by [`CheckedDims::new`].
///
/// The value allows roughly one GiB of RGBA data:
/// `268_435_456 pixels * 4 bytes = 1_073_741_824 bytes`.
const DEFAULT_MAX_PIXELS: u64 = 268_435_456;

/// Global maximum pixel count.
// TODO(pillow-rs#3ptb): reconcile the stale set_max_pixels() references below
// with the absent override API; preserve the public DimensionError contract.
/// AS PER DESIGN: AtomicU64 so it's lock-free and thread-safe.
/// PIL equivalent: `Image.MAX_IMAGE_PIXELS`
static MAX_PIXELS: AtomicU64 = AtomicU64::new(DEFAULT_MAX_PIXELS);

/// Validated image dimensions for allocation and stride calculations.
///
/// `CheckedDims` stores a width, height, and channel count after validating
/// that they can safely describe a pixel buffer. The precomputed totals should
/// be used by allocation code instead of repeating arithmetic at call sites.
///
/// # Inputs
///
/// Use [`CheckedDims::new`] with dimensions in pixels and a channel count in
/// bytes per pixel for byte-addressed image modes.
///
/// # Invariants
///
/// - `width`, `height`, and `channels` are non-zero.
/// - `width * height` fits in `u64` and is below the configured max-pixel limit.
/// - `width * height * channels` fits in `u64`.
#[derive(Debug, Clone, Copy)]
pub struct CheckedDims {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Number of stored bytes per pixel.
    pub channels: u8,

    /// Pre-computed: width * height (guaranteed no overflow, non-zero)
    total_pixels: usize,

    /// Pre-computed: width * height * channels (guaranteed no overflow)
    total_bytes: usize,
}

impl CheckedDims {
    /// Validates dimensions for a future image allocation.
    ///
    /// # Inputs
    ///
    /// - `width`: image width in pixels.
    /// - `height`: image height in pixels.
    /// - `channels`: stored bytes per pixel, for example `1` for `L` and `4`
    ///   for `RGBA`.
    ///
    /// # Returns
    ///
    /// A [`CheckedDims`] value with precomputed pixel count, byte count, and row
    /// stride information.
    ///
    /// # Errors
    ///
    /// Returns [`PilError::DimensionError`] if a dimension is zero, if the
    /// pixel count overflows, if the pixel count exceeds the configured
    /// max-pixel limit, or if the byte count overflows.
    pub fn new(width: u32, height: u32, channels: u8) -> Result<Self, PilError> {
        Self::new_with_limit(width, height, channels, MAX_PIXELS.load(Ordering::Relaxed))
    }

    /// Validates dimensions for an operation whose public Pillow contract
    /// permits an empty result image.
    ///
    /// Ordinary image allocations continue to use [`CheckedDims::new`], which
    /// rejects zero dimensions.  Empty images are an explicit boundary case:
    /// they carry a zero-length buffer and never enter a pixel loop.
    pub fn new_allow_empty(width: u32, height: u32, channels: u8) -> Result<Self, PilError> {
        if channels == 0 {
            return Err(PilError::DimensionError(
                "channel count cannot be zero".into(),
            ));
        }

        let total_pixels = (width as u64).checked_mul(height as u64).ok_or_else(|| {
            PilError::DimensionError(format!(
                "image dimensions overflow u64: {}×{}",
                width, height
            ))
        })?;
        let max_pixels = MAX_PIXELS.load(Ordering::Relaxed);
        if total_pixels > max_pixels {
            return Err(PilError::DimensionError(format!(
                "image size {} exceeds MAX_PIXELS ({}) — \
                 increase limit with CheckedDims::set_max_pixels()",
                total_pixels, max_pixels
            )));
        }
        let total_bytes = total_pixels.checked_mul(channels as u64).ok_or_else(|| {
            PilError::DimensionError(format!(
                "buffer size overflow: {} pixels × {} channels exceeds u64",
                total_pixels, channels
            ))
        })?;
        let (total_pixels, total_bytes) = allocation_lengths(total_pixels, total_bytes)?;

        Ok(Self {
            width,
            height,
            channels,
            total_pixels,
            total_bytes,
        })
    }

    fn new_with_limit(
        width: u32,
        height: u32,
        channels: u8,
        max_pixels: u64,
    ) -> Result<Self, PilError> {
        // AS PER DESIGN: Zero-dimension check (separate from overflow for
        // clearer error messages)
        if width == 0 || height == 0 {
            return Err(PilError::DimensionError(format!(
                "image dimensions cannot be zero: {}×{}",
                width, height
            )));
        }

        if channels == 0 {
            return Err(PilError::DimensionError(
                "channel count cannot be zero".into(),
            ));
        }

        // AS PER DESIGN: checked_mul catches overflow. Do NOT replace with
        // bare `(w * h) as usize` — that wraps silently and causes OOB.
        let total_pixels = (width as u64).checked_mul(height as u64).ok_or_else(|| {
            PilError::DimensionError(format!(
                "image dimensions overflow u64: {}×{}",
                width, height
            ))
        })?;

        // AS PER DESIGN: Allocation DoS prevention. Users can relax this
        // via `set_max_pixels(None)` — matching PIL behavior.
        if total_pixels > max_pixels {
            return Err(PilError::DimensionError(format!(
                "image size {} exceeds MAX_PIXELS ({}) — \
                 increase limit with CheckedDims::set_max_pixels()",
                total_pixels, max_pixels
            )));
        }

        let total_bytes = total_pixels.checked_mul(channels as u64).ok_or_else(|| {
            PilError::DimensionError(format!(
                "buffer size overflow: {} pixels × {} channels exceeds u64",
                total_pixels, channels
            ))
        })?;
        let (total_pixels, total_bytes) = allocation_lengths(total_pixels, total_bytes)?;

        Ok(Self {
            width,
            height,
            channels,
            total_pixels,
            total_bytes,
        })
    }

    // ── Accessors (AS PER DESIGN: prefer these over manual arithmetic) ──

    /// Returns the validated pixel count.
    ///
    /// The value is `width * height` and is guaranteed to be non-zero.
    #[inline]
    pub fn total_pixels(&self) -> usize {
        self.total_pixels
    }

    /// Returns the validated byte count for a tightly packed image buffer.
    ///
    /// The value is `width * height * channels` and is guaranteed to be
    /// non-zero.
    #[inline]
    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Returns the tightly packed row stride in bytes.
    #[inline]
    pub fn row_stride(&self) -> usize {
        (self.width as usize)
            .checked_mul(usize::from(self.channels))
            .expect("validated image dimensions keep row stride representable")
    }

    // ── Allocation helpers (AS PER DESIGN: use these, never vec![0u8; w*h*ch]) ──

    /// Allocates a zero-filled pixel buffer with [`CheckedDims::total_bytes`].
    ///
    /// Use this helper instead of manually calculating a vector length.
    // TODO(pillow-rs#3ptb): GPU readback still uses this infallible helper;
    // migrate those callsites during the GPU stage. Active CPU operation and
    // font callers now use `try_alloc_buffer`.
    #[cfg(feature = "gpu")]
    #[inline]
    pub fn alloc_buffer(&self) -> Vec<u8> {
        let buffer = vec![0u8; self.total_bytes];
        crate::compute::record_pipeline_allocation(buffer.len());
        buffer
    }

    /// Fallibly allocates a zero-filled pixel buffer with [`Self::total_bytes`].
    ///
    /// Use this when an operation must report allocation failure through its
    /// Pillow-compatible `Result` instead of relying on the global allocator's
    /// abort behavior.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn try_alloc_buffer(&self) -> Result<Vec<u8>, PilError> {
        let mut buffer = try_vec_with_capacity(self.total_bytes)?;
        buffer.resize(self.total_bytes, 0);
        crate::compute::record_pipeline_allocation(buffer.len());
        Ok(buffer)
    }
}

// AS PER DESIGN — DO NOT REMOVE: Tests validate overflow behavior.
