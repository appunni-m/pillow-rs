//! Composition rules for adjacent native-byte point operations.

use crate::compute::pool_cpu::helpers::allocation::try_buffer_with_capacity;
use crate::pipeline::PipelineOp;
use crate::raster::Mode;

pub(crate) struct ComposedPointLut {
    pub(crate) operations: usize,
    pub(crate) bands: usize,
    pub(crate) values: Vec<u8>,
}

/// Compose a consecutive point-operation run only for the exact modes whose
/// Pillow semantics match a channel-major byte lookup table.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible-fallback; parity=pending; benchmark=pending
pub(crate) fn compose_run(ops: &[PipelineOp], mode: Mode) -> Option<ComposedPointLut> {
    let bands = match mode {
        Mode::ImageLuma8 => 1,
        Mode::ImageLumaA8 => 2,
        Mode::ImageRgb8 => 3,
        Mode::ImageRgba8 => 4,
        _ => return None,
    };
    let invert_count = ops
        .iter()
        .take_while(|op| matches!(op, PipelineOp::Invert))
        .count();
    if invert_count >= 2 {
        let values = build_lut(bands, |value| {
            if invert_count % 2 == 1 {
                u8::MAX - value
            } else {
                value
            }
        })?;
        return Some(ComposedPointLut {
            operations: invert_count,
            bands,
            values,
        });
    }

    let mut values = identity_lut(bands)?;
    let mut operations = 0;
    for op in ops {
        let next = operation_lut(op, bands)?;
        compose_lut(&mut values, &next, bands);
        operations += 1;
    }
    (operations >= 2).then_some(ComposedPointLut {
        operations,
        bands,
        values,
    })
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn is_identity(lut: &[u8], bands: usize) -> bool {
    lut.len() == bands.saturating_mul(256)
        && lut.chunks_exact(256).all(|table| {
            table
                .iter()
                .enumerate()
                .all(|(index, &value)| value == index as u8)
        })
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-fallback; parity=pending; benchmark=pending
fn identity_lut(bands: usize) -> Option<Vec<u8>> {
    build_lut(bands, |value| value)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-fallback; parity=pending; benchmark=pending
fn operation_lut(op: &PipelineOp, bands: usize) -> Option<Vec<u8>> {
    match op {
        PipelineOp::Invert => build_lut(bands, |value| u8::MAX - value),
        PipelineOp::Solarize { threshold } => build_lut(bands, |value| {
            if value >= *threshold {
                u8::MAX - value
            } else {
                value
            }
        }),
        PipelineOp::Posterize { bits } if (1..=8).contains(bits) => {
            let mask = !((1u8 << (8 - bits)) - 1);
            build_lut(bands, |value| value & mask)
        }
        PipelineOp::Eval { lut } if lut.len() == bands * 256 => {
            let mut copied = try_buffer_with_capacity(lut.len()).ok()?;
            copied.extend_from_slice(lut);
            Some(copied)
        }
        _ => None,
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible-fallback; parity=pending; benchmark=pending
fn build_lut(bands: usize, mut map: impl FnMut(u8) -> u8) -> Option<Vec<u8>> {
    let length = bands.checked_mul(256)?;
    let mut lut = try_buffer_with_capacity(length).ok()?;
    for _ in 0..bands {
        for value in 0u16..=255 {
            lut.push(map(value as u8));
        }
    }
    Some(lut)
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
fn compose_lut(composed: &mut [u8], next: &[u8], bands: usize) {
    for band in 0..bands {
        let offset = band * 256;
        for value in 0..256usize {
            composed[offset + value] = next[offset + composed[offset + value] as usize];
        }
    }
}
