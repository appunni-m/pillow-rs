//! Convert-specific request facts supplied to operation declarations.

use super::{RequestFacts, StrategyInputs};
use crate::raster::Mode;

impl StrategyInputs {
    /// Supplies Convert's exact typed output identity.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    #[must_use]
    pub const fn with_convert_target(mut self, target_mode: Mode) -> Self {
        self.request = RequestFacts::ConvertTarget {
            target_mode,
            no_dither: false,
            adaptive_palette: false,
        };
        self
    }

    /// Supplies Convert's exact target and explicit no-dither selection.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    #[must_use]
    pub const fn with_convert_target_and_no_dither(
        mut self,
        target_mode: Mode,
        no_dither: bool,
    ) -> Self {
        self.request = RequestFacts::ConvertTarget {
            target_mode,
            no_dither,
            adaptive_palette: false,
        };
        self
    }

    /// Supplies ConvertMatrix's exact target identity and coefficient count.
    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    #[must_use]
    pub const fn with_convert_matrix(mut self, target_mode: Mode, coefficients: usize) -> Self {
        self.request = RequestFacts::ConvertMatrix {
            target_mode,
            coefficients,
        };
        self
    }
}
