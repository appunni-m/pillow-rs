//! Histogram-bin reduction and scalar I/F statistics shared by exact modes.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::error::PilError;
use crate::raster::RgbaImage;

pub(crate) type StatOutput = Vec<Vec<f64>>;

// CoreOnly Stat reduces the mode's native-sample Histogram bins directly.
// Its units are the 0..255 bin indices, matching ImageStat's documented
// histogram-based contract without converting or staging the source raster.

/// Input selected by the operation-level Stat preparation.
pub(crate) enum StatRequest<'a> {
    /// The prepared per-band Histogram result for Stat reduction.
    Histogram(&'a [u32]),
    /// Native scalar I/F samples, whose Pillow scaling needs an exact path.
    Scalar,
}

/// Reduces the prepared 256-bin bands without materializing converted rasters.
// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn histogram(request: StatRequest<'_>) -> Result<StatOutput, PilError> {
    match request {
        StatRequest::Histogram(histogram) => stat_from_byte_histogram(histogram),
        StatRequest::Scalar => Err(PilError::InternalError(
            "Stat histogram implementation received scalar input".into(),
        )),
    }
}

/// Computes Pillow's scaled I-mode statistics from native four-byte samples.
// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn scalar_i32(image: &RgbaImage) -> Result<StatOutput, PilError> {
    scalar_native_samples(image, false)
}

