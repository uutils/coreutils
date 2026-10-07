// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore strtime Yhello février FéVRIER juin

//! GNU date format modifier support
//!
//! This module implements GNU-compatible format modifiers for date formatting.
//! These modifiers extend standard strftime format specifiers with optional
//! width and flag modifiers.
//!
//! ## Syntax
//!
//! Format: `%[flags][width]specifier`
//!
//! ### Flags
//! - `-`: Do not pad the field
//! - `_`: Pad with spaces instead of zeros
//! - `0`: Pad with zeros (default for numeric fields)
//! - `^`: Convert ASCII letters to uppercase
//! - `#`: Uppercase names like `^`; lowercase %p and %Z, even with `^`;
//!   no effect on %c and %r (%P is always lowercase)
//! - `+`: Pad with zeros, and put `+` before a year (%C, %g, %G, %y, %Y, %F)
//!   that is wider than its natural width
//!
//! ### Width
//! - One or more digits specifying minimum field width
//! - Field will be padded to this width using the padding character
//!
//! ### Examples
//! - `%10Y`: Year padded to 10 digits with zeros (0000001999)
//! - `%_10m`: Month padded to 10 digits with spaces (        06)
//! - `%-d`: Day without padding (1 instead of 01)
//! - `%^B`: Month name in uppercase (JUNE)
//! - `%+4C`: Century with sign, padded to 4 characters (+019)

use jiff::ZonedDateTime;
use jiff::fmt::strtime::{BrokenDownTime, Config, PosixCustom};
use std::fmt;
use uucore::translate;

/// Upper bound on the field width we will allocate for. Anything wider is
/// rejected as `FieldWidthTooLarge` instead of being handed to the allocator.
/// A huge request (e.g. `%6666666666666D`) would otherwise abort the process
/// under a sanitizer before `try_reserve` could fail gracefully, and OOM
/// elsewhere.
const MAX_FORMAT_WIDTH: usize = u16::MAX as usize;

#[derive(Clone, Copy)]
enum Pad {
    None,
    Space,
    Zero,
}

/// Error type for format modifier operations
#[derive(Debug)]
pub enum FormatError {
    /// Error from the underlying jiff library
    JiffError(jiff::Error),
    /// Field width calculation overflowed or required allocation failed
    FieldWidthTooLarge { width: usize, specifier: String },
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::JiffError(e) => write!(f, "{e}"),
            Self::FieldWidthTooLarge { width, specifier } => write!(
                f,
                "{}",
                translate!(
                    "date-error-format-modifier-width-too-large",
                    "width" => width,
                    "specifier" => specifier
                )
            ),
        }
    }
}

impl From<jiff::Error> for FormatError {
    fn from(e: jiff::Error) -> Self {
        Self::JiffError(e)
    }
}

fn field_width_too_large(width: usize, specifier: &str) -> FormatError {
    FormatError::FieldWidthTooLarge {
        width,
        specifier: specifier.to_string(),
    }
}

/// A parsed `%`-format specifier: `%[flags][width][:colons]<letter>`.
pub struct ParsedSpec<'a> {
    /// Flag characters from `[_0^#+-]`.
    pub flags: &'a str,
    /// Explicit width, if present. `None` means no width was specified.
    /// A value that overflows `usize` is represented as `Some(usize::MAX)` so
    /// the downstream allocation check surfaces it as `FieldWidthTooLarge`.
    pub width: Option<usize>,
    /// The specifier itself, including any leading colons (e.g. `Y`, `:z`, `::z`).
    pub spec: &'a str,
    /// Total byte length of the parsed sequence including the leading `%`.
    pub len: usize,
}

/// Try to parse a format spec at the start of `s`.
///
/// Implements the grammar `%[_0^#+-]*[0-9]*:{0,3}[a-zA-Z]` anchored at the
/// beginning of `s`. Returns `None` if `s` does not start with `%` or no
/// valid specifier follows.
pub fn parse_format_spec(s: &str) -> Option<ParsedSpec<'_>> {
    let bytes = s.as_bytes();
    bytes.first().filter(|b| *b == &b'%')?;

    let mut pos = 1;

    // Flags: any of [_0^#+-], zero or more.
    let flags_start = pos;
    while bytes.get(pos).is_some_and(|c| b"_0^#+-".contains(c)) {
        pos += 1;
    }
    let flags = &s[flags_start..pos];

    // Width: zero or more ASCII digits.
    let width_start = pos;
    while bytes.get(pos).is_some_and(u8::is_ascii_digit) {
        pos += 1;
    }
    let width = if pos > width_start {
        Some(s[width_start..pos].parse::<usize>().unwrap_or(usize::MAX))
    } else {
        None
    };

    // Specifier: up to three `:` followed by a single ASCII letter.
    let spec_start = pos;
    while bytes.get(pos) == Some(&b':') && pos - spec_start < 3 {
        pos += 1;
    }
    bytes.get(pos).filter(|c| c.is_ascii_alphabetic())?;
    pos += 1;
    let spec = &s[spec_start..pos];

    Some(ParsedSpec {
        flags,
        width,
        spec,
        len: pos,
    })
}

/// Return the length of the `%%` at the start of `s`, also with flags or a
/// width before the second `%` (`%10%`): jiff reads all of them as a literal `%`.
pub fn literal_percent_len(s: &str) -> Option<usize> {
    let rest = s
        .strip_prefix('%')?
        .trim_start_matches(|c: char| "_0^#+-".contains(c) || c.is_ascii_digit());
    rest.starts_with('%').then(|| s.len() - rest.len() + 1)
}

/// Replace the specifiers for which `value_of` returns a value, with their
/// flags and width applied, and leave the others for later formatting.
///
/// This lets locale-dependent values (localized names, dates in another
/// calendar) go through the same modifiers as the values jiff formats.
pub fn localize_specifiers(
    format_string: &str,
    value_of: impl Fn(char) -> Option<String>,
) -> Result<String, FormatError> {
    let mut result = String::with_capacity(format_string.len());
    let mut rest = format_string;
    while let Some(start) = rest.find('%') {
        result.push_str(&rest[..start]);
        rest = &rest[start..];
        if let Some(len) = literal_percent_len(rest) {
            result.push_str(&rest[..len]);
            rest = &rest[len..];
            continue;
        }
        let Some(parsed) = parse_format_spec(rest) else {
            result.push('%');
            rest = &rest[1..];
            continue;
        };
        let value = match parsed.spec.as_bytes() {
            [conv] => value_of(char::from(*conv)),
            _ => None,
        };
        match value {
            Some(value) => {
                let value = if parsed.flags.is_empty() && parsed.width.is_none() {
                    value
                } else {
                    apply_spec_modifiers(&value, &parsed)?
                };
                // Keep the value literal for the formatting that follows
                result.push_str(&value.replace('%', "%%"));
            }
            None => result.push_str(&rest[..parsed.len]),
        }
        rest = &rest[parsed.len..];
    }
    result.push_str(rest);
    Ok(result)
}

