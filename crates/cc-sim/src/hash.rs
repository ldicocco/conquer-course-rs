//! A stable 64-bit hash (FNV-1a) for states, courses and tapes.
//!
//! `std::hash` makes no promise that a hash stays the same across Rust versions or
//! platforms, so golden files and server checks use this one. Floats are hashed by
//! their bits: two states are equal only if every bit is equal.

// ANCHOR: hasher
const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

#[derive(Clone, Copy, Debug)]
pub struct StableHasher(u64);

impl Default for StableHasher {
    fn default() -> Self {
        Self(OFFSET)
    }
}

impl StableHasher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(PRIME);
        }
        self
    }

    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.bytes(&[v])
    }

    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    pub fn f32(&mut self, v: f32) -> &mut Self {
        self.u32(v.to_bits())
    }

    pub fn finish(&self) -> u64 {
        self.0
    }
}
// ANCHOR_END: hasher

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    // ANCHOR: known_vectors
    fn known_vectors() {
        // Reference values of 64-bit FNV-1a.
        assert_eq!(StableHasher::new().finish(), 0xcbf2_9ce4_8422_2325);
        assert_eq!(
            StableHasher::new().bytes(b"a").finish(),
            0xaf63_dc4c_8601_ec8c
        );
        assert_eq!(
            StableHasher::new().bytes(b"foobar").finish(),
            0x8594_4171_f739_67e8
        );
    }
    // ANCHOR_END: known_vectors

    #[test]
    // ANCHOR: floats_bits
    fn floats_hash_by_bits() {
        let a = StableHasher::new().f32(0.0).finish();
        let b = StableHasher::new().f32(-0.0).finish();
        assert_ne!(a, b);
    }
    // ANCHOR_END: floats_bits
}
