// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore REDC BPSW Baillie Selfridge Jacobi cofactor primorial funcs ilog modpow Mersenne

//! Factorization of `u128` values, without heap allocation.
//!
//! This follows [`crate::u64_factor`] step by step, on wider arithmetic:
//! trial division by the same small primes, a primality test, then Pollard's
//! rho. Whatever fits in a `u64` along the way is handed to the `u64` code,
//! which is faster and whose primality test is deterministic.
//!
//! No small set of Miller-Rabin bases is known to be exact up to 2^128, so
//! primality is decided by the Baillie-PSW test instead. No composite number
//! passing it is known.

use crate::rho::{
    BLOCK_COUNT, BLOCK_LEN, BLOCKS_BEFORE_PRIMALITY_TEST, Divisor, Factors, MontgomeryArithmetic,
    ODD_PRIMES, SMALL_PRIME_COUNT, SMALL_PRIMES, inverse_mod_2_64, inverse_mod_2_128,
};
use crate::u64_factor;

/// A `u128` has at most 26 distinct prime factors: the product of the first
/// 27 primes does not fit.
pub(crate) type U128Factors = Factors<u128, 26>;

/// How many small primes one reduction of a `u128` covers.
const GROUP_LEN: usize = 4;

/// The product of [`GROUP_LEN`] consecutive small primes.
///
/// Reducing a `u128` modulo this product gives a `u64` that the same primes
/// divide, on which testing each of them takes a single multiplication.
struct Group {
    /// Below 2^52, as every prime is below 2^13.
    product: u64,
    /// The inverse of `product` modulo 2^64.
    inverse: u64,
}

/// The groups of each block of [`SMALL_PRIMES`].
static GROUPS: [[Group; BLOCK_LEN / GROUP_LEN]; BLOCK_COUNT] = {
    let mut groups = [const {
        [const {
            Group {
                product: 1,
                inverse: 1,
            }
        }; BLOCK_LEN / GROUP_LEN]
    }; BLOCK_COUNT];
    let mut i = 0;
    while i < SMALL_PRIME_COUNT {
        let group = &mut groups[i / BLOCK_LEN][i % BLOCK_LEN / GROUP_LEN];
        group.product *= ODD_PRIMES[i];
        group.inverse = inverse_mod_2_64(group.product);
        i += 1;
    }
    groups
};

impl Group {
    /// A number that is a multiple of a prime of the group exactly when `n`
    /// is.
    #[inline]
    fn reduce(&self, n: u128) -> u64 {
        // One step of Montgomery reduction. `m * product` has the same low half
        // as `n`, so `n - m * product` is `2^64 * (high - m_product_high)`, and
        // no prime of the group divides 2^64.
        let m = (n as u64).wrapping_mul(self.inverse);
        let m_product_high = ((u128::from(m) * u128::from(self.product)) >> 64) as u64;
        let (difference, borrow) = ((n >> 64) as u64).overflowing_sub(m_product_high);
        if borrow {
            difference.wrapping_add(self.product)
        } else {
            difference
        }
    }
}

/// Factorize `n`. Zero and one have no prime factors.
pub(crate) fn factorize(mut n: u128) -> U128Factors {
    let mut factors = Factors::new();
    if n < 2 {
        return factors;
    }

    let twos = n.trailing_zeros();
    if twos > 0 {
        factors.push_last(2, twos as u8);
        n >>= twos;
    }

    let start = n;
    let mut composite = 0;
    for (tried, (block, groups)) in SMALL_PRIMES.iter().zip(&GROUPS).enumerate() {
        if let Ok(n) = u64::try_from(n) {
            // The `u64` code does the rest of the trial division faster,
            // starting from the first block not tried yet.
            u64_factor::factorize_odd(n, tried, &mut factors);
            return factors;
        }
        if tried == BLOCKS_BEFORE_PRIMALITY_TEST && n == start {
            if is_prime(n) {
                factors.push_last(n, 1);
                return factors;
            }
            composite = n;
        }
        let (divisors, _) = block.divisors.as_chunks::<GROUP_LEN>();
        let (primes, _) = block.primes.as_chunks::<GROUP_LEN>();
        for ((group, divisors), primes) in groups.iter().zip(divisors).zip(primes) {
            // Dividing `n` by one prime does not change whether the others
            // divide it, so one reduction is enough for the group.
            let reduced = group.reduce(n);
            if divisors.iter().any(|divisor| divisor.divides(reduced)) {
                for (divisor, &prime) in divisors.iter().zip(primes) {
                    if divisor.divides(reduced) {
                        n = divide_out(n, u64::from(prime), divisor, &mut factors);
                    }
                }
            }
        }
    }

    factorize_cofactor(n, composite, &mut factors);
    factors
}

