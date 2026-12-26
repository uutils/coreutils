// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore fieldsets prefs febr abmon langinfo uppercased fset

//! Locale-aware datetime formatting utilities using ICU and jiff-icu

use icu_calendar::Date;
use icu_calendar::cal::{Buddhist, Ethiopian, Gregorian, Iso, Persian};
use icu_datetime::DateTimeFormatter;
use icu_datetime::FixedCalendarDateTimeFormatter;
use icu_datetime::fieldsets;
use icu_locale::Locale;
use jiff::ZonedDateTime;
use jiff::civil::Date as JiffDate;
use jiff_icu::ConvertFrom;
use std::borrow::Cow;
use std::sync::OnceLock;
use std::time::SystemTime;
use unicode_width::UnicodeWidthStr;

use crate::i18n::get_locale_from_env;

/// Default `ls --time-style=locale` formats (C/POSIX and month-first locales).
pub const LS_LOCALE_TIME_RECENT: &str = "%b %e %H:%M";
/// Older-file form of [`LS_LOCALE_TIME_RECENT`] (year instead of time).
pub const LS_LOCALE_TIME_OLDER: &str = "%b %e  %Y";

/// Get the locale for time/date formatting from `LC_TIME` environment variable
pub fn get_time_locale() -> &'static (Locale, super::UEncoding) {
    static TIME_LOCALE: OnceLock<(Locale, super::UEncoding)> = OnceLock::new();

    TIME_LOCALE.get_or_init(|| get_locale_from_env("LC_TIME"))
}

/// Check if we should use ICU for locale-aware time/date formatting
///
/// Returns true for non-C/POSIX locales, false otherwise
pub fn should_use_icu_locale() -> bool {
    use icu_locale::locale;

    let (locale, _encoding) = get_time_locale();

    // Use ICU for non-default locales (anything other than C/POSIX)
    // The default locale is "und" (undefined) representing C/POSIX
    *locale != locale!("und")
}

/// Determine the appropriate calendar system for a given locale
pub fn get_locale_calendar_type(locale: &Locale) -> CalendarType {
    let locale_str = locale.to_string();

    match locale_str.as_str() {
        // Thai locales use Buddhist calendar
        s if s.starts_with("th") => CalendarType::Buddhist,
        // Persian/Farsi locales use Persian calendar (Solar Hijri)
        s if s.starts_with("fa") => CalendarType::Persian,
        // Amharic (Ethiopian) locales use Ethiopian calendar
        s if s.starts_with("am") => CalendarType::Ethiopian,
        // Default to Gregorian for all other locales
        _ => CalendarType::Gregorian,
    }
}

/// Calendar types supported for locale-aware formatting
#[derive(Debug, Clone, PartialEq)]
pub enum CalendarType {
    /// Gregorian calendar (used by most locales)
    Gregorian,
    /// Buddhist calendar (Thai locales) - adds 543 years to Gregorian year
    Buddhist,
    /// Persian Solar Hijri calendar (Persian/Farsi locales) - subtracts 621/622 years
    Persian,
    /// Ethiopian calendar (Amharic locales) - subtracts 7/8 years
    Ethiopian,
}

/// Create a formatter for `$calendar` only. `DateTimeFormatter::try_new` can
/// pick any calendar at runtime, so it links the data of all of them, which
/// every utility then pays for in relocations at startup.
macro_rules! new_formatter {
    ($fset:expr, $calendar:expr) => {
        FixedCalendarDateTimeFormatter::try_new((&get_time_locale().0).into(), $fset)
            .ok()
            .map(|f| f.into_formatter($calendar))
    };
}

/// Create a formatter for month names in the calendar that dates are converted
/// to, so that %B agrees with %m. Thai month names are the same in the Buddhist
/// and Gregorian calendars.
macro_rules! new_month_formatter {
    ($fset:expr) => {
        match get_locale_calendar_type(&get_time_locale().0) {
            CalendarType::Persian => new_formatter!($fset, Persian),
            CalendarType::Ethiopian => new_formatter!($fset, Ethiopian::new()),
            CalendarType::Buddhist | CalendarType::Gregorian => new_formatter!($fset, Gregorian),
        }
    };
}

