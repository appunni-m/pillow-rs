//! A prepared implementation and its immutable selection receipt.

use crate::compute::registry::support::StrategySelection;

pub(crate) struct Prepared<S> {
    pub(crate) implementation: S,
    selection: StrategySelection,
}

impl<S> Prepared<S> {
    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    pub(crate) fn new(implementation: S, selection: StrategySelection) -> Self {
        Self {
            implementation,
            selection,
        }
    }

    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    pub(crate) fn selection(&self) -> &StrategySelection {
        &self.selection
    }

    // VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=pending
    pub(crate) fn composed_selections(&self) -> &[StrategySelection] {
        &[]
    }
}
