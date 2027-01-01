//! Public statistics result values and standalone summary helpers.

use crate::error::PilError;

use super::integer::{
    StatInteger, integer_floor_divide_by_two, integer_ratio_to_f64 as big_integer_ratio_to_f64,
    integer_to_f64,
};
use num_bigint::BigInt;

/// PIL-compatible statistics result. Every statistic is a per-band list.
#[derive(Debug, Clone)]
pub struct StatResult {
    /// Number of pixels contributing to each band.
    pub count: StatValue,
    /// Sum of channel values.
    pub sum: StatValue,
    /// Sum of squared channel values.
    pub sum2: StatValue,
    /// Mean channel value.
    pub mean: StatValue,
    /// Median channel value.
    pub median: StatValue,
    /// Root-mean-square channel value.
    pub rms: StatValue,
    /// Variance per channel.
    pub var: StatValue,
    /// Standard deviation per channel.
    pub stddev: StatValue,
    /// Minimum and maximum value per channel.
    pub extrema: StatValue,
}

/// Scalar or per-band statistic value.
#[derive(Debug, Clone)]
pub enum StatValue {
    /// Single integer statistic.
    Int(i64),
    /// Single floating-point statistic.
    Float(f64),
    /// Per-band integer statistics.
    IntList(Vec<i64>),
    /// Per-band arbitrary-width integer statistics.
    BigIntList(Vec<StatInteger>),
    /// Per-band floating-point statistics.
    FloatList(Vec<f64>),
    /// Per-band values whose zero-count entries retain Pillow's integer `0`
    /// while non-empty entries are floating-point results.
    NumberList(Vec<StatNumber>),
    /// Single-band extrema pair.
    ExtremaSingle((i64, i64)),
    /// Per-band extrema pairs.
    ExtremaList(Vec<(i64, i64)>),
}

/// One element in a lazily evaluated ImageStat property.
#[derive(Debug, Clone)]
pub enum StatNumber {
    /// Integer-valued result.
    Int(i64),
    /// Arbitrary-width integer value.
    BigInteger(StatInteger),
    /// Floating-point result.
    Float(f64),
}

