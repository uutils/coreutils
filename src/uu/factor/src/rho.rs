// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore splitmix

//! The parts of the `u64` and `u128` engines that only differ by the integer
//! type: the list of factors, the table of small primes, modular inverses
//! modulo a power of two, modular exponentiation, the Miller-Rabin round,
//! Fermat's method, Pollard's rho and the GCD it needs.
//!
//! Each engine provides its own Montgomery arithmetic through
//! [`MontgomeryArithmetic`]; the code here is generic over it and
//! monomorphized, so it costs nothing at run time.

use std::ops::{Shr, ShrAssign, SubAssign};

use num_integer::{Integer, Roots};
use num_traits::{ConstOne, ConstZero, PrimInt, WrappingMul, WrappingSub};

/// The prime factorization of a number, sorted by increasing prime.
///
/// `N` is the largest number of distinct primes a value of the type can have,
/// so that no allocation is needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Factors<T, const N: usize> {
    primes: [T; N],
    exponents: [u8; N],
    len: usize,
}

impl<T: Copy + Ord + Default, const N: usize> Factors<T, N> {
    pub(crate) fn new() -> Self {
        Self {
            primes: [T::default(); N],
            exponents: [0; N],
            len: 0,
        }
    }

    /// Record `exponent` more occurrences of `prime`, keeping the primes sorted.
    pub(crate) fn push(&mut self, prime: T, exponent: u8) {
        let mut at = self.len;
        while at > 0 && self.primes[at - 1] > prime {
            at -= 1;
        }
        if at > 0 && self.primes[at - 1] == prime {
            self.exponents[at - 1] += exponent;
            return;
        }
        self.primes.copy_within(at..self.len, at + 1);
        self.exponents.copy_within(at..self.len, at + 1);
        self.primes[at] = prime;
        self.exponents[at] = exponent;
        self.len += 1;
    }

    /// Record a prime larger than all those recorded so far.
    ///
    /// Trial division finds the primes in increasing order, so it does not
    /// need the search and the moves of [`Factors::push`].
    #[inline]
    pub(crate) fn push_last(&mut self, prime: T, exponent: u8) {
        debug_assert!(self.len == 0 || self.primes[self.len - 1] < prime);
        self.primes[self.len] = prime;
        self.exponents[self.len] = exponent;
        self.len += 1;
    }

    /// The `(prime, exponent)` pairs, by increasing prime.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (T, usize)> + '_ {
        self.primes[..self.len]
            .iter()
            .zip(&self.exponents[..self.len])
            .map(|(&prime, &exponent)| (prime, usize::from(exponent)))
    }
}

/// Trial division goes through the small primes in blocks of this many.
pub(crate) const BLOCK_LEN: usize = 16;

pub(crate) const BLOCK_COUNT: usize = 64;

/// A number that no prime of this many blocks divides is tested for primality
/// before the other blocks: if it is prime, trying them is a waste of time.
///
/// Numbers that were divided at least once are left out. More factors are
/// likely to follow, which would make the test useless.
pub(crate) const BLOCKS_BEFORE_PRIMALITY_TEST: usize = 24;

/// How many odd primes trial division covers.
pub(crate) const SMALL_PRIME_COUNT: usize = BLOCK_LEN * BLOCK_COUNT;

/// The first odd primes, and the prime that follows them.
pub(crate) const ODD_PRIMES: [u64; SMALL_PRIME_COUNT + 1] = {
    let mut primes = [0; SMALL_PRIME_COUNT + 1];
    let mut len = 0;
    let mut candidate = 3;
    while len < primes.len() {
        // Look for a divisor among the primes found so far.
        let mut i = 0;
        while i < len && primes[i] * primes[i] <= candidate && candidate % primes[i] != 0 {
            i += 1;
        }
        if i == len || primes[i] * primes[i] > candidate {
            primes[len] = candidate;
            len += 1;
        }
        candidate += 2;
    }
    primes
};

/// Numbers below this bound with no factor in [`SMALL_PRIMES`] are prime: it
/// is the square of the first prime left out.
pub(crate) const PRIME_BELOW: u64 = ODD_PRIMES[SMALL_PRIME_COUNT] * ODD_PRIMES[SMALL_PRIME_COUNT];