/// Divide `n` by `prime` as many times as possible, and record it as a factor.
fn divide_out(mut n: u128, prime: u64, divisor: &Divisor, factors: &mut U128Factors) -> u128 {
    // One more Newton step makes the inverse modulo 2^64 valid modulo 2^128.
    let inverse = u128::from(divisor.inverse);
    let inverse = inverse.wrapping_mul(2u128.wrapping_sub(inverse * u128::from(prime)));

    let mut exponent = 0;
    while let Some(quotient) = exact_quotient(n, prime, inverse) {
        n = quotient;
        exponent += 1;
    }
    factors.push_last(u128::from(prime), exponent);
    n
}

/// `n / prime` if `prime` divides `n`, given the inverse of `prime` modulo
/// 2^128.
#[inline]
fn exact_quotient(n: u128, prime: u64, inverse: u128) -> Option<u128> {
    // `quotient * prime = n (mod 2^128)`, so `quotient` is `n / prime` exactly
    // when that product does not wrap around.
    let quotient = n.wrapping_mul(inverse);
    let prime = u128::from(prime);
    let low = (quotient as u64 as u128) * prime;
    let high = (quotient >> 64) * prime + (low >> 64);
    (high >> 64 == 0).then_some(quotient)
}

/// Out of line, to keep it out of the trial division loop.
#[inline(never)]
fn is_prime(n: u128) -> bool {
    Montgomery::new(n).is_prime()
}

/// Factorize an odd `n` with no factor in [`SMALL_PRIMES`], or 1. It is not
/// tested for primality if it is `composite`, a number already known to be so,
/// or 0.
///
/// The recursion is shallow: it only goes on while `n` does not fit in a
/// `u64`, and each level splits `n` in two.
fn factorize_cofactor(n: u128, composite: u128, factors: &mut U128Factors) {
    if let Ok(n) = u64::try_from(n) {
        u64_factor::factorize_cofactor(n, factors);
        return;
    }

    let modulus = Montgomery::new(n);
    if n != composite && modulus.is_prime() {
        factors.push(n, 1);
        return;
    }
    let divisor = modulus.find_divisor();
    factorize_cofactor(divisor, 0, factors);
    factorize_cofactor(n / divisor, 0, factors);
}

/// The 256-bit product of `a` and `b`, as `(low half, high half)`.
#[inline]
fn mul_wide(a: u128, b: u128) -> (u128, u128) {
    const LOW: u128 = u64::MAX as u128;

    let (a_low, a_high) = (a & LOW, a >> 64);
    let (b_low, b_high) = (b & LOW, b >> 64);
    let low_low = a_low * b_low;
    let low_high = a_low * b_high;
    let high_low = a_high * b_low;
    let high_high = a_high * b_high;

    // The three terms that overlap bits 64..128; their sum is below 2^66.
    let middle = (low_low >> 64) + (low_high & LOW) + (high_low & LOW);
    let low = (low_low & LOW) | (middle << 64);
    let high = high_high + (low_high >> 64) + (high_low >> 64) + (middle >> 64);
    (low, high)
}

/// Arithmetic modulo an odd `n`, on values kept in Montgomery form
/// (`a * 2^128 mod n`). See `u64_factor::Montgomery`.
struct Montgomery {
    n: u128,
    /// The inverse of `n` modulo 2^128.
    n_inverse: u128,
    /// The Montgomery form of 1, i.e. `2^128 mod n`.
    one: u128,
}

impl Montgomery {
    /// `n` must be odd and greater than 1.
    fn new(n: u128) -> Self {
        debug_assert!(n % 2 == 1 && n > 1);

        let n_inverse = inverse_mod_2_128(n);
        let one = n.wrapping_neg() % n;
        Self { n, n_inverse, one }
    }

