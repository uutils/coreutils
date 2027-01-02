// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! Helpers for the `--tabs` lists of `expand` and `unexpand`.

/// Characters that separate the values of a tab stop list.
pub const TAB_STOP_SEPARATORS: [char; 3] = [' ', '\t', ','];

/// Start of the `+N` or `/N` that ends `value`, if there is one. The specifier
/// may be apart from its number, as in `/,2`, and may follow earlier
/// specifiers, as in `/,+2`. A specifier without a number, as in `2,/`, also
/// counts.
fn trailing_specifier_start(value: &str) -> Option<usize> {
    let bytes = value.as_bytes();
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1].is_ascii_digit() {
        end -= 1;
    }
    // Before the digits there can be separators and specifiers only.
    let mut start = end;
    while start > 0 && matches!(bytes[start - 1], b' ' | b'\t' | b',' | b'+' | b'/') {
        start -= 1;
    }
    // A specifier right after a digit, as in `2/3`, is not at the start of
    // a number, so it does not count.
    (start..end).find(|&i| {
        matches!(bytes[i], b'+' | b'/')
            && (i == 0 || matches!(bytes[i - 1], b' ' | b'\t' | b',' | b'+' | b'/'))
    })
}

/// Join the values of a repeated `--tabs` into one list. A `+N` or `/N` ending
/// one of them applies after all the tab stops, so it is moved to the end:
/// `-t/2 -t4` is the list `4,/2`.
pub fn join_tabs_values<'a>(values: impl IntoIterator<Item = &'a str>) -> String {
    let mut stops = vec![];
    let mut specifiers = vec![];
    for value in values {
        let value = value.trim_end_matches(TAB_STOP_SEPARATORS);
        if let Some(start) = trailing_specifier_start(value) {
            specifiers.push(&value[start..]);
            stops.push(value[..start].trim_end_matches(TAB_STOP_SEPARATORS));
        } else {
            stops.push(value);
        }
    }
    stops.extend(specifiers);
    // Drop empty pieces, such as the stops before a leading `/2`, so the
    // list does not start with a comma.
    stops.retain(|s| !s.is_empty());
    stops.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_specifiers() {
        for (value, start) in [
            ("/2", Some(0)),
            ("+2", Some(0)),
            ("/", Some(0)),
            ("2,/", Some(2)),
            ("/,2", Some(0)),
            ("/ 2", Some(0)),
            ("/,+2", Some(0)),
            (",/,2", Some(1)),
            ("4,/,+2", Some(2)),
            ("+/2", Some(0)),
            ("2,/3", Some(2)),
            ("2", None),
            ("2,4", None),
            ("/2,4", None),
            ("2/3", None),
            ("", None),
            ("x", None),
        ] {
            assert_eq!(trailing_specifier_start(value), start, "{value:?}");
        }
    }

    #[test]
    fn join_moves_specifiers_to_the_end() {
        assert_eq!(join_tabs_values(["/2", "4"]), "4,/2");
        assert_eq!(join_tabs_values(["/,2", "4"]), "4,/,2");
        assert_eq!(join_tabs_values(["/,+2", "4"]), "4,/,+2");
        assert_eq!(join_tabs_values(["4", "/2"]), "4,/2");
        assert_eq!(join_tabs_values(["2,/", "4"]), "2,4,/");
        assert_eq!(join_tabs_values(["/2", "/3"]), "/2,/3");
        assert_eq!(join_tabs_values(["1,2", "3,"]), "1,2,3");
    }
}