thread_local! {
    // Not a `static OnceLock`: ICU formatters are neither `Send` nor `Sync`.
    static MONTH_LONG: Option<DateTimeFormatter<fieldsets::M>> =
        new_month_formatter!(fieldsets::M::long());
    static MONTH_MEDIUM: Option<DateTimeFormatter<fieldsets::M>> =
        new_month_formatter!(fieldsets::M::medium());
    // Weekday names do not depend on the calendar.
    static WEEKDAY_LONG: Option<DateTimeFormatter<fieldsets::E>> =
        new_formatter!(fieldsets::E::long(), Gregorian);
    static WEEKDAY_SHORT: Option<DateTimeFormatter<fieldsets::E>> =
        new_formatter!(fieldsets::E::short(), Gregorian);
}

macro_rules! format_with {
    ($formatter:ident, $date:expr) => {
        $formatter.with(|f| Some(f.as_ref()?.format($date).to_string()))
    };
}

/// Transform a strftime format string to use locale-specific calendar values
pub fn localize_format_string(format: &str, date: JiffDate) -> String {
    const PERCENT_PLACEHOLDER: &str = "\x00\x00";

    let (locale, _) = get_time_locale();
    let iso_date = Date::<Iso>::convert_from(date);

    let mut fmt = format.replace("%%", PERCENT_PLACEHOLDER);

    // For non-Gregorian calendars, replace date components with converted values
    let calendar_type = get_locale_calendar_type(locale);
    if calendar_type != CalendarType::Gregorian {
        let (cal_year, cal_month, cal_day) = match calendar_type {
            CalendarType::Buddhist => {
                let d = iso_date.to_calendar(Buddhist);
                (
                    d.year().extended_year(),
                    d.month().ordinal,
                    d.day_of_month().0,
                )
            }
            CalendarType::Persian => {
                let d = iso_date.to_calendar(Persian);
                (
                    d.year().extended_year(),
                    d.month().ordinal,
                    d.day_of_month().0,
                )
            }
            CalendarType::Ethiopian => {
                let d = iso_date.to_calendar(Ethiopian::new());
                (
                    d.year().extended_year(),
                    d.month().ordinal,
                    d.day_of_month().0,
                )
            }
            CalendarType::Gregorian => unreachable!(),
        };
        fmt = fmt
            .replace("%Y", &cal_year.to_string())
            .replace("%m", &format!("{cal_month:02}"))
            .replace("%d", &format!("{cal_day:02}"))
            .replace("%e", &format!("{cal_day:2}"));
    }

    // Format localized names using ICU DateTimeFormatter
    if fmt.contains("%B")
        && let Some(name) = format_with!(MONTH_LONG, &iso_date)
    {
        fmt = fmt.replace("%B", &name);
    }
    if (fmt.contains("%b") || fmt.contains("%h"))
        && let Some(month_abbrev) = format_with!(MONTH_MEDIUM, &iso_date)
    {
        // ICU's medium format may include trailing periods (e.g., "febr." for Hungarian),
        // which when combined with locale format strings that also add periods after
        // %b (e.g., "%Y. %b. %d") results in double periods ("febr..").
        // The standard C/POSIX locale via nl_langinfo returns abbreviations
        // WITHOUT trailing periods, so we strip them here for consistency.
        let month_abbrev = month_abbrev.trim_end_matches('.').to_string();
        fmt = fmt
            .replace("%b", &month_abbrev)
            .replace("%h", &month_abbrev);
    }
    if fmt.contains("%A")
        && let Some(name) = format_with!(WEEKDAY_LONG, &iso_date)
    {
        fmt = fmt.replace("%A", &name);
    }
    if fmt.contains("%a")
        && let Some(name) = format_with!(WEEKDAY_SHORT, &iso_date)
    {
        fmt = fmt.replace("%a", &name);
    }

    fmt.replace(PERCENT_PLACEHOLDER, "%%")
}

/// `ls --time-style=locale` format pair `(recent, older)` for the current `LC_TIME`.
///
/// Without gettext catalogs, non-English locales infer day/month order from
/// `nl_langinfo(D_FMT)`. English locales keep the month-first defaults.
pub fn locale_ls_time_formats() -> (&'static str, &'static str) {
    static FORMATS: OnceLock<(&'static str, &'static str)> = OnceLock::new();
    *FORMATS.get_or_init(|| {
        if !should_use_icu_locale() {
            return (LS_LOCALE_TIME_RECENT, LS_LOCALE_TIME_OLDER);
        }
        infer_ls_time_formats_from_d_fmt()
    })
}

