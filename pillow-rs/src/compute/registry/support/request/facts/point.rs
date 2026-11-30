//! Point-specific request facts supplied to operation declarations.

use super::{RequestFacts, StrategyInputs};
use crate::raster::Mode;

impl StrategyInputs {
    /// Supplies Point's source, requested output mode, and table length.
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    #[must_use]
    pub const fn with_point_mode_output_lut(
        mut self,
        source_mode: Mode,
        target_mode: Mode,
        entries: usize,
    ) -> Self {
        self.request = RequestFacts::PointModeOutputLut {
            source_mode,
            target_mode,
            entries,
        };
        self
    }

    /// Supplies the expanded f64 table length to the exact-mode PointFloat contract.
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    #[must_use]
    pub const fn with_point_float_lut_entries(mut self, entries: usize) -> Self {
        self.request = RequestFacts::PointFloatLut { entries };
        self
    }
}
