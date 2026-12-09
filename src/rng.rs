/// Tiny xorshift. Visual RNG only; not Python's Mersenne Twister.
pub struct Rng {
    s: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { s: seed | 1 }
    }

    /// `BEAR_VIZ_SEED=<n>` pins the seed. Only used by bench/ so two builds can
    /// be compared on the same random trajectory instead of eyeballing noise.
    pub fn from_entropy() -> Self {
        if let Ok(v) = std::env::var("BEAR_VIZ_SEED") {
            if let Ok(n) = v.parse::<u64>() {
                return Self::new(n.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            }
        }
        let mut seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        seed ^= std::process::id() as u64;
        Self::new(seed)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.s;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.s = x;
        x
    }

    pub fn random(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }

    pub fn randrange(&mut self, n: usize) -> usize {
        if n <= 1 {
            return 0;
        }
        (self.random() * n as f64) as usize % n
    }

    pub fn randint(&mut self, a: i32, b: i32) -> i32 {
        if b <= a {
            return a;
        }
        a + self.randrange((b - a + 1) as usize) as i32
    }

    pub fn chance(&mut self, p: f64) -> bool {
        self.random() < p
    }

    pub fn shuffle<T>(&mut self, xs: &mut [T]) {
        for i in (1..xs.len()).rev() {
            let j = self.randrange(i + 1);
            xs.swap(i, j);
        }
    }
}
