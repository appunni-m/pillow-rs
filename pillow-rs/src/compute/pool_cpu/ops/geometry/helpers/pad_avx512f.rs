//! AVX-512F fill and row-copy kernels for native Pad samples.

#![allow(unsafe_code)] // PreparedPad validates the injected context before this shared leaf executes.

use crate::checked_dims::CheckedDims;
use crate::compute::registry::support::{OperationId, StrategyGuard, StrategySelection};
use crate::compute::{Architecture, Backend};
use crate::error::PilError;
use crate::raster::{ImageBuffer, Mode, Pixel};

const BLOCK_BYTES: usize = 64;
const MAX_PIXEL_BYTES: usize = 16;

/// Native scalar samples whose object bytes can be copied without normalization.
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
///
/// # Safety
/// Implementors must have no padding and must accept every possible bit pattern.
pub(crate) unsafe trait PadAvx512Sample: Copy {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    fn bytes(samples: &[Self]) -> Result<&[u8], PilError>;
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    fn bytes_mut(samples: &mut [Self]) -> Result<&mut [u8], PilError>;
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    fn uninit_bytes_mut(
        samples: &mut [std::mem::MaybeUninit<Self>],
    ) -> Result<&mut [std::mem::MaybeUninit<u8>], PilError>;
}

macro_rules! impl_pad_avx512_sample {
    ($sample:ty) => {
        // SAFETY: these primitive types have no padding, and every bit pattern is valid.
        unsafe impl PadAvx512Sample for $sample {
            // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            fn bytes(samples: &[Self]) -> Result<&[u8], PilError> {
                let length = samples
                    .len()
                    .checked_mul(std::mem::size_of::<Self>())
                    .ok_or_else(|| PilError::DimensionError("Pad sample bytes overflow".into()))?;
                // SAFETY: u8, u16, and f32 have no padding and every bit pattern is valid.
                Ok(unsafe { std::slice::from_raw_parts(samples.as_ptr().cast(), length) })
            }

            // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            fn bytes_mut(samples: &mut [Self]) -> Result<&mut [u8], PilError> {
                let length = samples
                    .len()
                    .checked_mul(std::mem::size_of::<Self>())
                    .ok_or_else(|| PilError::DimensionError("Pad sample bytes overflow".into()))?;
                // SAFETY: writes repeat complete primitive sample representations in native order.
                Ok(unsafe { std::slice::from_raw_parts_mut(samples.as_mut_ptr().cast(), length) })
            }

            // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            fn uninit_bytes_mut(
                samples: &mut [std::mem::MaybeUninit<Self>],
            ) -> Result<&mut [std::mem::MaybeUninit<u8>], PilError> {
                let length = samples
                    .len()
                    .checked_mul(std::mem::size_of::<Self>())
                    .ok_or_else(|| PilError::DimensionError("Pad sample bytes overflow".into()))?;
                // SAFETY: MaybeUninit<Self> has Self's layout, so its byte span is a valid
                // MaybeUninit<u8> slice even before any sample bytes have been initialized.
                Ok(unsafe { std::slice::from_raw_parts_mut(samples.as_mut_ptr().cast(), length) })
            }
        }
    };
}

impl_pad_avx512_sample!(u8);
impl_pad_avx512_sample!(u16);
impl_pad_avx512_sample!(f32);