/// The inverse of the odd number `n` modulo 2^128. Truncated to 64 bits, it
/// is the inverse modulo 2^64.
pub(crate) const fn inverse_mod_2_128(n: u128) -> u128 {
    // `n * n = 1 (mod 8)`, so `n` is its own inverse on the low 3 bits. Each
    // Newton step doubles the number of correct bits: 3, 6, ..., 192.
    let mut inverse = n;
    let mut step = 0;
    while step < 6 {
        inverse = inverse.wrapping_mul(2u128.wrapping_sub(n.wrapping_mul(inverse)));
        step += 1;
    }
    inverse
}

/// The inverse of the odd number `n` modulo 2^64.
pub(crate) const fn inverse_mod_2_64(n: u64) -> u64 {
    inverse_mod_2_128(n as u128) as u64
}

/// What is needed to test divisibility by an odd prime `p` with one
/// multiplication: `n` is a multiple of `p` exactly when
/// `n * inverse (mod 2^64) <= limit`, and that product is then `n / p`.
#[derive(Clone, Copy)]
pub(crate) struct Divisor {
    /// The inverse of `p` modulo 2^64.
    pub(crate) inverse: u64,
    /// `u64::MAX / p`
    pub(crate) limit: u64,
}

impl Divisor {
    #[inline]
    pub(crate) fn divides(&self, n: u64) -> bool {
        n.wrapping_mul(self.inverse) <= self.limit
    }
}

/// Consecutive small primes.
pub(crate) struct Block {
    /// The square of the first prime of the block. A number below it that no
    /// prime of the previous blocks divides is prime, or 1.
    pub(crate) bound: u64,
    pub(crate) divisors: [Divisor; BLOCK_LEN],
    /// The primes themselves, only needed once a factor is found.
    pub(crate) primes: [u16; BLOCK_LEN],
}

impl Block {
    /// Whether a prime of the block divides `n`.
    #[inline]
    pub(crate) fn has_factor_of(&self, n: u64) -> bool {
        // The compiler unrolls this into one multiplication, one comparison and
        // one branch that is rarely taken per prime.
        self.divisors.iter().any(|divisor| divisor.divides(n))
    }

    /// The primes of the block, with what divides by them.
    #[inline]
    pub(crate) fn iter(&self) -> impl Iterator<Item = (u64, &Divisor)> {
        self.primes
            .iter()
            .map(|&p| u64::from(p))
            .zip(&self.divisors)
    }
}

/// The first [`SMALL_PRIME_COUNT`] odd primes, in increasing order.
pub(crate) static SMALL_PRIMES: [Block; BLOCK_COUNT] = {
    let mut blocks = [const {
        Block {
            bound: 0,
            divisors: [Divisor {
                inverse: 0,
                limit: 0,
            }; BLOCK_LEN],
            primes: [0; BLOCK_LEN],
        }
    }; BLOCK_COUNT];
    let mut i = 0;
    while i < SMALL_PRIME_COUNT {
        let prime = ODD_PRIMES[i];
        let block = &mut blocks[i / BLOCK_LEN];
        if i % BLOCK_LEN == 0 {
            block.bound = prime * prime;
        }
        block.divisors[i % BLOCK_LEN] = Divisor {
            inverse: inverse_mod_2_64(prime),
            limit: u64::MAX / prime,
        };
        block.primes[i % BLOCK_LEN] = prime as u16;
        i += 1;
    }
    blocks
};

/// An unsigned integer type that an engine works on.
pub(crate) trait Word:
    PrimInt
    + ConstZero
    + ConstOne
    + Integer
    + Roots
    + WrappingMul
    + WrappingSub
    + Shr<u32, Output = Self>
    + ShrAssign<u32>
    + SubAssign
{
}

impl<W> Word for W where
    W: PrimInt
        + ConstZero
        + ConstOne
        + Integer
        + Roots
        + WrappingMul
        + WrappingSub
        + Shr<u32, Output = Self>
        + ShrAssign<u32>
        + SubAssign
{
}

/// Arithmetic modulo an odd `n`, on values kept in Montgomery form.
pub(crate) trait MontgomeryArithmetic {
    type Word: Word;

    /// In Pollard's rho, differences are multiplied together and their GCD
    /// with `n` is taken once per batch of this size rather than once per
    /// step.
    const BATCH: u64;

    /// `n`
    fn modulus(&self) -> Self::Word;

    /// The Montgomery form of 1.
    fn one(&self) -> Self::Word;

    /// The Montgomery form of `a * b`, for `a` and `b` in Montgomery form.
    fn mul(&self, a: Self::Word, b: Self::Word) -> Self::Word;