/// Check if format string contains any GNU modifiers and format if present.
///
/// This function combines modifier detection and formatting in a single pass
/// for better performance. If no modifiers are found, returns None and the
/// caller should use standard formatting. If modifiers are found, returns
/// the formatted string.
pub fn format_with_modifiers_if_present(
    date: &ZonedDateTime,
    format_string: &str,
    config: &Config<PosixCustom>,
) -> Option<Result<String, FormatError>> {
    if !has_gnu_modifiers(format_string) {
        return None;
    }

    // If we have modifiers, format the string
    Some(format_with_modifiers(date, format_string, config))
}

/// Quick check: does the format string contain any GNU modifier
/// (a flag or width) on a `%`-spec, ignoring `%%` literals?
///
/// Note that colon-prefixed specifiers without flags or width (e.g. `%:z`,
/// `%::z`) are deliberately *not* considered modifiers: jiff's strftime can
/// format them directly, so the caller can take the standard fast path.
fn has_gnu_modifiers(format_string: &str) -> bool {
    let bytes = format_string.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            // Skip %% literal
            if bytes.get(i + 1) == Some(&b'%') {
                i += 2;
                continue;
            }
            if let Some(parsed) = parse_format_spec(&format_string[i..]) {
                if !parsed.flags.is_empty() || parsed.width.is_some() {
                    return true;
                }
                i += parsed.len;
                continue;
            }
        }
        i += 1;
    }
    false
}

/// Process a format string with GNU modifiers.
///
/// # Arguments
/// * `date` - The date to format
/// * `format_string` - Format string with GNU modifiers
/// * `config` - Strftime configuration
///
/// # Returns
/// Formatted string with modifiers applied
///
/// # Errors
/// Returns `FormatError` if formatting fails
fn format_with_modifiers(
    date: &ZonedDateTime,
    format_string: &str,
    config: &Config<PosixCustom>,
) -> Result<String, FormatError> {
    let mut result = String::new();
    let broken_down = BrokenDownTime::from(date);

    // Reused across iterations to avoid allocating a fresh `String` per spec.
    // Holds the leading `%` plus the specifier itself (e.g. `%Y`, `%::z`),
    // which is at most a handful of bytes.
    let mut base_format = String::with_capacity(8);

    let bytes = format_string.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            // Handle %% literal: emit a single '%' and continue.
            if bytes.get(i + 1) == Some(&b'%') {
                result.push('%');
                i += 2;
                continue;
            }

            if let Some(parsed) = parse_format_spec(&format_string[i..]) {
                // Format the base specifier first, reusing `base_format`.
                base_format.clear();
                base_format.push('%');
                base_format.push_str(parsed.spec);
                let formatted = broken_down.to_string_with_config(config, &base_format)?;

                if !parsed.flags.is_empty() || parsed.width.is_some() {
                    result.push_str(&apply_spec_modifiers(&formatted, &parsed)?);
                } else {
                    result.push_str(&formatted);
                }

                i += parsed.len;
                continue;
            }
        }

        // Pass-through: copy a single UTF-8 code point unchanged.
        let ch_len = format_string[i..].chars().next().map_or(1, char::len_utf8);
        result.push_str(&format_string[i..i + ch_len]);
        i += ch_len;
    }

    Ok(result)
}

/// Apply the flags and width of `parsed` to `value`, its conversion formatted
/// without them.
fn apply_spec_modifiers(value: &str, parsed: &ParsedSpec<'_>) -> Result<String, FormatError> {
    // Composite conversions are already expanded as a whole;
    // timezone conversions need sign-aware width handling.
    if is_composite_specifier(parsed.spec) {
        apply_composite_modifiers(value, parsed)
    } else if parsed.spec.ends_with('z') && !parsed.flags.is_empty() {
        apply_timezone_modifiers(value, parsed)
    } else {
        apply_modifiers(value, parsed)
    }
}

/// Composite strftime conversions are expanded atomically by GNU date. In
/// particular, `-` and `_` do not alter the padding of the fields inside an
/// expansion such as `%D` or `%T`; an explicit width applies to the complete
/// expansion instead. `%F` is intentionally handled as a regular numeric field
/// so its modifiers apply to the year component, as GNU specifies.
fn is_composite_specifier(specifier: &str) -> bool {
    matches!(specifier, "c" | "D" | "R" | "r" | "T" | "x" | "X" | "v")
}

/// Apply flags and an optional width to the complete composite value rather
/// than changing the padding of the fields inside it.
pub fn apply_composite_modifiers(
    value: &str,
    parsed: &ParsedSpec<'_>,
) -> Result<String, FormatError> {
    let mut pad = Pad::Space;
    let mut uppercase = false;

    for flag in parsed.flags.chars() {
        match flag {
            '-' => pad = Pad::None,
            '_' => pad = Pad::Space,
            '0' | '+' => pad = Pad::Zero,
            '^' => {
                uppercase = true;
            }
            _ => {}
        }
    }

    let mut result = value.to_string();
    if uppercase {
        // Only ASCII letters change, as in the other conversions
        result.make_ascii_uppercase();
    }

    if matches!(pad, Pad::None) {
        return Ok(result);
    }

    let Some(width) = parsed.width else {
        return Ok(result);
    };
    if width > MAX_FORMAT_WIDTH {
        return Err(field_width_too_large(width, parsed.spec));
    }
    if width <= result.len() {
        return Ok(result);
    }

    let padding = width - result.len();
    let mut padded_result = try_alloc_padded(result.len(), padding, width, parsed.spec)?;
    let pad_char = match pad {
        Pad::Space => ' ',
        Pad::Zero => '0',
        Pad::None => unreachable!(),
    };
    padded_result.extend(std::iter::repeat_n(pad_char, padding));
    padded_result.push_str(&result);
    Ok(padded_result)
}

