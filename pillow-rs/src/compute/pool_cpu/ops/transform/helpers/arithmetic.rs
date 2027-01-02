//! Compile-time floating-point policies used by Transform scalar kernels.

/// Operations whose exact order is part of Transform's target parity contract.
pub(crate) trait Arithmetic: Copy {
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    #[inline(always)]
    fn f32_add(&self, left: f32, right: f32) -> f32 {
        left + right
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f32_sub(&self, left: f32, right: f32) -> f32 {
        left - right
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f32_mul_add(&self, left: f32, right: f32, addend: f32) -> f32 {
        left.mul_add(right, addend)
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f64_from_f32(&self, value: f32) -> f64 {
        f64::from(value)
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f32_from_f64(&self, value: f64) -> f32 {
        value as f32
    }

    // VERIFY: source=reviewed@2027-01-02/transform-i32-conversion; parity=pending; benchmark=pending
    #[inline(always)]
    fn i32_from_f64(&self, value: f64) -> i32 {
        value as i32
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f64_neg(&self, value: f64) -> f64 {
        -value
    }

    // VERIFY: source=reviewed@2027-01-01/x86-cubic-coefficients; parity=pending; benchmark=pending
    #[inline(always)]
    fn cubic_vertical_leading(&self, first: f64, second: f64) -> f64 {
        self.f64_add(self.f64_neg(first), second)
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f64_sub(&self, left: f64, right: f64) -> f64 {
        left - right
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f64_add(&self, left: f64, right: f64) -> f64 {
        left + right
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f64_mul_add(&self, left: f64, right: f64, addend: f64) -> f64 {
        left.mul_add(right, addend)
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn geometry_madd(&self, left: f64, right: f64, addend: f64) -> f64 {
        left.mul_add(right, addend)
    }

    // VERIFY: source=reviewed@2027-01-02/transform-scalar-geometry; parity=pending; benchmark=pending
    #[inline(always)]
    fn nearest_coordinate(&self, value: f64) -> i64 {
        super::affine::nearest_sample_coordinate_with_policy::<false>(value)
    }
}

/// Portable fused scalar arithmetic for targets without a named baseline.
#[derive(Clone, Copy, Default)]
pub(crate) struct PortableArithmetic;

impl Arithmetic for PortableArithmetic {}

/// x86 scalar arithmetic preserves separate multiply and add for Geometry.c.
#[derive(Clone, Copy, Default)]
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) struct X86Arithmetic;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
impl Arithmetic for X86Arithmetic {
    // Geometry.c's x86 float-to-int instruction returns INT_MIN for invalid
    // conversions, including NaN. Rust's saturating cast returns zero for NaN.
    // VERIFY: source=reviewed@2027-01-02/transform-i32-conversion; parity=pending; benchmark=pending
    #[inline(always)]
    fn i32_from_f64(&self, value: f64) -> i32 {
        if (-2147483648.0..2147483648.0).contains(&value) {
            value as i32
        } else {
            i32::MIN
        }
    }

    // Geometry.c's x86 build starts the fourth coefficient with second - first.
    // VERIFY: source=reviewed@2027-01-01/x86-cubic-coefficients; parity=pending; benchmark=pending
    #[inline(always)]
    fn cubic_vertical_leading(&self, first: f64, second: f64) -> f64 {
        self.f64_sub(second, first)
    }

    // VERIFY: source=reviewed@2027-01-01/x86-transform-nan; parity=pending; benchmark=pending
    #[inline(always)]
    fn f32_add(&self, left: f32, right: f32) -> f32 {
        if left.is_nan() {
            return f32::from_bits(left.to_bits() | 0x0040_0000);
        }
        if right.is_nan() {
            return f32::from_bits(right.to_bits() | 0x0040_0000);
        }
        if left.is_infinite() && right.is_infinite() && left != right {
            return f32::from_bits(0xffc0_0000);
        }
        left + right
    }

    // VERIFY: source=reviewed@2027-01-01/x86-transform-nan; parity=pending; benchmark=pending
    #[inline(always)]
    fn f32_sub(&self, left: f32, right: f32) -> f32 {
        if left.is_nan() {
            return f32::from_bits(left.to_bits() | 0x0040_0000);
        }
        if right.is_nan() {
            return f32::from_bits(right.to_bits() | 0x0040_0000);
        }
        if left.is_infinite() && left == right {
            return f32::from_bits(0xffc0_0000);
        }
        left - right
    }

    // VERIFY: source=reviewed@2027-01-01/x86-transform-nan; parity=pending; benchmark=pending
    #[inline(always)]
    fn f32_mul_add(&self, left: f32, right: f32, addend: f32) -> f32 {
        self.f32_add(left * right, addend)
    }

    // VERIFY: source=reviewed@2027-01-01/x86-transform-nan; parity=pending; benchmark=pending
    #[inline(always)]
    fn f64_from_f32(&self, value: f32) -> f64 {
        if !value.is_nan() {
            return f64::from(value);
        }
        let bits = value.to_bits();
        let payload = u64::from((bits & 0x007f_ffff) | (1 << 22)) << 29;
        let sign = u64::from(bits & 0x8000_0000) << 32;
        f64::from_bits(sign | 0x7ff0_0000_0000_0000 | payload)
    }

    // VERIFY: source=reviewed@2027-01-01/x86-transform-nan; parity=pending; benchmark=pending
    #[inline(always)]
    fn f32_from_f64(&self, value: f64) -> f32 {
        if !value.is_nan() {
            return value as f32;
        }
        let bits = value.to_bits();
        let payload = ((bits & 0x000f_ffff_ffff_ffff) >> 29) as u32 | (1 << 22);
        let sign = ((bits >> 32) as u32) & 0x8000_0000;
        f32::from_bits(sign | 0x7f80_0000 | payload)
    }

    // VERIFY: source=reviewed@2027-01-01/x86-transform-nan; parity=pending; benchmark=pending
    #[inline(always)]
    fn f64_sub(&self, left: f64, right: f64) -> f64 {
        if left.is_nan() {
            return left;
        }
        if right.is_nan() {
            return right;
        }
        if left.is_infinite() && left == right {
            return f64::from_bits(0xfff8_0000_0000_0000);
        }
        left - right
    }

    // VERIFY: source=reviewed@2027-01-01/x86-transform-nan; parity=pending; benchmark=pending
    #[inline(always)]
    fn f64_add(&self, left: f64, right: f64) -> f64 {
        if left.is_nan() {
            return left;
        }
        if right.is_nan() {
            return right;
        }
        if left.is_infinite() && right.is_infinite() && left != right {
            return f64::from_bits(0xfff8_0000_0000_0000);
        }
        left + right
    }

    // VERIFY: source=reviewed@2027-01-01/x86-transform-nan; parity=pending; benchmark=pending
    #[inline(always)]
    fn f64_mul_add(&self, left: f64, right: f64, addend: f64) -> f64 {
        self.f64_add(left * right, addend)
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn geometry_madd(&self, left: f64, right: f64, addend: f64) -> f64 {
        left * right + addend
    }

    // VERIFY: source=reviewed@2027-01-02/transform-scalar-geometry; parity=pending; benchmark=pending
    #[inline(always)]
    fn nearest_coordinate(&self, value: f64) -> i64 {
        super::affine::nearest_sample_coordinate_with_policy::<true>(value)
    }
}

/// AArch64 scalar arithmetic uses fused operations for Geometry.c.
#[derive(Clone, Copy, Default)]
#[cfg(target_arch = "aarch64")]
pub(crate) struct Aarch64Arithmetic;

#[cfg(target_arch = "aarch64")]
impl Arithmetic for Aarch64Arithmetic {}

/// Wasm32 preserves the oracle's NaN payload and exceptional-operation order.
#[derive(Clone, Copy, Default)]
#[cfg(target_arch = "wasm32")]
pub(crate) struct Wasm32Arithmetic;

#[cfg(target_arch = "wasm32")]
impl Arithmetic for Wasm32Arithmetic {
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    #[inline(always)]
    fn f32_add(&self, left: f32, right: f32) -> f32 {
        if left.is_nan() {
            return quiet_f32_nan(left);
        }
        if right.is_nan() {
            return quiet_f32_nan(right);
        }
        if opposite_infinite_f32(left, right) {
            return f32::from_bits(0x7fc0_0000);
        }
        left + right
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f32_sub(&self, left: f32, right: f32) -> f32 {
        if left.is_nan() {
            return quiet_f32_nan(left);
        }
        if right.is_nan() {
            return quiet_f32_nan(right);
        }
        if opposite_infinite_f32(left, right) {
            return f32::from_bits(0x7fc0_0000);
        }
        left - right
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f32_mul_add(&self, left: f32, right: f32, addend: f32) -> f32 {
        if addend.is_nan() {
            return quiet_f32_nan(addend);
        }
        if left.is_nan() {
            return quiet_f32_nan(left);
        }
        if right.is_nan() {
            return quiet_f32_nan(right);
        }
        if (left == 0.0 && right.is_infinite()) || (left.is_infinite() && right == 0.0) {
            return f32::from_bits(0x7fc0_0000);
        }
        if left.is_infinite()
            && right.is_finite()
            && addend.is_infinite()
            && (left.is_sign_positive() == right.is_sign_positive()) != addend.is_sign_positive()
        {
            return f32::from_bits(0x7fc0_0000);
        }
        left.mul_add(right, addend)
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f64_from_f32(&self, value: f32) -> f64 {
        if !value.is_nan() {
            return f64::from(value);
        }
        let bits = value.to_bits();
        let payload = u64::from((bits & 0x007f_ffff) | (1 << 22)) << 29;
        let sign = u64::from(bits & 0x8000_0000) << 32;
        f64::from_bits(sign | 0x7ff0_0000_0000_0000 | payload)
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f32_from_f64(&self, value: f64) -> f32 {
        if !value.is_nan() {
            return value as f32;
        }
        let bits = value.to_bits();
        let payload = ((bits & 0x000f_ffff_ffff_ffff) >> 29) as u32 | (1 << 22);
        let sign = ((bits >> 32) as u32) & 0x8000_0000;
        f32::from_bits(sign | 0x7f80_0000 | payload)
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f64_neg(&self, value: f64) -> f64 {
        if value.is_nan() { value } else { -value }
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f64_sub(&self, left: f64, right: f64) -> f64 {
        if left.is_nan() {
            return left;
        }
        if right.is_nan() {
            return right;
        }
        if opposite_infinite_f64(left, right) {
            return f64::from_bits(0x7ff8_0000_0000_0000);
        }
        left - right
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f64_add(&self, left: f64, right: f64) -> f64 {
        if left.is_nan() {
            return left;
        }
        if right.is_nan() {
            return right;
        }
        if opposite_infinite_f64(left, right) {
            return f64::from_bits(0x7ff8_0000_0000_0000);
        }
        left + right
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn f64_mul_add(&self, left: f64, right: f64, addend: f64) -> f64 {
        if addend.is_nan() {
            return addend;
        }
        if left.is_nan() {
            return left;
        }
        if right.is_nan() {
            return right;
        }
        if (left == 0.0 && right.is_infinite()) || (left.is_infinite() && right == 0.0) {
            return f64::from_bits(0x7ff8_0000_0000_0000);
        }
        let product = left * right;
        if product.is_infinite()
            && addend.is_infinite()
            && product.is_sign_positive() != addend.is_sign_positive()
        {
            return f64::from_bits(0x7ff8_0000_0000_0000);
        }
        left.mul_add(right, addend)
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

    #[inline(always)]
    fn geometry_madd(&self, left: f64, right: f64, addend: f64) -> f64 {
        left.mul_add(right, addend)
    }
}
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

#[inline(always)]
#[cfg(target_arch = "wasm32")]
fn quiet_f32_nan(value: f32) -> f32 {
    f32::from_bits(value.to_bits() | (1 << 22))
}
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

#[inline(always)]
#[cfg(target_arch = "wasm32")]
fn opposite_infinite_f32(left: f32, right: f32) -> bool {
    left.is_infinite() && right.is_infinite() && left.is_sign_positive() != right.is_sign_positive()
}
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending

#[inline(always)]
#[cfg(target_arch = "wasm32")]
fn opposite_infinite_f64(left: f64, right: f64) -> bool {
    left.is_infinite() && right.is_infinite() && left.is_sign_positive() != right.is_sign_positive()
}

/// Arithmetic used by the scalar byte Transform fallback on this target.
/// Named architecture strategies can select their own arithmetic independently.
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) type ScalarGeometry = X86Arithmetic;
#[cfg(target_arch = "aarch64")]
pub(crate) type ScalarGeometry = Aarch64Arithmetic;
#[cfg(target_arch = "wasm32")]
pub(crate) type ScalarGeometry = Wasm32Arithmetic;
#[cfg(not(any(
    target_arch = "x86",
    target_arch = "x86_64",
    target_arch = "aarch64",
    target_arch = "wasm32"
)))]
pub(crate) type ScalarGeometry = PortableArithmetic;
