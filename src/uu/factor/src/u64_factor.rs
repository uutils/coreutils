// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore REDC Jaeschke Sinclair cofactor Carmichael primorial funcs

//! Factorization of `u64` values, without heap allocation.
//!
//! The pipeline is the classic one:
//!
//! 1. trial division by the small primes of [`SMALL_PRIMES`], using a
//!    multiplication by a modular inverse instead of a division;
//! 2. a deterministic Miller-Rabin test on what is left;
//! 3. Pollard's rho (Brent's variant) to split composites.
//!
//! Numbers that the first small primes do not divide go through step 2 before
//! the end of step 1, see [`BLOCKS_BEFORE_PRIMALITY_TEST`].
//!
//! Steps 2 and 3 work in Montgomery form, see [`Montgomery`]. The code they
//! share with [`crate::u128_factor`] is in [`crate::rho`].

use crate::rho::{
    BLOCKS_BEFORE_PRIMALITY_TEST, Block, Divisor, Factors, MontgomeryArithmetic, PRIME_BELOW,
    SMALL_PRIMES, inverse_mod_2_64,
};

/// A `u64` has at most 15 distinct prime factors: the product of the first 16
/// primes does not fit.
pub(crate) type U64Factors = Factors<u64, 15>;

/// Factorize `n`. Zero and one have no prime factors.
pub(crate) fn factorize(mut n: u64) -> U64Factors {
    let mut factors = Factors::new();
    if n < 2 {
        return factors;
    }

    let twos = n.trailing_zeros();
    if twos > 0 {
        factors.push_last(2, twos as u8);
        n >>= twos;
    }
    factorize_odd(n, 0, &mut factors);
    factors
}

/// Factorize an odd `n` that has no factor in the first `tried` blocks of
/// [`SMALL_PRIMES`], adding its prime factors to `factors`, which must hold
/// smaller primes only.
///
/// The `u128` engine also calls this, once what it has left fits in a `u64`,
/// so that it does not try the same small primes again.
pub(crate) fn factorize_odd<T, const N: usize>(
    mut n: u64,
    tried: usize,
    factors: &mut Factors<T, N>,
) where
    T: From<u64> + Copy + Ord + Default,
{
    let start = n;
    if tried == 0 {
        // The first primes find most of the factors, and `n` may not need the
        // others: check after each of them whether it is time to stop.
        for (prime, divisor) in SMALL_PRIMES[0].iter() {
            if prime * prime > n {
                push_prime_or_one(n, factors);
                return;
            }
            n = divide_out(n, prime, divisor, factors);
        }
    }
    let early = tried.clamp(1, BLOCKS_BEFORE_PRIMALITY_TEST)..BLOCKS_BEFORE_PRIMALITY_TEST;
    if let Some(n) = try_blocks(n, &SMALL_PRIMES[early], factors) {
        // The `u128` engine only tries blocks on its own before a number that
        // it divided.
        let undivided = tried == 0 && n == start;
        factorize_after_early_blocks(n, tried, undivided, factors);
    }
}

/// The part of [`factorize_odd`] that small numbers do not reach. Kept out of
/// line, so that they do not pay for it.
#[inline(never)]
fn factorize_after_early_blocks<T, const N: usize>(
    n: u64,
    tried: usize,
    undivided: bool,
    factors: &mut Factors<T, N>,
) where
    T: From<u64> + Copy + Ord + Default,
{
    let known_composite = undivided && n >= PRIME_BELOW;
    if known_composite && Montgomery::new(n).is_prime() {
        factors.push_last(T::from(n), 1);
        return;
    }
    let late = tried.max(BLOCKS_BEFORE_PRIMALITY_TEST)..;
    if let Some(rest) = try_blocks(n, &SMALL_PRIMES[late], factors) {
        if known_composite && rest == n {
            split(&Montgomery::new(n), factors);
        } else {
            factorize_cofactor(rest, factors);
        }
    }
}

