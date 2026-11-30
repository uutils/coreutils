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

use std::ops::{Shr, ShrAssign, SubAssign};

use num_integer::{Integer, Roots};
use num_traits::{ConstOne, ConstZero, PrimInt, WrappingMul, WrappingSub};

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
            if exponent.is_odd() {
                result = self.mul(result, square);
            }
            square = self.mul(square, square);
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
