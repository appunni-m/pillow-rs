//! AVX-512F coordinate and bilinear arithmetic for byte, F32, and I32 Transform.

#![allow(unsafe_code)] // The prepared AVX-512F mode strategy guards this leaf.

use super::super::vector_affine_bilinear::AffineBilinearKernel;
use crate::compute::pool_cpu::ops::rotate::helpers::vector_interpolation::{
    self, LANES, RotateSample,
};
use crate::compute::{Architecture, registry::support::StrategySelection};
use crate::error::PilError;
use wide::f64x8;

#[cfg(target_arch = "x86")]
use std::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64 as arch;

// Keep construction private so safe trait methods cannot reach target-feature
// code without first checking the retained selection and captured host capability.
pub(crate) struct Avx512FKernel {
    _private: (),
}

impl Avx512FKernel {
    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(crate) fn affine_coordinates(
        &self,
        affine: [f64; 6],
        x_centers: [f64; LANES],
        y_center: f64,
    ) -> ([f64; LANES], [f64; LANES]) {
        // SAFETY: construction of this token verifies the selected AVX-512F strategy.
        unsafe { affine_coordinates(affine, x_centers, y_center) }
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(crate) fn interpolate_f32(
        &self,
        neighbors: [[f32; LANES]; 4],
        fx: [f64; LANES],
        fy: [f64; LANES],
    ) -> [f32; LANES] {
        // SAFETY: construction of this token verifies the selected AVX-512F strategy.
        unsafe { bilinear_f32_values(neighbors, fx, fy) }
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(crate) fn interpolate_f32_separate(
        &self,
        neighbors: [[f32; LANES]; 4],
        fx: [f64; LANES],
        fy: [f64; LANES],
    ) -> [f32; LANES] {
        // SAFETY: construction of this token verifies the selected AVX-512F strategy.
        unsafe { bilinear_f32_separate_values(neighbors, fx, fy) }
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(crate) fn projective_coordinates(
        &self,
        data: [f64; 8],
        x_centers: [f64; LANES],
        y_center: f64,
        quad: bool,
    ) -> ([f64; LANES], [f64; LANES]) {
        // SAFETY: construction of this token verifies the selected AVX-512F strategy.
        unsafe { projective_coordinates(data, x_centers, y_center, quad) }
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(crate) fn affine_coordinates_separate(
        &self,
        affine: [f64; 6],
        x_centers: [f64; LANES],
        y_center: f64,
    ) -> ([f64; LANES], [f64; LANES]) {
        // SAFETY: construction of this token verifies the selected AVX-512F strategy.
        unsafe { affine_coordinates_separate(affine, x_centers, y_center) }
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    pub(crate) fn interpolate_i32(
        &self,
        neighbors: [[i32; LANES]; 4],
        fx: [f64; LANES],
        fy: [f64; LANES],
    ) -> [i32; LANES] {
        // SAFETY: construction of this token verifies the selected AVX-512F strategy.
        unsafe { bilinear_i32_values(neighbors, fx, fy) }
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
pub(crate) fn checked_kernel(selection: &StrategySelection) -> Result<Avx512FKernel, PilError> {
    if selection.selects_available_architecture(Architecture::Avx512F) {
        Ok(Avx512FKernel { _private: () })
    } else {
        Err(PilError::InternalError(
            "AVX-512F Transform is unavailable on this CPU".into(),
        ))
    }
}

impl AffineBilinearKernel for Avx512FKernel {
    const PATH: &'static str = "avx512f";

    // VERIFY: source=reviewed@2027-01-02/transform-coordinate-policy; parity=pending; benchmark=pending
    fn sample_pixel(
        &self,
        affine: [f64; 6],
        width: usize,
        height: usize,
        x: usize,
        y: usize,
    ) -> RotateSample {
        vector_interpolation::sample_coordinates_with::<false>(affine, width, height, x, y)
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    fn sample_block(
        &self,
        affine: [f64; 6],
        source_width: usize,
        source_height: usize,
        x: usize,
        y: usize,
        count: usize,
    ) -> [RotateSample; LANES] {
        let x_centers = std::array::from_fn(|lane| (x + lane) as f64 + 0.5);
        let y_center = y as f64 + 0.5;
        // SAFETY: this kernel value can only be created by checked_kernel,
        // which verifies host AVX-512F support. The coordinate arrays contain
        // exactly eight initialized f64 lanes.
        let (source_x, source_y) = unsafe { affine_coordinates(affine, x_centers, y_center) };
        std::array::from_fn(|lane| {
            if lane < count {
                vector_interpolation::sample_coordinates_from_source(
                    source_x[lane],
                    source_y[lane],
                    source_width,
                    source_height,
                )
            } else {
                RotateSample::default()
            }
        })
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    fn interpolate(&self, neighbors: [f64x8; 4], fx: f64x8, fy: f64x8) -> [u8; LANES] {
        // SAFETY: this kernel value can only be created by checked_kernel,
        // which verifies host AVX-512F support.
        unsafe { bilinear_values(neighbors, fx, fy) }.map(|value| value as u8)
    }

    // VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    fn interpolate_unpremultiplied(
        &self,
        neighbors: [f64x8; 4],
        fx: f64x8,
        fy: f64x8,
        alpha: [u8; LANES],
    ) -> [u8; LANES] {
        // SAFETY: this kernel value can only be created by checked_kernel,
        // which verifies host AVX-512F support.
        let premultiplied = unsafe { bilinear_values(neighbors, fx, fy) }.map(|value| value as u8);
        let premultiplied_f64 = premultiplied.map(f64::from);
        let alpha_f64 = alpha.map(f64::from);
        // SAFETY: this kernel value can only be created by checked_kernel,
        // which verifies host AVX-512F support. Both input arrays contain
        // eight initialized f64 lanes.
        let restored = unsafe { unpremultiply_values(premultiplied_f64, alpha_f64) };
        std::array::from_fn(|lane| {
            if alpha[lane] == 0 {
                premultiplied[lane]
            } else {
                restored[lane] as u8
            }
        })
    }
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn affine_coordinates(
    affine: [f64; 6],
    x_centers: [f64; LANES],
    y_center: f64,
) -> ([f64; LANES], [f64; LANES]) {
    let [a, b, c, d, e, f] = affine;
    let mut source_x_values = [0.0; LANES];
    let mut source_y_values = [0.0; LANES];
    // SAFETY: this function is target-feature enabled, and x_centers plus both
    // output arrays contain eight initialized f64 elements.
    unsafe {
        let x = arch::_mm512_loadu_pd(x_centers.as_ptr());
        let y = arch::_mm512_set1_pd(y_center);
        let by = arch::_mm512_mul_pd(arch::_mm512_set1_pd(b), y);
        let ey = arch::_mm512_mul_pd(arch::_mm512_set1_pd(e), y);
        let source_x = arch::_mm512_add_pd(
            arch::_mm512_fmadd_pd(arch::_mm512_set1_pd(a), x, by),
            arch::_mm512_set1_pd(c),
        );
        let source_y = arch::_mm512_add_pd(
            arch::_mm512_fmadd_pd(arch::_mm512_set1_pd(d), x, ey),
            arch::_mm512_set1_pd(f),
        );
        arch::_mm512_storeu_pd(source_x_values.as_mut_ptr(), source_x);
        arch::_mm512_storeu_pd(source_y_values.as_mut_ptr(), source_y);
    }
    (source_x_values, source_y_values)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn affine_coordinates_separate(
    affine: [f64; 6],
    x_centers: [f64; LANES],
    y_center: f64,
) -> ([f64; LANES], [f64; LANES]) {
    let [a, b, c, d, e, f] = affine;
    let mut source_x_values = [0.0; LANES];
    let mut source_y_values = [0.0; LANES];
    // SAFETY: this target-feature function only reads and writes eight-lane
    // initialized arrays; each multiply and add remains a separate operation.
    unsafe {
        let x = arch::_mm512_loadu_pd(x_centers.as_ptr());
        let y = arch::_mm512_set1_pd(y_center);
        let ax = arch::_mm512_mul_pd(arch::_mm512_set1_pd(a), x);
        let by = arch::_mm512_mul_pd(arch::_mm512_set1_pd(b), y);
        let dx = arch::_mm512_mul_pd(arch::_mm512_set1_pd(d), x);
        let ey = arch::_mm512_mul_pd(arch::_mm512_set1_pd(e), y);
        let source_x = arch::_mm512_add_pd(arch::_mm512_add_pd(ax, by), arch::_mm512_set1_pd(c));
        let source_y = arch::_mm512_add_pd(arch::_mm512_add_pd(dx, ey), arch::_mm512_set1_pd(f));
        arch::_mm512_storeu_pd(source_x_values.as_mut_ptr(), source_x);
        arch::_mm512_storeu_pd(source_y_values.as_mut_ptr(), source_y);
    }
    (source_x_values, source_y_values)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn projective_coordinates(
    data: [f64; 8],
    x_centers: [f64; LANES],
    y_center: f64,
    quad: bool,
) -> ([f64; LANES], [f64; LANES]) {
    let mut source_x_values = [0.0; LANES];
    let mut source_y_values = [0.0; LANES];
    // SAFETY: this target-feature function only reads and writes initialized
    // eight-lane arrays and preserves the scalar x86 multiply/add grouping.
    unsafe {
        let x = arch::_mm512_loadu_pd(x_centers.as_ptr());
        let y = arch::_mm512_set1_pd(y_center);
        let source_x;
        let source_y;
        if quad {
            let sx_first = arch::_mm512_add_pd(
                arch::_mm512_mul_pd(arch::_mm512_set1_pd(data[1]), x),
                arch::_mm512_set1_pd(data[0]),
            );
            let sx_linear = arch::_mm512_add_pd(
                arch::_mm512_mul_pd(arch::_mm512_set1_pd(data[2]), y),
                sx_first,
            );
            let sx_product = arch::_mm512_mul_pd(arch::_mm512_set1_pd(data[3]), x);
            source_x = arch::_mm512_add_pd(arch::_mm512_mul_pd(sx_product, y), sx_linear);

            let sy_first = arch::_mm512_add_pd(
                arch::_mm512_mul_pd(arch::_mm512_set1_pd(data[5]), x),
                arch::_mm512_set1_pd(data[4]),
            );
            let sy_linear = arch::_mm512_add_pd(
                arch::_mm512_mul_pd(arch::_mm512_set1_pd(data[6]), y),
                sy_first,
            );
            let sy_product = arch::_mm512_mul_pd(arch::_mm512_set1_pd(data[7]), x);
            source_y = arch::_mm512_add_pd(arch::_mm512_mul_pd(sy_product, y), sy_linear);
        } else {
            let denominator_linear = arch::_mm512_add_pd(
                arch::_mm512_mul_pd(arch::_mm512_set1_pd(data[6]), x),
                arch::_mm512_mul_pd(arch::_mm512_set1_pd(data[7]), y),
            );
            let denominator = arch::_mm512_add_pd(denominator_linear, arch::_mm512_set1_pd(1.0));
            let sx_numerator = arch::_mm512_add_pd(
                arch::_mm512_add_pd(
                    arch::_mm512_mul_pd(arch::_mm512_set1_pd(data[0]), x),
                    arch::_mm512_mul_pd(arch::_mm512_set1_pd(data[1]), y),
                ),
                arch::_mm512_set1_pd(data[2]),
            );
            let sy_numerator = arch::_mm512_add_pd(
                arch::_mm512_add_pd(
                    arch::_mm512_mul_pd(arch::_mm512_set1_pd(data[3]), x),
                    arch::_mm512_mul_pd(arch::_mm512_set1_pd(data[4]), y),
                ),
                arch::_mm512_set1_pd(data[5]),
            );
            source_x = arch::_mm512_div_pd(sx_numerator, denominator);
            source_y = arch::_mm512_div_pd(sy_numerator, denominator);
        }
        arch::_mm512_storeu_pd(source_x_values.as_mut_ptr(), source_x);
        arch::_mm512_storeu_pd(source_y_values.as_mut_ptr(), source_y);
    }
    (source_x_values, source_y_values)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn bilinear_values(neighbors: [f64x8; 4], fx: f64x8, fy: f64x8) -> [f64; LANES] {
    let values = neighbors.map(f64x8::to_array);
    let fraction_x = fx.to_array();
    let fraction_y = fy.to_array();
    let mut output = [0.0; LANES];
    // SAFETY: this function is target-feature enabled, and every input and
    // output array contains exactly eight initialized f64 values.
    unsafe {
        let n0 = arch::_mm512_loadu_pd(values[0].as_ptr());
        let n1 = arch::_mm512_loadu_pd(values[1].as_ptr());
        let n2 = arch::_mm512_loadu_pd(values[2].as_ptr());
        let n3 = arch::_mm512_loadu_pd(values[3].as_ptr());
        let fraction_x = arch::_mm512_loadu_pd(fraction_x.as_ptr());
        let fraction_y = arch::_mm512_loadu_pd(fraction_y.as_ptr());
        let top = arch::_mm512_fmadd_pd(arch::_mm512_sub_pd(n1, n0), fraction_x, n0);
        let bottom = arch::_mm512_fmadd_pd(arch::_mm512_sub_pd(n3, n2), fraction_x, n2);
        let result = arch::_mm512_fmadd_pd(arch::_mm512_sub_pd(bottom, top), fraction_y, top);
        arch::_mm512_storeu_pd(output.as_mut_ptr(), result);
    }
    output
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn bilinear_f32_values(
    neighbors: [[f32; LANES]; 4],
    fx: [f64; LANES],
    fy: [f64; LANES],
) -> [f32; LANES] {
    let [left_top, right_top, left_bottom, right_bottom] = neighbors;
    let top_delta: [f64; LANES] =
        std::array::from_fn(|lane| f64::from(right_top[lane] - left_top[lane]));
    let bottom_delta: [f64; LANES] =
        std::array::from_fn(|lane| f64::from(right_bottom[lane] - left_bottom[lane]));
    let left_top = left_top.map(f64::from);
    let left_bottom = left_bottom.map(f64::from);
    let mut values = [0.0; LANES];
    // SAFETY: this function is target-feature enabled; every array contains
    // exactly eight initialized lanes and each store targets the local result.
    unsafe {
        let top = arch::_mm512_fmadd_pd(
            arch::_mm512_loadu_pd(top_delta.as_ptr()),
            arch::_mm512_loadu_pd(fx.as_ptr()),
            arch::_mm512_loadu_pd(left_top.as_ptr()),
        );
        let bottom = arch::_mm512_fmadd_pd(
            arch::_mm512_loadu_pd(bottom_delta.as_ptr()),
            arch::_mm512_loadu_pd(fx.as_ptr()),
            arch::_mm512_loadu_pd(left_bottom.as_ptr()),
        );
        let result = arch::_mm512_fmadd_pd(
            arch::_mm512_sub_pd(bottom, top),
            arch::_mm512_loadu_pd(fy.as_ptr()),
            top,
        );
        arch::_mm512_storeu_pd(values.as_mut_ptr(), result);
    }
    values.map(|value| value as f32)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn bilinear_f32_separate_values(
    neighbors: [[f32; LANES]; 4],
    fx: [f64; LANES],
    fy: [f64; LANES],
) -> [f32; LANES] {
    let [left_top, right_top, left_bottom, right_bottom] = neighbors;
    let top_delta: [f64; LANES] =
        std::array::from_fn(|lane| f64::from(right_top[lane] - left_top[lane]));
    let bottom_delta: [f64; LANES] =
        std::array::from_fn(|lane| f64::from(right_bottom[lane] - left_bottom[lane]));
    let left_top = left_top.map(f64::from);
    let left_bottom = left_bottom.map(f64::from);
    let mut values = [0.0; LANES];
    // SAFETY: all inputs and outputs contain eight initialized lanes; explicit
    // multiply and add instructions match the x86 projective F32 policy.
    unsafe {
        let top = arch::_mm512_add_pd(
            arch::_mm512_mul_pd(
                arch::_mm512_loadu_pd(top_delta.as_ptr()),
                arch::_mm512_loadu_pd(fx.as_ptr()),
            ),
            arch::_mm512_loadu_pd(left_top.as_ptr()),
        );
        let bottom = arch::_mm512_add_pd(
            arch::_mm512_mul_pd(
                arch::_mm512_loadu_pd(bottom_delta.as_ptr()),
                arch::_mm512_loadu_pd(fx.as_ptr()),
            ),
            arch::_mm512_loadu_pd(left_bottom.as_ptr()),
        );
        let vertical_delta = arch::_mm512_sub_pd(bottom, top);
        let result = arch::_mm512_add_pd(
            arch::_mm512_mul_pd(vertical_delta, arch::_mm512_loadu_pd(fy.as_ptr())),
            top,
        );
        arch::_mm512_storeu_pd(values.as_mut_ptr(), result);
    }
    values.map(|value| value as f32)
}

// VERIFY: source=reviewed@2027-01-02/transform-i32-conversion; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn bilinear_i32_values(
    neighbors: [[i32; LANES]; 4],
    fx: [f64; LANES],
    fy: [f64; LANES],
) -> [i32; LANES] {
    let [left_top, right_top, left_bottom, right_bottom] = neighbors;
    let top_delta: [f64; LANES] =
        std::array::from_fn(|lane| f64::from(right_top[lane].wrapping_sub(left_top[lane])));
    let bottom_delta: [f64; LANES] =
        std::array::from_fn(|lane| f64::from(right_bottom[lane].wrapping_sub(left_bottom[lane])));
    let left_top = left_top.map(f64::from);
    let left_bottom = left_bottom.map(f64::from);
    let mut values = [0.0; LANES];
    // SAFETY: this target-feature function reads and writes initialized
    // eight-lane arrays. Separate multiply/add instructions preserve I-mode
    // interpolation order; wrapping subtraction happened before widening.
    unsafe {
        let fraction_x = arch::_mm512_loadu_pd(fx.as_ptr());
        let fraction_y = arch::_mm512_loadu_pd(fy.as_ptr());
        let top = arch::_mm512_add_pd(
            arch::_mm512_mul_pd(arch::_mm512_loadu_pd(top_delta.as_ptr()), fraction_x),
            arch::_mm512_loadu_pd(left_top.as_ptr()),
        );
        let bottom = arch::_mm512_add_pd(
            arch::_mm512_mul_pd(arch::_mm512_loadu_pd(bottom_delta.as_ptr()), fraction_x),
            arch::_mm512_loadu_pd(left_bottom.as_ptr()),
        );
        let vertical_delta = arch::_mm512_sub_pd(bottom, top);
        let result = arch::_mm512_add_pd(arch::_mm512_mul_pd(vertical_delta, fraction_y), top);
        arch::_mm512_storeu_pd(values.as_mut_ptr(), result);
    }
    use crate::compute::pool_cpu::ops::transform::helpers::arithmetic::{
        Arithmetic, X86Arithmetic,
    };
    values.map(|value| X86Arithmetic.i32_from_f64(value))
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
#[target_feature(enable = "avx512f")]
unsafe fn unpremultiply_values(premultiplied: [f64; LANES], alpha: [f64; LANES]) -> [f64; LANES] {
    let mut output = [0.0; LANES];
    // SAFETY: this function is target-feature enabled, and both input and the
    // output arrays contain eight initialized f64 values.
    unsafe {
        let values = arch::_mm512_loadu_pd(premultiplied.as_ptr());
        let alpha = arch::_mm512_loadu_pd(alpha.as_ptr());
        let divisor = arch::_mm512_max_pd(alpha, arch::_mm512_set1_pd(1.0));
        let numerator = arch::_mm512_mul_pd(values, arch::_mm512_set1_pd(255.0));
        let result = arch::_mm512_div_pd(numerator, divisor);
        arch::_mm512_storeu_pd(output.as_mut_ptr(), result);
    }
    output
}