    /// One step of Pollard's rho: the Montgomery reduction of
    /// `x^2 + increment`. The increment is added before reducing, which is
    /// one modular addition less per step.
    fn square_add(&self, x: Self::Word, increment: Self::Word) -> Self::Word;

    #[inline]
    fn pow(&self, base: Self::Word, mut exponent: Self::Word) -> Self::Word {
        let mut result = self.one();
        let mut square = base;
        while exponent > Self::Word::ZERO {
            // Squaring before the branch keeps rustc 1.89 from widening `square`
            // across it, which costs a multiplication by zero per step on `u64`.
            let next = self.mul(square, square);
            if exponent.is_odd() {
                result = self.mul(result, square);
            }
            square = next;
            exponent >>= 1;
        }
        result
    }

    /// Whether `n` passes the Miller-Rabin test for every base in `bases`,
    /// given in Montgomery form.
    fn is_strong_probable_prime(&self, bases: impl IntoIterator<Item = Self::Word>) -> bool {
        let n = self.modulus();
        let mont_one = self.one();
        let minus_one = n - mont_one;
        let shift = (n - Self::Word::ONE).trailing_zeros();
        let odd_part = (n - Self::Word::ONE) >> shift;

        bases.into_iter().all(|base| {
            // A multiple of `n` says nothing about it.
            if base == Self::Word::ZERO {
                return true;
            }
            let mut x = self.pow(base, odd_part);
            if x == mont_one || x == minus_one {
                return true;
            }
            for _ in 1..shift {
                x = self.mul(x, x);
                if x == minus_one {
                    return true;
                }
            }
            false
        })
    }

    /// A proper divisor of the composite `n`, found with Brent's variant of
    /// Pollard's rho.
    fn find_divisor(&self) -> Self::Word {
        let n = self.modulus();
        if let Some(divisor) = fermat_divisor(n) {
            return divisor;
        }

        let unit = Self::Word::ONE;
        let mut increment = Self::Word::ZERO;
        loop {
            // A sequence can cycle without exposing a factor; another
            // polynomial `x^2 + increment` then gives a different sequence.
            increment = increment + unit;
            let step = |x| self.square_add(x, increment);

            let mut y = unit + unit;
            let mut x;
            let mut batch_start;
            let mut product = self.one();
            let mut divisor;
            let mut round = 1;
            'search: loop {
                x = y;
                for _ in 0..round {
                    y = step(y);
                }
                let mut done = 0;
                loop {
                    batch_start = y;
                    let batch = Self::BATCH.min(round - done);
                    for _ in 0..batch {
                        y = step(y);
                        product = self.mul(product, abs_diff(x, y));
                    }
                    divisor = gcd(product, n);
                    if divisor != unit {
                        break 'search;
                    }
                    done += batch;
                    if done >= round {
                        break;
                    }
                }
                round *= 2;
            }

            if divisor == n {
                // Several factors showed up in the same batch: replay it one
                // step at a time.
                loop {
                    batch_start = step(batch_start);
                    divisor = gcd(abs_diff(x, batch_start), n);
                    if divisor != unit {
                        break;
                    }
                }
            }
            if divisor != n {
                return divisor;
            }
        }
    }
}

/// Fermat's method, for a few steps only: look for `a` with `a^2 - n` a
/// square `b^2`, so that `n = (a - b) * (a + b)`.
///
/// This finds the factors of an odd composite `n` when they are close to its
/// square root, squares of primes included. Those are the factors Pollard's
/// rho takes the longest to find.
pub(crate) fn fermat_divisor<W: Word>(n: W) -> Option<W> {
    const STEPS: usize = 4;

    let root = n.sqrt();
    if root * root == n {
        return Some(root);
    }
    let mut a = root;
    for _ in 0..STEPS {
        a = a + W::ONE;
        // `a^2` can wrap, but `a^2 - n` cannot: `a <= root + STEPS` and
        // `n >= root^2`, so it is at most `2 * STEPS * root + STEPS^2`, far
        // below the type's maximum. The wrapped result is then exact.
        let square = a.wrapping_mul(&a).wrapping_sub(&n);
        let b = square.sqrt();
        if b * b == square {
            return Some(a - b);
        }
    }
    None
}

#[inline]
fn abs_diff<W: Word>(a: W, b: W) -> W {
    if a > b { a - b } else { b - a }
}