/// Replace unescaped `%b` / `%h` with the padded locale month for `ls`.
///
/// Keeps `%%` escaped for a later `strftime`. Falls back to `format` for
/// C/POSIX or when month names cannot be loaded.
pub fn localize_ls_time_format(format: &str, time: SystemTime) -> Cow<'_, str> {
    if !should_use_icu_locale() || !ls_format_has_month_token(format) {
        return Cow::Borrowed(format);
    }
    let Ok(zoned) = ZonedDateTime::try_from(time) else {
        return Cow::Borrowed(format);
    };
    let Some(months) = padded_locale_abmons() else {
        return Cow::Borrowed(format);
    };
    let month_idx = (zoned.month() as usize).saturating_sub(1);
    let Some(abbr) = months.get(month_idx) else {
        return Cow::Borrowed(format);
    };
    Cow::Owned(replace_ls_month_tokens(format, abbr))
}

/// True when `format` contains an unescaped `%b` or `%h` (GNU `%%` escapes).
fn ls_format_has_month_token(format: &str) -> bool {
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            continue;
        }
        // `%%` consumes the second `%` here and is not a month token.
        if let Some('b' | 'h') = chars.next() {
            return true;
        }
    }
    false
}

/// Expand unescaped `%b`/`%h` to `abbr`, leaving `%%` as `%%` for `strftime`.
fn replace_ls_month_tokens(format: &str, abbr: &str) -> String {
    let mut out = String::with_capacity(format.len());
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('%') => {
                out.push('%');
                out.push('%');
            }
            None => out.push('%'),
            Some('b' | 'h') => out.push_str(abbr),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
        }
    }
    out
}

fn is_english_time_locale() -> bool {
    get_time_locale().0.to_string().starts_with("en")
}

fn infer_ls_time_formats_from_d_fmt() -> (&'static str, &'static str) {
    // GNU English catalogs keep month-first `%b %e`. Without catalogs that is
    // also the default, so do not flip `en_*` just because D_FMT is day-first
    // (`en_GB` uses `%d/%m/%y`).
    if is_english_time_locale() {
        return (LS_LOCALE_TIME_RECENT, LS_LOCALE_TIME_OLDER);
    }
    locale_d_fmt().map_or((LS_LOCALE_TIME_RECENT, LS_LOCALE_TIME_OLDER), |d_fmt| {
        infer_ls_time_formats_from_d_fmt_str(&d_fmt)
    })
}

fn infer_ls_time_formats_from_d_fmt_str(d_fmt: &str) -> (&'static str, &'static str) {
    let day_pos = d_fmt.find("%d").or_else(|| d_fmt.find("%e"));
    let month_pos = d_fmt.find("%m").or_else(|| d_fmt.find("%b"));
    match (day_pos, month_pos) {
        (Some(day), Some(month)) if day < month => {
            let after_day = &d_fmt[day..];
            // Match GNU column alignment: recent uses `HH:MM` (5 chars), older
            // uses `YYYY` (4 chars), so the older form keeps two spaces before
            // the year just like `LS_LOCALE_TIME_OLDER`.
            if after_day.starts_with("%d.") || after_day.starts_with("%e.") {
                ("%e. %b %H:%M", "%e. %b  %Y")
            } else {
                ("%e %b %H:%M", "%e %b  %Y")
            }
        }
        _ => (LS_LOCALE_TIME_RECENT, LS_LOCALE_TIME_OLDER),
    }
}

#[cfg(all(
    unix,
    not(target_os = "android"),
    not(target_os = "cygwin"),
    not(target_os = "redox")
))]
fn locale_d_fmt() -> Option<String> {
    use core::ffi::CStr;

    // SAFETY: `setlocale(LC_TIME, "")` reloads LC_TIME from the environment.
    // Callers cache the result via OnceLock, so concurrent setlocale races are
    // limited to the first initialization.
    unsafe {
        libc::setlocale(libc::LC_TIME, c"".as_ptr());
    }
    // SAFETY: `nl_langinfo(D_FMT)` returns a pointer owned by the libc locale
    // object. We copy the bytes into an owned String before returning.
    let ptr = unsafe { libc::nl_langinfo(libc::D_FMT) };
    if ptr.is_null() {
        return None;
    }
    // SAFETY: ptr is a non-null C string from nl_langinfo.
    let value = unsafe { CStr::from_ptr(ptr) }.to_str().ok()?;
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

#[cfg(any(
    not(unix),
    target_os = "android",
    target_os = "cygwin",
    target_os = "redox"
))]
fn locale_d_fmt() -> Option<String> {
    None
}