/// Remove the zero padding from the hour component of a numeric timezone.
/// GNU still keeps the minute and second components, if present.
fn strip_timezone_hour_padding(value: &str) -> String {
    if !value.starts_with(['+', '-']) {
        return value.to_string();
    }

    let (sign, body) = value.split_at(1);
    if body.chars().all(|c| c == '0') {
        return format!("{sign}0");
    }

    // `%z` has a four-digit hour/minute form. `%:::z` may instead contain
    // only the hour, so both forms are handled here.
    let (hour, rest) = match body.find(':') {
        Some(i) => (&body[..i], &body[i..]),
        None if body.len() >= 4 => (&body[..body.len() - 2], &body[body.len() - 2..]),
        None => (body, ""),
    };

    let hour = hour.trim_start_matches('0');
    let hour = if hour.is_empty() { "0" } else { hour };
    format!("{sign}{hour}{rest}")
}

/// Return the natural width of each timezone spelling before modifiers apply.
fn timezone_default_width(specifier: &str) -> usize {
    match specifier {
        "z" => 5,
        ":z" => 6,
        "::z" => 9,
        ":::z" => 3,
        _ => 0,
    }
}

/// Apply modifiers to timezone offsets without separating a sign from its
/// numeric field or losing the variable-width colon forms.
fn apply_timezone_modifiers(value: &str, parsed: &ParsedSpec<'_>) -> Result<String, FormatError> {
    let mode = parsed
        .flags
        .chars()
        .rfind(|&flag| matches!(flag, '-' | '_' | '0' | '+'));

    let result = if matches!(mode, Some('-' | '_')) {
        strip_timezone_hour_padding(value)
    } else {
        value.to_string()
    };

    if mode == Some('-') {
        return Ok(result);
    }

    let width = parsed
        .width
        .unwrap_or_else(|| timezone_default_width(parsed.spec));
    if width > MAX_FORMAT_WIDTH {
        return Err(field_width_too_large(width, parsed.spec));
    }
    if width <= result.len() {
        return Ok(result);
    }

    let padding = width - result.len();
    let mut padded = try_alloc_padded(result.len(), padding, width, parsed.spec)?;
    if mode == Some('0') && result.starts_with(['+', '-']) {
        padded.push_str(&result[..1]);
        padded.extend(std::iter::repeat_n('0', padding));
        padded.push_str(&result[1..]);
    } else {
        padded.extend(std::iter::repeat_n(' ', padding));
        padded.push_str(&result);
    }
    Ok(padded)
}

/// Returns true if the specifier produces text output (default pad is space)
/// rather than numeric output (default pad is zero).
fn is_text_specifier(specifier: &str) -> bool {
    matches!(
        specifier.chars().last(),
        Some('A' | 'a' | 'B' | 'b' | 'h' | 'Z' | 'p' | 'P')
    )
}

/// Returns true if the specifier defaults to space padding.
/// This includes text specifiers, the `%n` and `%t` whitespace specifiers,
/// and numeric specifiers like %e and %k that use blank-padding by default
/// in GNU date.
fn is_space_padded_specifier(specifier: &str) -> bool {
    matches!(
        specifier.chars().last(),
        Some('A' | 'a' | 'B' | 'b' | 'h' | 'Z' | 'p' | 'P' | 'e' | 'k' | 'l' | 'n' | 't')
    )
}

/// Returns true if the specifier formats a year or a part of one. These are
/// the only conversions to which the `+` flag adds a sign.
fn is_year_specifier(specifier: &str) -> bool {
    matches!(specifier, "C" | "g" | "G" | "y" | "Y" | "F")
}

/// Apply the usual modifiers to a number supplied by date. Unlike jiff's
/// formatted fields, these digits do not yet have their default padding.
pub(super) fn format_number(
    mut parsed: ParsedSpec<'_>,
    number: i64,
) -> Result<String, FormatError> {
    let digits = number.to_string();
    let width = parsed
        .width
        .unwrap_or_else(|| get_default_width(parsed.spec));
    if parsed.flags.is_empty() && width <= digits.len() {
        return Ok(digits);
    }
    parsed.width = Some(width);
    apply_modifiers(&digits, &parsed)
}

/// Returns the default width for a specifier.
/// This is used when a flag like `_` is used without an explicit width.
fn get_default_width(specifier: &str) -> usize {
    #[allow(clippy::match_same_arms)] // needs comment at each arms
    match specifier.chars().last() {
        // Day of month: 2 digits (01-31)
        Some('d' | 'e') => 2,
        // Month: 2 digits (01-12)
        Some('m') => 2,
        // Hour: 2 digits (00-23)
        Some('H' | 'k') => 2,
        // Hour (12-hour): 2 digits (01-12)
        Some('I' | 'l') => 2,
        // Minute: 2 digits (00-59)
        Some('M') => 2,
        // Second: 2 digits (00-60)
        Some('S') => 2,
        // Year (2-digit): 2 digits
        Some('y') => 2,
        // Day of year: 3 digits (001-366)
        Some('j') => 3,
        // Week number: 2 digits (00-53)
        Some('U' | 'W' | 'V') => 2,
        // Day of week: 1 digit (0-6 or 1-7)
        Some('w' | 'u') => 1,
        // Century: 2 digits (00-99)
        Some('C') => 2,
        // Full year: 4 digits
        Some('Y' | 'G') => 4,
        // ISO week year (2-digit): 2 digits
        Some('g') => 2,
        // Epoch seconds: typically 10 digits (but variable)
        Some('s') => 0,
        // Nanoseconds: 9 digits
        Some('N') => 9,
        // Quarter: 1 digit
        Some('q') => 1,
        // Timezone offset: varies
        Some('z') => 0,
        // Text specifiers have no default width
        _ => 0,
    }
}

/// Strip default padding (leading zeros or leading spaces) from a value,
/// preserving at least one character.
fn strip_default_padding(value: &str) -> String {
    if value.starts_with('0') && value.len() >= 2 {
        let stripped = value.trim_start_matches('0');
        if stripped.is_empty() {
            return "0".to_string();
        }
        if stripped
            .chars()
            .next()
            .as_ref()
            .is_some_and(char::is_ascii_digit)
        {
            return stripped.to_string();
        }
    }
    if value.starts_with(' ') {
        let stripped = value.trim_start();
        if !stripped.is_empty() {
            return stripped.to_string();
        }
    }
    value.to_string()
}