    /// `2^256 mod n`: multiplying by it converts to Montgomery form. It
    /// costs 128 modular additions, so callers compute it once.
    fn r_squared(&self) -> u128 {
        // Doubling `2^128 mod n` 128 times gives `2^256 mod n`.
        (0..128).fold(self.one, |power, _| self.add(power, power))
    }

    /// Montgomery reduction (REDC): `t / 2^128 mod n`, for a `t` below
    /// `n * 2^128` given as `(low half, high half)`.
    #[inline]
    fn reduce(&self, (low, high): (u128, u128)) -> u128 {
        // `m * n` has the same low half as `t`, so only the high halves need
        // subtracting.
        let m = low.wrapping_mul(self.n_inverse);
        let (_, m_n_high) = mul_wide(m, self.n);
        let (difference, borrow) = high.overflowing_sub(m_n_high);
        if borrow {
            difference.wrapping_add(self.n)
        } else {
            difference
        }
    }

    #[inline]
    fn add(&self, a: u128, b: u128) -> u128 {
        let (sum, carry) = a.overflowing_add(b);
        if carry || sum >= self.n {
            sum.wrapping_sub(self.n)
        } else {
            sum
        }
    }

    #[inline]
    fn sub(&self, a: u128, b: u128) -> u128 {
        let (difference, borrow) = a.overflowing_sub(b);
        if borrow {
            difference.wrapping_add(self.n)
        } else {
            difference
        }
    }

    /// `a / 2 mod n`
    #[inline]
    fn halve(&self, a: u128) -> u128 {
        if a.is_multiple_of(2) {
            a / 2
        } else {
            // `(a + n) / 2`, without overflowing: both are odd.
            a / 2 + self.n / 2 + 1
        }
    }

    /// The Montgomery form of a small integer, which may be negative, given
    /// `r_squared` from [`Self::r_squared`].
    fn small_to_montgomery(&self, a: i64, r_squared: u128) -> u128 {
        let magnitude = self.mul(u128::from(a.unsigned_abs()) % self.n, r_squared);
        if a < 0 {
            self.sub(0, magnitude)
        } else {
            magnitude
        }
    }

    /// The Baillie-PSW test: a Miller-Rabin test to base 2 followed by a
    /// strong Lucas test.
    fn is_prime(&self) -> bool {
        self.is_strong_probable_prime([self.add(self.one, self.one)])
            && self.is_strong_lucas_probable_prime()
    }

    /// The strong Lucas probable prime test, with Selfridge's choice of
    /// parameters: `D` is the first of 5, -7, 9, -11, ... whose Jacobi symbol
    /// over `n` is -1, `P = 1` and `Q = (1 - D) / 4`.
    ///
    /// With `n + 1 = d * 2^s` and `d` odd, `n` passes when `U_d = 0` or
    /// `V_(d * 2^r) = 0` for some `r < s`, where `U` and `V` are the Lucas
    /// sequences of `P` and `Q` modulo `n`.
    fn is_strong_lucas_probable_prime(&self) -> bool {
        let n = self.n;
        // `n + 1` does not wrap: `n` has no small factor, and 3 divides
        // `u128::MAX`.
        debug_assert!(n != u128::MAX);
        // A square has no `D` with Jacobi symbol -1.
        let root = n.isqrt();
        if root * root == n {
            return false;
        }

        let mut discriminant: i64 = 5;
        loop {
            let magnitude = u128::from(discriminant.unsigned_abs());
            let residue = if discriminant < 0 {
                n - magnitude
            } else {
                magnitude
            };
            match jacobi(residue, n) {
                -1 => break,
                // `D` shares a factor with `n`, which is far larger than `D`.
                0 => return false,
                _ if discriminant > 0 => discriminant = -(discriminant + 2),
                _ => discriminant = 2 - discriminant,
            }
        }
        let r_squared = self.r_squared();
        let q = self.small_to_montgomery((1 - discriminant) / 4, r_squared);
        let discriminant = self.small_to_montgomery(discriminant, r_squared);

        let shift = (n + 1).trailing_zeros();
        let odd_part = (n + 1) >> shift;

        // Walk the bits of `odd_part` from the top, keeping `U_k`, `V_k` and
        // `Q^k`. Doubling `k`:
        //   U_2k = U_k * V_k        V_2k = V_k^2 - 2 * Q^k
        // and adding one to `k`, with `P = 1`:
        //   U_(k+1) = (U_k + V_k) / 2        V_(k+1) = (D * U_k + V_k) / 2
        let (mut lucas_u, mut lucas_v, mut q_power) = (self.one, self.one, q);
        for bit in (0..odd_part.ilog2()).rev() {
            lucas_u = self.mul(lucas_u, lucas_v);
            lucas_v = self.sub(self.mul(lucas_v, lucas_v), self.add(q_power, q_power));
            q_power = self.mul(q_power, q_power);
            if (odd_part >> bit) & 1 == 1 {
                let next_u = self.halve(self.add(lucas_u, lucas_v));
                lucas_v = self.halve(self.add(self.mul(discriminant, lucas_u), lucas_v));
                lucas_u = next_u;
                q_power = self.mul(q_power, q);
            }
        }

        if lucas_u == 0 || lucas_v == 0 {
            return true;
        }
        for _ in 1..shift {
            lucas_v = self.sub(self.mul(lucas_v, lucas_v), self.add(q_power, q_power));
            if lucas_v == 0 {
                return true;
            }
            q_power = self.mul(q_power, q_power);
        }
        false
    }
}

