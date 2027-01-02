//! Shared Entropy arithmetic selected by the injected CPU architecture.

use crate::compute::Architecture;
use crate::compute::registry::support::{
    ImplementationSupport, OperationId, StrategyGuard, StrategySelection,
};
use crate::error::PilError;
use crate::raster::Mode;

// VERIFY: source=reviewed@2027-01-02/entropy-strategy; parity=pending; benchmark=pending
pub(crate) const fn architecture(mode: Mode) -> ImplementationSupport {
    ImplementationSupport::cpu(
        OperationId::Entropy,
        mode,
        Architecture::Aarch64,
        cfg!(target_arch = "aarch64"),
        &[],
        StrategyGuard::Always,
    )
}

/// Arithmetic sequence selected once before reducing histogram bins.
pub(crate) enum EntropyStrategy {
    Default,
    Aarch64,
}

impl EntropyStrategy {
    // VERIFY: source=reviewed@2027-01-02/entropy-strategy; parity=pending; benchmark=pending
    pub(crate) fn select(selection: StrategySelection, mode: Mode) -> Result<Self, PilError> {
        let implementation = selection.implementation;
        if implementation.operation != OperationId::Entropy || implementation.mode != mode {
            return Err(PilError::InternalError(
                "Entropy selection did not match its operation and mode".into(),
            ));
        }
        match implementation.architecture {
            Architecture::Default => Ok(Self::Default),
            Architecture::Aarch64 => Ok(Self::Aarch64),
            arch => Err(PilError::InternalError(format!(
                "Entropy has no {arch:?} strategy"
            ))),
        }
    }

    // VERIFY: source=reviewed@2027-01-02/entropy-strategy; parity=pending; benchmark=pending
    pub(crate) fn from_bins(&self, bins: &[u32]) -> f64 {
        match self {
            Self::Default => entropy_from_bins::<false>(bins),
            Self::Aarch64 => entropy_from_bins::<true>(bins),
        }
    }

    // VERIFY: source=reviewed@2027-01-02/entropy-strategy; parity=pending; benchmark=pending
    pub(crate) fn equal_channel_bins(&self, mode: Mode) -> Option<f64> {
        match self {
            Self::Default => equal_channel_bins::<false>(mode),
            Self::Aarch64 => equal_channel_bins::<true>(mode),
        }
    }
}

// VERIFY: source=reviewed@2027-01-02/entropy-strategy; parity=pending; benchmark=pending
fn entropy_from_bins<const FUSED: bool>(bins: &[u32]) -> f64 {
    let total = bins.iter().map(|&count| u64::from(count)).sum::<u64>() as f64;
    if total == 0.0 {
        return f64::NAN;
    }
    let mut entropy = 0.0;
    for &count in bins {
        if count > 0 {
            let probability = f64::from(count) / total;
            entropy = accumulate::<FUSED>(probability * probability.ln(), entropy);
        }
    }
    -entropy
}

// VERIFY: source=reviewed@2027-01-02/entropy-strategy; parity=pending; benchmark=pending
#[inline]
fn accumulate<const FUSED: bool>(contribution: f64, entropy: f64) -> f64 {
    if FUSED {
        contribution.mul_add(std::f64::consts::LOG2_E, entropy)
    } else {
        contribution * std::f64::consts::LOG2_E + entropy
    }
}

// VERIFY: source=reviewed@2027-01-02/entropy-strategy; parity=pending; benchmark=pending
fn equal_channel_bins<const FUSED: bool>(mode: Mode) -> Option<f64> {
    let (band_count, probability): (u32, f64) = match mode {
        Mode::ImageRgb8 => (3, 1.0 / 3.0),
        Mode::ImageCmyk8 => (4, 0.25),
        _ => return None,
    };
    let contribution = probability * probability.ln();
    let mut entropy = 0.0;
    for _ in 0..band_count {
        entropy = accumulate::<FUSED>(contribution, entropy);
    }
    Some(-entropy)
}
