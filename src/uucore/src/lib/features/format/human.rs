// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore gnulibs sfmt replacen

//! `human`-size formatting
//!
//! Format sizes like gnulibs [`human_readable()`] would

#[derive(Copy, Clone, PartialEq)]
pub enum SizeFormat {
    Bytes,
    Binary,  // Powers of 1024, --human-readable, -h
    Decimal, // Powers of 1000, --si
}

/// There are a few peculiarities to how GNU formats the sizes:
/// 1. One decimal place is given if and only if the size is smaller than 10
/// 2. It rounds sizes up.
/// 3. The human-readable format uses powers for 1024, but does not display the "i"
///    that is commonly used to denote Kibi, Mebi, etc.
/// 4. Kibi and Kilo are denoted differently ("k" and "K", respectively)
/// 5. The decimal separator follows `LC_NUMERIC` ("1.3M" in C, "1,3M" in `fr_FR`)
fn format_prefixed(size: u64, base: u64, prefixes: &[&str; 6]) -> String {
    if size < base {
        return size.to_string();
    }
    let mut unit = base;
    let mut index = 0;
    while size / unit >= base {
        unit *= base;
        index += 1;
    }

    // Check whether we get more than 10 if we round up to the first decimal
    // because we want to display 9.81 as "9.9", not as "10".
    let tenths = (u128::from(size) * 10).div_ceil(u128::from(unit));
    if tenths >= 100 {
        let whole = tenths.div_ceil(10);
        if whole >= u128::from(base) {
            let number = localize_decimal("1.0".to_string());
            return format!("{number}{}", prefixes[index + 1]);
        }
        format!("{whole}{}", prefixes[index])
    } else {
        let number = format!("{}.{}", tenths / 10, tenths % 10);
        format!("{}{}", localize_decimal(number), prefixes[index])
    }
}

fn localize_decimal(s: String) -> String {
    #[cfg(feature = "i18n-decimal")]
    {
        let sep = crate::i18n::decimal::locale_decimal_separator();
        if sep == "." {
            s
        } else {
            s.replacen('.', sep, 1)
        }
    }
    #[cfg(not(feature = "i18n-decimal"))]
    {
        s
    }
}

pub fn human_readable(size: u64, sfmt: SizeFormat) -> String {
    match sfmt {
        SizeFormat::Binary => format_prefixed(size, 1024, &["K", "M", "G", "T", "P", "E"]),
        SizeFormat::Decimal => format_prefixed(size, 1000, &["k", "M", "G", "T", "P", "E"]),
        SizeFormat::Bytes => size.to_string(),
    }
}

#[cfg(test)]
#[test]
fn test_human_readable() {
    let test_cases = [
        (133_456_345, SizeFormat::Binary, "128M"),
        (12 * 1024 * 1024, SizeFormat::Binary, "12M"),
        (8500, SizeFormat::Binary, "8.4K"),
        (1023 * 1024, SizeFormat::Binary, "1023K"),
        (1023 * 1024 + 1, SizeFormat::Binary, "1.0M"),
        (1024 * 1024 - 1, SizeFormat::Binary, "1.0M"),
        (1024 * 1024 * 1024 - 1, SizeFormat::Binary, "1.0G"),
        (999_000, SizeFormat::Decimal, "999k"),
        (999_001, SizeFormat::Decimal, "1.0M"),
        ((1 << 53) + 1, SizeFormat::Binary, "8.1P"),
        (u64::MAX, SizeFormat::Binary, "16E"),
        (u64::MAX, SizeFormat::Decimal, "19E"),
    ];

    // The separator comes from the locale the test process runs under.
    for &(size, sfmt, expected_str) in &test_cases {
        assert_eq!(
            human_readable(size, sfmt),
            localize_decimal(expected_str.to_string())
        );
    }
}