/// Divide `n` by the primes of `blocks`, which must follow those already
/// tried. Returns what is left, or `None` once `n` is completely factorized.
#[inline]
fn try_blocks<T, const N: usize>(
    mut n: u64,
    blocks: &[Block],
    factors: &mut Factors<T, N>,
) -> Option<u64>
where
    T: From<u64> + Copy + Ord + Default,
{
    for block in blocks {
        if block.bound > n {
            push_prime_or_one(n, factors);
            return None;
        }
        if block.has_factor_of(n) {
            for (prime, divisor) in block.iter() {
                n = divide_out(n, prime, divisor, factors);
            }
        }
    }
    Some(n)
}

/// Factorize an odd `n` that has no factor in [`SMALL_PRIMES`], or 1.
///
/// The `u128` engine calls this for the parts of a number that fit in a `u64`
/// after trial division.
pub(crate) fn factorize_cofactor<T, const N: usize>(n: u64, factors: &mut Factors<T, N>)
where
    T: From<u64> + Copy + Ord + Default,
{
    if n == 1 {
        return;
    }
    if n < PRIME_BELOW {
        factors.push(T::from(n), 1);
    } else {
        factorize_large(n, factors);
    }
}

/// Record what is left of a number once no prime up to its square root divides
/// it.
#[inline]
fn push_prime_or_one<T, const N: usize>(n: u64, factors: &mut Factors<T, N>)
where
    T: From<u64> + Copy + Ord + Default,
{
    if n > 1 {
        factors.push_last(T::from(n), 1);
    }
}

/// Divide `n` by `prime` as many times as possible, and record it as a factor
/// if it is one.
#[inline]
fn divide_out<T, const N: usize>(
    mut n: u64,
    prime: u64,
    divisor: &Divisor,
    factors: &mut Factors<T, N>,
) -> u64
where
    T: From<u64> + Copy + Ord + Default,
{
    let mut quotient = n.wrapping_mul(divisor.inverse);
    if quotient <= divisor.limit {
        let mut exponent = 0;
        while quotient <= divisor.limit {
            n = quotient;
            exponent += 1;
            quotient = n.wrapping_mul(divisor.inverse);
        }
        factors.push_last(T::from(prime), exponent);
    }
    n
}

/// Factorize an odd `n` above 1 that has no factor in [`SMALL_PRIMES`].
///
/// The recursion is shallow: every prime factor is above 8167, so there are
/// at most four of them.
fn factorize_large<T, const N: usize>(n: u64, factors: &mut Factors<T, N>)
where
    T: From<u64> + Copy + Ord + Default,
{
    let modulus = Montgomery::new(n);
    if modulus.is_prime() {
        factors.push(T::from(n), 1);
        return;
    }
    split(&modulus, factors);
}

/// Factorize a composite `n` that has no factor in [`SMALL_PRIMES`].
fn split<T, const N: usize>(modulus: &Montgomery, factors: &mut Factors<T, N>)
where
    T: From<u64> + Copy + Ord + Default,
{
    let divisor = modulus.find_divisor();
    factorize_large(divisor, factors);
    factorize_large(modulus.n / divisor, factors);
}

/// Arithmetic modulo an odd `n`, on values kept in Montgomery form.
///
/// The Montgomery form of `a` is `a * 2^64 mod n`. Multiplying two such values
/// and reducing with [`Montgomery::mul`] needs no division by `n`, which is
/// what makes modular exponentiation and Pollard's rho cheap.
struct Montgomery {
    n: u64,
    /// The inverse of `n` modulo 2^64.
    n_inverse: u64,
    /// The Montgomery form of 1, i.e. `2^64 mod n`.
    one: u64,
    /// `2^128 mod n`: multiplying by it converts to Montgomery form.
    r_squared: u64,
}

