//! Rust implementation of the musl default rand() stream.

#[derive(Clone, Default)]
pub(crate) struct ProcessRand {
    state: u64,
}

impl ProcessRand {
    pub(crate) const MAX: f64 = 2_147_483_647.0;

    // VERIFY: source=reviewed@2027-01-02/musl-rand; parity=pending; benchmark=pending
    pub(crate) fn next(&mut self) -> u32 {
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.state >> 33) as u32
    }

    // VERIFY: source=reviewed@2027-01-02/musl-rand; parity=pending; benchmark=pending
    pub(super) fn advance(&mut self, steps: u64) {
        let mut exponent = steps;
        let mut multiplier = 6_364_136_223_846_793_005u64;
        let mut increment = 1u64;
        while exponent != 0 {
            if exponent & 1 != 0 {
                self.state = self.state.wrapping_mul(multiplier).wrapping_add(increment);
            }
            increment = increment.wrapping_mul(multiplier.wrapping_add(1));
            multiplier = multiplier.wrapping_mul(multiplier);
            exponent >>= 1;
        }
    }
}