/// Reuses Pad's checked clipping and output construction with AVX-512F kernels.
// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn pad<P, T>(
    image: &ImageBuffer<P, Vec<T>>,
    frame: super::pad_dimensions::PadFrame,
    fill: [T; 4],
    mode: Mode,
    selection: &StrategySelection,
) -> Result<(ImageBuffer<P, Vec<T>>, u64, u64), PilError>
where
    P: Pixel<Subpixel = T>,
    T: PadAvx512Sample,
{
    validate(image, frame, mode, selection)?;
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        // SAFETY: the fill closure initializes all slots with valid primitive representations;
        // its byte view is limited to those carriers, and output is separate from the source.
        return unsafe {
            super::pad_samples::pad_with_kernels(
                image,
                frame,
                fill,
                |output, pattern| {
                    let output = T::uninit_bytes_mut(output)?;
                    let pattern = T::bytes(pattern)?;
                    // SAFETY: the selected CPU strategy was admitted for AVX-512F; fill writes
                    // every byte of the output, including the scalar tail.
                    Ok(fill_avx512f(output, pattern))
                },
                |destination, source| {
                    let destination = T::bytes_mut(destination)?;
                    let source = T::bytes(source)?;
                    // SAFETY: the selected CPU strategy was admitted for AVX-512F.
                    Ok(copy_avx512f(destination, source))
                },
            )
        };
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        let _ = (image, frame, fill, mode, selection);
        Err(PilError::InternalError(
            "Pad AVX-512F strategy is unavailable on this target".into(),
        ))
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
fn validate<P, T>(
    image: &ImageBuffer<P, Vec<T>>,
    frame: super::pad_dimensions::PadFrame,
    mode: Mode,
    selection: &StrategySelection,
) -> Result<(), PilError>
where
    P: Pixel<Subpixel = T>,
    T: PadAvx512Sample,
{
    let channels = P::CHANNEL_COUNT;
    let sample_bytes = u8::try_from(std::mem::size_of::<T>())
        .map_err(|_| PilError::DimensionError("Pad sample size overflow".into()))?;
    let bytes_per_pixel = channels
        .checked_mul(sample_bytes)
        .filter(|bytes| usize::from(*bytes) <= MAX_PIXEL_BYTES)
        .ok_or_else(|| PilError::DimensionError("Pad pixel size overflow".into()))?;
    let source = CheckedDims::new(image.width(), image.height(), bytes_per_pixel)?;
    let output = CheckedDims::new_allow_empty(frame.width, frame.height, bytes_per_pixel)?;
    let implementation = selection.implementation;
    let guard = StrategyGuard::PadAvx512F {
        channels,
        sample_bytes,
    };
    if !(1..=4).contains(&channels)
        || !matches!(sample_bytes, 1 | 2 | 4)
        || !selection.selects_available_architecture(Architecture::Avx512F)
        || selection.requested_backend != Backend::Cpu
        || selection.requested_architecture != Architecture::Avx512F
        || implementation.backend != Backend::Cpu
        || implementation.operation != OperationId::Pad
        || implementation.mode != mode
        || implementation.architecture != Architecture::Avx512F
        || selection.guard != guard
        || source.total_bytes() / usize::from(sample_bytes) != image.as_raw().len()
        || output.total_bytes() < BLOCK_BYTES
    {
        return Err(PilError::InternalError(
            "Pad AVX-512F received an ineligible strategy request".into(),
        ));
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx512f")]
/// Fills every output byte with the repeating sample pattern.
///
/// # Safety
/// The current CPU must support AVX-512F; `pattern` must be nonempty and at most 16 bytes.
unsafe fn fill_avx512f(output: &mut [std::mem::MaybeUninit<u8>], pattern: &[u8]) -> (u64, u64) {
    #[cfg(target_arch = "x86")]
    use core::arch::x86 as arch;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64 as arch;

    let mut patterns = [[0_u8; BLOCK_BYTES]; MAX_PIXEL_BYTES];
    for (phase, block) in patterns.iter_mut().enumerate().take(pattern.len()) {
        for (index, lane) in block.iter_mut().enumerate() {
            *lane = pattern[(phase + index) % pattern.len()];
        }
    }
    let mut offset = 0;
    let mut phase = 0;
    while offset + BLOCK_BYTES <= output.len() {
        // SAFETY: each pattern block is initialized and output has one full block remaining.
        unsafe {
            let vector = arch::_mm512_loadu_si512(patterns[phase].as_ptr().cast());
            arch::_mm512_storeu_si512(output.as_mut_ptr().add(offset).cast(), vector);
        }
        offset += BLOCK_BYTES;
        phase = (phase + BLOCK_BYTES) % pattern.len();
    }
    for (index, lane) in output[offset..].iter_mut().enumerate() {
        lane.write(pattern[(offset + index) % pattern.len()]);
    }
    (
        (offset / BLOCK_BYTES) as u64,
        (output.len() - offset) as u64,
    )
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx512f")]
/// Copies the source prefix into a same-length output slice.
///
/// # Safety
/// The current CPU must support AVX-512F, and both slices must have the same length.
unsafe fn copy_avx512f(destination: &mut [u8], source: &[u8]) -> (u64, u64) {
    #[cfg(target_arch = "x86")]
    use core::arch::x86 as arch;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64 as arch;

    let mut offset = 0;
    while offset + BLOCK_BYTES <= source.len() {
        // SAFETY: caller supplies equal-length slices and each iteration stays within both.
        unsafe {
            let vector = arch::_mm512_loadu_si512(source.as_ptr().add(offset).cast());
            arch::_mm512_storeu_si512(destination.as_mut_ptr().add(offset).cast(), vector);
        }
        offset += BLOCK_BYTES;
    }
    destination[offset..].copy_from_slice(&source[offset..]);
    (
        (offset / BLOCK_BYTES) as u64,
        (source.len() - offset) as u64,
    )
}