impl MontgomeryArithmetic for Montgomery {
    type Word = u128;
    const BATCH: u64 = 256;

    #[inline]
    fn modulus(&self) -> u128 {
        self.n
    }

    #[inline]
    fn one(&self) -> u128 {
        self.one
    }

    #[inline]
    fn mul(&self, a: u128, b: u128) -> u128 {
        self.reduce(mul_wide(a, b))
    }

    /// `x^2 + increment` stays below `n * 2^128`: its high half is at most
    /// `n - 2` before the carry.
    #[inline]
    fn square_add(&self, x: u128, increment: u128) -> u128 {
        let (low, high) = mul_wide(x, x);
        let (low, carry) = low.overflowing_add(increment);
        self.reduce((low, high + u128::from(carry)))
    }
}

/// The Jacobi symbol of `a` over the odd number `n`.
fn jacobi(mut a: u128, mut n: u128) -> i32 {
    let mut sign = 1;
    a %= n;
    while a != 0 {
        let twos = a.trailing_zeros();
        a >>= twos;
        // 2 is a quadratic non-residue modulo `n = 3 or 5 (mod 8)`.
        if twos % 2 == 1 && matches!(n % 8, 3 | 5) {
            sign = -sign;
        }
        // Quadratic reciprocity: swapping two numbers that are both
        // `3 (mod 4)` changes the sign.
        if a % 4 == 3 && n % 4 == 3 {
            sign = -sign;
        }
        std::mem::swap(&mut a, &mut n);
        a %= n;
    }
    if n == 1 { sign } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::{GROUP_LEN, GROUPS, Montgomery, factorize, jacobi, mul_wide};
    use crate::rho::test_util::{assert_factors_eq, pairs, random_u64s};
    use crate::rho::{MontgomeryArithmetic, SMALL_PRIMES};
    use num_bigint::BigUint;
    use num_prime::nt_funcs::{factorize128, is_prime};
    use num_prime::{Primality, PrimalityTestConfig};

    /// Random `u128` values, each made of two draws of [`random_u64s`].
    fn random_numbers(seed: u64) -> impl Iterator<Item = u128> {
        let mut halves = random_u64s(seed);
        std::iter::repeat_with(move || {
            let high = halves.next().unwrap();
            (u128::from(high) << 64) | u128::from(halves.next().unwrap())
        })
    }

    fn reference_is_prime(n: u128) -> bool {
        let config = Some(PrimalityTestConfig::bpsw());
        !matches!(is_prime(&BigUint::from(n), config), Primality::No)
    }

    fn next_prime(from: u128) -> u128 {
        (from..=u128::MAX).find(|&n| reference_is_prime(n)).unwrap()
    }

    fn assert_matches_reference(n: u128) {
        assert_factors_eq(n, &factorize(n), factorize128(n));
    }

    fn assert_factors_multiply_back(n: u128) {
        let factors = factorize(n);
        let product = factors.iter().fold(1u128, |product, (prime, exponent)| {
            product * prime.pow(exponent as u32)
        });
        assert_eq!(product, n, "product of the factors of {n}");
        for (prime, _) in factors.iter() {
            assert!(reference_is_prime(prime), "{prime} is prime");
        }
    }

    #[test]
    fn groups_hold_the_products_of_the_small_primes() {
        for (block, groups) in SMALL_PRIMES.iter().zip(&GROUPS) {
            for (primes, group) in block.primes.chunks(GROUP_LEN).zip(groups) {
                let product: u64 = primes.iter().map(|&prime| u64::from(prime)).product();
                assert_eq!(group.product, product);
                assert_eq!(group.product.wrapping_mul(group.inverse), 1);
            }
        }
    }

    #[test]
    fn group_reduction_matches_remainder() {
        let numbers: Vec<u128> = [0, 1, u128::from(u64::MAX), 1 << 64, u128::MAX]
            .into_iter()
            .chain(random_numbers(7).take(500))
            .collect();
        for (block, groups) in SMALL_PRIMES.iter().zip(&GROUPS) {
            for (primes, group) in block.primes.chunks(GROUP_LEN).zip(groups) {
                let product = u128::from(group.product);
                // Random numbers are seldom multiples of the larger primes, so
                // also try the multiples just below each number.
                let multiples = [product, u128::from(primes[0]), u128::from(primes[3])];
                for &n in &numbers {
                    for n in multiples.map(|m| n / m * m).into_iter().chain([n]) {
                        let reduced = group.reduce(n);
                        assert_eq!((u128::from(reduced) << 64) % product, n % product, "{n}");
                        for &prime in primes {
                            assert_eq!(
                                reduced.is_multiple_of(u64::from(prime)),
                                n.is_multiple_of(u128::from(prime)),
                                "{prime} and {n}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn numbers_that_drop_below_2_64_in_each_block() {
        // The largest prime below 2^64: times any prime, it needs a `u128`.
        let large: u128 = 18_446_744_073_709_551_557;
        for (i, block) in SMALL_PRIMES.iter().enumerate() {
            let next = SMALL_PRIMES.get(i + 1).map_or(8171, |next| next.primes[0]);
            let next = u128::from(next);
            let primes = block.primes.map(u128::from);
            let last = primes[primes.len() - 1];
            for p in primes {
                assert_eq!(pairs(&factorize(p * large)), [(p, 1), (large, 1)]);
                // What is left after `p` still has a factor in the same block,
                // in the next one, or in both.
                for rest in [last, next, last * next, last * last * next] {
                    let n = p * (large / rest * rest);
                    assert!(n > u128::from(u64::MAX));
                    assert_matches_reference(n);
                }
            }
        }
    }

    #[test]
    fn numbers_tested_for_primality_before_the_late_blocks() {
        let large: u128 = (1 << 64) + 13;
        for p in SMALL_PRIMES.iter().flat_map(|block| block.primes) {
            let p = u128::from(p);
            assert_eq!(pairs(&factorize(p * large)), [(p, 1), (large, 1)]);
            assert_eq!(pairs(&factorize(p * p * large)), [(p, 2), (large, 1)]);
            assert_eq!(
                pairs(&factorize(2 * p * large)),
                [(2, 1), (p, 1), (large, 1)]
            );
        }
        // Undivided, with or without a factor to find afterwards.
        assert_eq!(pairs(&factorize(8171 * large)), [(8171, 1), (large, 1)]);
        assert_eq!(pairs(&factorize(2 * large)), [(2, 1), (large, 1)]);
        assert_eq!(pairs(&factorize(3 * large)), [(3, 1), (large, 1)]);
    }

    #[test]
    fn mul_wide_matches_big_integers() {
        let extremes = [
            0,
            1,
            u128::from(u64::MAX),
            1 << 64,
            u128::MAX - 1,
            u128::MAX,
        ];
        let operands: Vec<u128> = extremes
            .into_iter()
            .chain(random_numbers(1).take(200))
            .collect();
        for &a in &operands {
            for &b in &operands {
                let (low, high) = mul_wide(a, b);
                let expected = BigUint::from(a) * BigUint::from(b);
                let actual = (BigUint::from(high) << 128) + BigUint::from(low);
                assert_eq!(actual, expected, "{a} * {b}");
            }
        }
    }

    #[test]
    fn montgomery_arithmetic_matches_big_integers() {
        let moduli = [3, (1 << 64) + 13, (1 << 127) - 1, u128::MAX, u128::MAX - 2]
            .into_iter()
            .chain(random_numbers(2).map(|n| n | 1).take(50));
        for n in moduli {
            let modulus = Montgomery::new(n);
            let big_n = BigUint::from(n);
            let r_squared = modulus.r_squared();
            let to_montgomery = |a: u128| modulus.mul(a % n, r_squared);
            let from_montgomery = |a: u128| modulus.reduce((a, 0));

            assert_eq!(from_montgomery(modulus.one), 1 % n);
            let operands = [0, 1, 2, n - 1, n / 2]
                .into_iter()
                .chain(random_numbers(n as u64).map(|a| a % n).take(20));
            for a in operands {
                let b = (a ^ (n >> 1)) % n;
                let (big_a, big_b) = (BigUint::from(a), BigUint::from(b));
                let (ma, mb) = (to_montgomery(a), to_montgomery(b));

                assert_eq!(from_montgomery(ma), a, "round trip of {a} mod {n}");
                assert_eq!(
                    BigUint::from(from_montgomery(modulus.mul(ma, mb))),
                    (&big_a * &big_b) % &big_n,
                    "{a} * {b} mod {n}"
                );
                assert_eq!(
                    BigUint::from(from_montgomery(modulus.add(ma, mb))),
                    (&big_a + &big_b) % &big_n,
                    "{a} + {b} mod {n}"
                );
                assert_eq!(
                    BigUint::from(from_montgomery(modulus.sub(ma, mb))),
                    (&big_a + &big_n - &big_b) % &big_n,
                    "{a} - {b} mod {n}"
                );
                let half = from_montgomery(modulus.halve(ma));
                assert_eq!(
                    (BigUint::from(half) * 2u32) % &big_n,
                    big_a,
                    "{a} / 2 mod {n}"
                );
                assert_eq!(
                    BigUint::from(from_montgomery(modulus.pow(ma, b))),
                    big_a.modpow(&big_b, &big_n),
                    "{a} ^ {b} mod {n}"
                );
            }
            assert_eq!(
                BigUint::from(from_montgomery(modulus.small_to_montgomery(-7, r_squared))),
                (&big_n - (BigUint::from(7u32) % &big_n)) % &big_n
            );
        }
    }

    #[test]
    fn jacobi_symbol() {
        // Squares are residues, and the symbol is multiplicative.
        assert_eq!(jacobi(0, 9), 0);
        assert_eq!(jacobi(1, 9), 1);
        assert_eq!(jacobi(2, 7), 1);
        assert_eq!(jacobi(3, 7), -1);
        assert_eq!(jacobi(5, 21), 1);
        assert_eq!(jacobi(6, 21), 0);
        assert_eq!(jacobi(1001, 9907), -1);
        for n in random_numbers(3).map(|n| n | 1).take(200) {
            let (a, b) = (n >> 70, n >> 80);
            assert_eq!(jacobi(a, n) * jacobi(b, n), jacobi(a * b, n));
            assert!(matches!(jacobi(b * b, n), 0 | 1));
        }
    }

    #[test]
    fn known_primes_and_composites() {
        let primes = [
            (1 << 64) + 13,
            (1 << 89) - 1,
            (1 << 107) - 1,
            (1 << 127) - 1,
            // The largest prime below 2^128.
            u128::MAX - 158,
        ];
        for n in primes {
            assert!(Montgomery::new(n).is_prime(), "{n} is prime");
            assert_eq!(pairs(&factorize(n)), [(n, 1)]);
        }

        let p = (1 << 61) - 1;
        let q = (1 << 64) + 13;
        let composites = [
            // Squares and products of large primes.
            p * p,
            next_prime(1 << 63) * next_prime(1 << 63),
            next_prime(1 << 63) * next_prime((1 << 63) + 1000),
            p * q,
            // Mersenne numbers with a prime exponent are strong pseudoprimes
            // to base 2: 2^67 - 1, 2^101 - 1, 2^103 - 1.
            (1 << 67) - 1,
            (1 << 101) - 1,
            (1 << 103) - 1,
            // Fermat numbers are too: 2^64 + 1.
            (1 << 64) + 1,
            u128::MAX,
        ];
        for n in composites {
            assert!(!reference_is_prime(n));
            assert!(!Montgomery::new(n).is_prime(), "{n} is composite");
        }
    }

    #[test]
    fn primality_matches_reference() {
        // Odd numbers of every size above 2^64, with enough primes among
        // them: every candidate is tested along with the next odd numbers.
        let candidates = random_numbers(4)
            .enumerate()
            .map(|(i, n)| (n >> (i % 63)) | (1 << 64) | 1)
            .take(3_000);
        let mut primes = 0;
        for start in candidates {
            for n in (start..).step_by(2).take(8) {
                let expected = reference_is_prime(n);
                assert_eq!(Montgomery::new(n).is_prime(), expected, "{n}");
                primes += usize::from(expected);
            }
        }
        assert!(primes > 100, "only {primes} primes were tested");
    }

    #[test]
    fn edge_cases() {
        assert_eq!(pairs(&factorize(0)), []);
        assert_eq!(pairs(&factorize(1)), []);
        assert_eq!(pairs(&factorize(97)), [(97, 1)]);
        assert_eq!(pairs(&factorize(1 << 127)), [(2, 127)]);
        assert_eq!(pairs(&factorize(1 << 64)), [(2, 64)]);
        assert_eq!(pairs(&factorize(3_u128.pow(80))), [(3, 80)]);
        assert_eq!(
            pairs(&factorize(u128::MAX)),
            [
                (3, 1),
                (5, 1),
                (17, 1),
                (257, 1),
                (641, 1),
                (65537, 1),
                (274_177, 1),
                (6_700_417, 1),
                (67_280_421_310_721, 1)
            ]
        );

        // The product of the first 26 primes: as many distinct factors as fit.
        let primorial: u128 = (2..=101).filter(|&n| reference_is_prime(n)).product();
        let first_primes = factorize(primorial);
        assert_eq!(first_primes.iter().count(), 26);
        assert!(first_primes.iter().all(|(_, exponent)| exponent == 1));
        assert_matches_reference(primorial);

        // Powers of primes on both sides of 2^64.
        let below = 18_446_744_073_709_551_557;
        let above = (1 << 64) + 13;
        assert_eq!(pairs(&factorize(below * below)), [(below, 2)]);
        assert_eq!(pairs(&factorize(above * below)), [(below, 1), (above, 1)]);
        // Two primes on either side of 2^64, which Fermat's method finds at
        // once and Pollard's rho only after a long time.
        let (below, above) = ((1 << 64) - 2253, (1 << 64) + 2253);
        assert_eq!(pairs(&factorize(below * above)), [(below, 1), (above, 1)]);
        assert_eq!(pairs(&factorize(4099_u128.pow(10))), [(4099, 10)]);
        assert_eq!(pairs(&factorize(8171_u128.pow(9))), [(8171, 9)]);
        assert_eq!(pairs(&factorize(1_000_003_u128.pow(6))), [(1_000_003, 6)]);
        let p = next_prime(1 << 40);
        assert_eq!(pairs(&factorize(p * p * p)), [(p, 3)]);
        assert_eq!(
            pairs(&factorize(4 * 9 * p * p * p)),
            [(2, 2), (3, 2), (p, 3)]
        );

        for n in (1 << 64) - 300..(1 << 64) + 300 {
            assert_matches_reference(n);
        }
    }

    #[test]
    fn random_numbers_match_reference() {
        // Products of two random numbers, one of them of 64 bits: above
        // 2^64, with prime factors that Pollard's rho finds quickly.
        for (i, n) in random_numbers(5).take(300).enumerate() {
            let (a, b) = (n >> 64 | 1 << 63, (n as u64 as u128) >> (i % 40 + 24));
            assert_matches_reference(a * (b | 1));
        }
    }

    #[test]
    fn products_of_large_primes() {
        let mut primes = random_numbers(6)
            .map(|n| (n >> 96) | (1 << 31) | 1)
            .filter(|&n| reference_is_prime(n));
        for _ in 0..30 {
            let mut chosen = [
                primes.next().unwrap(),
                primes.next().unwrap(),
                primes.next().unwrap(),
            ];
            chosen.sort_unstable();
            let [p, q, r] = chosen;
            assert_eq!(pairs(&factorize(p * q * r)), [(p, 1), (q, 1), (r, 1)]);
            assert_eq!(pairs(&factorize(p * p * q)), [(p, 2), (q, 1)]);
            assert_matches_reference(p * q * r);
            assert_factors_multiply_back(6 * 4099 * p * q * r);
        }
    }
}
