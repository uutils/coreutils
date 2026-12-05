// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! Helpers for the argument rewrites GNU accepts but clap does not parse.

use std::ffi::OsString;

/// Split arguments that attach their value to a short option.
///
/// clap drops the `=` from `-t=` and `-d=`, so give the value its own
/// argument. See <https://github.com/uutils/coreutils/issues/2424#issuecomment-863825242>.
pub fn split_attached_short_value(args: Vec<OsString>, short: &str) -> Vec<OsString> {
    split_attached_short_value_in_cluster(args, short, &[])
}

/// Also rewrite a value-carrying option at the end of a cluster, such as
/// `paste -sd=`. `cluster_flags` lists the boolean options allowed before it.
pub fn split_attached_short_value_in_cluster(
    args: Vec<OsString>,
    short: &str,
    cluster_flags: &[u8],
) -> Vec<OsString> {
    let mut result = Vec::with_capacity(args.len());
    // `--` ends option parsing; everything after it is an operand, and
    // rewriting one would turn a file name into an option.
    let mut operands_only = false;
    let short_bytes = short.as_bytes();
    let short_letter = short_bytes.get(1).copied();
    for arg in args {
        if operands_only {
            result.push(arg);
            continue;
        }
        if arg == "--" {
            operands_only = true;
            result.push(arg);
            continue;
        }

        // Split on encoded bytes: join and paste accept non-UTF-8 separators.
        let bytes = arg.as_encoded_bytes();

        // Direct form: `-d=...`, `-t=...`, `-t:`.
        if let Some(value) = bytes.strip_prefix(short_bytes)
            && !value.is_empty()
        {
            result.push(OsString::from(short));
            result.push(os_string_from_bytes(value));
            continue;
        }

        // Clustered form: `-sd=...` is `-s` followed by `-d=...`.
        if let (Some(letter), Some(rest)) = (short_letter, bytes.strip_prefix(b"-"))
            && !rest.starts_with(b"-")
            && let Some(pos) = rest.iter().position(|&byte| byte == letter)
            && pos > 0
            && rest.get(pos + 1) == Some(&b'=')
            && rest[..pos].iter().all(|byte| cluster_flags.contains(byte))
        {
            result.push(os_string_from_bytes(&bytes[..=pos]));
            result.push(OsString::from(short));
            result.push(os_string_from_bytes(&rest[pos + 1..]));
            continue;
        }

        result.push(arg);
    }
    result
}

/// Build an `OsString` from a slice of an existing `OsStr` encoding.
fn os_string_from_bytes(bytes: &[u8]) -> OsString {
    // SAFETY: `bytes` is a slice of a valid `OsStr` encoding, split at an
    // ASCII boundary.
    unsafe { OsString::from_encoded_bytes_unchecked(bytes.to_vec()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rewrite(args: &[&str], short: &str) -> Vec<String> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        split_attached_short_value(args, short)
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn splits_an_attached_value() {
        assert_eq!(rewrite(&["-t=", "f1", "f2"], "-t"), ["-t", "=", "f1", "f2"]);
        assert_eq!(rewrite(&["-t:", "f1"], "-t"), ["-t", ":", "f1"]);
    }

    #[test]
    fn respects_the_end_of_options_marker() {
        // Everything after `--` is an operand, even when it looks attached.
        assert_eq!(
            rewrite(&["-t,", "--", "-t=x", "b.txt"], "-t"),
            ["-t", ",", "--", "-t=x", "b.txt"]
        );
        assert_eq!(rewrite(&["--", "-t=x"], "-t"), ["--", "-t=x"]);
        assert_eq!(rewrite(&["--", "--", "-t=x"], "-t"), ["--", "--", "-t=x"]);
    }

    #[test]
    fn keeps_everything_else() {
        assert_eq!(rewrite(&["-t", "=", "f1"], "-t"), ["-t", "=", "f1"]);
        assert_eq!(rewrite(&["-t", "f1"], "-t"), ["-t", "f1"]);
        assert_eq!(rewrite(&["-e", "f1"], "-t"), ["-e", "f1"]);
        assert_eq!(
            rewrite(&["--field-separator="], "-t"),
            ["--field-separator="]
        );
    }

    fn rewrite_with_flags(args: &[&str], short: &str, flags: &[u8]) -> Vec<String> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        split_attached_short_value_in_cluster(args, short, flags)
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn splits_a_clustered_attached_value() {
        assert_eq!(
            rewrite_with_flags(&["-sd=", "f1"], "-d", b"sz"),
            ["-s", "-d", "=", "f1"]
        );
        assert_eq!(
            rewrite_with_flags(&["-zd=", "f1"], "-d", b"sz"),
            ["-z", "-d", "=", "f1"]
        );
        assert_eq!(
            rewrite_with_flags(&["-szd=", "f1"], "-d", b"sz"),
            ["-sz", "-d", "=", "f1"]
        );
    }

    #[test]
    fn does_not_split_unknown_cluster_flags() {
        assert_eq!(
            rewrite_with_flags(&["-ad=", "f1"], "-d", b"sz"),
            ["-ad=", "f1"]
        );
        assert_eq!(
            rewrite_with_flags(&["-sad=", "f1"], "-d", b"sz"),
            ["-sad=", "f1"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn preserves_non_utf8_attached_values() {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};

        let arg = OsString::from_vec(b"-d\xA7".to_vec());
        let result = split_attached_short_value(vec![arg], "-d");
        assert_eq!(result.len(), 2);
        assert_eq!(result[0], OsString::from("-d"));
        assert_eq!(result[1].as_bytes(), b"\xA7");
    }
}
