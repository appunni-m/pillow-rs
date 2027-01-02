//! Rust implementation of the Darwin default rand() stream.

#[derive(Clone)]
pub(crate) struct ProcessRand {
    state: u32,
}

impl Default for ProcessRand {
    // VERIFY: source=reviewed@2027-01-02/darwin-rand; parity=pending; benchmark=pending
    fn default() -> Self {
        Self { state: 1 }
    }
}

impl ProcessRand {
    pub(crate) const MAX: f64 = 2_147_483_647.0;

    // VERIFY: source=reviewed@2027-01-02/darwin-rand; parity=pending; benchmark=pending
    pub(crate) fn next(&mut self) -> u32 {
        self.state = (u64::from(self.state) * 16_807 % 2_147_483_647) as u32;
        self.state
    }

    // VERIFY: source=reviewed@2027-01-02/darwin-rand; parity=pending; benchmark=pending
    pub(super) fn advance(&mut self, steps: u64) {
        const MODULUS: u64 = 2_147_483_647;
        let mut exponent = steps;
        let mut factor = 16_807u64;
        let mut multiplier = 1u64;
        while exponent != 0 {
            if exponent & 1 != 0 {
                multiplier = multiplier * factor % MODULUS;
            }
            factor = factor * factor % MODULUS;
            exponent >>= 1;
        }
        self.state = (u64::from(self.state) * multiplier % MODULUS) as u32;
    }
}
