//! Process-global random sequence and effect control buffers.

use crate::checked_dims::try_vec_with_capacity;
use crate::error::PilError;
use std::sync::{Mutex, OnceLock};

// Pillow's random effects use the platform C runtime's process-default stream.
// Keep the implementation in Rust and select the matching runtime at build time.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[path = "random/glibc.rs"]
mod platform;
#[cfg(all(target_os = "linux", target_env = "musl"))]
#[path = "random/musl.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "random/windows.rs"]
mod platform;
#[cfg(not(any(
    all(target_os = "linux", target_env = "gnu"),
    all(target_os = "linux", target_env = "musl"),
    target_os = "windows"
)))]
#[path = "random/park_miller.rs"]
mod platform;

pub(crate) use platform::ProcessRand;

static PROCESS_RNG: OnceLock<Mutex<ProcessRand>> = OnceLock::new();

// VERIFY: source=reviewed@2027-01-02/platform-random; parity=pending; benchmark=pending
fn process_rng() -> &'static Mutex<ProcessRand> {
    PROCESS_RNG.get_or_init(|| Mutex::new(ProcessRand::default()))
}

/// Runs a scalar control section on the shared process stream.
// VERIFY: source=reviewed@2027-01-02/platform-random; parity=pending; benchmark=pending
pub(crate) fn with_process_rng<T>(f: impl FnOnce(&mut ProcessRand) -> T) -> Result<T, PilError> {
    let mut rng = process_rng()
        .lock()
        .map_err(|_| PilError::InternalError("effect RNG lock poisoned".into()))?;
    Ok(f(&mut rng))
}

/// Builds Pillow's ordered scatter relocation map for GPU gather execution.
// VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
#[cfg(feature = "gpu")]
pub(crate) fn effect_spread_mapping(
    width: u32,
    height: u32,
    distance: u32,
) -> Result<Vec<u32>, PilError> {
    let indices = effect_spread_indices(width, height, distance)?;
    Ok(indices
        .into_iter()
        .map(|index| u32::try_from(index).unwrap_or(u32::MAX))
        .collect())
}

/// Builds a usize relocation map for native CPU sample gathering.
// VERIFY: source=reviewed@2027-01-02/platform-spread; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn effect_spread_indices(
    width: u32,
    height: u32,
    distance: u32,
) -> Result<Vec<usize>, PilError> {
    let pixels = checked_pixels(width, height, "effect_spread")?;
    let mut mapping = try_vec_with_capacity(pixels)?;
    mapping.extend(0..pixels);
    if distance == 0 || pixels == 0 {
        return Ok(mapping);
    }

    let distance_i32 = i32::try_from(distance)
        .map_err(|_| PilError::ValueError("effect_spread distance is too large".into()))?;
    let width_i32 = i32::try_from(width)
        .map_err(|_| PilError::ValueError("effect_spread width is too large".into()))?;
    let height_i32 = i32::try_from(height)
        .map_err(|_| PilError::ValueError("effect_spread height is too large".into()))?;
    let half_distance = distance_i32 / 2;

    if distance == 1 {
        effect_spread_advance_identity_rng(width, height)?;
        return Ok(mapping);
    }

    with_process_rng(|rng| {
        for y in 0..height_i32 {
            for x in 0..width_i32 {
                let source = y as usize * width as usize + x as usize;
                let destination_x = x + (rng.next() as i32 % distance_i32) - half_distance;
                let destination_y = y + (rng.next() as i32 % distance_i32) - half_distance;
                if destination_x >= 0
                    && destination_x < width_i32
                    && destination_y >= 0
                    && destination_y < height_i32
                {
                    let destination =
                        destination_y as usize * width as usize + destination_x as usize;
                    mapping[destination] = source;
                    mapping[source] = destination;
                } else {
                    // Pillow overwrites this position from the original image
                    // even if an earlier relocation wrote into it.
                    mapping[source] = source;
                }
            }
        }
    })?;
    Ok(mapping)
}

/// Advances the shared stream by the two draws consumed per pixel at distance one.
// VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
pub(crate) fn effect_spread_advance_identity_rng(width: u32, height: u32) -> Result<(), PilError> {
    let pixels = checked_pixels(width, height, "effect_spread")?;
    let steps = u64::try_from(pixels)
        .ok()
        .and_then(|pixels| pixels.checked_mul(2))
        .ok_or_else(|| PilError::ValueError("effect_spread RNG step count overflow".into()))?;
    with_process_rng(|rng| rng.advance(steps))?;
    Ok(())
}

/// Generates Pillow's L-mode Gaussian-noise samples in stream order.
// VERIFY: source=reviewed@2027-01-02/platform-noise; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn effect_noise_values(
    width: u32,
    height: u32,
    sigma: f64,
) -> Result<Vec<u8>, PilError> {
    let pixels = checked_pixels(width, height, "effect_noise")?;
    let mut values = try_vec_with_capacity(pixels)?;
    values.resize(pixels, 0u8);
    let sigma = f64::from(sigma as f32);
    with_process_rng(|rng| {
        let rand_scale = 2.0 / ProcessRand::MAX;
        for pixel in &mut values {
            let (v1, radius) = loop {
                let v1 = rng.next() as f64 * rand_scale - 1.0;
                let v2 = rng.next() as f64 * rand_scale - 1.0;
                let radius = v1 * v1 + v2 * v2;
                if radius < 1.0 {
                    break (v1, radius);
                }
            };
            let factor = (-2.0 * radius.ln() / radius).sqrt();
            let this = factor * v1;
            let value = 128.0 + sigma * this;
            *pixel = if value <= 0.0 {
                0
            } else if value >= 255.0 {
                255
            } else {
                value as u8
            };
        }
    })?;
    Ok(values)
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
fn checked_pixels(width: u32, height: u32, operation: &str) -> Result<usize, PilError> {
    usize::try_from(width)
        .ok()
        .and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .ok_or_else(|| PilError::ValueError(format!("{operation} image dimensions overflow")))
}
