//! AVX-512F strategy for exact L-mode Mandelbrot output.

#![allow(unsafe_code)] // The selected AVX-512F strategy owns these instructions.

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::compute::Architecture;
use crate::compute::pool_cpu::ops::effects::helpers::generator::GeneratedImage;
use crate::compute::registry::support::StrategySelection;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::compute::registry::support::{Backend, OperationId, StrategyGuard};
use crate::error::PilError;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::checked_dims::CheckedDims;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::compute::pool_cpu::ops::effects::luma8::helpers::mandelbrot;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::raster::{DynamicImage, GrayImage};

#[cfg(target_arch = "x86")]
use core::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as arch;

// VERIFY: source=reviewed@2027-01-02/mandelbrot-avx512-grid; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) fn execute(
    size: (u32, u32),
    extent: (f64, f64, f64, f64),
    quality: i32,
    selection: StrategySelection,
) -> Result<GeneratedImage, PilError> {
    validate_selection(&selection)?;
    let (width, height) = size;
    let (x0, y0, x1, y1) = extent;
    let dx = x1 - x0;
    let dy = y1 - y0;
    // Match Pillow's one-pixel-axis arithmetic, which yields NaN coordinates.
    let dr = dx / (width - 1) as f64;
    let di = dy / (height - 1) as f64;
    let margin = mandelbrot::membership_margin(quality);
    let mut pixels = CheckedDims::new(width, height, 1)?.try_alloc_buffer()?;
    let vector_width = width as usize / 8 * 8;
    let mut vector_blocks = 0u64;
    let mut scalar_tail = 0u64;

    for y in 0..height as usize {
        let row = &mut pixels[y * width as usize..(y + 1) * width as usize];
        let ci = mandelbrot::coordinate(y, di, y0);
        vector_blocks = vector_blocks.saturating_add(process_row_vectors(
            row,
            vector_width,
            dr,
            x0,
            ci,
            margin,
            quality,
        ));
        for x in vector_width..width as usize {
            let cr = mandelbrot::coordinate(x, dr, x0);
            row[x] = if mandelbrot::known_interior(cr, ci, margin) {
                0
            } else {
                mandelbrot::pixel_value(cr, ci, quality)
            };
            scalar_tail = scalar_tail.saturating_add(1);
        }
    }

    crate::compute::record_pipeline_operation_path("avx512f");
    crate::compute::record_pipeline_operation_vector_blocks(vector_blocks);
    crate::compute::record_pipeline_operation_scalar_tail(scalar_tail);
    let image = GrayImage::from_raw(width, height, pixels)
        .ok_or_else(|| PilError::InternalError("AVX-512F Mandelbrot shape mismatch".into()))?;
    Ok(GeneratedImage {
        image: DynamicImage::ImageLuma8(image),
        vector_blocks,
        scalar_tail,
    })
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn validate_selection(selection: &StrategySelection) -> Result<(), PilError> {
    let implementation = selection.implementation;
    if selection.requested_backend == Backend::Cpu
        && selection.requested_architecture == Architecture::Avx512F
        && implementation.backend == Backend::Cpu
        && implementation.operation == OperationId::EffectMandelbrot
        && implementation.mode == crate::raster::Mode::ImageLuma8
        && implementation.architecture == Architecture::Avx512F
        && selection.guard == StrategyGuard::EffectMandelbrotVector
        && selection.selects_available_architecture(Architecture::Avx512F)
    {
        Ok(())
    } else {
        Err(PilError::InternalError(
            "Mandelbrot received an ineligible AVX-512F strategy selection".into(),
        ))
    }
}

// VERIFY: source=reviewed@2027-01-02/mandelbrot-avx512-block-grid; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn process_row_vectors(
    row: &mut [u8],
    vector_width: usize,
    dr: f64,
    x0: f64,
    ci: f64,
    margin: f64,
    quality: i32,
) -> u64 {
    let mut blocks = 0u64;
    for x_start in (0..vector_width).step_by(8) {
        let mut real = [0.0; 8];
        let mut active = [false; 8];
        let mut active_count = 0usize;
        for lane in 0..8 {
            let x = x_start + lane;
            let cr = mandelbrot::coordinate(x, dr, x0);
            real[lane] = cr;
            if mandelbrot::known_interior(cr, ci, margin) {
                row[x] = 0;
            } else {
                active[lane] = true;
                active_count += 1;
            }
        }
        if active_count != 0 {
            // SAFETY: strategy selection requires a host with AVX-512F.
            blocks = blocks.saturating_add(unsafe {
                process_block(row, x_start, &real, ci, quality, &mut active, active_count)
            });
        }
    }
    blocks
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx512f")]
unsafe fn process_block(
    row: &mut [u8],
    x_start: usize,
    real: &[f64; 8],
    ci: f64,
    quality: i32,
    active: &mut [bool; 8],
    mut active_count: usize,
) -> u64 {
    let mut magnitudes = [0.0; 8];
    // SAFETY: all vector addresses point to initialized eight-element arrays.
    let real_vector = unsafe { arch::_mm512_loadu_pd(real.as_ptr()) };
    let ci_vector = arch::_mm512_set1_pd(ci);
    let twice = arch::_mm512_set1_pd(2.0);
    let zero = arch::_mm512_setzero_pd();
    let mut zx = zero;
    let mut zy = zero;
    let mut zx2 = zero;
    let mut zy2 = zero;
    let mut iteration = 1i32;
    let mut vector_blocks = 0u64;

    loop {
        // Keep each operation separate and in Pillow's scalar order.
        let doubled_x = arch::_mm512_mul_pd(twice, zx);
        zy = arch::_mm512_add_pd(arch::_mm512_mul_pd(doubled_x, zy), ci_vector);
        zx = arch::_mm512_add_pd(arch::_mm512_sub_pd(zx2, zy2), real_vector);
        zx2 = arch::_mm512_mul_pd(zx, zx);
        zy2 = arch::_mm512_mul_pd(zy, zy);
        let magnitude = arch::_mm512_add_pd(zx2, zy2);
        // SAFETY: the destination is a local eight-element array.
        unsafe { arch::_mm512_storeu_pd(magnitudes.as_mut_ptr(), magnitude) };
        for lane in 0..8 {
            if active[lane] && magnitudes[lane] > 100.0 {
                row[x_start + lane] = (iteration * 255 / quality) as u8;
                active[lane] = false;
                active_count -= 1;
            }
        }
        vector_blocks = vector_blocks.saturating_add(1);
        if active_count == 0 {
            break;
        }
        if iteration > quality {
            for (lane, lane_active) in active.iter().enumerate() {
                if *lane_active {
                    row[x_start + lane] = 0;
                }
            }
            break;
        }
        iteration += 1;
    }
    vector_blocks
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
pub(crate) fn execute(
    _size: (u32, u32),
    _extent: (f64, f64, f64, f64),
    _quality: i32,
    _selection: StrategySelection,
) -> Result<GeneratedImage, PilError> {
    Err(PilError::InternalError(
        "AVX-512F Mandelbrot strategy is unavailable on this architecture".into(),
    ))
}
