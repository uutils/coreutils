// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

#![cfg(feature = "i18n-collator")]

use uucore::i18n::collator::init_locale_collation;

/// Keep this the only test in the file: it sets the locale of the whole process.
#[test]
fn test_locale_collation_stays_enabled() {
    // SAFETY: no other thread accesses the environment
    unsafe { std::env::set_var("LC_ALL", "en_US.UTF-8") };
    assert!(init_locale_collation());
    assert!(init_locale_collation());
}