impl Montgomery {
    /// `n` must be odd and greater than 1.
    fn new(n: u64) -> Self {
        debug_assert!(n % 2 == 1 && n > 1);
        let one = n.wrapping_neg() % n;
        let r_squared = ((u128::from(one) * u128::from(one)) % u128::from(n)) as u64;
        Self {
            n,
            n_inverse: inverse_mod_2_64(n),
            one,
            r_squared,
        }
    }

    /// Montgomery reduction (REDC): `t / 2^64 mod n`, for `t < n * 2^64`.
    #[inline]
    fn reduce(&self, t: u128) -> u64 {
        // `m * n` has the same low half as `t`, so `t - m * n` is a multiple
        // of 2^64 and only the high halves need subtracting.
        let m = (t as u64).wrapping_mul(self.n_inverse);
        let high = (t >> 64) as u64;
        let m_n_high = ((u128::from(m) * u128::from(self.n)) >> 64) as u64;
        let (difference, borrow) = high.overflowing_sub(m_n_high);
        if borrow {
            difference.wrapping_add(self.n)
        } else {
            difference
        }
    }

    /// The Montgomery form of `a`, which may be larger than `n`: the product
    /// stays below `n * 2^64`, as [`Montgomery::reduce`] needs.
    fn to_montgomery(&self, a: u64) -> u64 {
        self.mul(a, self.r_squared)
    }

    /// Deterministic Miller-Rabin: the base sets below are proven to leave no
    /// strong pseudoprime in their range (Jaeschke for the first two, Sinclair
    /// for the one covering every `u64`).
    fn is_prime(&self) -> bool {
        const BASES_32: &[u64] = &[2, 7, 61];
        const BASES_40: &[u64] = &[2, 13, 23, 1_662_803];
        const BASES_64: &[u64] = &[2, 325, 9375, 28178, 450_775, 9_780_504, 1_795_265_022];

        let bases = if self.n < 4_759_123_141 {
            BASES_32
        } else if self.n < 1_122_004_669_633 {
            BASES_40
        } else {
            BASES_64
        };

        self.is_strong_probable_prime(bases.iter().map(|&base| self.to_montgomery(base)))
    }
}

impl MontgomeryArithmetic for Montgomery {
    type Word = u64;
    const BATCH: u64 = 128;

    #[inline]
    fn modulus(&self) -> u64 {
        self.n
    }

    #[inline]
    fn one(&self) -> u64 {
        self.one
    }

    #[inline]
    fn mul(&self, a: u64, b: u64) -> u64 {
        self.reduce(u128::from(a) * u128::from(b))
    }

    /// `x^2 + increment` stays below `n * 2^64`.
    #[inline]
    fn square_add(&self, x: u64, increment: u64) -> u64 {
        self.reduce(u128::from(x) * u128::from(x) + u128::from(increment))
    }
}

#[cfg(test)]
mod tests {
    use super::{Montgomery, factorize};
    use crate::rho::MontgomeryArithmetic;
    use crate::rho::test_util::{assert_factors_eq, pairs, random_u64s as random_numbers};
    use crate::rho::{BLOCK_LEN, PRIME_BELOW, SMALL_PRIMES};
    use num_prime::nt_funcs::{factorize64, is_prime64};

    fn small_primes() -> impl Iterator<Item = u64> {
        SMALL_PRIMES
            .iter()
            .flat_map(|block| block.primes)
            .map(u64::from)
    }

    fn assert_matches_reference(n: u64) {
        assert_factors_eq(n, &factorize(n), factorize64(n));
    }

    #[test]
    fn small_prime_table_is_the_first_odd_primes() {
        let primes: Vec<u64> = small_primes().collect();
        let expected: Vec<u64> = (3..=8167).filter(|&n| is_prime64(n)).collect();
        assert_eq!(primes, expected);
        assert_eq!(PRIME_BELOW, 8171 * 8171);
        for (block, primes) in SMALL_PRIMES.iter().zip(primes.chunks(BLOCK_LEN)) {
            assert_eq!(block.bound, primes[0] * primes[0]);
        }
    }

