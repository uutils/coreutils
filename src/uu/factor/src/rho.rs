// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! The parts of the `u64` and `u128` engines that only differ by the integer
//! type: modular exponentiation, the Miller-Rabin round, Fermat's method,
//! Pollard's rho and the GCD it needs.
//!
//! Each engine provides its own Montgomery arithmetic through
//! [`MontgomeryArithmetic`]; the code here is generic over it and
//! monomorphized, so it costs nothing at run time.

use std::ops::{Add, Mul, Shr, ShrAssign, Sub, SubAssign};

/// An unsigned integer type that an engine works on.
pub(crate) trait Word:
    Copy
    + Ord
    + Add<Output = Self>
    + Sub<Output = Self>
    + SubAssign
    + Mul<Output = Self>
    + Shr<u32, Output = Self>
    + ShrAssign<u32>
{
    const ZERO: Self;
    const ONE: Self;

    fn trailing_zeros(self) -> u32;
    fn abs_diff(self, other: Self) -> Self;
    fn isqrt(self) -> Self;
    fn is_odd(self) -> bool;
    /// `a^2 - n` for `a^2 >= n`, or `None` when it cannot be computed.
    fn square_minus(a: Self, n: Self) -> Option<Self>;
}

macro_rules! impl_word {
    ($word:ty, |$a:ident, $n:ident| $square_minus:expr) => {
        impl Word for $word {
            const ZERO: Self = 0;
            const ONE: Self = 1;

            #[inline]
            fn trailing_zeros(self) -> u32 {
                <$word>::trailing_zeros(self)
            }

            #[inline]
            fn abs_diff(self, other: Self) -> Self {
                <$word>::abs_diff(self, other)
            }

            #[inline]
            fn isqrt(self) -> Self {
                <$word>::isqrt(self)
            }

            #[inline]
            fn is_odd(self) -> bool {
                self & 1 == 1
            }

            #[inline]
            fn square_minus($a: Self, $n: Self) -> Option<Self> {
                $square_minus
            }
        }
    };
}

// `a^2` can exceed `u64::MAX` when `n` is close to it, but `a^2 - n` cannot
// for the `a` that Fermat's method tries.
impl_word!(u64, |a, n| u64::try_from(
    u128::from(a) * u128::from(a) - u128::from(n)
)
.ok());
impl_word!(u128, |a, n| a.checked_mul(a).map(|square| square - n));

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
            if exponent.is_odd() {
                result = self.mul(result, square);
            }
            square = self.mul(square, square);
            exponent >>= 1;
        }
        result
    }

    /// Whether `n` passes the Miller-Rabin test for `base`, given in
    /// Montgomery form.
    fn is_strong_probable_prime(&self, base: Self::Word) -> bool {
        let n = self.modulus();
        let one = self.one();
        let shift = (n - Self::Word::ONE).trailing_zeros();
        let minus_one = n - one;

        let mut x = self.pow(base, (n - Self::Word::ONE) >> shift);
        if x == one || x == minus_one {
            return true;
        }
        for _ in 1..shift {
            x = self.mul(x, x);
            if x == minus_one {
                return true;
            }
        }
        false
    }

    /// A proper divisor of the composite `n`, found with Brent's variant of
    /// Pollard's rho.
    fn find_divisor(&self) -> Self::Word {
        let n = self.modulus();
        if let Some(divisor) = fermat_divisor(n) {
            return divisor;
        }

        let one = Self::Word::ONE;
        let mut increment = Self::Word::ZERO;
        loop {
            // A sequence can cycle without exposing a factor; another
            // polynomial `x^2 + increment` then gives a different sequence.
            increment = increment + one;
            let step = |x| self.square_add(x, increment);

            let mut y = one + one;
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
                        product = self.mul(product, x.abs_diff(y));
                    }
                    divisor = gcd(product, n);
                    if divisor != one {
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
                    divisor = gcd(x.abs_diff(batch_start), n);
                    if divisor != one {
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

    let root = n.isqrt();
    if root * root == n {
        return Some(root);
    }
    let mut a = root;
    for _ in 0..STEPS {
        a = a + W::ONE;
        // When `a^2 - n` cannot be computed, it cannot for a larger `a`
        // either.
        let square = W::square_minus(a, n)?;
        let b = square.isqrt();
        if b * b == square {
            return Some(a - b);
        }
    }
    None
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

#[cfg(test)]
mod tests {
    use super::{fermat_divisor, gcd};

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
        assert_eq!(fermat_divisor(u128::MAX), None);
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