fn padded_locale_abmons() -> Option<&'static [String; 12]> {
    static ABMONS: OnceLock<Option<[String; 12]>> = OnceLock::new();
    ABMONS
        .get_or_init(|| {
            if !should_use_icu_locale() {
                return None;
            }
            padded_locale_abmons_inner()
        })
        .as_ref()
}

#[cfg(all(
    unix,
    not(target_os = "android"),
    not(target_os = "cygwin"),
    not(target_os = "redox")
))]
fn padded_locale_abmons_inner() -> Option<[String; 12]> {
    let mut names = read_locale_abmon_names()?;
    pad_abmon_names(&mut names)?;
    Some(names)
}

/// Read `nl_langinfo(ABMON_1..12)` as owned byte strings for the current `LC_TIME`.
#[cfg(all(
    unix,
    not(target_os = "android"),
    not(target_os = "cygwin"),
    not(target_os = "redox")
))]
fn read_locale_abmon_bytes() -> Option<[Vec<u8>; 12]> {
    use core::ffi::CStr;

    let abmon_items: [libc::nl_item; 12] = [
        libc::ABMON_1,
        libc::ABMON_2,
        libc::ABMON_3,
        libc::ABMON_4,
        libc::ABMON_5,
        libc::ABMON_6,
        libc::ABMON_7,
        libc::ABMON_8,
        libc::ABMON_9,
        libc::ABMON_10,
        libc::ABMON_11,
        libc::ABMON_12,
    ];

    // SAFETY: setlocale and nl_langinfo are standard POSIX functions.
    // We call setlocale(LC_TIME, "") to initialize from environment variables,
    // then read the abbreviated month names. This is called once (via OnceLock)
    // and cached, so the race window with other setlocale callers is minimal.
    // The nl_langinfo return pointer is immediately copied below.
    unsafe {
        libc::setlocale(libc::LC_TIME, c"".as_ptr());
    }

    let mut names: [Vec<u8>; 12] = Default::default();
    for (i, &item) in abmon_items.iter().enumerate() {
        // SAFETY: nl_langinfo returns a valid C string pointer for valid nl_item values.
        let ptr = unsafe { libc::nl_langinfo(item) };
        if ptr.is_null() {
            return None;
        }
        let name = unsafe { CStr::from_ptr(ptr) }.to_bytes();
        if name.is_empty() {
            return None;
        }
        names[i] = name.to_vec();
    }

    Some(names)
}

/// UTF-8 view of [`read_locale_abmon_bytes`] for `ls` padding (rejects `%`).
#[cfg(all(
    unix,
    not(target_os = "android"),
    not(target_os = "cygwin"),
    not(target_os = "redox")
))]
fn read_locale_abmon_names() -> Option<[String; 12]> {
    let raw = read_locale_abmon_bytes()?;
    let mut names: [String; 12] = Default::default();
    for (i, bytes) in raw.iter().enumerate() {
        let name = std::str::from_utf8(bytes).ok()?;
        if name.is_empty() || name.contains('%') {
            return None;
        }
        names[i] = name.to_string();
    }
    Some(names)
}

#[cfg(any(
    not(unix),
    target_os = "android",
    target_os = "cygwin",
    target_os = "redox"
))]
fn read_icu_medium_abmon_names() -> Option<[String; 12]> {
    // Keep trailing periods from ICU medium names (French "nov.") so ls matches
    // glibc ABMON; `localize_format_string` strips them for `date` only.
    let formatter = new_formatter!(fieldsets::M::medium(), Gregorian)?;
    let mut names: [String; 12] = Default::default();
    for i in 0..12u8 {
        let iso_date = Date::<Iso>::try_new_iso(2000, i + 1, 1).ok()?;
        let formatted = formatter.format(&iso_date).to_string();
        if formatted.is_empty() || formatted.contains('%') {
            return None;
        }
        names[i as usize] = formatted;
    }
    Some(names)
}

#[cfg(any(
    not(unix),
    target_os = "android",
    target_os = "cygwin",
    target_os = "redox"
))]
fn padded_locale_abmons_inner() -> Option<[String; 12]> {
    let mut names = read_icu_medium_abmon_names()?;
    pad_abmon_names(&mut names)?;
    Some(names)
}

fn pad_abmon_names(names: &mut [String; 12]) -> Option<()> {
    let widths: [usize; 12] = std::array::from_fn(|i| names[i].width());
    if widths.contains(&0) {
        return None;
    }
    let max_width = *widths.iter().max()?;
    for (name, width) in names.iter_mut().zip(widths) {
        let fill = max_width - width;
        if fill == 0 {
            continue;
        }
        let pad = " ".repeat(fill);
        // GNU left-aligns when the abbreviation does not start with a digit.
        if name.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            name.insert_str(0, &pad);
        } else {
            name.push_str(&pad);
        }
    }
    Some(())
}

