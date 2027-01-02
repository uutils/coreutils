// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use std::cmp::Ordering;
use std::sync::OnceLock;

use icu_collator::{self, CollatorBorrowed};

use crate::i18n::{DEFAULT_LOCALE, get_collating_locale};

pub use icu_collator::options::{
    AlternateHandling, CaseLevel, CollatorOptions, MaxVariable, Strength,
};

static COLLATOR: OnceLock<CollatorBorrowed> = OnceLock::new();

/// Will initialize the collator if not already initialized.
/// returns `true` if initialization happened
pub fn try_init_collator(opts: CollatorOptions) -> bool {
    COLLATOR
        .set(CollatorBorrowed::try_new(get_collating_locale().0.clone().into(), opts).unwrap())
        .is_ok()
}

/// Will initialize the collator and panic if already initialized.
pub fn init_collator(opts: CollatorOptions) {
    COLLATOR
        .set(CollatorBorrowed::try_new(get_collating_locale().0.clone().into(), opts).unwrap())
        .expect("Collator already initialized");
}

/// Check if locale collation should be used.
pub fn should_use_locale_collation() -> bool {
    get_collating_locale().0 != DEFAULT_LOCALE
}

/// Initialize the collator for locale-aware string comparison if needed.
///
/// This function checks if the current locale requires locale-aware collation
/// (UTF-8 encoding) and initializes the ICU collator with appropriate settings
/// if necessary. For C/POSIX locales, no initialization is needed as byte
/// comparison is sufficient.
///
/// # Returns
///
/// `true` if locale-aware collation is in use, `false` if using C/POSIX locale
/// (no initialization needed).
///
/// # Example
///
/// ```
/// use uucore::i18n::collator::init_locale_collation;
///
/// if init_locale_collation() {
///     // Using locale-aware collation
/// } else {
///     // Using byte comparison (C/POSIX locale)
/// }
/// ```
pub fn init_locale_collation() -> bool {
    use crate::i18n::{UEncoding, get_locale_encoding};

    // Use ICU collation only for UTF-8 locales that are NOT C/POSIX
    // (e.g. en_US.UTF-8, but not C.UTF-8 — C still uses byte comparison)
    if get_locale_encoding() != UEncoding::Utf8 || !should_use_locale_collation() {
        return false;
    }

    // The collator may already be set by an earlier call in the same process
    let _ = try_init_collator(locale_collator_options());
    true
}

/// Collator options used for locale-aware comparison, so that every utility
/// orders lines the same way as `sort`.
pub fn locale_collator_options() -> CollatorOptions {
    // Shifted mode to match GNU behavior
    let mut opts = CollatorOptions::default();
    opts.alternate_handling = Some(AlternateHandling::Shifted);
    // Like glibc, also ignore symbols such as `+`, `|` and `~` at the first level, not
    // only spaces and punctuation
    opts.max_variable = Some(MaxVariable::Symbol);
    opts.strength = Some(Strength::Quaternary);
    opts
}

/// Compute the ICU collation sort key for the given input bytes and append it to `buf`.
/// This allows pre-computing sort keys once per line, then comparing them with simple
/// byte comparison during sorting (much faster than calling `compare_utf8` per comparison).
pub fn compute_sort_key_utf8(input: &[u8], buf: &mut Vec<u8>) {
    let c = COLLATOR
        .get()
        .expect("compute_sort_key_utf8 called before collator initialization");
    c.write_sort_key_utf8_to(input, buf)
        .expect("ICU write_sort_key_utf8_to failed");
}

/// Compare both strings with regard to the current locale.
///
/// Collator ties are broken by reversed bytes, as `sort` does for whole lines,
/// so `Equal` means identical bytes.
pub fn locale_cmp(left: &[u8], right: &[u8]) -> Ordering {
    // If the detected locale is 'C', just do byte-wise comparison
    if get_collating_locale().0 == DEFAULT_LOCALE {
        left.cmp(right)
    } else {
        // Fall back to byte comparison if collator is not available
        COLLATOR.get().map_or_else(
            || left.cmp(right),
            |c| c.compare_utf8(left, right).then_with(|| right.cmp(left)),
        )
    }
}

/// Locale-aware comparison for hot paths, when the caller already knows
/// that locale collation is in use.
///
/// Byte-identical inputs are equal without calling ICU. Byte order is *not*
/// collation order even for ASCII (punctuation is ignored at the primary level
/// with shifted alternate handling, case is a tertiary difference), so every
/// other comparison goes through the collator, with ties broken as in
/// [`locale_cmp`].
/// Falls back to byte comparison if the collator is not initialized.
#[inline]
pub fn locale_cmp_unchecked(left: &[u8], right: &[u8]) -> Ordering {
    if left == right {
        return Ordering::Equal;
    }
    COLLATOR.get().map_or_else(
        || left.cmp(right),
        |c| c.compare_utf8(left, right).then_with(|| right.cmp(left)),
    )
}
