use super::ellipse::EllipseState;

// Arc, chord, and pie clipping expressions contain at most four half-plane
// leaves, so both their expression nodes and normalized row intervals fit in
// fixed inline storage.
const MAX_CLIP_INTERVALS: usize = 4;
const MAX_CLIP_NODES: usize = MAX_CLIP_INTERVALS * 2 - 1;
type Interval = (i32, i32);

#[derive(Clone, Copy)]
enum ClipExpr {
    Empty,
    HalfPlane { a: f64, b: f64, c: f64 },
    And { left: usize, right: usize },
    Or { left: usize, right: usize },
}

#[derive(Clone, Copy)]
pub(super) struct ClipNode {
    nodes: [ClipExpr; MAX_CLIP_NODES],
    len: usize,
    root: usize,
}

impl ClipNode {
    // VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
    fn combine(left: Self, right: Self, is_and: bool) -> Self {
        let right_offset = left.len;
        let root = right_offset + right.len;
        debug_assert!(root < MAX_CLIP_NODES);
        let mut nodes = [ClipExpr::Empty; MAX_CLIP_NODES];
        nodes[..left.len].copy_from_slice(&left.nodes[..left.len]);
        for (index, expression) in right.nodes[..right.len].iter().copied().enumerate() {
            nodes[right_offset + index] = expression.with_offset(right_offset);
        }
        nodes[root] = if is_and {
            ClipExpr::And {
                left: left.root,
                right: right.root + right_offset,
            }
        } else {
            ClipExpr::Or {
                left: left.root,
                right: right.root + right_offset,
            }
        };
        Self {
            nodes,
            len: root + 1,
            root,
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
    fn transpose(&mut self) {
        for expression in &mut self.nodes[..self.len] {
            if let ClipExpr::HalfPlane { a, b, .. } = expression {
                std::mem::swap(a, b);
            }
        }
    }
}

impl ClipExpr {
    // VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
    fn with_offset(self, offset: usize) -> Self {
        match self {
            Self::And { left, right } => Self::And {
                left: left + offset,
                right: right + offset,
            },
            Self::Or { left, right } => Self::Or {
                left: left + offset,
                right: right + offset,
            },
            expression => expression,
        }
    }
}

#[derive(Clone, Copy)]
struct IntervalSet {
    values: [Interval; MAX_CLIP_INTERVALS],
    len: usize,
}

impl IntervalSet {
    // VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
    fn empty() -> Self {
        Self {
            values: [(0, 0); MAX_CLIP_INTERVALS],
            len: 0,
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
    fn push(&mut self, interval: Interval) {
        debug_assert!(self.len < MAX_CLIP_INTERVALS);
        self.values[self.len] = interval;
        self.len += 1;
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
    fn as_slice(&self) -> &[Interval] {
        &self.values[..self.len]
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
fn union_intervals(mut intervals: IntervalSet) -> IntervalSet {
    intervals.values[..intervals.len].sort_unstable();
    let mut merged_len = 0;
    for read in 0..intervals.len {
        let (left, right) = intervals.values[read];
        if merged_len != 0 && left <= intervals.values[merged_len - 1].1.saturating_add(1) {
            intervals.values[merged_len - 1].1 = intervals.values[merged_len - 1].1.max(right);
        } else {
            intervals.values[merged_len] = (left, right);
            merged_len += 1;
        }
    }
    intervals.len = merged_len;
    intervals
}

// VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
fn intersect_intervals(left: &IntervalSet, right: &IntervalSet) -> IntervalSet {
    let mut intersections = IntervalSet::empty();
    let mut left_index = 0;
    let mut right_index = 0;
    while left_index < left.len && right_index < right.len {
        let (left_start, left_end) = left.values[left_index];
        let (right_start, right_end) = right.values[right_index];
        let start = left_start.max(right_start);
        let end = left_end.min(right_end);
        if start <= end {
            intersections.push((start, end));
        }
        if left_end < right_end {
            left_index += 1;
        } else {
            right_index += 1;
        }
    }
    union_intervals(intersections)
}

// VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
fn clip_intervals(node: Option<&ClipNode>, x0: i32, y: i32, x1: i32) -> IntervalSet {
    let Some(node) = node else {
        let mut intervals = IntervalSet::empty();
        intervals.push((x0, x1));
        return intervals;
    };
    clip_expression_intervals(node, node.root, x0, y, x1)
}

// VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
fn clip_expression_intervals(
    node: &ClipNode,
    index: usize,
    x0: i32,
    y: i32,
    x1: i32,
) -> IntervalSet {
    match node.nodes[index] {
        ClipExpr::Empty => IntervalSet::empty(),
        ClipExpr::HalfPlane { a, b, c } => {
            const EPSILON: f64 = 1e-9;
            let mut x0 = x0;
            let mut x1 = x1;
            let y = f64::from(y);
            if a.abs() < EPSILON {
                if b * y + c < -EPSILON {
                    return IntervalSet::empty();
                }
            } else {
                let intersection_x = -(b * y + c) / a;
                if a * f64::from(x0) + b * y + c < EPSILON {
                    x0 = f64::from(x0).max(intersection_x).round() as i32;
                }
                if a * f64::from(x1) + b * y + c < EPSILON {
                    x1 = f64::from(x1).min(intersection_x).round() as i32;
                }
            }
            if x0 <= x1 {
                let mut intervals = IntervalSet::empty();
                intervals.push((x0, x1));
                intervals
            } else {
                IntervalSet::empty()
            }
        }
        ClipExpr::And { left, right } => {
            let left = clip_expression_intervals(node, left, x0, y, x1);
            let right = clip_expression_intervals(node, right, x0, y, x1);
            intersect_intervals(&left, &right)
        }
        ClipExpr::Or { left, right } => {
            let mut intervals = clip_expression_intervals(node, left, x0, y, x1);
            let right = clip_expression_intervals(node, right, x0, y, x1);
            for interval in right.as_slice() {
                intervals.push(*interval);
            }
            union_intervals(intervals)
        }
    }
}

pub(crate) struct ClipEllipseState {
    ellipse: EllipseState,
    root: Option<ClipNode>,
    buffer: [(i32, i32, i32); MAX_CLIP_INTERVALS],
    buffer_head: usize,
    buffer_len: usize,
}

impl ClipEllipseState {
    // VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
    fn new(ellipse: EllipseState, root: Option<ClipNode>) -> Self {
        Self {
            ellipse,
            root,
            buffer: [(0, 0, 0); MAX_CLIP_INTERVALS],
            buffer_head: 0,
            buffer_len: 0,
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
    fn next(&mut self) -> Option<(i32, i32, i32)> {
        while self.buffer_len == 0 {
            let (x0, y, x1) = self.ellipse.next()?;
            for &(left, right) in clip_intervals(self.root.as_ref(), x0, y, x1).as_slice() {
                let write = (self.buffer_head + self.buffer_len) % MAX_CLIP_INTERVALS;
                self.buffer[write] = (left, y, right);
                self.buffer_len += 1;
            }
        }
        let span = self.buffer[self.buffer_head];
        self.buffer_head = (self.buffer_head + 1) % MAX_CLIP_INTERVALS;
        self.buffer_len -= 1;
        if self.buffer_len == 0 {
            self.buffer_head = 0;
        }
        Some(span)
    }
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn normalize_angles(mut start: f32, mut end: f32) -> (f32, f32) {
    if end - start >= 360.0 {
        return (0.0, 360.0);
    }
    start = if start < 0.0 {
        360.0 - ((-start) % 360.0)
    } else {
        start
    } % 360.0;
    end = start
        + if end < start {
            360.0 - ((start - end) % 360.0)
        } else {
            (end - start) % 360.0
        };
    (start, end)
}

// VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
pub(super) fn clip(a: f64, b: f64, c: f64) -> ClipNode {
    let mut nodes = [ClipExpr::Empty; MAX_CLIP_NODES];
    nodes[0] = ClipExpr::HalfPlane { a, b, c };
    ClipNode {
        nodes,
        len: 1,
        root: 0,
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
pub(super) fn and(left: ClipNode, right: ClipNode) -> ClipNode {
    ClipNode::combine(left, right, true)
}

// VERIFY: source=reviewed@2026-12-07; allocation=stack-only; parity=pending; benchmark=pending
pub(super) fn or(left: ClipNode, right: ClipNode) -> ClipNode {
    ClipNode::combine(left, right, false)
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn arc_clip_state(a: i32, b: i32, width: i32, start: f32, end: f32) -> ClipEllipseState {
    if a < b {
        let mut state = arc_clip_state(b, a, width, 90.0 - end, 90.0 - start);
        state.ellipse = EllipseState::new(a, b, width);
        if let Some(root) = state.root.as_mut() {
            root.transpose();
        }
        return state;
    }

    let (start, end) = normalize_angles(start, end);
    let root = if end == start + 360.0 {
        None
    } else {
        let start_radians = f64::from(start).to_radians();
        let end_radians = f64::from(end).to_radians();
        let axis_delta = (i64::from(a) * i64::from(a) - i64::from(b) * i64::from(b)) as f64;
        let left = clip(
            -f64::from(a) * start_radians.sin(),
            f64::from(b) * start_radians.cos(),
            axis_delta * (f64::from(start) * std::f64::consts::PI / 90.0).sin() / 2.0,
        );
        let right = clip(
            f64::from(a) * end_radians.sin(),
            -f64::from(b) * end_radians.cos(),
            -axis_delta * (f64::from(end) * std::f64::consts::PI / 90.0).sin() / 2.0,
        );
        if start % 180.0 == 0.0 || end % 180.0 == 0.0 {
            Some(if end - start < 180.0 {
                and(left, right)
            } else {
                or(left, right)
            })
        } else if (((start / 180.0) as i32 + (end / 180.0) as i32) % 2) == 1 {
            let start_half_plane = clip(
                0.0,
                if ((start / 180.0) as i32) % 2 == 0 {
                    1.0
                } else {
                    -1.0
                },
                0.0,
            );
            let end_half_plane = clip(
                0.0,
                if ((end / 180.0) as i32) % 2 == 0 {
                    1.0
                } else {
                    -1.0
                },
                0.0,
            );
            Some(or(and(start_half_plane, left), and(end_half_plane, right)))
        } else {
            let combine = |left, right| {
                if end - start < 180.0 {
                    and(left, right)
                } else {
                    or(left, right)
                }
            };
            Some(combine(
                combine(left, right),
                clip(
                    0.0,
                    if !(180.0..=540.0).contains(&end) {
                        1.0
                    } else {
                        -1.0
                    },
                    0.0,
                ),
            ))
        }
    };
    ClipEllipseState::new(EllipseState::new(a, b, width), root)
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn chord_clip_state(
    a: i32,
    b: i32,
    width: i32,
    start: f32,
    end: f32,
) -> ClipEllipseState {
    let start = f64::from(start).to_radians();
    let end = f64::from(end).to_radians();
    let start_x = f64::from(a) * start.cos();
    let end_x = f64::from(a) * end.cos();
    let start_y = f64::from(b) * start.sin();
    let end_y = f64::from(b) * end.sin();
    let line_a = end_y - start_y;
    let line_b = start_x - end_x;
    let line_c = -(line_a * start_x + line_b * start_y);
    ClipEllipseState::new(
        EllipseState::new(a, b, width),
        Some(clip(line_a, line_b, line_c)),
    )
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn chord_line_clip_state(
    a: i32,
    b: i32,
    width: i32,
    start: f32,
    end: f32,
) -> ClipEllipseState {
    let start = f64::from(start).to_radians();
    let end = f64::from(end).to_radians();
    let start_x = f64::from(a) * start.cos();
    let end_x = f64::from(a) * end.cos();
    let start_y = f64::from(b) * start.sin();
    let end_y = f64::from(b) * end.sin();
    let line_a = end_y - start_y;
    let line_b = start_x - end_x;
    let line_c = -(line_a * start_x + line_b * start_y);
    let opposite_c = 2.0 * f64::from(width) * (line_a * line_a + line_b * line_b).sqrt() - line_c;
    ClipEllipseState::new(
        EllipseState::new(a, b, a.saturating_add(b).saturating_add(1)),
        Some(and(
            clip(line_a, line_b, line_c),
            clip(-line_a, -line_b, opposite_c),
        )),
    )
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn pie_side_clip_state(a: i32, b: i32, width: i32, angle: f32) -> ClipEllipseState {
    let angle = f64::from(angle).to_radians();
    let x = f64::from(a) * angle.cos();
    let y = f64::from(b) * angle.sin();
    let line_a = -y;
    let line_b = x;
    let line_c = f64::from(width) * (line_a * line_a + line_b * line_b).sqrt();
    ClipEllipseState::new(
        EllipseState::new(a, b, a.saturating_add(b).saturating_add(1)),
        Some(and(
            and(clip(line_a, line_b, line_c), clip(-line_a, -line_b, line_c)),
            clip(line_b, -line_a, 0.0),
        )),
    )
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn pie_clip_state(a: i32, b: i32, width: i32, start: f32, end: f32) -> ClipEllipseState {
    let start_radians = f64::from(start).to_radians();
    let end_radians = f64::from(end).to_radians();
    let start_x = f64::from(a) * start_radians.cos();
    let end_x = f64::from(a) * end_radians.cos();
    let start_y = f64::from(b) * start_radians.sin();
    let end_y = f64::from(b) * end_radians.sin();
    let left = clip(-start_y, start_x, 0.0);
    let right = clip(end_y, -end_x, 0.0);
    let mut root = if end - start < 180.0 {
        and(left, right)
    } else {
        or(left, right)
    };
    if end - start < 90.0 {
        root = and(
            root,
            clip((start_x + end_x) / 2.0, (start_y + end_y) / 2.0, 0.0),
        );
    }
    ClipEllipseState::new(EllipseState::new(a, b, width), Some(root))
}

// VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
pub(crate) fn for_each_clipped_ellipse_span<F>(
    x0: i32,
    y0: i32,
    a: i32,
    b: i32,
    mut state: ClipEllipseState,
    mut visit: F,
) where
    F: FnMut(i32, i32, i32),
{
    while let Some((segment_x0, segment_y, segment_x1)) = state.next() {
        let map_coordinate = |origin: i32, offset: i32, diameter: i32| {
            (i64::from(origin) + (i64::from(offset) + i64::from(diameter)) / 2)
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        };
        visit(
            map_coordinate(x0, segment_x0, a),
            map_coordinate(y0, segment_y, b),
            map_coordinate(x0, segment_x1, a),
        );
    }
}