/// The greatest common divisor of `a` and the odd number `b`.
pub(crate) fn gcd<W: Word>(mut a: W, mut b: W) -> W {
    if a == W::ZERO {
        return b;
    }
    a >>= a.trailing_zeros();
    loop {
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        b -= a;
        if b == W::ZERO {
            return a;
        }
        b >>= b.trailing_zeros();
    }
}

/// Helpers shared by the tests of both engines.
#[cfg(test)]
pub(crate) mod test_util {
    use super::Factors;
    use std::fmt::{Debug, Display};

    /// A small deterministic generator (splitmix64), so failures reproduce.
    pub(crate) fn random_u64s(seed: u64) -> impl Iterator<Item = u64> {
        let mut state = seed;
        std::iter::repeat_with(move || {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        })
    }

    pub(crate) fn pairs<T: Copy + Ord + Default, const N: usize>(
        factors: &Factors<T, N>,
    ) -> Vec<(T, usize)> {
        factors.iter().collect()
    }

    /// Check the factors found for `n` against a reference factorization.
    pub(crate) fn assert_factors_eq<T, const N: usize>(
        n: T,
        actual: &Factors<T, N>,
        expected: impl IntoIterator<Item = (T, usize)>,
    ) where
        T: Copy + Ord + Default + Debug + Display,
    {
        let expected: Vec<(T, usize)> = expected.into_iter().collect();
        assert_eq!(pairs(actual), expected, "factors of {n}");
    }
}

#[cfg(test)]
mod tests {
    use super::{Block, SMALL_PRIMES, fermat_divisor, gcd, inverse_mod_2_128};

    #[test]
    fn inverses_modulo_powers_of_two() {
        for n in [
            1_u128,
            3,
            4093,
            u128::from(u64::MAX),
            u128::MAX,
            (1 << 127) + 1,
        ] {
            assert_eq!(n.wrapping_mul(inverse_mod_2_128(n)), 1, "{n}");
        }
        for (prime, divisor) in SMALL_PRIMES.iter().flat_map(Block::iter) {
            assert_eq!(prime.wrapping_mul(divisor.inverse), 1);
        }
    }

    #[test]
    fn fermat_finds_close_factors_only() {
        assert_eq!(fermat_divisor(4099_u64 * 4099), Some(4099));
        assert_eq!(fermat_divisor(4099_u64 * 4111), Some(4099));
        assert_eq!(
            fermat_divisor(4_294_967_279_u64 * 4_294_967_291),
            Some(4_294_967_279)
        );
        // 2^64 - 1 = (2^32 - 1) * (2^32 + 1), with `a^2` past `u64::MAX`.
        assert_eq!(fermat_divisor(u64::MAX), Some(u64::from(u32::MAX)));
        assert_eq!(fermat_divisor(4099_u64 * 1_000_003), None);

        // 2^64 - 59 and 2^64 - 95 are primes.
        let (p, q) = (u128::from(u64::MAX - 58), u128::from(u64::MAX - 94));
        assert_eq!(fermat_divisor(p * p), Some(p));
        assert_eq!(fermat_divisor(p * q), Some(q));
        // 2^128 - 1 = (2^64 - 1) * (2^64 + 1), with `a^2` past `u128::MAX`.
        assert_eq!(fermat_divisor(u128::MAX), Some(u128::from(u64::MAX)));
        // 2^64 - 2253 and 2^64 + 2253 are primes on either side of 2^64, so
        // the first `a` tried is 2^64 and `a^2` wraps to 0.
        let (p, q) = ((1_u128 << 64) - 2253, (1_u128 << 64) + 2253);
        assert_eq!(fermat_divisor(p * q), Some(p));
        assert_eq!(fermat_divisor(4099 * p), None);
    }

    #[test]
    fn gcd_with_an_odd_number() {
        assert_eq!(gcd(0_u64, 9), 9);
        assert_eq!(gcd(12_u64, 9), 3);
        assert_eq!(gcd(9_u64, 9), 9);
        assert_eq!(gcd(1_u64 << 40, 9), 1);
        assert_eq!(gcd(3_u64 * 5 * 7, 5 * 7 * 11), 35);

        assert_eq!(gcd(0_u128, 9), 9);
        assert_eq!(gcd(1_u128 << 100, 9), 1);
        let p = (1_u128 << 64) + 13;
        assert_eq!(gcd(p * 6, p * 35), p);
    }
}
