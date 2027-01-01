//! Exact arbitrary-width integer support for precomputed ImageStat inputs.

use num_bigint::{BigInt, BigUint, Sign};

use crate::error::PilError;

use super::result::{StatResult, StatValue};

/// An arbitrary-width integer carried across the Python ImageStat boundary.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatInteger(BigInt);

/// Sum native nonnegative bins without allocating an intermediate histogram.
/// Return `None` if the reader encounters a value requiring the general path.
#[doc(hidden)]
// VERIFY: source=reviewed@2027-01-02/stat-count-reader; parity=pending; benchmark=pending
pub fn stat_count_nonnegative_by(
    length: usize,
    mut read: impl FnMut(usize) -> Option<u64>,
) -> Option<StatValue> {
    let mut small = Vec::new();
    let mut big: Option<Vec<StatInteger>> = None;
    for start in (0..length).step_by(256) {
        let mut total = 0i128;
        for index in start..length.min(start.saturating_add(256)) {
            total += i128::from(read(index)?);
        }
        if let Some(values) = &mut big {
            values.push(StatInteger::from_i128(total));
        } else if let Ok(value) = i64::try_from(total) {
            small.push(value);
        } else {
            let mut values = small
                .drain(..)
                .map(|value| StatInteger::from_i128(i128::from(value)))
                .collect::<Vec<_>>();
            values.push(StatInteger::from_i128(total));
            big = Some(values);
        }
    }
    Some(big.map_or(StatValue::IntList(small), StatValue::BigIntList))
}

impl StatInteger {
    /// Parses a signed hexadecimal integer for lossless Python integer input.
    // VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
    #[doc(hidden)]
    pub fn from_hex(value: &str) -> Option<Self> {
        BigInt::parse_bytes(value.as_bytes(), 16).map(Self)
    }

    /// Returns a signed hexadecimal spelling for lossless Python conversion.
    // VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
    #[doc(hidden)]
    #[must_use]
    pub fn to_hex(&self) -> String {
        self.0.to_str_radix(16)
    }

    /// Returns a signed decimal spelling suitable for JavaScript `BigInt`.
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    #[doc(hidden)]
    #[must_use]
    pub fn to_decimal(&self) -> String {
        self.0.to_str_radix(10)
    }

    // VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
    pub(crate) fn from_bigint(value: BigInt) -> Self {
        Self(value)
    }

    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    pub(crate) fn from_i128(value: i128) -> Self {
        Self(BigInt::from(value))
    }

    // VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
    pub(crate) const fn as_bigint(&self) -> &BigInt {
        &self.0
    }
}

/// Converts an integer ratio using Python's correctly rounded true division.
// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
pub(crate) fn integer_ratio_to_f64(
    numerator: &BigInt,
    denominator: &BigInt,
) -> Result<f64, PilError> {
    if denominator.sign() == Sign::NoSign {
        return Err(PilError::ZeroDivisionError("division by zero".into()));
    }
    let negative = (numerator.sign() == Sign::Minus) ^ (denominator.sign() == Sign::Minus);
    let sign_bit = if negative { 1_u64 << 63 } else { 0 };
    let numerator = numerator.magnitude();
    let denominator = denominator.magnitude();
    if numerator.bits() == 0 {
        return Ok(f64::from_bits(sign_bit));
    }

    let mut exponent = i128::from(numerator.bits()) - i128::from(denominator.bits());
    if exponent > 1024 {
        return Err(integer_ratio_overflow());
    }
    if exponent < -1075 {
        return Ok(f64::from_bits(sign_bit));
    }
    let below_power = if exponent >= 0 {
        let shift = usize::try_from(exponent)
            .map_err(|_| PilError::InternalError("integer ratio shift overflowed".into()))?;
        numerator < &(denominator << shift)
    } else {
        let shift = usize::try_from(-exponent)
            .map_err(|_| PilError::InternalError("integer ratio shift overflowed".into()))?;
        (numerator << shift) < *denominator
    };
    if below_power {
        exponent -= 1;
    }
    if exponent > 1023 {
        return Err(integer_ratio_overflow());
    }
    if exponent < -1075 {
        return Ok(f64::from_bits(sign_bit));
    }

    let normal = exponent >= -1022;
    let shift = if normal { 52 - exponent } else { 1074 };
    let (scaled_numerator, scaled_denominator) = if shift >= 0 {
        let shift = usize::try_from(shift)
            .map_err(|_| PilError::InternalError("integer ratio shift overflowed".into()))?;
        (numerator << shift, denominator.clone())
    } else {
        let shift = usize::try_from(-shift)
            .map_err(|_| PilError::InternalError("integer ratio shift overflowed".into()))?;
        (numerator.clone(), denominator << shift)
    };
    let mut significand = &scaled_numerator / &scaled_denominator;
    let remainder = &scaled_numerator % &scaled_denominator;
    let complement = &scaled_denominator - &remainder;
    let odd = (&significand % 2_u8) != BigUint::from(0_u8);
    if remainder > complement || (remainder == complement && odd) {
        significand += 1_u8;
    }

    if normal && significand == BigUint::from(1_u64 << 53) {
        significand >>= 1_usize;
        exponent += 1;
        if exponent > 1023 {
            return Err(integer_ratio_overflow());
        }
    }
    let digits = significand.to_u64_digits();
    let significand = digits.first().copied().unwrap_or(0);
    let payload = if normal {
        let exponent_bits = u64::try_from(exponent + 1023)
            .map_err(|_| PilError::InternalError("integer ratio exponent was invalid".into()))?;
        (exponent_bits << 52) | significand.saturating_sub(1_u64 << 52)
    } else {
        significand
    };
    Ok(f64::from_bits(sign_bit | payload))
}