/// Abbreviated month names for the current `LC_TIME` locale as raw bytes,
/// with blanks stripped and uppercased using ASCII case folding.
///
/// Each entry corresponds to months January (index 0) through December (index 11).
/// Returns `None` for C/POSIX locale (caller should use English defaults).
/// This matches the GNU coreutils approach of storing uppercased, blank-stripped names.
pub fn get_locale_months() -> Option<&'static [Vec<u8>; 12]> {
    static LOCALE_MONTHS: OnceLock<Option<[Vec<u8>; 12]>> = OnceLock::new();

    LOCALE_MONTHS
        .get_or_init(|| {
            if !should_use_icu_locale() {
                return None;
            }
            get_locale_months_inner()
        })
        .as_ref()
}

/// Unix implementation using `nl_langinfo` for exact match with `locale abmon` output.
#[cfg(all(
    unix,
    not(target_os = "android"),
    not(target_os = "cygwin"),
    not(target_os = "redox")
))]
fn get_locale_months_inner() -> Option<[Vec<u8>; 12]> {
    let raw = read_locale_abmon_bytes()?;
    let mut months: [Vec<u8>; 12] = Default::default();
    for (i, name) in raw.iter().enumerate() {
        // Strip blanks and uppercase using ASCII case folding, matching GNU behavior
        months[i] = name
            .iter()
            .filter(|&&b| !b.is_ascii_whitespace())
            .map(|&b| b.to_ascii_uppercase())
            .collect();
        if months[i].is_empty() {
            return None;
        }
    }
    Some(months)
}

