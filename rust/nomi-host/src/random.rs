//! std's `random` for a generator a program holds: each function takes its
//! state and answers a value and the next state (internal/stdrandom).

use nomi_num::{BigInt, Int};

/// The generator, splitmix64: 64 bits of state, and 64 random bits a step.
struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = self.0;
        let z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ z >> 31
    }

    /// A number from 0 up to `n`, each as likely as another.
    fn below(&mut self, n: u64) -> u64 {
        // The numbers from the last multiple of n on are drawn again.
        let limit = u64::MAX - u64::MAX % n;
        loop {
            let z = self.next();
            if z < limit {
                return z % n;
            }
        }
    }

    /// The state, as the Int a program holds.
    fn state(&self) -> i64 {
        self.0 as i64
    }
}

/// `random.between`: a number from `from` to `to`, both included, and `from`
/// when `to` is below it.
pub(crate) fn between(state: &Int, from: &Int, to: &Int) -> (Int, i64) {
    let mut generator = SplitMix(state.low64());
    if from > to {
        return (from.clone(), generator.state());
    }
    let (Some(first), Some(last)) = (from.as_i64(), to.as_i64()) else {
        let offset = wide_below(&mut generator, &(&(to - from) + &Int::ONE));
        return (from + &offset, generator.state());
    };
    let value = match (last.wrapping_sub(first) as u64).checked_add(1) {
        Some(width) => first.wrapping_add_unsigned(generator.below(width)),
        // Every i64, so the bits drawn are the number.
        None => generator.next() as i64,
    };
    (value.into(), generator.state())
}

/// A number from 0 up to `width`, which is above 0 and of any size: as many
/// bits as it has, drawn again until they are below it.
fn wide_below(generator: &mut SplitMix, width: &Int) -> Int {
    let bits = width.bit_length();
    let mask = (BigInt::from(1) << bits) - 1;
    loop {
        let mut drawn = BigInt::ZERO;
        for _ in 0..(bits + 63) / 64 {
            drawn = (drawn << 64) + generator.next();
        }
        let drawn = Int::from(drawn & &mask);
        if drawn < *width {
            return drawn;
        }
    }
}

/// `random.unit_float`: a Float from 0 up to 1, of 53 random bits.
pub(crate) fn unit_float(state: &Int) -> (f64, i64) {
    let mut generator = SplitMix(state.low64());
    let bits = generator.next() >> 11;
    (bits as f64 / (1u64 << 53) as f64, generator.state())
}