/// Apply width and flag modifiers to a formatted value.
///
/// The specifier inside `parsed` (e.g., "d", "B", "Y") determines the default
/// padding character (space for text, zero for numeric).
/// Flags are processed in order so that when conflicting flags appear,
/// the last one takes precedence (e.g., `_+` means `+` wins for padding).
pub fn apply_modifiers(value: &str, parsed: &ParsedSpec<'_>) -> Result<String, FormatError> {
    let flags = parsed.flags;
    let width = parsed.width;
    let specifier = parsed.spec;
    let mut result = value.to_string();

    // Determine default pad character based on specifier type
    // Determine default pad character based on specifier type.
    // Text specifiers (month names, etc.) and numeric specifiers like %e, %k, %l
    // default to space padding; other numeric specifiers default to zero padding.
    let default_pad = if is_space_padded_specifier(specifier) {
        ' '
    } else {
        '0'
    };

    // Process flags in order - last conflicting flag wins
    let mut pad_char = default_pad;
    let mut no_pad = false;
    let mut uppercase = false;
    let mut swap_case = false;
    let mut force_sign = false;
    let mut underscore_flag = false;

    for flag in flags.chars() {
        match flag {
            '-' => {
                no_pad = true;
                force_sign = false;
            }
            '_' => {
                no_pad = false;
                pad_char = ' ';
                underscore_flag = true;
                force_sign = false;
            }
            '0' => {
                no_pad = false;
                pad_char = '0';
                force_sign = false;
            }
            '^' => {
                uppercase = true;
            }
            '#' => {
                swap_case = true;
            }
            '+' => {
                force_sign = true;
                no_pad = false;
                pad_char = '0';
            }
            _ => {}
        }
    }

    // `#` only acts on names, %p and %Z; on names it uppercases like `^`, on
    // %p and %Z it lowercases and wins over `^`. %P is always lowercase.
    // Only ASCII letters change, as the case is changed byte by byte:
    // "février" becomes "FéVRIER".
    let conversion = specifier.chars().last();
    if swap_case && matches!(conversion, Some('p' | 'Z')) {
        result.make_ascii_lowercase();
    } else if (uppercase && conversion != Some('P'))
        || (swap_case && matches!(conversion, Some('a' | 'A' | 'b' | 'B' | 'h')))
    {
        result.make_ascii_uppercase();
    }

    // %N is a fraction, not an integer, so it has its own width and padding rules.
    if specifier.ends_with('N') && result.len() == 9 && result.bytes().all(|b| b.is_ascii_digit()) {
        let pad = if no_pad { None } else { Some(pad_char) };
        return apply_nanosecond_modifiers(&result, width, pad, specifier);
    }

    // If no_pad flag is active, suppress all padding and return
    if no_pad {
        return Ok(strip_default_padding(&result));
    }

    let unmodified_width = result.len();

    // Handle padding flag without explicit width: use default width.
    // This applies when _ or 0 flag overrides the default padding character
    // and no explicit width is specified (e.g., %_m, %0e).
    let effective_width = match width {
        Some(w) => w,
        None if underscore_flag || pad_char != default_pad => get_default_width(specifier),
        None => 0,
    };
    if effective_width > MAX_FORMAT_WIDTH {
        return Err(field_width_too_large(effective_width, specifier));
    }

    // When the requested width is narrower than the default formatted width, GNU first removes default padding and then reapplies the requested width.
    if effective_width > 0 && effective_width < result.len() {
        result = strip_default_padding(&result);
    }

    // Strip default padding when switching pad characters on numeric fields
    if !is_text_specifier(specifier) && result.len() >= 2 {
        if pad_char == ' ' && result.starts_with('0') {
            // Switching to space padding: strip leading zeros
            result = strip_default_padding(&result);
        } else if pad_char == '0' && result.starts_with(' ') {
            // Switching to zero padding: strip leading spaces
            result = strip_default_padding(&result);
        }
    }

    // Apply force sign for year values.
    // GNU behavior: `+` only adds a sign when it is the last padding flag, and
    // only to the year conversions (%C, %g, %G, %y, %Y and the year of %F). The
    // sign is added if the width is wider than the conversion's natural width,
    // or if the value itself has more digits than that (e.g., year > 4 digits).
    // For any other conversion `+` just pads with zeros, like `0`.
    if force_sign
        && is_year_specifier(specifier)
        && result
            .chars()
            .next()
            .is_some_and(|c| !matches!(c, '+' | '-') && c.is_ascii_digit())
    {
        // `%F` applies the sign to its year only when the width can expand the
        // complete composite; narrower widths leave the existing date intact.
        // `result` is never longer than `unmodified_width`, so for `%F` only
        // the width check below can add the sign.
        let natural_width = if specifier == "F" {
            unmodified_width
        } else {
            get_default_width(specifier)
        };
        let width_allows_sign = width.is_some_and(|width| width > natural_width);
        if width_allows_sign || result.len() > natural_width {
            result.insert(0, '+');
        }
    }

    // Apply width padding
    if effective_width > result.len() {
        let padding = effective_width - result.len();
        let has_sign = result.starts_with('+') || result.starts_with('-');

        if pad_char == '0' && has_sign {
            // Zero padding: sign first, then zeros (e.g., "-0022")
            let sign = result.chars().next().unwrap();
            let rest = &result[1..];
            let mut padded = try_alloc_padded(result.len(), padding, effective_width, specifier)?;
            padded.push(sign);
            padded.extend(std::iter::repeat_n('0', padding));
            padded.push_str(rest);
            result = padded;
        } else {
            // Default: pad on the left (e.g., "  -22" or "  1999")
            let mut padded = try_alloc_padded(result.len(), padding, effective_width, specifier)?;
            padded.extend(std::iter::repeat_n(pad_char, padding));
            padded.push_str(&result);
            result = padded;
        }
    }

    Ok(result)
}

/// Apply width and padding to the 9-digit nanosecond field of `%N`.
///
/// The digits are the leading digits of a fraction of a second, so a width
/// narrower than 9 keeps the first `width` digits (including leading zeros)
/// and a wider width pads on the right. Within the requested width, trailing
/// zeros are replaced by the pad character, or dropped when `pad` is `None`
/// (the `-` flag). Without a width the field is 9 characters wide, and only
/// the `_` flag changes its digits.
fn apply_nanosecond_modifiers(
    digits: &str,
    width: Option<usize>,
    pad: Option<char>,
    specifier: &str,
) -> Result<String, FormatError> {
    let Some(width) = width else {
        if pad == Some(' ') {
            return apply_nanosecond_modifiers(digits, Some(digits.len()), pad, specifier);
        }
        return Ok(digits.to_string());
    };
    if width > MAX_FORMAT_WIDTH {
        return Err(field_width_too_large(width, specifier));
    }
    if width == 0 {
        return Ok(digits.to_string());
    }
    let significant = significant_nanosecond_digits(&digits[..width.min(digits.len())]);
    let Some(pad_char) = pad else {
        return Ok(significant.to_string());
    };
    let padding = width - significant.len();
    let mut padded = try_alloc_padded(significant.len(), padding, width, specifier)?;
    padded.push_str(significant);
    padded.extend(std::iter::repeat_n(pad_char, padding));
    Ok(padded)
}

