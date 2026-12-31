//! Typed request decoding shared by the per-record MESH strategies.

use crate::compute::pool_cpu::ops::transform::ops::TransformRequest;
use crate::error::PilError;
use crate::pipeline::TransformMethod;

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
pub(crate) fn record_parameters(
    request: TransformRequest<'_>,
) -> Result<((i64, i64, i64, i64), [f64; 8]), PilError> {
    if !matches!(request.method, TransformMethod::Mesh) {
        return Err(PilError::InternalError(
            "Transform expected MESH parameters".into(),
        ));
    }
    let [x0, y0, x1, y1, a, b, c, d, e, f, g, h] = request.data else {
        return Err(PilError::InternalError(
            "Transform MESH record shape changed after admission".into(),
        ));
    };
    let coordinates = [*x0, *y0, *x1, *y1].map(to_coordinate);
    let [Some(x0), Some(y0), Some(x1), Some(y1)] = coordinates else {
        return Err(PilError::InternalError(
            "Transform MESH box changed after admission".into(),
        ));
    };
    Ok(((x0, y0, x1, y1), [*a, *b, *c, *d, *e, *f, *g, *h]))
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
fn to_coordinate(value: f64) -> Option<i64> {
    // Match the scalar MESH conversion: finite integral f64 values cast to
    // i64 with Rust's saturating float-to-int semantics at either bound.
    (value.is_finite() && value.fract() == 0.0).then_some(value as i64)
}

// VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
pub(crate) fn clipped_box(
    (x0, y0, x1, y1): (i64, i64, i64, i64),
    width: u32,
    height: u32,
) -> (usize, usize, usize, usize) {
    let clip_x = |value: i64| value.max(0).min(i64::from(width)) as usize;
    let clip_y = |value: i64| value.max(0).min(i64::from(height)) as usize;
    (clip_x(x0), clip_y(y0), clip_x(x1), clip_y(y1))
}
