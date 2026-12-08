use crate::checked_dims::{try_copy_slice, try_vec_with_capacity};
use crate::error::PilError;

/// Numeric component kind retained while P Draw resolves a palette tuple.
#[derive(Debug, Clone, PartialEq)]
pub enum PaletteColorComponent {
    /// An integer that fits the core tuple carrier.
    Integer(i64),
    /// An arbitrary-size integer outside the core tuple carrier, stored as a
    /// normalized sign and big-endian magnitude.
    WideInteger {
        /// Whether the original integer was negative.
        negative: bool,
        /// Absolute value as a normalized big-endian byte sequence.
        magnitude: Vec<u8>,
    },
    /// A floating-point component whose kind affects `bytes(tuple)` errors.
    Float(f64),
}

impl PaletteColorComponent {
    /// Converts an integral floating-point input to its exact integer value.
    #[doc(hidden)]
    // VERIFY: source=reviewed@2026-12-07; allocation=TODO; parity=pending; benchmark=pending
    pub fn from_integral_f64(value: f64) -> Option<Self> {
        if !value.is_finite() || value.fract() != 0.0 {
            return None;
        }
        if value >= i64::MIN as f64 && value < -(i64::MIN as f64) {
            return Some(Self::Integer(value as i64));
        }
        let (negative, magnitude) = float_integer_magnitude(value)?;
        Some(Self::WideInteger {
            negative,
            magnitude,
        })
    }
}

/// Clones parsed palette components while reserving the outer vector and
/// arbitrary-size integer magnitudes fallibly.
// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn try_clone_palette_components(
    components: &[PaletteColorComponent],
) -> Result<Vec<PaletteColorComponent>, PilError> {
    let mut cloned = try_vec_with_capacity(components.len())?;
    for component in components {
        cloned.push(match component {
            PaletteColorComponent::Integer(value) => PaletteColorComponent::Integer(*value),
            PaletteColorComponent::WideInteger {
                negative,
                magnitude,
            } => PaletteColorComponent::WideInteger {
                negative: *negative,
                magnitude: try_copy_slice(magnitude)?,
            },
            PaletteColorComponent::Float(value) => PaletteColorComponent::Float(*value),
        });
    }
    Ok(cloned)
}

fn float_integer_magnitude(value: f64) -> Option<(bool, Vec<u8>)> {
    if !value.is_finite() || value.fract() != 0.0 {
        return None;
    }
    if value == 0.0 {
        return Some((false, Vec::new()));
    }

    let bits = value.abs().to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32 - 1023;
    let significand = (bits & ((1_u64 << 52) - 1)) | (1_u64 << 52);
    let (integer, shift) = if exponent < 52 {
        (significand >> (52 - exponent) as u32, 0)
    } else {
        (significand, (exponent - 52) as usize)
    };
    let mut magnitude = integer.to_be_bytes().to_vec();
    while magnitude.first() == Some(&0) {
        magnitude.remove(0);
    }
    if shift != 0 {
        let byte_shift = shift / 8;
        let bit_shift = shift % 8;
        if bit_shift != 0 {
            let mut carry = 0_u16;
            for byte in magnitude.iter_mut().rev() {
                let shifted = (u16::from(*byte) << bit_shift) | carry;
                *byte = shifted as u8;
                carry = shifted >> 8;
            }
            if carry != 0 {
                magnitude.insert(0, carry as u8);
            }
        }
        magnitude.resize(magnitude.len() + byte_shift, 0);
    }
    Some((value.is_sign_negative(), magnitude))
}

// VERIFY: source=reviewed@2026-12-07; allocation=none; parity=pending; benchmark=pending
fn integer_matches_magnitude(value: i64, negative: bool, magnitude: &[u8]) -> bool {
    if value == 0 {
        return !negative && magnitude.is_empty();
    }
    if value.is_negative() != negative {
        return false;
    }
    let bytes = value.unsigned_abs().to_be_bytes();
    let Some(first) = bytes.iter().position(|byte| *byte != 0) else {
        return false;
    };
    &bytes[first..] == magnitude
}

