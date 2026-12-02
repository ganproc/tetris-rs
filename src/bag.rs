//! SplitMix64 pseudo-random generator and the 7-bag randomizer.

use crate::piece::Kind;

/// SplitMix64 generator. The state advances by a fixed odd constant and the
/// output is a bijective mix of the state.
#[derive(Clone, Debug)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub const fn new(seed: u64) -> SplitMix64 {
        SplitMix64 { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A value in `0..bound`, taken as `next_u64() % bound`. `bound` must be
    /// non-zero. The modulo bias is below 2^-60 for the bounds used here.
    pub fn below(&mut self, bound: u64) -> u64 {
        assert!(bound > 0, "bound must be non-zero");
        self.next_u64() % bound
    }
}

/// The 7-bag randomizer: each bag holds one of every kind, shuffled, and is
/// dealt out completely before the next bag is generated.
#[derive(Clone, Debug)]
pub struct Bag {
    rng: SplitMix64,
    /// Remaining pieces of the current bag; the next piece is the last entry.
    remaining: Vec<Kind>,
}

impl Bag {
    pub fn new(seed: u64) -> Bag {
        Bag {
            rng: SplitMix64::new(seed),
            remaining: Vec::with_capacity(Kind::ALL.len()),
        }
    }

    /// Deals the next piece, generating a new bag when the current one is empty.
    pub fn next_kind(&mut self) -> Kind {
        if self.remaining.is_empty() {
            self.refill();
        }
        self.remaining.pop().expect("bag was just refilled")
    }

    /// Fisher-Yates shuffle of `Kind::ALL`: for `i` from 6 down to 1, swap
    /// entry `i` with entry `j = below(i + 1)`.
    fn refill(&mut self) {
        let mut bag = Kind::ALL;
        for i in (1..bag.len()).rev() {
            let j = self.rng.below(i as u64 + 1) as usize;
            bag.swap(i, j);
        }
        // Reversed so that `pop` deals the entries from index 0 upward.
        self.remaining.extend(bag.iter().rev());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn splitmix64_matches_reference_outputs_for_seed_1234567() {
        let mut rng = SplitMix64::new(1234567);
        let expected = [
            6457827717110365317u64,
            3203168211198807973,
            9817491932198370423,
            4593380528125082431,
            16408922859458223821,
        ];
        for want in expected {
            assert_eq!(rng.next_u64(), want);
        }
    }

    #[test]
    fn splitmix64_matches_reference_outputs_for_seed_0() {
        let mut rng = SplitMix64::new(0);
        assert_eq!(rng.next_u64(), 0xE220_A839_7B1D_CDAF);
        assert_eq!(rng.next_u64(), 7960286522194355700);
        assert_eq!(rng.next_u64(), 487617019471545679);
    }

    #[test]
    fn below_stays_in_range() {
        let mut rng = SplitMix64::new(7);
        for bound in 1..=20u64 {
            for _ in 0..200 {
                assert!(rng.below(bound) < bound);
            }
        }
    }

    #[test]
    #[should_panic]
    fn below_zero_panics() {
        SplitMix64::new(1).below(0);
    }

    #[test]
    fn every_bag_of_seven_holds_each_kind_once() {
        let mut bag = Bag::new(42);
        for _ in 0..200 {
            let chunk: HashSet<Kind> = (0..7).map(|_| bag.next_kind()).collect();
            assert_eq!(chunk.len(), 7);
        }
    }

    #[test]
    fn counts_are_even_over_more_than_a_thousand_pieces() {
        let mut bag = Bag::new(2024);
        let mut counts = std::collections::HashMap::new();
        for _ in 0..1001 {
            *counts.entry(bag.next_kind()).or_insert(0u32) += 1;
        }
        // 1001 = 143 bags of 7, so every kind appears exactly 143 times.
        assert_eq!(counts.len(), 7);
        assert!(counts.values().all(|&n| n == 143));
    }

    #[test]
    fn equal_seeds_give_equal_sequences() {
        let mut a = Bag::new(99);
        let mut b = Bag::new(99);
        for _ in 0..1000 {
            assert_eq!(a.next_kind(), b.next_kind());
        }
    }

    #[test]
    fn different_seeds_give_different_sequences() {
        let mut a = Bag::new(1);
        let mut b = Bag::new(2);
        let sa: Vec<Kind> = (0..70).map(|_| a.next_kind()).collect();
        let sb: Vec<Kind> = (0..70).map(|_| b.next_kind()).collect();
        assert_ne!(sa, sb);
    }

    #[test]
    fn shuffle_is_fisher_yates_from_the_generator() {
        // Recompute the first bag by hand from the generator outputs.
        let mut rng = SplitMix64::new(5);
        let mut expect = Kind::ALL;
        for i in (1..7).rev() {
            let j = (rng.next_u64() % (i as u64 + 1)) as usize;
            expect.swap(i, j);
        }
        let mut bag = Bag::new(5);
        let dealt: Vec<Kind> = (0..7).map(|_| bag.next_kind()).collect();
        assert_eq!(dealt, expect.to_vec());
    }
}
