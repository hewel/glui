// xorshift32: keep the corpus independent of platform word size and crate versions.
pub struct Seed(pub u32);

impl Seed {
    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    pub fn below(&mut self, bound: usize) -> usize {
        self.next() as usize % bound
    }
}