    #[test]
    fn numbers_around_the_bound_of_each_block() {
        let bounds = SMALL_PRIMES.iter().map(|block| block.bound);
        for bound in bounds.chain([8167 * 8167, PRIME_BELOW]) {
            for n in bound - 7..bound + 1000 {
                assert_matches_reference(n);
            }
        }
    }

    #[test]
    fn several_factors_in_one_block() {
        for block in &SMALL_PRIMES {
            let [p, q, .., r, s] = block.primes.map(u64::from);
            let last = 18_446_744_073_709_551_557;
            for n in [
                p * q,
                p * p * s,
                r * s,
                p * q * r * s,
                q * q * q,
                s * s * s * s,
            ] {
                assert_matches_reference(n);
                // The same with something left for the following blocks.
                if let Some(n) = n.checked_mul(8171) {
                    assert_matches_reference(n);
                }
                assert_matches_reference(last / n * n);
            }
        }
    }

    #[test]
    fn numbers_tested_for_primality_before_the_late_blocks() {
        let primes = [8171, 1_000_003, 4_294_967_291];
        for &q in &primes {
            // Undivided and composite, without a factor in the table.
            for &r in &primes {
                assert_matches_reference(q * r);
            }
            // One or two factors that only the late blocks find, unless `p` is
            // in an early one, in a number that was divided before or not.
            for p in small_primes() {
                for n in [p * q, 2 * p * q, 9 * p * q, p * p * q] {
                    assert_matches_reference(n);
                }
            }
        }
        // Primes on both sides of `PRIME_BELOW`, divided before or not.
        for n in (PRIME_BELOW - 2000..PRIME_BELOW + 2000).filter(|&n| is_prime64(n)) {
            assert_eq!(pairs(&factorize(n)), [(n, 1)]);
            assert_eq!(pairs(&factorize(2 * n)), [(2, 1), (n, 1)]);
            assert_eq!(pairs(&factorize(3 * n)), [(3, 1), (n, 1)]);
        }
    }

    #[test]
    fn zero_and_one_have_no_factors() {
        assert_eq!(pairs(&factorize(0)), []);
        assert_eq!(pairs(&factorize(1)), []);
    }

    #[test]
    fn every_number_up_to_a_million() {
        const LIMIT: usize = 1_000_000;
        let mut smallest_factor = vec![0; LIMIT + 1];
        for i in 2..=LIMIT {
            if smallest_factor[i] == 0 {
                for multiple in (i..=LIMIT).step_by(i) {
                    if smallest_factor[multiple] == 0 {
                        smallest_factor[multiple] = i;
                    }
                }
            }
        }

        for n in 2..=LIMIT {
            let mut expected: Vec<(u64, usize)> = Vec::new();
            let mut rest = n;
            while rest > 1 {
                let prime = smallest_factor[rest] as u64;
                match expected.last_mut() {
                    Some((last, exponent)) if *last == prime => *exponent += 1,
                    _ => expected.push((prime, 1)),
                }
                rest /= smallest_factor[rest];
            }
            assert_eq!(pairs(&factorize(n as u64)), expected, "factors of {n}");
        }
    }

