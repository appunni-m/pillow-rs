//! Rust implementation of the default glibc rand() stream.

#[derive(Clone)]
pub(crate) struct ProcessRand {
    state: [u32; 31],
    front: usize,
    rear: usize,
}

impl Default for ProcessRand {
    // VERIFY: source=reviewed@2027-01-02/glibc-rand; parity=pending; benchmark=pending
    fn default() -> Self {
        let mut state = [0; 31];
        state[0] = 1;
        for i in 1..state.len() {
            state[i] = (u64::from(state[i - 1]) * 16_807 % 2_147_483_647) as u32;
        }
        let mut rng = Self {
            state,
            front: 3,
            rear: 0,
        };
        for _ in 0..310 {
            rng.next();
        }
        rng
    }
}

impl ProcessRand {
    pub(crate) const MAX: f64 = 2_147_483_647.0;

    // VERIFY: source=reviewed@2027-01-02/glibc-rand; parity=pending; benchmark=pending
    pub(crate) fn next(&mut self) -> u32 {
        let value = self.state[self.front].wrapping_add(self.state[self.rear]);
        self.state[self.front] = value;
        self.front = (self.front + 1) % self.state.len();
        self.rear = (self.rear + 1) % self.state.len();
        value >> 1
    }

    // VERIFY: source=reviewed@2027-01-02/glibc-rand; parity=pending; benchmark=pending
    pub(super) fn advance(&mut self, steps: u64) {
        for _ in 0..steps {
            self.next();
        }
    }
}