/// Histogram storage accepted by one lazy ImageStat property request.
#[derive(Debug, Clone, Copy)]
pub enum StatHistogram<'a> {
    /// Nonnegative integer histogram values.
    Integer(&'a [u64]),
    /// Signed or arbitrary-width integer histogram values.
    BigInteger(&'a [StatInteger]),
    /// Floating-point or otherwise non-integer histogram values.
    Float(&'a [f64]),
}

/// Cached numeric property values passed between lazy ImageStat reducers.
#[derive(Debug, Clone, Copy)]
pub enum StatSeries<'a> {
    /// Integer results retained as integers until Pillow would divide them.
    Integer(&'a [i64]),
    /// Arbitrary-width integer results retained until division.
    BigInteger(&'a [StatInteger]),
    /// Floating-point results from a floating-point histogram.
    Float(&'a [f64]),
}

/// The lazy ImageStat property and the cached dependencies it consumes.
pub enum StatPropertyRequest<'a> {
    /// Sum the histogram in 256-value slices, including a partial tail.
    Count(StatHistogram<'a>),
    /// Weighted sum; Pillow indexes all 256 bins in each slice.
    Sum(StatHistogram<'a>),
    /// Weighted squared sum; Pillow indexes all 256 bins in each slice.
    Sum2(StatHistogram<'a>),
    /// Arithmetic mean from the independently cached sum and count.
    Mean {
        /// Public band indices.
        bands: &'a [usize],
        /// Cached sum values.
        sum: StatSeries<'a>,
        /// Cached count values.
        count: StatSeries<'a>,
    },
    /// Median from the histogram and independently cached counts.
    Median {
        /// Histogram bins.
        histogram: StatHistogram<'a>,
        /// Public band indices.
        bands: &'a [usize],
        /// Cached count values.
        count: StatSeries<'a>,
    },
    /// Root-mean-square from cached squared sums and counts.
    Rms {
        /// Public band indices.
        bands: &'a [usize],
        /// Cached squared sums.
        sum2: StatSeries<'a>,
        /// Cached count values.
        count: StatSeries<'a>,
    },
    /// Variance from the independently cached count, sum, and squared sum.
    Variance {
        /// Public band indices.
        bands: &'a [usize],
        /// Cached sum values.
        sum: StatSeries<'a>,
        /// Cached squared sums.
        sum2: StatSeries<'a>,
        /// Cached count values.
        count: StatSeries<'a>,
    },
    /// Standard deviation from cached variances.
    Stddev {
        /// Public band indices.
        bands: &'a [usize],
        /// Cached variance values.
        variance: &'a [f64],
    },
    /// Minimum and maximum occupied bins in each 256-value slice.
    Extrema(StatHistogram<'a>),
}

/// Evaluates one ImageStat property using only the dependencies Pillow reads.
///
/// Keeping each request separate preserves lazy cache dependencies and the
/// property-specific `IndexError` behavior of partial histogram bands.
// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
pub fn stat_histogram_property(request: StatPropertyRequest<'_>) -> Result<StatValue, PilError> {
    match request {
        StatPropertyRequest::Count(histogram) => property_count(histogram),
        StatPropertyRequest::Sum(histogram) => property_sum(histogram, false),
        StatPropertyRequest::Sum2(histogram) => property_sum(histogram, true),
        StatPropertyRequest::Mean { bands, sum, count } => property_mean(bands, sum, count),
        StatPropertyRequest::Median {
            histogram,
            bands,
            count,
        } => property_median(histogram, bands, count),
        StatPropertyRequest::Rms { bands, sum2, count } => property_rms(bands, sum2, count),
        StatPropertyRequest::Variance {
            bands,
            sum,
            sum2,
            count,
        } => property_variance(bands, sum, sum2, count),
        StatPropertyRequest::Stddev { bands, variance } => property_stddev(bands, variance),
        StatPropertyRequest::Extrema(histogram) => property_extrema(histogram),
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=fail@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.count.standard
fn property_count(histogram: StatHistogram<'_>) -> Result<StatValue, PilError> {
    match histogram {
        StatHistogram::Integer(data) => Ok(unsigned_integer_counts(data)),
        StatHistogram::BigInteger(data) => Ok(StatValue::BigIntList(
            data.chunks(256)
                .map(|band| {
                    let total = band
                        .iter()
                        .fold(BigInt::from(0_u8), |sum, value| sum + value.as_bigint());
                    StatInteger::from_bigint(total)
                })
                .collect(),
        )),
        StatHistogram::Float(data) => Ok(StatValue::FloatList(
            data.chunks(256).map(|band| band.iter().sum()).collect(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pass@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.sum.standard+sum2.standard
fn property_sum(histogram: StatHistogram<'_>, squared: bool) -> Result<StatValue, PilError> {
    match histogram {
        StatHistogram::Integer(data) => integer_weighted_sums(data, squared),
        StatHistogram::BigInteger(data) => bigint_weighted_sums(data, squared),
        StatHistogram::Float(data) => {
            let bands = float_weighted_sums(data, squared)?;
            Ok(StatValue::FloatList(bands))
        }
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-edc333a877734f8fbd4e453124375a71; benchmark=fail@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.count.standard
fn unsigned_integer_counts(data: &[u64]) -> StatValue {
    let mut small_results = Vec::new();
    let mut big_results: Option<Vec<StatInteger>> = None;
    for band in data.chunks(256) {
        let total = band.iter().map(|&value| i128::from(value)).sum::<i128>();
        if let Some(results) = &mut big_results {
            results.push(StatInteger::from_i128(total));
        } else if let Ok(value) = i64::try_from(total) {
            small_results.push(value);
        } else {
            let mut results = small_results
                .drain(..)
                .map(|value| StatInteger::from_i128(i128::from(value)))
                .collect::<Vec<_>>();
            results.push(StatInteger::from_i128(total));
            big_results = Some(results);
        }
    }
    big_results.map_or(StatValue::IntList(small_results), StatValue::BigIntList)
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-edc333a877734f8fbd4e453124375a71; benchmark=pass@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.sum.standard+sum2.standard
fn integer_weighted_sums(data: &[u64], squared: bool) -> Result<StatValue, PilError> {
    let mut small_results = Vec::new();
    let mut big_results: Option<Vec<StatInteger>> = None;
    for start in (0..data.len()).step_by(256) {
        let mut total = 0i128;
        for bin in 0..256 {
            let frequency = *data.get(start + bin).ok_or_else(stat_index_error)?;
            let bin_value = bin as i128;
            let weight = if squared {
                bin_value * bin_value
            } else {
                bin_value
            };
            total += weight * i128::from(frequency);
        }
        if let Some(results) = &mut big_results {
            results.push(StatInteger::from_i128(total));
        } else if let Ok(value) = i64::try_from(total) {
            small_results.push(value);
        } else {
            let mut results = small_results
                .drain(..)
                .map(|value| StatInteger::from_i128(i128::from(value)))
                .collect::<Vec<_>>();
            results.push(StatInteger::from_i128(total));
            big_results = Some(results);
        }
    }
    Ok(big_results.map_or(StatValue::IntList(small_results), StatValue::BigIntList))
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
fn bigint_weighted_sums(data: &[StatInteger], squared: bool) -> Result<StatValue, PilError> {
    let mut results = Vec::new();
    for start in (0..data.len()).step_by(256) {
        let mut total = BigInt::from(0_u8);
        for bin in 0..256 {
            let frequency = data.get(start + bin).ok_or_else(stat_index_error)?;
            let weight = if squared { bin * bin } else { bin };
            total += frequency.as_bigint() * weight;
        }
        results.push(StatInteger::from_bigint(total));
    }
    Ok(StatValue::BigIntList(results))
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn float_weighted_sums(data: &[f64], squared: bool) -> Result<Vec<f64>, PilError> {
    let mut results = Vec::new();
    for start in (0..data.len()).step_by(256) {
        let mut total = 0.0;
        for bin in 0..256 {
            let frequency = *data.get(start + bin).ok_or_else(stat_index_error)?;
            let bin_value = bin as f64;
            let weight = if squared {
                bin_value * bin_value
            } else {
                bin_value
            };
            total += weight * frequency;
        }
        results.push(total);
    }
    Ok(results)
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pass@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.mean.standard
fn property_mean(
    bands: &[usize],
    sum: StatSeries<'_>,
    count: StatSeries<'_>,
) -> Result<StatValue, PilError> {
    let values = bands
        .iter()
        .map(|&band| {
            let count_value = stat_series_value(count, band)?;
            if !stat_number_is_zero(&count_value) {
                let sum_value = stat_series_value(sum, band)?;
                Ok(StatNumber::Float(stat_number_divide(
                    &sum_value,
                    &count_value,
                )?))
            } else {
                Ok(StatNumber::Int(0))
            }
        })
        .collect::<Result<_, PilError>>()?;
    Ok(StatValue::NumberList(values))
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=fail@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.median.standard
fn property_median(
    histogram: StatHistogram<'_>,
    bands: &[usize],
    count: StatSeries<'_>,
) -> Result<StatValue, PilError> {
    let values = bands
        .iter()
        .map(|&band| {
            let start = band.checked_mul(256).ok_or_else(stat_index_error)?;
            let count = stat_series_value(count, band)?;
            match (histogram, count) {
                (StatHistogram::Integer(data), StatNumber::Int(count)) if count >= 0 => {
                    median_bin_integer(data, start, (count as u64) / 2)
                }
                (StatHistogram::BigInteger(data), StatNumber::BigInteger(count)) => {
                    let half = integer_floor_divide_by_two(count.as_bigint());
                    median_bin_big_integer(data, start, &half)
                }
                (StatHistogram::BigInteger(data), StatNumber::Int(count)) => {
                    let half = integer_floor_divide_by_two(&BigInt::from(count));
                    median_bin_big_integer(data, start, &half)
                }
                (StatHistogram::Integer(data), StatNumber::BigInteger(count)) => {
                    let half = integer_floor_divide_by_two(count.as_bigint());
                    median_bin_unsigned_big_integer(data, start, &half)
                }
                (histogram, count) => {
                    // Pillow 13.0's empty integer band keeps half at zero, so
                    // its scan falls through to bin 255.
                    let half = (stat_number_to_f64(&count)? / 2.0).floor();
                    median_bin_float(histogram, start, half)
                }
            }
        })
        .collect::<Result<_, PilError>>()?;
    Ok(StatValue::IntList(values))
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
fn median_bin_big_integer(
    data: &[StatInteger],
    start: usize,
    half: &BigInt,
) -> Result<i64, PilError> {
    let mut cumulative = BigInt::from(0_u8);
    for bin in 0..256 {
        cumulative += data
            .get(start + bin)
            .ok_or_else(stat_index_error)?
            .as_bigint();
        if &cumulative > half {
            return Ok(bin as i64);
        }
    }
    Ok(255)
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn median_bin_unsigned_big_integer(
    data: &[u64],
    start: usize,
    half: &BigInt,
) -> Result<i64, PilError> {
    let mut cumulative = BigInt::from(0_u8);
    for bin in 0..256 {
        cumulative += BigInt::from(*data.get(start + bin).ok_or_else(stat_index_error)?);
        if &cumulative > half {
            return Ok(bin as i64);
        }
    }
    Ok(255)
}

// VERIFY: source=reviewed@2027-01-02/stat-median-accumulation; parity=pass@2027-01-02/native-arm64-stat-public; benchmark=pending
fn median_bin_integer(data: &[u64], start: usize, half: u64) -> Result<i64, PilError> {
    Ok(median_bin_integer_by(start, half, |index| {
        data.get(index)
            .copied()
            .ok_or_else(stat_index_error)
            .map(Some)
    })?
    .ok_or_else(stat_index_error)?)
}

// VERIFY: source=reviewed@2027-01-02/stat-median-reader; parity=pass@2027-01-02/native-arm64-stat-public; benchmark=pending
fn median_bin_integer_by(
    start: usize,
    half: u64,
    mut read: impl FnMut(usize) -> Result<Option<u64>, PilError>,
) -> Result<Option<i64>, PilError> {
    let mut cumulative = 0u64;
    for bin in 0..256 {
        let Some(frequency) = read(start.checked_add(bin).ok_or_else(stat_index_error)?)? else {
            return Ok(None);
        };
        let Some(total) = cumulative.checked_add(frequency) else {
            // An overflow necessarily exceeds any representable half count.
            return Ok(Some(bin as i64));
        };
        cumulative = total;
        if cumulative > half {
            return Ok(Some(bin as i64));
        }
    }
    Ok(Some(255))
}

/// Read only the bins needed for a median, or return `None` when the caller
/// cannot supply a native nonnegative integer. The caller can then use the
/// general histogram strategy.
#[doc(hidden)]
// VERIFY: source=reviewed@2027-01-02/stat-median-reader; parity=pass@2027-01-02/native-arm64-stat-public; benchmark=pending
pub fn stat_median_nonnegative_by(
    bands: &[usize],
    counts: &[i64],
    mut read: impl FnMut(usize) -> Result<Option<u64>, PilError>,
) -> Result<Option<StatValue>, PilError> {
    let mut values = Vec::with_capacity(bands.len());
    for &band in bands {
        let count = *counts.get(band).ok_or_else(stat_index_error)?;
        if count < 0 {
            return Ok(None);
        }
        let start = band.checked_mul(256).ok_or_else(stat_index_error)?;
        let Some(value) = median_bin_integer_by(start, count as u64 / 2, &mut read)? else {
            return Ok(None);
        };
        values.push(value);
    }
    Ok(Some(StatValue::IntList(values)))
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn median_bin_float(
    histogram: StatHistogram<'_>,
    start: usize,
    half: f64,
) -> Result<i64, PilError> {
    let mut cumulative = 0.0;
    for bin in 0..256 {
        cumulative += histogram_value(histogram, start + bin)?;
        if cumulative > half {
            return Ok(bin as i64);
        }
    }
    Ok(255)
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn histogram_value(histogram: StatHistogram<'_>, index: usize) -> Result<f64, PilError> {
    match histogram {
        StatHistogram::Integer(data) => data
            .get(index)
            .map(|&value| value as f64)
            .ok_or_else(stat_index_error),
        StatHistogram::BigInteger(data) => data
            .get(index)
            .ok_or_else(stat_index_error)
            .and_then(|value| integer_to_f64(value.as_bigint())),
        StatHistogram::Float(data) => data.get(index).copied().ok_or_else(stat_index_error),
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pass@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.rms.standard
fn property_rms(
    bands: &[usize],
    sum2: StatSeries<'_>,
    count: StatSeries<'_>,
) -> Result<StatValue, PilError> {
    let values = bands
        .iter()
        .map(|&band| {
            let count = stat_series_value(count, band)?;
            if !stat_number_is_zero(&count) {
                let sum2 = stat_series_value(sum2, band)?;
                let value = stat_number_divide(&sum2, &count)?;
                Ok(StatNumber::Float(python_sqrt(value)?))
            } else {
                Ok(StatNumber::Int(0))
            }
        })
        .collect::<Result<_, PilError>>()?;
    Ok(StatValue::NumberList(values))
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=fail@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.var.standard
fn property_variance(
    bands: &[usize],
    sum: StatSeries<'_>,
    sum2: StatSeries<'_>,
    count: StatSeries<'_>,
) -> Result<StatValue, PilError> {
    let values = bands
        .iter()
        .map(|&band| {
            let count = stat_series_value(count, band)?;
            if !stat_number_is_zero(&count) {
                let sum = stat_series_value(sum, band)?;
                let sum2 = stat_series_value(sum2, band)?;
                let value = match (sum, sum2, count) {
                    (StatNumber::Int(sum), StatNumber::Int(sum2), StatNumber::Int(count))
                        if count > 0 =>
                    {
                        let square = i128::from(sum) * i128::from(sum);
                        let correction = python_integer_ratio(square as u128, count.unsigned_abs())
                            * if count < 0 { -1.0 } else { 1.0 };
                        (sum2 as f64 - correction) / count as f64
                    }
                    (sum, sum2, count)
                        if stat_number_as_bigint(&sum).is_some()
                            && stat_number_as_bigint(&sum2).is_some()
                            && stat_number_as_bigint(&count).is_some() =>
                    {
                        let sum = stat_number_as_bigint(&sum).ok_or_else(stat_index_error)?;
                        let sum2 = stat_number_as_bigint(&sum2).ok_or_else(stat_index_error)?;
                        let count = stat_number_as_bigint(&count).ok_or_else(stat_index_error)?;
                        let square = &sum * &sum;
                        let correction = big_integer_ratio_to_f64(&square, &count)?;
                        let sum2 = integer_to_f64(&sum2)?;
                        let count = integer_to_f64(&count)?;
                        (sum2 - correction) / count
                    }
                    (sum, sum2, count) => {
                        let sum = stat_number_to_f64(&sum)?;
                        let sum2 = stat_number_to_f64(&sum2)?;
                        let count = stat_number_to_f64(&count)?;
                        (sum2 - (sum * sum) / count) / count
                    }
                };
                Ok(StatNumber::Float(value))
            } else {
                Ok(StatNumber::Int(0))
            }
        })
        .collect::<Result<_, PilError>>()?;
    Ok(StatValue::NumberList(values))
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
fn stat_series_value(series: StatSeries<'_>, band: usize) -> Result<StatNumber, PilError> {
    match series {
        StatSeries::Integer(values) => values
            .get(band)
            .copied()
            .map(StatNumber::Int)
            .ok_or_else(stat_index_error),
        StatSeries::BigInteger(values) => values
            .get(band)
            .cloned()
            .map(StatNumber::BigInteger)
            .ok_or_else(stat_index_error),
        StatSeries::Float(values) => values
            .get(band)
            .copied()
            .map(StatNumber::Float)
            .ok_or_else(stat_index_error),
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
fn stat_number_is_zero(value: &StatNumber) -> bool {
    match value {
        StatNumber::Int(value) => *value == 0,
        StatNumber::BigInteger(value) => value.as_bigint().sign() == num_bigint::Sign::NoSign,
        StatNumber::Float(value) => *value == 0.0,
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn stat_number_to_f64(value: &StatNumber) -> Result<f64, PilError> {
    match value {
        StatNumber::Int(value) => Ok(*value as f64),
        StatNumber::BigInteger(value) => integer_to_f64(value.as_bigint()),
        StatNumber::Float(value) => Ok(*value),
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
fn stat_number_divide(numerator: &StatNumber, denominator: &StatNumber) -> Result<f64, PilError> {
    match (numerator, denominator) {
        (StatNumber::Int(numerator), StatNumber::Int(denominator)) => {
            let sign = if (*numerator < 0) ^ (*denominator < 0) {
                -1.0
            } else {
                1.0
            };
            Ok(sign
                * python_integer_ratio(
                    numerator.unsigned_abs() as u128,
                    denominator.unsigned_abs(),
                ))
        }
        (numerator, denominator)
            if stat_number_as_bigint(numerator).is_some()
                && stat_number_as_bigint(denominator).is_some() =>
        {
            let numerator = stat_number_as_bigint(numerator).ok_or_else(stat_index_error)?;
            let denominator = stat_number_as_bigint(denominator).ok_or_else(stat_index_error)?;
            big_integer_ratio_to_f64(&numerator, &denominator)
        }
        (numerator, denominator) => {
            Ok(stat_number_to_f64(numerator)? / stat_number_to_f64(denominator)?)
        }
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pending
fn stat_number_as_bigint(value: &StatNumber) -> Option<BigInt> {
    match value {
        StatNumber::Int(value) => Some(BigInt::from(*value)),
        StatNumber::BigInteger(value) => Some(value.as_bigint().clone()),
        StatNumber::Float(_) => None,
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-edc333a877734f8fbd4e453124375a71; benchmark=pending
fn python_integer_ratio(numerator: u128, denominator: u64) -> f64 {
    if numerator == 0 {
        return 0.0;
    }
    if denominator == 0 {
        return f64::NAN;
    }
    let numerator_bits = 128 - numerator.leading_zeros() as i32;
    let denominator = u128::from(denominator);
    let denominator_bits = 128 - denominator.leading_zeros() as i32;
    let mut exponent = numerator_bits - denominator_bits;
    if exponent >= 0 {
        if numerator < (denominator << exponent as u32) {
            exponent -= 1;
        }
    } else if (numerator << (-exponent) as u32) < denominator {
        exponent -= 1;
    }
    let shift = 52 - exponent;
    let (scaled_numerator, scaled_denominator) = if shift >= 0 {
        (numerator << shift as u32, denominator)
    } else {
        (numerator, denominator << (-shift) as u32)
    };
    let mut significand = scaled_numerator / scaled_denominator;
    let remainder = scaled_numerator % scaled_denominator;
    let complement = scaled_denominator - remainder;
    if remainder > complement || (remainder == complement && significand & 1 == 1) {
        significand += 1;
    }
    if significand == 1u128 << 53 {
        significand >>= 1;
        exponent += 1;
    }
    let exponent_bits = (exponent + 1023) as u64;
    f64::from_bits((exponent_bits << 52) | (significand as u64 - (1u64 << 52)))
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pass@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.stddev.standard
fn property_stddev(bands: &[usize], variance: &[f64]) -> Result<StatValue, PilError> {
    let values = bands
        .iter()
        .map(|&band| {
            let value = *variance.get(band).ok_or_else(stat_index_error)?;
            Ok(python_sqrt(value)?)
        })
        .collect::<Result<_, PilError>>()?;
    Ok(StatValue::FloatList(values))
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=fail@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.extrema.standard
fn property_extrema(histogram: StatHistogram<'_>) -> Result<StatValue, PilError> {
    let mut values = Vec::new();
    match histogram {
        StatHistogram::Integer(data) => {
            for band in data.chunks(256) {
                if band.len() != 256 {
                    return Err(stat_index_error());
                }
                values.push(extrema_in_band(band.iter().map(|&value| value != 0)));
            }
        }
        StatHistogram::BigInteger(data) => {
            for band in data.chunks(256) {
                if band.len() != 256 {
                    return Err(stat_index_error());
                }
                values
                    .push(extrema_in_band(band.iter().map(|value| {
                        value.as_bigint().sign() != num_bigint::Sign::NoSign
                    })));
            }
        }
        StatHistogram::Float(data) => {
            for band in data.chunks(256) {
                if band.len() != 256 {
                    return Err(stat_index_error());
                }
                values.push(extrema_in_band(band.iter().map(|&value| value != 0.0)));
            }
        }
    }
    Ok(StatValue::ExtremaList(values))
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=fail@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.extrema.standard
fn extrema_in_band(present: impl Iterator<Item = bool>) -> (i64, i64) {
    let mut minimum = None;
    let mut maximum = None;
    for (index, present) in present.enumerate() {
        if present {
            let index = index as i64;
            minimum.get_or_insert(index);
            maximum = Some(index);
        }
    }
    (minimum.unwrap_or(255), maximum.unwrap_or(0))
}

// VERIFY: source=reviewed@2026-12-02; parity=pass@migration-parity-7e0d4f6f7ae64828917c6b19e754496b; benchmark=pass@migration-benchmark-3b1c4f94806e4e6e9f19eccfd49e338d/pil-imagestat-stat.rms.standard+stddev.standard
fn python_sqrt(value: f64) -> Result<f64, PilError> {
    if value < 0.0 {
        return Err(PilError::ValueError("math domain error".into()));
    }
    Ok(if value == 0.0 { 0.0 } else { value.sqrt() })
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn stat_index_error() -> PilError {
    PilError::IndexError("list index out of range".into())
}

/// Computes Pillow statistics from an arbitrary-width integer histogram.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
#[doc(hidden)]
pub fn stat_from_big_integer_histogram(data: &[StatInteger]) -> Result<StatResult, PilError> {
    super::integer::stat_from_big_integer_histogram(data)
}

impl StatResult {
    // VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    pub(super) fn from_bands(bands: &[Vec<f64>]) -> Self {
        let fi = |idx: usize| -> StatValue {
            StatValue::IntList(bands.iter().map(|b| b[idx] as i64).collect())
        };
        let ff = |idx: usize| -> StatValue {
            StatValue::FloatList(bands.iter().map(|b| b[idx]).collect())
        };
        let extrema = |min_idx, max_idx| -> StatValue {
            // Always use list format for extrema: [[min, max]] for single, [[min,max], ...] for multi
            StatValue::ExtremaList(
                bands
                    .iter()
                    .map(|b| (b[min_idx] as i64, b[max_idx] as i64))
                    .collect(),
            )
        };
        StatResult {
            count: fi(0),
            sum: ff(1),
            sum2: ff(2),
            mean: ff(3),
            median: fi(4),
            rms: ff(5),
            var: ff(6),
            stddev: ff(7),
            extrema: extrema(8, 9),
        }
    }
}

/// Computes Pillow's integer-valued ImageStat path from histogram counts.
///
/// Pillow 13 accumulates integer histogram bins into integer `count`, `sum`,
/// and `sum2` values. Keeping the sum integer until after squaring preserves
/// the exact quotient rounding used by its variance formula.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub fn stat_from_integer_histogram(data: &[u64]) -> StatResult {
    let mut count_values = Vec::new();
    let mut sum_values = Vec::new();
    let mut sum2_values = Vec::new();
    let mut means = Vec::new();
    let mut medians = Vec::new();
    let mut rms_values = Vec::new();
    let mut variances = Vec::new();
    let mut stddev_values = Vec::new();
    let mut extrema_values = Vec::new();

    for histogram in data.chunks_exact(256) {
        let (count, sum, sum2, median, minimum, maximum) = integer_histogram_moments(histogram);
        let mean = (count > 0)
            .then(|| integer_ratio_to_f64(sum, count))
            .unwrap_or(0.0);
        let rms = (count > 0)
            .then(|| integer_ratio_to_f64(sum2, count).sqrt())
            .unwrap_or(0.0);
        let variance = if count > 0 {
            let square = sum.checked_mul(sum).unwrap_or(u128::MAX);
            ((sum2 as f64 - integer_ratio_to_f64(square, count)) / count as f64).max(0.0)
        } else {
            0.0
        };

        count_values.push(count as i64);
        sum_values.push(sum as i64);
        sum2_values.push(sum2 as i64);
        means.push(mean);
        medians.push(median as i64);
        rms_values.push(rms);
        variances.push(variance);
        stddev_values.push(variance.sqrt());
        extrema_values.push((minimum as i64, maximum as i64));
    }

    StatResult {
        count: StatValue::IntList(count_values),
        sum: StatValue::IntList(sum_values),
        sum2: StatValue::IntList(sum2_values),
        mean: StatValue::FloatList(means),
        median: StatValue::IntList(medians),
        rms: StatValue::FloatList(rms_values),
        var: StatValue::FloatList(variances),
        stddev: StatValue::FloatList(stddev_values),
        extrema: StatValue::ExtremaList(extrema_values),
    }
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn integer_histogram_moments(histogram: &[u64]) -> (u128, u128, u128, usize, usize, usize) {
    let count = histogram.iter().map(|&value| u128::from(value)).sum();
    let mut sum = 0u128;
    let mut sum2 = 0u128;
    let mut cumulative = 0u128;
    let mut median = 255;
    let mut minimum = 255;
    let mut maximum = 0;
    for (index, &frequency) in histogram.iter().enumerate() {
        let frequency = u128::from(frequency);
        sum += index as u128 * frequency;
        sum2 += (index * index) as u128 * frequency;
        cumulative += frequency;
        if median == 255 && cumulative > count / 2 {
            median = index;
        }
        if frequency > 0 {
            minimum = minimum.min(index);
            maximum = maximum.max(index);
        }
    }
    (count, sum, sum2, median, minimum, maximum)
}

// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
fn integer_ratio_to_f64(numerator: u128, denominator: u128) -> f64 {
    if numerator == 0 || denominator == 0 {
        return 0.0;
    }
    let mut exponent = (u128::BITS - numerator.leading_zeros()) as i32
        - (u128::BITS - denominator.leading_zeros()) as i32;
    let ratio_below_power = if exponent >= 0 {
        numerator < (denominator << exponent as u32)
    } else {
        (numerator << (-exponent) as u32) < denominator
    };
    if ratio_below_power {
        exponent -= 1;
    }

    let shift = 52 - exponent;
    let (scaled_numerator, scaled_denominator) = if shift >= 0 {
        let Some(value) = numerator.checked_shl(shift as u32) else {
            return numerator as f64 / denominator as f64;
        };
        (value, denominator)
    } else {
        let Some(value) = denominator.checked_shl((-shift) as u32) else {
            return numerator as f64 / denominator as f64;
        };
        (numerator, value)
    };
    let mut significand = scaled_numerator / scaled_denominator;
    let remainder = scaled_numerator % scaled_denominator;
    let complement = scaled_denominator - remainder;
    if remainder > complement || (remainder == complement && significand & 1 != 0) {
        significand += 1;
    }
    if significand == (1u128 << 53) {
        significand >>= 1;
        exponent += 1;
    }
    let exponent_bits = (exponent + 1023) as u64;
    let fraction_bits = (significand - (1u128 << 52)) as u64;
    f64::from_bits((exponent_bits << 52) | fraction_bits)
}

/// Computes Pillow `ImageStat.Stat` values from a precomputed histogram.
///
/// A histogram is partitioned into complete 256-bin bands. Each returned band
/// contains `[count, sum, sum2, mean, median, rms, var, stddev, min, max]`,
/// matching the representation used by [`crate::image::Image::stat`]. An
/// incomplete final band is ignored. This typed core reducer is not the
/// property-by-property compatibility adapter for arbitrary Python
/// `ImageStat.Stat(list)` inputs.
// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
pub fn stat_from_histogram(data: &[f64]) -> StatResult {
    let bands: Vec<Vec<f64>> = data
        // Pillow creates one band per complete 256-entry histogram segment.
        .chunks_exact(256)
        .map(|histogram| {
            let count: f64 = histogram.iter().sum();
            let sum: f64 = histogram
                .iter()
                .enumerate()
                .map(|(index, &frequency)| index as f64 * frequency)
                .sum();
            let sum2: f64 = histogram
                .iter()
                .enumerate()
                .map(|(index, &frequency)| {
                    let value = index as f64;
                    value * value * frequency
                })
                .sum();
            let mean = if count > 0.0 { sum / count } else { 0.0 };
            let rms = if count > 0.0 {
                (sum2 / count).sqrt()
            } else {
                0.0
            };
            let variance = if count > 0.0 {
                ((sum2 - (sum * sum) / count) / count).max(0.0)
            } else {
                0.0
            };
            let stddev = variance.sqrt();

            let mut cumulative = 0.0;
            let half = (count / 2.0).floor();
            let mut median: f64 = 255.0;
            let mut min_bin: f64 = 255.0;
            let mut max_bin: f64 = 0.0;
            for (index, &frequency) in histogram.iter().enumerate() {
                cumulative += frequency;
                if cumulative > half && median == 255.0 {
                    median = index as f64;
                }
                if frequency > 0.0 {
                    min_bin = min_bin.min(index as f64);
                    max_bin = max_bin.max(index as f64);
                }
            }

            vec![
                count, sum, sum2, mean, median, rms, variance, stddev, min_bin, max_bin,
            ]
        })
        .collect();
    StatResult::from_bands(&bands)
}

/// Computes basic statistics for non-image numeric input.
///
/// This is the Pillow `ImageStat` fallback for plain lists. The returned tuple
/// is `(count, sum, mean, min, max)`.
// VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
pub fn stat_from_list(data: &[f64]) -> (f64, f64, f64, f64, f64) {
    let count = data.len() as f64;
    let sum: f64 = data.iter().sum();
    let mean = if count > 0.0 { sum / count } else { 0.0 };
    let min_val = if count > 0.0 {
        data.iter().cloned().fold(f64::MAX, f64::min)
    } else {
        0.0
    };
    let max_val = if count > 0.0 {
        data.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
    } else {
        0.0
    };
    (count, sum, mean, min_val, max_val)
}