/// Non-Unix fallback using ICU `DateTimeFormatter`.
#[cfg(any(
    not(unix),
    target_os = "android",
    target_os = "cygwin",
    target_os = "redox"
))]
fn get_locale_months_inner() -> Option<[Vec<u8>; 12]> {
    // Abbreviated Gregorian names ("Jan", "Feb"), like nl_langinfo(ABMON_*) on
    // Unix: `sort -M` gives rank N to the name of ISO month N, whatever
    // calendar %B uses.
    let names = read_icu_medium_abmon_names()?;
    let mut months: [Vec<u8>; 12] = Default::default();
    for (i, name) in names.iter().enumerate() {
        // Strip blanks and uppercase using ASCII case folding
        months[i] = name
            .bytes()
            .filter(|b| !b.is_ascii_whitespace())
            .map(|b| b.to_ascii_uppercase())
            .collect();
        if months[i].is_empty() {
            return None;
        }
    }
    Some(months)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verify that ICU `M::medium()` produces abbreviated month names matching
    /// what `nl_langinfo(ABMON_*)` returns on Unix. This is the format used by
    /// the non-Unix fallback in `get_locale_months_inner`.
    #[test]
    fn test_icu_medium_month_produces_abbreviated_names() {
        use icu_locale::locale;

        let locale: Locale = locale!("en-US");
        let formatter = DateTimeFormatter::try_new(locale.into(), fieldsets::M::medium()).unwrap();

        let expected = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];

        for (i, exp) in expected.iter().enumerate() {
            let iso_date = Date::<Iso>::try_new_iso(2000, (i + 1) as u8, 1).unwrap();
            let formatted = formatter.format(&iso_date).to_string();
            assert_eq!(
                &formatted,
                exp,
                "M::medium() for month {} should produce abbreviated name",
                i + 1
            );
        }
    }

    /// Confirm that `M::short()` gives numeric months and `M::long()` gives full names,
    /// so `M::medium()` is the only correct choice for abbreviated month names.
    #[test]
    fn test_icu_short_and_long_month_formats_differ() {
        use icu_locale::locale;

        let locale: Locale = locale!("en-US");
        let iso_jan = Date::<Iso>::try_new_iso(2000, 1, 1).unwrap();

        let short_fmt =
            DateTimeFormatter::try_new(locale.clone().into(), fieldsets::M::short()).unwrap();
        let long_fmt = DateTimeFormatter::try_new(locale.into(), fieldsets::M::long()).unwrap();

        // M::short() produces numeric ("1"), not "Jan"
        assert_eq!(short_fmt.format(&iso_jan).to_string(), "1");
        // M::long() produces full name ("January"), not "Jan"
        assert_eq!(long_fmt.format(&iso_jan).to_string(), "January");
    }

    #[test]
    fn test_calendar_type_detection() {
        use icu_locale::locale;
        assert_eq!(
            get_locale_calendar_type(&locale!("th-TH")),
            CalendarType::Buddhist
        );
        assert_eq!(
            get_locale_calendar_type(&locale!("fa-IR")),
            CalendarType::Persian
        );
        assert_eq!(
            get_locale_calendar_type(&locale!("am-ET")),
            CalendarType::Ethiopian
        );
        assert_eq!(
            get_locale_calendar_type(&locale!("en-US")),
            CalendarType::Gregorian
        );
    }

    #[test]
    fn test_infer_ls_time_formats_from_d_fmt() {
        assert_eq!(
            infer_ls_time_formats_from_d_fmt_str("%m/%d/%Y"),
            (LS_LOCALE_TIME_RECENT, LS_LOCALE_TIME_OLDER)
        );
        assert_eq!(
            infer_ls_time_formats_from_d_fmt_str("%d/%m/%Y"),
            ("%e %b %H:%M", "%e %b  %Y")
        );
        assert_eq!(
            infer_ls_time_formats_from_d_fmt_str("%d.%m.%Y"),
            ("%e. %b %H:%M", "%e. %b  %Y")
        );
    }

    #[test]
    fn test_replace_ls_month_tokens_keeps_escaped_percent() {
        assert_eq!(replace_ls_month_tokens("+%%b", "nov."), "+%%b");
        assert_eq!(replace_ls_month_tokens("%b", "nov."), "nov.");
        assert_eq!(replace_ls_month_tokens("%%b %b", "nov."), "%%b nov.");
        assert!(ls_format_has_month_token("%b"));
        assert!(!ls_format_has_month_token("%%b"));
        assert!(!ls_format_has_month_token("%%"));
    }

    #[test]
    fn test_pad_abmon_names_left_aligns_text() {
        let mut names = [
            "nov.".to_string(),
            "sept.".to_string(),
            "mai".to_string(),
            "a".to_string(),
            "b".to_string(),
            "c".to_string(),
            "d".to_string(),
            "e".to_string(),
            "f".to_string(),
            "g".to_string(),
            "h".to_string(),
            "i".to_string(),
        ];
        pad_abmon_names(&mut names).unwrap();
        assert_eq!(names[0], "nov. ");
        assert_eq!(names[1], "sept.");
        assert_eq!(names[2], "mai  ");
        assert_eq!(names[0].width(), names[1].width());
    }

    #[test]
    fn test_pad_abmon_names_right_aligns_digit_prefix() {
        let mut names = [
            "9".to_string(),
            "sept.".to_string(),
            "mai".to_string(),
            "a".to_string(),
            "b".to_string(),
            "c".to_string(),
            "d".to_string(),
            "e".to_string(),
            "f".to_string(),
            "g".to_string(),
            "h".to_string(),
            "i".to_string(),
        ];
        pad_abmon_names(&mut names).unwrap();
        assert_eq!(names[0], "    9");
        assert_eq!(names[1], "sept.");
        assert_eq!(names[0].width(), names[1].width());
    }

    #[test]
    fn test_localize_ls_time_format() {
        let time = SystemTime::UNIX_EPOCH;
        // Escaped `%%b` and formats without a month token stay borrowed.
        assert!(matches!(
            localize_ls_time_format("%%b literal", time),
            Cow::Borrowed("%%b literal")
        ));
        assert!(matches!(
            localize_ls_time_format("%Y-%m-%d", time),
            Cow::Borrowed("%Y-%m-%d")
        ));

        if !should_use_icu_locale() {
            assert!(matches!(
                localize_ls_time_format("%b %e %H:%M", time),
                Cow::Borrowed("%b %e %H:%M")
            ));
            return;
        }

        let Some(months) = padded_locale_abmons() else {
            return;
        };
        let month_idx = (ZonedDateTime::try_from(time).unwrap().month() as usize).saturating_sub(1);
        let abbr = &months[month_idx];
        let owned = localize_ls_time_format("%b %e %H:%M", time);
        assert_eq!(owned.as_ref(), format!("{abbr} %e %H:%M"));
        // Escaped percent must survive for strftime (`%%` -> `%`).
        assert_eq!(
            localize_ls_time_format("%%b %b", time).as_ref(),
            format!("%%b {abbr}")
        );
    }
}