/// Computes Pillow's scaled F-mode statistics from native four-byte samples.
// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
pub(crate) fn scalar_f32(image: &RgbaImage) -> Result<StatOutput, PilError> {
    scalar_native_samples(image, true)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn scalar_native_samples(image: &RgbaImage, is_f: bool) -> Result<StatOutput, PilError> {
    let mode = if is_f {
        crate::raster::Mode::ImageF32
    } else {
        crate::raster::Mode::ImageI32
    };
    let logical_bytes = super::logical_storage::logical_byte_storage(image, mode)?;
    scalar_materialized(logical_bytes, is_f)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn scalar_materialized(rgba: &[u8], is_f: bool) -> Result<StatOutput, PilError> {
    let n_pixels = rgba.len() / 4;
    if n_pixels == 0 {
        return Err(PilError::ValueError("min/max not given".into()));
    }
    let decode = |bytes: &[u8]| {
        let bytes: [u8; 4] = [bytes[0], bytes[1], bytes[2], bytes[3]];
        if is_f {
            f32::from_le_bytes(bytes) as f64
        } else {
            i32::from_le_bytes(bytes) as f64
        }
    };
    let mut samples = rgba.chunks_exact(4);
    let first = decode(samples.next().expect("n_pixels guarantees one sample"));
    let (mut min_val, mut max_val) = (first, first);
    for bytes in samples {
        let value = decode(bytes);
        if value.partial_cmp(&min_val) == Some(std::cmp::Ordering::Less) {
            min_val = value;
        }
        if value.partial_cmp(&max_val) == Some(std::cmp::Ordering::Greater) {
            max_val = value;
        }
    }
    if (max_val - min_val).abs() < f64::EPSILON {
        return one_stat_output(empty_stat_values()?);
    }
    let histogram = scalar_histogram(rgba, is_f, min_val, max_val);
    one_stat_output(stat_from_histogram_band(&histogram)?)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn scalar_histogram(rgba: &[u8], is_f: bool, min_val: f64, max_val: f64) -> [u64; 256] {
    let mut histogram = [0u64; 256];
    if is_f {
        // NO_PILLOW_SUPPORT: Pillow Histo.c directly casts scaled F32 values
        // to C int, which is undefined for NaN, infinity, and out-of-range
        // values. Rust's clamp and float-to-usize cast define those samples.
        let min_f = min_val as f32;
        let max_f = max_val as f32;
        let scale = 255.0_f32 / (max_f - min_f);
        for bytes in rgba.chunks_exact(4) {
            let value = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            let bin = ((value - min_f) * scale).clamp(0.0, 255.0) as usize;
            histogram[bin] += 1;
        }
    } else {
        // NO_PILLOW_SUPPORT: Pillow Histo.c subtracts I extrema and samples
        // in signed C arithmetic, whose overflow is undefined. This reducer
        // uses the established f64 calculation across the full I32 range.
        let scale = 255.0 / (max_val - min_val);
        for bytes in rgba.chunks_exact(4) {
            let value = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f64;
            let bin = if value == max_val {
                255
            } else {
                ((value - min_val) * scale).clamp(0.0, 255.0) as usize
            };
            histogram[bin] += 1;
        }
    }
    histogram
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn stat_from_byte_histogram(histogram: &[u32]) -> Result<StatOutput, PilError> {
    let bands = histogram.chunks_exact(256);
    let mut statistics = try_buffer_with_capacity(bands.len())?;
    for band in bands {
        statistics.push(stat_from_histogram_band(band)?);
    }
    Ok(statistics)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible-propagated; parity=pending; benchmark=pending
fn stat_from_histogram_band<T: Copy + Into<u64>>(band: &[T]) -> Result<Vec<f64>, PilError> {
    let count_u64: u64 = band
        .iter()
        .map(|frequency| {
            let frequency: u64 = (*frequency).into();
            frequency
        })
        .sum();
    let count = count_u64 as f64;
    if count_u64 == 0 {
        return empty_stat_values();
    }
    let sum_u64: u64 = band
        .iter()
        .enumerate()
        .map(|(value, &frequency)| {
            let frequency: u64 = frequency.into();
            value as u64 * frequency
        })
        .sum();
    let sum2_u64: u64 = band
        .iter()
        .enumerate()
        .map(|(value, &frequency)| {
            let frequency: u64 = frequency.into();
            (value as u64).pow(2) * frequency
        })
        .sum();
    let sum = sum_u64 as f64;
    let sum2 = sum2_u64 as f64;
    let mean = sum / count;
    let rms = (sum2 / count).sqrt();
    // Pillow squares its integer sum before converting the quotient to a
    // float. Preserve that exact intermediate to avoid rounding the square
    // early, which can create small variance errors or a negative zero-case.
    let sum_squared_over_count =
        exact_integer_ratio_to_f64(u128::from(sum_u64) * u128::from(sum_u64), count_u64);
    let variance = (sum2 - sum_squared_over_count) / count;
    let stddev = variance.sqrt();
    let half = count_u64 / 2;
    let (mut cumulative, mut median) = (0u64, None);
    let (mut minimum, mut maximum) = (255.0_f64, 0.0_f64);
    for (value, &frequency) in band.iter().enumerate() {
        let frequency: u64 = frequency.into();
        if frequency > 0 {
            minimum = minimum.min(value as f64);
            maximum = maximum.max(value as f64);
        }
        cumulative += frequency;
        if median.is_none() && cumulative > half {
            median = Some(value as f64);
        }
    }
    stat_values([
        count,
        sum,
        sum2,
        mean,
        median.unwrap_or(255.0),
        rms,
        variance,
        stddev,
        minimum,
        maximum,
    ])
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn empty_stat_values() -> Result<Vec<f64>, PilError> {
    stat_values([0.0, 0.0, 0.0, 0.0, 255.0, 0.0, 0.0, 0.0, 255.0, 0.0])
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn stat_values(values: [f64; 10]) -> Result<Vec<f64>, PilError> {
    let mut statistics = try_buffer_with_capacity(values.len())?;
    statistics.extend(values);
    Ok(statistics)
}

// VERIFY: source=reviewed@2026-12-14; allocation=fallible; parity=pending; benchmark=pending
fn one_stat_output(statistics: Vec<f64>) -> Result<StatOutput, PilError> {
    let mut output = try_buffer_with_capacity(1)?;
    output.push(statistics);
    Ok(output)
}

/// Converts an exact nonnegative integer ratio to its correctly rounded `f64`.
// The parity run covered 13 ImageStat var/stddev cases on CPU/default.
// VERIFY: source=reviewed@2026-12-14; parity=pass@migration-parity-fd2dac291b8048e39dde660533387660; benchmark=pending
fn exact_integer_ratio_to_f64(numerator: u128, denominator: u64) -> f64 {
    if numerator == 0 {
        return 0.0;
    }

    let denominator = u128::from(denominator);
    debug_assert_ne!(denominator, 0);

    let numerator_bits = (u128::BITS - numerator.leading_zeros()) as i32;
    let denominator_bits = (u128::BITS - denominator.leading_zeros()) as i32;
    let mut exponent = numerator_bits - denominator_bits;
    let below_power = if exponent >= 0 {
        numerator < (denominator << exponent as u32)
    } else {
        (numerator << exponent.unsigned_abs()) < denominator
    };
    if below_power {
        exponent -= 1;
    }

    let scale = 52 - exponent;
    let (scaled_numerator, scaled_denominator) = if scale >= 0 {
        (numerator << scale as u32, denominator)
    } else {
        (numerator, denominator << scale.unsigned_abs())
    };
    let mut significand = scaled_numerator / scaled_denominator;
    let remainder = scaled_numerator % scaled_denominator;
    let distance_to_next = scaled_denominator - remainder;
    if remainder > distance_to_next || (remainder == distance_to_next && significand & 1 == 1) {
        significand += 1;
    }
    if significand == (1_u128 << 53) {
        significand >>= 1;
        exponent += 1;
    }

    let exponent_bits = (exponent + 1023) as u64;
    let fraction_bits = (significand - (1_u128 << 52)) as u64;
    f64::from_bits((exponent_bits << 52) | fraction_bits)
}