/// Keep at least one digit of `digits` and drop its trailing zeros.
fn significant_nanosecond_digits(digits: &str) -> &str {
    let trimmed = digits.trim_end_matches('0');
    if trimmed.is_empty() {
        &digits[..1]
    } else {
        trimmed
    }
}

/// Allocate a `String` with enough capacity for `current_len + padding`,
/// returning `FieldWidthTooLarge` on arithmetic overflow or allocation failure.
fn try_alloc_padded(
    current_len: usize,
    padding: usize,
    width: usize,
    specifier: &str,
) -> Result<String, FormatError> {
    if width > MAX_FORMAT_WIDTH {
        return Err(field_width_too_large(width, specifier));
    }

    let target_len = current_len
        .checked_add(padding)
        .ok_or_else(|| field_width_too_large(width, specifier))?;
    let mut s = String::new();
    s.try_reserve(target_len)
        .map_err(|_| field_width_too_large(width, specifier))?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::{civil, tz::TimeZone};

    fn make_test_date(year: i16, month: i8, day: i8, hour: i8) -> ZonedDateTime {
        civil::date(year, month, day)
            .at(hour, 0, 0, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap()
    }

    fn get_config() -> Config<PosixCustom> {
        Config::new().custom(PosixCustom::new()).lenient(true)
    }

    /// Build a `ParsedSpec` for unit-testing `apply_modifiers` without a real
    /// format string.  `len` is set to 0 because these tests never use it.
    fn spec<'a>(flags: &'a str, width: Option<usize>, spec: &'a str) -> ParsedSpec<'a> {
        ParsedSpec {
            flags,
            width,
            spec,
            len: 0,
        }
    }

    #[test]
    fn test_apply_composite_modifiers() {
        // en_GB's `%r`; the expected values are GNU date's.
        let value = " 8:17:48 pm UTC";
        for (flags, width, expected) in [
            ("^", None, " 8:17:48 PM UTC"),
            ("#", None, value),
            ("-", Some(20), value),
            ("", Some(20), "      8:17:48 pm UTC"),
            ("0", Some(20), "00000 8:17:48 pm UTC"),
            ("_0", Some(20), "00000 8:17:48 pm UTC"),
            ("0_", Some(20), "      8:17:48 pm UTC"),
            ("+", Some(20), "00000 8:17:48 pm UTC"),
            ("^", Some(20), "      8:17:48 PM UTC"),
        ] {
            let result = apply_composite_modifiers(value, &spec(flags, width, "r")).unwrap();
            assert_eq!(result, expected, "flags {flags:?}, width {width:?}");
        }
        assert!(matches!(
            apply_composite_modifiers(value, &spec("", Some(usize::MAX), "r")),
            Err(FormatError::FieldWidthTooLarge { .. })
        ));
        assert_eq!(
            apply_composite_modifiers(value, &spec("-", Some(usize::MAX), "r")).unwrap(),
            value
        );
        // Only ASCII letters are uppercased: el_GR's `%r` keeps "μμ"
        assert_eq!(
            apply_composite_modifiers("03:00:00 μμ", &spec("^", None, "r")).unwrap(),
            "03:00:00 μμ"
        );
    }

    #[test]
    fn test_width_and_padding_modifiers() {
        let date = make_test_date(1999, 6, 1, 0);
        let config = get_config();

        // Test basic width with zero padding
        let result = format_with_modifiers(&date, "%10Y", &config).unwrap();
        assert_eq!(result, "0000001999");

        // Test large width
        let result = format_with_modifiers(&date, "%20Y", &config).unwrap();
        assert_eq!(result, "00000000000000001999");
        assert_eq!(result.len(), 20);

        // Test underscore (space) padding with month
        let result = format_with_modifiers(&date, "%_10m", &config).unwrap();
        assert_eq!(result, "         6");
        assert_eq!(result.len(), 10);

        // Test underscore padding with day
        let date_day5 = make_test_date(1999, 6, 5, 0);
        let result = format_with_modifiers(&date_day5, "%_10d", &config).unwrap();
        assert_eq!(result, "         5");
    }

    #[test]
    fn test_no_pad_and_case_flags() {
        let date = make_test_date(1999, 6, 1, 0);
        let config = get_config();

        // Test no-pad: %-10Y suppresses all padding (width ignored)
        let result = format_with_modifiers(&date, "%-10Y", &config).unwrap();
        assert_eq!(result, "1999");

        // Test no-pad: %-d strips default zero padding
        let result = format_with_modifiers(&date, "%-d", &config).unwrap();
        assert_eq!(result, "1");

        // Test uppercase: %^B should uppercase month name
        let result = format_with_modifiers(&date, "%^B", &config).unwrap();
        assert_eq!(result, "JUNE");

        // Test uppercase with width: %^10B should uppercase and space-pad (text specifier)
        let result = format_with_modifiers(&date, "%^10B", &config).unwrap();
        assert_eq!(result, "      JUNE");
        assert_eq!(result.len(), 10);
    }

    #[test]
    fn test_sign_flags() {
        let date = make_test_date(1970, 1, 1, 0);
        let config = get_config();

        // Test force sign with century: %+4C
        let result = format_with_modifiers(&date, "%+4C", &config).unwrap();
        assert!(result.starts_with('+'));
        assert_eq!(result.len(), 4);

        // Test force sign with zero padding: %+6Y
        let result = format_with_modifiers(&date, "%+6Y", &config).unwrap();
        assert_eq!(result, "+01970");
    }

    #[test]
    fn test_combined_flags_underscore_and_sign() {
        let date = make_test_date(1970, 1, 1, 0);
        let config = get_config();
        // %_+6Y: _ sets space pad, then + overrides to zero pad with sign (last wins)
        let result = format_with_modifiers(&date, "%_+6Y", &config).unwrap();
        assert_eq!(result, "+01970");
    }

    #[test]
    fn test_combined_flags_no_pad_and_uppercase() {
        let date = make_test_date(1999, 6, 1, 0);
        let config = get_config();
        // %-^10B: uppercase + no-pad (- suppresses all padding, width ignored)
        let result = format_with_modifiers(&date, "%-^10B", &config).unwrap();
        assert_eq!(result, "JUNE");
    }

    #[test]
    fn test_swap_case_flag() {
        let date = make_test_date(1999, 6, 1, 0);
        let config = get_config();
        // %#B: swap case on "June" (mixed case) → uppercase
        let result = format_with_modifiers(&date, "%#B", &config).unwrap();
        assert_eq!(result, "JUNE");
    }

    #[test]
    fn test_localize_specifiers() {
        let value_of = |conv| match conv {
            'B' => Some("février".to_string()),
            'd' => Some("01".to_string()),
            'b' => Some("50%".to_string()),
            'D' => Some("06/14/26".to_string()),
            _ => None,
        };
        // Flags and width apply to the localized value, only ASCII letters
        // change case, other specifiers and %% are left for later formatting
        let result = localize_specifiers("%B|%^B|%-d|%_d|%10b|%%B|%H|%:z|%b", value_of).unwrap();
        assert_eq!(result, "février|FéVRIER|1| 1|       50%%|%%B|%H|%:z|50%%");
        // jiff reads %10% and %-% as a literal %, so the B after %10% is plain
        // text
        let result = localize_specifiers("%10%B|%-%%B", value_of).unwrap();
        assert_eq!(result, "%10%B|%-%février");
        // Composite conversions are modified as a whole
        let result = localize_specifiers("%-D|%_D|%10D", value_of).unwrap();
        assert_eq!(result, "06/14/26|06/14/26|  06/14/26");
    }

    #[test]
    fn test_width_smaller_than_result() {
        let date = make_test_date(1999, 6, 1, 0);
        let config = get_config();
        // %1d: width 1 < "01".len() → strip zero padding → "1"
        let result = format_with_modifiers(&date, "%1d", &config).unwrap();
        assert_eq!(result, "1");
    }

    #[test]
    fn test_edge_cases_and_special_formats() {
        let date = make_test_date(1999, 6, 1, 0);
        let config = get_config();

        // Test width zero (no effect)
        let result = format_with_modifiers(&date, "%Y", &config).unwrap();
        assert_eq!(result, "1999");

        // Test no modifiers (standard format)
        let result = format_with_modifiers(&date, "%Y-%m-%d", &config).unwrap();
        assert_eq!(result, "1999-06-01");

        // Test %% escape sequence
        let result = format_with_modifiers(&date, "%%Y=%Y", &config).unwrap();
        assert_eq!(result, "%Y=1999");

        // Test multiple modifiers in one format string
        // %-5d: no-pad suppresses all padding → "1" (width ignored)
        let result = format_with_modifiers(&date, "%10Y-%_5m-%-5d", &config).unwrap();
        assert_eq!(result, "0000001999-    6-1");
    }

    #[test]
    fn test_modifier_detection() {
        let date = make_test_date(1999, 6, 1, 0);
        let config = get_config();

        // Should detect modifiers
        let result = format_with_modifiers_if_present(&date, "%10Y", &config);
        assert!(result.is_some());

        // Should not detect modifiers
        let result = format_with_modifiers_if_present(&date, "%Y-%m-%d", &config);
        assert!(result.is_none());

        // Should detect flag without width
        let result = format_with_modifiers_if_present(&date, "%^B", &config);
        assert!(result.is_some());
    }

    #[test]
    fn test_negative_values_with_space_padding() {
        // Test case from GNU test: neg-secs2
        // Format: %_5s with value -22 should produce "  -22" (space-padded)
        use jiff::Timestamp;

        let ts = Timestamp::from_second(-22).unwrap();
        let date = ts.to_zoned_datetime(TimeZone::UTC);
        let config = get_config();

        let result = format_with_modifiers(&date, "%_5s", &config).unwrap();
        assert_eq!(
            result, "  -22",
            "Space padding should pad before the sign for negative numbers"
        );
    }

    // Unit tests for apply_modifiers function
    #[test]
    fn test_apply_modifiers_basic() {
        // No modifiers (numeric specifier)
        assert_eq!(
            apply_modifiers("1999", &spec("", None, "Y")).unwrap(),
            "1999"
        );
        // Zero padding
        assert_eq!(
            apply_modifiers("1999", &spec("0", Some(10), "Y")).unwrap(),
            "0000001999"
        );
        // Space padding (strips leading zeros)
        assert_eq!(
            apply_modifiers("06", &spec("_", Some(5), "m")).unwrap(),
            "    6"
        );
        // No-pad (strips leading zeros, width ignored)
        assert_eq!(
            apply_modifiers("01", &spec("-", Some(5), "d")).unwrap(),
            "1"
        );
        // Uppercase
        assert_eq!(
            apply_modifiers("june", &spec("^", None, "B")).unwrap(),
            "JUNE"
        );
        // Swap case: all uppercase → lowercase
        assert_eq!(
            apply_modifiers("UTC", &spec("#", None, "Z")).unwrap(),
            "utc"
        );
        // Only ASCII letters are lowercased: "ÖS" (tr_TR) becomes "Ös"
        assert_eq!(apply_modifiers("ÖS", &spec("#", None, "p")).unwrap(), "Ös");
        // Swap case: mixed case → uppercase
        assert_eq!(
            apply_modifiers("June", &spec("#", None, "B")).unwrap(),
            "JUNE"
        );
    }

    #[test]
    fn test_apply_modifiers_signs() {
        // Force sign with explicit width
        assert_eq!(
            apply_modifiers("1970", &spec("+", Some(6), "Y")).unwrap(),
            "+01970"
        );
        // Force sign without explicit width: should NOT add sign for 4-digit year
        assert_eq!(
            apply_modifiers("1999", &spec("+", None, "Y")).unwrap(),
            "1999"
        );
        // Force sign without explicit width: SHOULD add sign for year > 4 digits
        assert_eq!(
            apply_modifiers("12345", &spec("+", None, "Y")).unwrap(),
            "+12345"
        );
        // Negative with zero padding: sign first, then zeros
        assert_eq!(
            apply_modifiers("-22", &spec("0", Some(5), "s")).unwrap(),
            "-0022"
        );
        // Negative with space padding: spaces first, then sign
        assert_eq!(
            apply_modifiers("-22", &spec("_", Some(5), "s")).unwrap(),
            "  -22"
        );
        // Force sign (_+): + is last, overrides _ → zero pad, but only years get a sign
        assert_eq!(
            apply_modifiers("5", &spec("_+", Some(5), "s")).unwrap(),
            "00005"
        );
        // No-pad + uppercase: no padding applied
        assert_eq!(
            apply_modifiers("june", &spec("-^", Some(10), "B")).unwrap(),
            "JUNE"
        );
    }

    #[test]
    fn test_case_flag_precedence() {
        // Test that ^ (uppercase) overrides # (swap case)
        assert_eq!(
            apply_modifiers("June", &spec("^#", None, "B")).unwrap(),
            "JUNE"
        );
        assert_eq!(
            apply_modifiers("June", &spec("#^", None, "B")).unwrap(),
            "JUNE"
        );
        // Test # alone: names are uppercased whatever their case
        assert_eq!(
            apply_modifiers("June", &spec("#", None, "B")).unwrap(),
            "JUNE"
        );
        assert_eq!(
            apply_modifiers("JUNE", &spec("#", None, "B")).unwrap(),
            "JUNE"
        );
        assert_eq!(
            apply_modifiers("juin", &spec("#", None, "B")).unwrap(),
            "JUIN"
        );
    }

    #[test]
    fn test_apply_modifiers_text_specifiers() {
        // Text specifiers default to space padding
        assert_eq!(
            apply_modifiers("June", &spec("", Some(10), "B")).unwrap(),
            "      June"
        );
        assert_eq!(
            apply_modifiers("Mon", &spec("", Some(10), "a")).unwrap(),
            "       Mon"
        );
        // Numeric specifiers default to zero padding
        assert_eq!(
            apply_modifiers("6", &spec("", Some(10), "m")).unwrap(),
            "0000000006"
        );
    }

    #[test]
    fn test_apply_modifiers_width_smaller_than_result() {
        // Width smaller than result strips default padding
        assert_eq!(apply_modifiers("01", &spec("", Some(1), "d")).unwrap(), "1");
        assert_eq!(apply_modifiers("06", &spec("", Some(1), "m")).unwrap(), "6");
    }

    #[test]
    fn test_apply_modifiers_parametrized() {
        let test_cases = vec![
            ("1", "0", Some(3), "Y", "001"),
            ("1", "_", Some(3), "d", "  1"),
            ("1", "-", Some(3), "d", "1"), // no-pad: width ignored
            ("abc", "^", Some(5), "B", "  ABC"), // text specifier: space pad
            ("5", "+", Some(4), "s", "0005"), // not a year: zero pad, no sign
            ("5", "_+", Some(4), "s", "0005"), // + is last: zero pad
            ("-3", "0", Some(5), "s", "-0003"),
            ("05", "_", Some(3), "d", "  5"),
            ("09", "-", Some(4), "d", "9"), // no-pad: width ignored
            ("1970", "_+", Some(6), "Y", "+01970"), // + is last: zero pad with sign
        ];

        for (value, flags, width, s, expected) in test_cases {
            let p = spec(flags, width, s);
            assert_eq!(
                apply_modifiers(value, &p).unwrap(),
                expected,
                "value='{value}', flags='{flags}', width={width:?}, spec='{s}'",
            );
        }
    }

    #[test]
    fn test_apply_modifiers_width_too_large() {
        let err = apply_modifiers("x", &spec("", Some(usize::MAX), "c")).unwrap_err();
        assert!(matches!(
            err,
            FormatError::FieldWidthTooLarge { width, specifier }
            if width == usize::MAX && specifier == "c"
        ));
    }

    #[test]
    fn test_format_with_modifiers_width_overflows_usize() {
        // A width literal that overflows `usize` must surface as
        // `FieldWidthTooLarge` (via the downstream allocation check),
        // not silently fall back to width 0.
        let date = make_test_date(1999, 6, 1, 0);
        let config = get_config();
        let huge = "9".repeat(40);
        let format = format!("%{huge}Y");
        let err = format_with_modifiers(&date, &format, &config).unwrap_err();
        assert!(matches!(
            err,
            FormatError::FieldWidthTooLarge { width, specifier }
            if width == usize::MAX && specifier == "Y"
        ));
    }

    #[test]
    fn test_try_alloc_padded_rejects_width_above_supported_max() {
        // A target length exactly at the cap is allowed; one byte over is rejected.
        assert!(try_alloc_padded(0, MAX_FORMAT_WIDTH, MAX_FORMAT_WIDTH, "Y").is_ok());
        let err = try_alloc_padded(1, 1, MAX_FORMAT_WIDTH + 1, "s").unwrap_err();
        assert!(matches!(
            err,
            FormatError::FieldWidthTooLarge { width, specifier }
            if width == MAX_FORMAT_WIDTH + 1 && specifier == "s"
        ));
    }

    #[test]
    fn test_apply_modifiers_rejects_width_above_review_cap() {
        let width = u16::MAX as usize + 1;
        let err = apply_modifiers("00", &spec("", Some(width), "S")).unwrap_err();
        assert!(matches!(
            err,
            FormatError::FieldWidthTooLarge { width: rejected, specifier }
            if rejected == width && specifier == "S"
        ));
    }

    #[test]
    fn test_underscore_flag_without_width() {
        // %_m should pad month to default width 2 with spaces
        assert_eq!(apply_modifiers("6", &spec("_", None, "m")).unwrap(), " 6");
        // %_d should pad day to default width 2 with spaces
        assert_eq!(apply_modifiers("1", &spec("_", None, "d")).unwrap(), " 1");
        // %_H should pad hour to default width 2 with spaces
        assert_eq!(apply_modifiers("5", &spec("_", None, "H")).unwrap(), " 5");
        // %_Y should pad year to default width 4 with spaces
        assert_eq!(
            apply_modifiers("1999", &spec("_", None, "Y")).unwrap(),
            "1999"
        );
        // already at default width
    }

    #[test]
    fn test_plus_flag_without_width() {
        // %+Y without width should NOT add sign for 4-digit year
        assert_eq!(
            apply_modifiers("1999", &spec("+", None, "Y")).unwrap(),
            "1999"
        );
        // %+Y without width SHOULD add sign for year > 4 digits
        assert_eq!(
            apply_modifiers("12345", &spec("+", None, "Y")).unwrap(),
            "+12345"
        );
        // %+Y with explicit width should add sign
        assert_eq!(
            apply_modifiers("1999", &spec("+", Some(6), "Y")).unwrap(),
            "+01999"
        );
    }

    #[test]
    fn test_plus_flag_signs_only_years() {
        let test_cases = vec![
            // Not a year: `+` zero pads like `0` and never adds a sign
            ("01", "+", Some(3), "m", "001"),
            ("05", "+", Some(4), "d", "0005"),
            (" 5", "+", Some(3), "e", "005"),
            ("005", "+", Some(4), "j", "0005"),
            ("03", "+", Some(2), "H", "03"),
            // A year gets a sign only when wider than its natural width
            ("2020", "+", Some(4), "Y", "2020"),
            ("2020", "+", Some(3), "Y", "2020"),
            ("2020", "+", Some(5), "Y", "+2020"),
            ("2020", "+", Some(5), "G", "+2020"),
            ("20", "+", Some(2), "C", "20"),
            ("20", "+", Some(3), "C", "+20"),
            ("20", "+", Some(2), "y", "20"),
            ("20", "+", Some(3), "y", "+20"),
            ("20", "+", Some(3), "g", "+20"),
            ("0099", "+", Some(3), "Y", "099"),
            // A later padding flag cancels the sign
            ("2020", "+0", Some(5), "Y", "02020"),
            ("2020", "+_", Some(5), "Y", " 2020"),
            ("2020", "+-", Some(5), "Y", "2020"),
            ("2020", "0+", Some(5), "Y", "+2020"),
            ("2020", "-+", Some(5), "Y", "+2020"),
            ("2020", "+^", Some(5), "Y", "+2020"),
            ("12345", "+0", None, "Y", "12345"),
            ("2020-01-05", "+_", Some(11), "F", " 2020-01-05"),
            ("2020-01-05", "+0", Some(11), "F", "02020-01-05"),
        ];

        for (value, flags, width, s, expected) in test_cases {
            assert_eq!(
                apply_modifiers(value, &spec(flags, width, s)).unwrap(),
                expected,
                "value='{value}', flags='{flags}', width={width:?}, spec='{s}'",
            );
        }
    }

    #[test]
    fn test_zero_flag_on_space_padded_specifiers() {
        // GNU date: %0e should override space-padding with zero-padding
        // Verified: `date -d "2024-06-05" "+%0e"` → "05"
        let date = make_test_date(1999, 6, 5, 5);
        let config = get_config();

        // %0e: day-of-month (normally space-padded) with 0 flag → zero-padded
        let result = format_with_modifiers(&date, "%0e", &config).unwrap();
        assert_eq!(result, "05", "GNU: %0e should produce '05', not ' 5'");

        // %0k: hour (normally space-padded) with 0 flag → zero-padded
        let result = format_with_modifiers(&date, "%0k", &config).unwrap();
        assert_eq!(result, "05", "GNU: %0k should produce '05', not ' 5'");
    }

    #[test]
    fn test_underscore_century_default_width() {
        // GNU date: %C default width is 2, not 4
        // Verified: `date -d "2024-06-15" "+%_C"` → "20" (no extra padding)
        let date = make_test_date(1999, 6, 1, 0);
        let config = get_config();

        // %_C: century with underscore flag, no explicit width
        // Default width for %C should be 2 (century is 00-99)
        let result = format_with_modifiers(&date, "%_C", &config).unwrap();
        assert_eq!(
            result, "19",
            "GNU: %_C should produce '19', not '  19' (default width is 2, not 4)"
        );
    }

    #[test]
    fn test_parse_format_spec() {
        // (input, expected: Some((flags, width, spec, len)) or None)
        type ParsedTuple = (&'static str, Option<usize>, &'static str, usize);
        let cases: &[(&str, Option<ParsedTuple>)] = &[
            // ---- plain single-letter specifiers ----
            ("%Y", Some(("", None, "Y", 2))),
            ("%a", Some(("", None, "a", 2))),
            ("%B", Some(("", None, "B", 2))),
            // ---- single flag, no width ----
            ("%-d", Some(("-", None, "d", 3))),
            ("%_m", Some(("_", None, "m", 3))),
            ("%0e", Some(("0", None, "e", 3))),
            ("%^B", Some(("^", None, "B", 3))),
            ("%#Z", Some(("#", None, "Z", 3))),
            ("%+Y", Some(("+", None, "Y", 3))),
            // ---- combined flags ----
            ("%_+Y", Some(("_+", None, "Y", 4))),
            ("%-^B", Some(("-^", None, "B", 4))),
            // ---- width only ----
            ("%10Y", Some(("", Some(10), "Y", 4))),
            ("%4C", Some(("", Some(4), "C", 3))),
            // `0` is a flag, then `5` is the width.
            ("%05d", Some(("0", Some(5), "d", 4))),
            // ---- flags + width ----
            ("%_10m", Some(("_", Some(10), "m", 5))),
            ("%+6Y", Some(("+", Some(6), "Y", 4))),
            ("%-5d", Some(("-", Some(5), "d", 4))),
            ("%+4C", Some(("+", Some(4), "C", 4))),
            // ---- colon-prefixed specifiers (numeric timezones) ----
            ("%:z", Some(("", None, ":z", 3))),
            ("%::z", Some(("", None, "::z", 4))),
            ("%:::z", Some(("", None, ":::z", 5))),
            ("%::::z", None),
            ("%-3:z", Some(("-", Some(3), ":z", 5))),
            // ---- only the spec is consumed; trailing text is ignored ----
            ("%Y-%m-%d", Some(("", None, "Y", 2))),
            ("%10Yhello", Some(("", Some(10), "Y", 4))),
            // ---- invalid: should return None ----
            ("Y", None),
            ("", None),
            ("%", None),
            ("%-", None),
            ("%10", None),
            ("%_+", None),
            ("%:", None),
            ("%::", None),
            ("%%", None), // %% is not a spec — caller handles it.
            ("%é", None), // non-ASCII letter
        ];

        for (input, expected) in cases {
            let actual = parse_format_spec(input).map(|p| (p.flags, p.width, p.spec, p.len));
            assert_eq!(actual, *expected, "input = {input:?}");
        }
    }

    #[test]
    fn test_has_gnu_modifiers() {
        // (input, expected)
        let cases: &[(&str, bool)] = &[
            // ---- modifier present (flag and/or width) ----
            ("%10Y", true),
            ("%^B", true),
            ("%-d", true),
            ("%_m", true),
            ("%+Y", true),
            ("today is %-d of %B", true),
            ("%5:z", true),
            // %% mixed with a real modifier is still detected.
            ("%%%-d", true),
            ("%%%10Y", true),
            // ---- no modifier: plain specs only ----
            ("%Y-%m-%d", false),
            ("%H:%M:%S", false),
            ("%a %b %e %T %Z %Y", false),
            ("", false),
            ("no percent here", false),
            // ---- %% literals must never count as modifiers ----
            ("%%", false),
            ("100%% done", false),
            ("%%Y", false),
            ("%%10", false),
            // ---- colon specs without flags/width are not modifiers ----
            ("%:z", false),
            ("%::z", false),
        ];

        for (input, expected) in cases {
            assert_eq!(has_gnu_modifiers(input), *expected, "input = {input:?}");
        }
    }
}
