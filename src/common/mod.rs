// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

pub mod validation;

/// Wrap the utility list for both help screens, reserving four columns on each side.
pub fn format_utility_list(list: &str, columns: usize) -> String {
    let width = columns.min(100).saturating_sub(8);
    textwrap::indent(&textwrap::fill(list, width), "    ")
}

#[cfg(test)]
mod tests {
    use super::format_utility_list;

    #[test]
    fn utility_list_fits_narrow_terminals() {
        for columns in 0..=9 {
            assert_eq!(format_utility_list("a, b", columns), "    a\n    ,\n    b");
        }
        assert_eq!(format_utility_list("a, b", 12), "    a, b");
    }
}
