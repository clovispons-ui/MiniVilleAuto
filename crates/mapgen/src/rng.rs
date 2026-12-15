//! Petit générateur pseudo-aléatoire xorshift64 : déterministe, sans crate `rand`.
//!
//! Partagé avec le jeu (`core.rs` le réexporte) : le stationnement l'utilise ici, les alarmes là-bas.

/// Graine de secours : xorshift renvoie 0 pour toujours si l'état vaut 0.
const ZERO_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// Générateur xorshift64 (Marsaglia, décalages 13, 7, 17).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XorShift64(u64);

impl XorShift64 {
    /// Même graine = même suite. La graine 0 est remplacée par une constante non nulle.
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 { ZERO_SEED } else { seed })
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// Nombre dans [0, 1).
    pub fn next_f32(&mut self) -> f32 {
        // 24 bits de poids fort : autant que la mantisse d'un f32.
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Vrai avec la probabilité `p`.
    pub fn chance(&mut self, p: f32) -> bool {
        self.next_f32() < p
    }

    /// Entier dans [0, n) (`n` > 0).
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_sequence() {
        let (mut a, mut b) = (XorShift64::new(42), XorShift64::new(42));
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        assert_ne!(XorShift64::new(1).next_u64(), XorShift64::new(2).next_u64());
    }

    #[test]
    fn zero_seed_does_not_stick() {
        let mut r = XorShift64::new(0);
        assert!((0..10).all(|_| r.next_u64() != 0));
    }

    #[test]
    fn chance_is_about_right() {
        let mut r = XorShift64::new(7);
        let hits = (0..10_000).filter(|_| r.chance(0.5)).count();
        assert!((4_800..5_200).contains(&hits), "{hits} / 10000");
        let mut r = XorShift64::new(7);
        assert!((0..1000).all(|_| (0.0..1.0).contains(&r.next_f32())));
    }
}