/// Converts an integer to `f64`, raising Python's overflow fault if needed.
// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
pub(crate) fn integer_to_f64(value: &BigInt) -> Result<f64, PilError> {
    integer_ratio_to_f64(value, &BigInt::from(1_u8))
}

/// Computes Python's floor division by two for signed integers.
// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
pub(crate) fn integer_floor_divide_by_two(value: &BigInt) -> BigInt {
    let divisor = BigInt::from(2_u8);
    let quotient = value / &divisor;
    let remainder = value % divisor;
    if value.sign() == Sign::Minus && remainder != BigInt::from(0_u8) {
        quotient - 1_u8
    } else {
        quotient
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn integer_ratio_overflow() -> PilError {
    PilError::OverflowError("integer division result too large for a float".into())
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub(super) fn stat_from_big_integer_histogram(
    data: &[StatInteger],
) -> Result<StatResult, PilError> {
    let mut counts = Vec::new();
    let mut sums = Vec::new();
    let mut sums_squared = Vec::new();
    let mut means = Vec::new();
    let mut medians = Vec::new();
    let mut rms_values = Vec::new();
    let mut variances = Vec::new();
    let mut standard_deviations = Vec::new();
    let mut extrema = Vec::new();

    for histogram in data.chunks_exact(256) {
        let (count, sum, sum2, median, minimum, maximum) = big_integer_histogram_moments(histogram);
        let (mean, rms, variance, standard_deviation) =
            big_integer_histogram_derived_values(&count, &sum, &sum2)?;
        counts.push(StatInteger::from_bigint(count));
        sums.push(StatInteger::from_bigint(sum));
        sums_squared.push(StatInteger::from_bigint(sum2));
        means.push(mean);
        medians.push(median as i64);
        rms_values.push(rms);
        variances.push(variance);
        standard_deviations.push(standard_deviation);
        extrema.push((minimum as i64, maximum as i64));
    }

    Ok(StatResult {
        count: StatValue::BigIntList(counts),
        sum: StatValue::BigIntList(sums),
        sum2: StatValue::BigIntList(sums_squared),
        mean: StatValue::FloatList(means),
        median: StatValue::IntList(medians),
        rms: StatValue::FloatList(rms_values),
        var: StatValue::FloatList(variances),
        stddev: StatValue::FloatList(standard_deviations),
        extrema: StatValue::ExtremaList(extrema),
    })
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn big_integer_histogram_moments(
    histogram: &[StatInteger],
) -> (BigInt, BigInt, BigInt, usize, usize, usize) {
    let mut count = BigInt::from(0_u8);
    let mut sum = BigInt::from(0_u8);
    let mut sum2 = BigInt::from(0_u8);
    for (index, frequency) in histogram.iter().enumerate() {
        let value = frequency.as_bigint();
        let bin = BigInt::from(index);
        count += value;
        sum += value * &bin;
        sum2 += value * &bin * &bin;
    }

    let half = integer_floor_divide_by_two(&count);
    let mut cumulative = BigInt::from(0_u8);
    let mut median = 255;
    let mut minimum = 255;
    let mut maximum = 0;
    for (index, frequency) in histogram.iter().enumerate() {
        let value = frequency.as_bigint();
        cumulative += value;
        if median == 255 && cumulative > half {
            median = index;
        }
        if value.sign() != Sign::NoSign {
            minimum = minimum.min(index);
            maximum = index;
        }
    }
    (count, sum, sum2, median, minimum, maximum)
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn big_integer_histogram_derived_values(
    count: &BigInt,
    sum: &BigInt,
    sum2: &BigInt,
) -> Result<(f64, f64, f64, f64), PilError> {
    if count.sign() == Sign::NoSign {
        return Ok((0.0, 0.0, 0.0, 0.0));
    }

    let mean = integer_ratio_to_f64(sum, count)?;
    let rms = python_sqrt(integer_ratio_to_f64(sum2, count)?)?;
    let correction = integer_ratio_to_f64(&(sum * sum), count)?;
    let variance = (integer_to_f64(sum2)? - correction) / integer_to_f64(count)?;
    let standard_deviation = python_sqrt(variance)?;
    Ok((mean, rms, variance, standard_deviation))
}

fn python_sqrt(value: f64) -> Result<f64, PilError> {
    if value < 0.0 {
        return Err(PilError::ValueError("math domain error".into()));
    }
    Ok(if value == 0.0 { 0.0 } else { value.sqrt() })
}
