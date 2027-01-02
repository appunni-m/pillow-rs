//! Rust implementation of the Windows CRT default rand() stream.

#[derive(Clone)]
pub(crate) struct ProcessRand {
    state: u32,
}

impl Default for ProcessRand {
    // VERIFY: source=reviewed@2027-01-02/windows-rand; parity=pending; benchmark=pending
    fn default() -> Self {
        Self { state: 1 }
    }
}

impl ProcessRand {
    pub(crate) const MAX: f64 = 32_767.0;

    // VERIFY: source=reviewed@2027-01-02/windows-rand; parity=pending; benchmark=pending
    pub(crate) fn next(&mut self) -> u32 {
        self.state = self.state.wrapping_mul(214_013).wrapping_add(2_531_011);
        (self.state >> 16) & 0x7fff
    }

    // VERIFY: source=reviewed@2027-01-02/windows-rand; parity=pending; benchmark=pending
    pub(super) fn advance(&mut self, steps: u64) {
        let mut exponent = steps;
        let mut multiplier = 214_013u32;
        let mut increment = 2_531_011u32;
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