// VERIFY: source=reviewed@2026-12-07; allocation=none; parity=pending; benchmark=pending
fn float_matches_magnitude(value: f64, negative: bool, magnitude: &[u8]) -> bool {
    if !value.is_finite() || value.fract() != 0.0 {
        return false;
    }
    if value == 0.0 {
        return !negative && magnitude.is_empty();
    }
    if value.is_sign_negative() != negative {
        return false;
    }

    let bits = value.abs().to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32 - 1023;
    let significand = (bits & ((1_u64 << 52) - 1)) | (1_u64 << 52);
    let (integer, shift) = if exponent < 52 {
        (significand >> (52 - exponent) as u32, 0)
    } else {
        (significand, (exponent - 52) as usize)
    };
    let bytes = integer.to_be_bytes();
    let Some(first) = bytes.iter().position(|byte| *byte != 0) else {
        return false;
    };
    let bit_shift = shift % 8;
    let byte_shift = shift / 8;
    let mut shifted = bytes;
    let mut carry = 0_u16;
    if bit_shift != 0 {
        for byte in shifted[first..].iter_mut().rev() {
            let value = (u16::from(*byte) << bit_shift) | carry;
            *byte = value as u8;
            carry = value >> 8;
        }
    }

    let carry_len: usize = if carry != 0 { 1 } else { 0 };
    let expected_len = carry_len
        .checked_add(shifted.len() - first)
        .and_then(|length| length.checked_add(byte_shift));
    if expected_len != Some(magnitude.len()) {
        return false;
    }
    let mut cursor = 0;
    if carry != 0 {
        if magnitude[0] != carry as u8 {
            return false;
        }
        cursor += 1;
    }
    for &byte in &shifted[first..] {
        if magnitude[cursor] != byte {
            return false;
        }
        cursor += 1;
    }
    magnitude[cursor..].iter().all(|&byte| byte == 0)
}

fn wide_integer_equals(
    negative: bool,
    magnitude: &[u8],
    other_negative: bool,
    other_magnitude: &[u8],
) -> bool {
    negative == other_negative && magnitude == other_magnitude
}

// VERIFY: source=reviewed@2026-12-07; allocation=none; parity=pending; benchmark=pending
pub(super) fn palette_components_equal(
    left: &[PaletteColorComponent],
    right: &[PaletteColorComponent],
) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|(left, right)| match (left, right) {
            (PaletteColorComponent::Integer(left), PaletteColorComponent::Integer(right)) => {
                left == right
            }
            (
                PaletteColorComponent::WideInteger {
                    negative: left_negative,
                    magnitude: left_magnitude,
                },
                PaletteColorComponent::WideInteger {
                    negative: right_negative,
                    magnitude: right_magnitude,
                },
            ) => wide_integer_equals(
                *left_negative,
                left_magnitude,
                *right_negative,
                right_magnitude,
            ),
            (PaletteColorComponent::Float(left), PaletteColorComponent::Float(right)) => {
                left == right
            }
            (PaletteColorComponent::Integer(integer), PaletteColorComponent::Float(float))
            | (PaletteColorComponent::Float(float), PaletteColorComponent::Integer(integer)) => {
                float.is_finite()
                    && float.fract() == 0.0
                    && *float >= i64::MIN as f64
                    && *float < -(i64::MIN as f64)
                    && (*float as i64) == *integer
            }
            (
                PaletteColorComponent::WideInteger {
                    negative,
                    magnitude,
                },
                PaletteColorComponent::Float(float),
            )
            | (
                PaletteColorComponent::Float(float),
                PaletteColorComponent::WideInteger {
                    negative,
                    magnitude,
                },
            ) => float_matches_magnitude(*float, *negative, magnitude),
            (
                PaletteColorComponent::WideInteger {
                    negative,
                    magnitude,
                },
                PaletteColorComponent::Integer(integer),
            )
            | (
                PaletteColorComponent::Integer(integer),
                PaletteColorComponent::WideInteger {
                    negative,
                    magnitude,
                },
            ) => integer_matches_magnitude(*integer, *negative, magnitude),
        })
}

pub(super) fn palette_component_matches_byte(component: &PaletteColorComponent, byte: u8) -> bool {
    match component {
        PaletteColorComponent::Integer(value) => *value == i64::from(byte),
        PaletteColorComponent::WideInteger { .. } => false,
        PaletteColorComponent::Float(value) => *value == f64::from(byte),
    }
}

pub(super) fn palette_component_to_byte(component: &PaletteColorComponent) -> Result<u8, PilError> {
    match component {
        PaletteColorComponent::Integer(value) => u8::try_from(*value)
            .map_err(|_| PilError::ValueError("bytes must be in range(0, 256)".into())),
        PaletteColorComponent::WideInteger { .. } => Err(PilError::ValueError(
            "bytes must be in range(0, 256)".into(),
        )),
        PaletteColorComponent::Float(_) => Err(PilError::TypeError(
            "'float' object cannot be interpreted as an integer".into(),
        )),
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(super) fn expand_palette_metadata(
    palette: Vec<u8>,
    rgba: bool,
) -> Result<(Vec<u8>, Option<Vec<u8>>), PilError> {
    if !rgba {
        return Ok((palette, None));
    }
    let rgb_length = (palette.len() / 4)
        .checked_mul(3)
        .ok_or_else(|| PilError::MemoryError("RGB palette size overflows".into()))?;
    let alpha_length = palette.len() / 4;
    let mut rgb = try_vec_with_capacity(rgb_length)?;
    let mut alpha = try_vec_with_capacity(alpha_length)?;
    for color in palette.chunks_exact(4) {
        rgb.extend_from_slice(&color[..3]);
        alpha.push(color[3]);
    }
    Ok((rgb, Some(alpha)))
}