    #[test]
    fn edge_cases() {
        // The largest prime below 2^64, and its neighbors.
        assert_eq!(
            pairs(&factorize(18_446_744_073_709_551_557)),
            [(18_446_744_073_709_551_557, 1)]
        );
        assert_eq!(pairs(&factorize(1 << 63)), [(2, 63)]);
        assert_eq!(
            pairs(&factorize(u64::MAX)),
            [
                (3, 1),
                (5, 1),
                (17, 1),
                (257, 1),
                (641, 1),
                (65537, 1),
                (6_700_417, 1)
            ]
        );
        // The product of the first 15 primes: as many distinct factors as fit.
        let primorial = 614_889_782_588_491_410;
        assert_eq!(factorize(primorial).iter().count(), 15);
        assert_matches_reference(primorial);
        // The largest square of a prime, and powers of primes past the table.
        assert_eq!(
            pairs(&factorize(4_294_967_291 * 4_294_967_291)),
            [(4_294_967_291, 2)]
        );
        assert_eq!(pairs(&factorize(8171 * 8171)), [(8171, 2)]);
        assert_eq!(pairs(&factorize(8171_u64.pow(4))), [(8171, 4)]);
        assert_eq!(pairs(&factorize(1_000_003_u64.pow(3))), [(1_000_003, 3)]);
        assert_eq!(pairs(&factorize(3_u64.pow(40))), [(3, 40)]);
        // Two primes just below 2^32: the hardest shape for Pollard's rho.
        assert_eq!(
            pairs(&factorize(4_294_967_279 * 4_294_967_291)),
            [(4_294_967_279, 1), (4_294_967_291, 1)]
        );
        for n in u64::MAX - 2000..=u64::MAX {
            assert_matches_reference(n);
        }
    }

    #[test]
    fn strong_pseudoprimes_are_seen_as_composite() {
        // Carmichael numbers and strong pseudoprimes to several small bases,
        // none of which has a factor in the small prime table.
        for n in [
            // The smallest strong pseudoprime to bases 2, 3, 5 and 7.
            3_215_031_751,
            // The smallest one to the first 5, 6, 7 and 9 prime bases.
            2_152_302_898_747,
            3_474_749_660_383,
            341_550_071_728_321,
            3_825_123_056_546_413_051,
        ] {
            assert!(!is_prime64(n));
            if small_primes().all(|prime| n % prime != 0) {
                assert!(!Montgomery::new(n).is_prime(), "{n} is composite");
            }
            assert_matches_reference(n);
        }
    }

    #[test]
    fn a_base_that_is_a_multiple_of_n_is_skipped() {
        // 7 and 61 are bases of the Miller-Rabin set used below 4_759_123_141.
        assert!(Montgomery::new(7).is_prime());
        assert!(Montgomery::new(61).is_prime());

        let montgomery = Montgomery::new(61);
        for a in [0, 1, 60, 61, 62, 1 << 32, u64::MAX - 1, u64::MAX] {
            let one = u128::from(u64::MAX) + 1;
            let expected = u128::from(a % 61) * one % 61;
            assert_eq!(u128::from(montgomery.to_montgomery(a)), expected, "{a}");
        }
        let multiple = montgomery.to_montgomery(2 * 61);
        assert_eq!(multiple, 0);
        assert!(montgomery.is_strong_probable_prime([multiple]));
    }

    #[test]
    fn primality_matches_reference_on_numbers_without_small_factors() {
        let candidates = random_numbers(1)
            .flat_map(|n| [n | 1, (n >> 20) | 1, (n >> 30) | 1])
            .filter(|&n| n > 1 << 24 && small_primes().all(|prime| n % prime != 0))
            .take(20_000);
        for n in candidates {
            assert_eq!(Montgomery::new(n).is_prime(), is_prime64(n), "{n}");
        }
    }

    #[test]
    fn random_numbers_match_reference() {
        for n in random_numbers(2).take(2_000) {
            assert_matches_reference(n);
            assert_matches_reference(n >> 16);
            assert_matches_reference(n >> 32);
        }
    }

    #[test]
    fn semiprimes_match_reference() {
        let mut primes = random_numbers(3)
            .map(|n| (n >> 32) | 1)
            .filter(|&n| is_prime64(n));
        for _ in 0..200 {
            let (p, q) = (primes.next().unwrap(), primes.next().unwrap());
            let expected = if p == q {
                vec![(p, 2)]
            } else {
                vec![(p.min(q), 1), (p.max(q), 1)]
            };
            assert_eq!(pairs(&factorize(p * q)), expected, "factors of {p} * {q}");
        }
    }
}
