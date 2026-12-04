// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore sigaction SIGBUS SIGSEGV extendedbigdecimal myutil logind ohos

//! library ~ (core/bundler file)

// #![deny(missing_docs)] //TODO: enable this
#![cfg_attr(
    any(
        target_os = "android",
        target_os = "haiku",
        target_os = "illumos",
        all(target_os = "linux", target_env = "ohos"),
        target_os = "openbsd",
        target_os = "solaris",
        all(target_os = "windows", target_env = "gnu", not(target_abi = "llvm"))
    ),
    allow(
        clippy::missing_const_for_thread_local,
        reason = "https://github.com/rust-lang/rust-clippy/issues/13422"
    )
)]

// * feature-gated external crates (re-shared as public internal modules)
#[cfg(feature = "libc")]
pub extern crate libc;
#[cfg(all(feature = "windows-sys", windows))]
pub extern crate windows_sys;

//## internal modules

mod features; // feature-gated code modules
mod macros; // crate macros (macro_rules-type; exported to `crate::...`)
mod mods; // core cross-platform modules

pub use uucore_procs::*;

// * cross-platform modules
#[cfg(all(feature = "fs", any(unix, windows, target_os = "wasi")))]
pub use crate::mods::io;
pub use crate::mods::{clap_localization, display, error, line_ending, locale, os, panic, posix};

// * feature-gated modules
#[cfg(feature = "backup-control")]
pub use crate::features::backup_control;
#[cfg(feature = "benchmark")]
pub use crate::features::benchmark;
#[cfg(feature = "buf-copy")]
pub use crate::features::buf_copy;
#[cfg(feature = "checksum")]
pub use crate::features::checksum;
#[cfg(feature = "colors")]
pub use crate::features::colors;
#[cfg(feature = "encoding")]
pub use crate::features::encoding;
#[cfg(feature = "extendedbigdecimal")]
pub use crate::features::extendedbigdecimal;
#[cfg(feature = "fast-inc")]
pub use crate::features::fast_inc;
#[cfg(feature = "format")]
pub use crate::features::format;
#[cfg(all(feature = "fs", any(unix, windows, target_os = "wasi")))]
pub use crate::features::fs;
#[cfg(feature = "hardware")]
pub use crate::features::hardware;
#[cfg(feature = "i18n-common")]
pub use crate::features::i18n;
#[cfg(feature = "lines")]
pub use crate::features::lines;
#[cfg(feature = "numeric-str-cmp")]
pub use crate::features::numeric_str_cmp;
#[cfg(any(
    feature = "parser",
    feature = "parser-num",
    feature = "parser-size",
    feature = "parser-glob"
))]
pub use crate::features::parser;
#[cfg(feature = "quoting-style")]
pub use crate::features::quoting_style;
#[cfg(feature = "ranges")]
pub use crate::features::ranges;
#[cfg(feature = "ringbuffer")]
pub use crate::features::ringbuffer;
#[cfg(feature = "sum")]
pub use crate::features::sum;
#[cfg(all(feature = "systemd_logind", target_os = "linux"))]
pub use crate::features::systemd_logind;
#[cfg(feature = "time")]
pub use crate::features::time;
#[cfg(feature = "update-control")]
pub use crate::features::update_control;
#[cfg(feature = "uptime")]
pub use crate::features::uptime;
#[cfg(feature = "version-cmp")]
pub use crate::features::version_cmp;
#[cfg(feature = "zeroed-alloc")]
pub use crate::features::zeroed_alloc;
pub use crate::features::{char_width, diagnostics};

// * (platform-specific) feature-gated modules
// ** non-windows (i.e. Unix + Fuchsia)
#[cfg(all(not(windows), feature = "mode"))]
pub use crate::features::mode;
// ** unix-only
#[cfg(all(unix, feature = "entries"))]
pub use crate::features::entries;
#[cfg(all(unix, feature = "perms"))]
pub use crate::features::perms;
#[cfg(all(feature = "pipes", any(target_os = "linux", target_os = "android")))]
pub use crate::features::pipes;
#[cfg(all(any(unix, windows), feature = "process"))]
pub use crate::features::process;
#[cfg(all(unix, feature = "safe-copy"))]
pub use crate::features::safe_copy;
#[cfg(all(feature = "safe-traversal", unix, not(target_os = "redox")))]
pub use crate::features::safe_traversal;
#[cfg(has_signals)]
pub use crate::features::signals;
#[cfg(all(
    feature = "utmpx",
    any(
        target_vendor = "apple",
        target_os = "cygwin",
        target_os = "freebsd",
        target_os = "linux",
        target_os = "netbsd"
    )
))]
pub use crate::features::utmpx;
// ** windows-only
#[cfg(all(windows, feature = "wide"))]
pub use crate::features::wide;

#[cfg(feature = "fsext")]
pub use crate::features::fsext;

#[cfg(all(
    feature = "fsxattr",
    any(
        target_os = "freebsd",
        target_os = "hurd",
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "netbsd"
    )
))]
pub use crate::features::fsxattr;

#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
pub use crate::features::selinux;

#[cfg(all(feature = "smack", target_os = "linux"))]
pub use crate::features::smack;

//## core functions

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader};
#[cfg(unix)]
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::str::Utf8Chunk;
use std::sync::{LazyLock, OnceLock, atomic::Ordering};
use std::{iter, str};

pub fn get_canonical_util_name(util_name: &str) -> &str {
    // remove the "uu_" prefix
    let util_name = &util_name[3..];
    match util_name {
        // uu_test aliases - '[' is an alias for test
        "[" => "test",
        "dir" | "vdir" => "ls", // aliases for ls
        // Default case - return the util name as is
        _ => util_name,
    }
}

#[macro_export]
macro_rules! bin_inner {
    ($util:ident, $post:expr) => {
        pub fn main() {
            use std::io::Write;
            use uucore::locale;

            // Preserve inherited SIGPIPE settings (e.g., from env --default-signal=PIPE)
            #[cfg(unix)]
            uucore::panic::preserve_inherited_sigpipe();

            // suppress extraneous error output for SIGPIPE failures/panics
            uucore::panic::mute_sigpipe_panic();
            locale::setup_localization(uucore::get_canonical_util_name(stringify!($util)))
                .unwrap_or_else(|err| {
                    match err {
                        uucore::locale::LocalizationError::ParseResource {
                            error: err_msg,
                            snippet,
                        } => eprintln!("Localization parse error at {snippet}: {err_msg:?}"),
                        other => eprintln!("Could not init the localization system: {other}"),
                    }
                    std::process::exit(99)
                });

            // execute utility code
            let code = $util::uumain(uucore::args_os());
            $post

            // WASI's proc_exit traps on exit statuses outside [0, 126); remap first.
            #[cfg(target_os = "wasi")]
            let code = uucore::error::wasi_safe_exit_code(code);
            std::process::exit(code);
        }
    };
}
/// Execute utility code for `util`.
///
/// This macro expands to a main function that invokes the `uumain` function in `util`
/// Exits with code returned by `uumain`.
#[macro_export]
macro_rules! bin {
    ($util:ident, no_flush) => {
        ::uucore::bin_inner! {$util, {}}
    };
    ($util:ident) => {
        ::uucore::bin_inner! {$util, {
            // (defensively) flush stdout for utility prior to exit; see <https://github.com/rust-lang/rust/issues/23818>
            if let Err(e) = std::io::stdout().flush() {
                eprintln!("Error flushing stdout: {e}");
            }
        }}
    };
}

/// Generate the version string for clap.
///
/// The generated string has the format `(<project name>) <version>`, for
/// example: "(uutils coreutils) 0.30.0". clap will then prefix it with the util name.
#[macro_export]
macro_rules! crate_version {
    () => {
        concat!("(uutils coreutils) ", env!("CARGO_PKG_VERSION"))
    };
}

/// Generate the usage string for clap.
///
/// This function does two things. It indents all but the first line to align
/// the lines because clap adds "Usage: " to the first line. And it replaces
/// all occurrences of `{}` with the execution phrase and returns the resulting
/// `String`. It does **not** support more advanced formatting features such
/// as `{0}`.
pub fn format_usage(s: &str) -> String {
    let s = s.replace('\n', &format!("\n{}", " ".repeat(7)));
    s.replace("{}", execution_phrase())
}

/// Creates a localized help template for clap commands.
///
/// This function returns a help template that uses the localized
/// "Usage:" label from the translation files. This ensures consistent
/// localization across all utilities.
///
/// Note: We avoid using clap's `{usage-heading}` placeholder because it is
/// hardcoded to "Usage:" and cannot be localized. Instead, we manually
/// construct the usage line with the localized label.
///
/// # Parameters
/// - `util_name`: The name of the utility (for localization setup)
///
/// # Example
/// ```no_run
/// use clap::Command;
/// use uucore::localized_help_template;
///
/// let app = Command::new("myutil")
///     .help_template(localized_help_template("myutil"));
/// ```
pub fn localized_help_template(util_name: &str) -> clap::builder::StyledStr {
    use std::io::IsTerminal;

    // Determine if colors should be enabled - same logic as configure_localized_command
    let colors_enabled = if std::env::var("NO_COLOR").is_ok() {
        false
    } else if std::env::var("CLICOLOR_FORCE").is_ok() || std::env::var("FORCE_COLOR").is_ok() {
        true
    } else {
        IsTerminal::is_terminal(&std::io::stdout())
            && std::env::var("TERM").unwrap_or_default() != "dumb"
    };

    localized_help_template_with_colors(util_name, colors_enabled)
}

/// Create a localized help template with explicit color control
/// This ensures color detection consistency between clap and our template
pub fn localized_help_template_with_colors(
    util_name: &str,
    colors_enabled: bool,
) -> clap::builder::StyledStr {
    use std::fmt::Write;

    // Ensure localization is initialized for this utility
    let _ = locale::setup_localization(util_name);

    // Get the localized "Usage" label
    let usage_label = crate::locale::translate!("common-usage");

    // Create a styled template
    let mut template = clap::builder::StyledStr::new();

    // Add the basic template parts
    writeln!(template, "{{before-help}}{{about-with-newline}}").unwrap();

    // Add styled usage header (bold + underline like clap's default)
    if colors_enabled {
        write!(
            template,
            "\x1b[1m\x1b[4m{usage_label}:\x1b[0m {{usage}}\n\n"
        )
        .unwrap();
    } else {
        write!(template, "{usage_label}: {{usage}}\n\n").unwrap();
    }

    // Add the rest
    write!(template, "{{all-args}}{{after-help}}").unwrap();

    template
}

/// Used to check if the utility is the second argument.
/// Used to check if we were called as a multicall binary (`coreutils <utility>`)
pub fn get_utility_is_second_arg() -> bool {
    macros::UTILITY_IS_SECOND_ARG.load(Ordering::SeqCst)
}

/// Change the value of `UTILITY_IS_SECOND_ARG` to true
/// Used to specify that the utility is the second argument.
pub fn set_utility_is_second_arg() {
    macros::UTILITY_IS_SECOND_ARG.store(true, Ordering::SeqCst);
}

// args_os() can be expensive to call, it copies all of argv before iterating.
// So if we want only the first arg or so it's overkill. We cache it.
#[cfg(windows)]
static ARGV: LazyLock<Vec<OsString>> = LazyLock::new(|| wild::args_os().collect());
#[cfg(not(windows))]
static ARGV: LazyLock<Vec<OsString>> = LazyLock::new(|| std::env::args_os().collect());

static UTIL_NAME: LazyLock<String> = LazyLock::new(|| {
    let base_index = usize::from(get_utility_is_second_arg());
    let is_man = usize::from(ARGV[base_index].eq("manpage"));
    let argv_index = base_index + is_man;

    // Strip directory path to show only utility name
    // (e.g., "mkdir" instead of "./target/debug/mkdir")
    // in version output, error messages, and other user-facing output
    std::path::Path::new(&ARGV[argv_index])
        .file_name()
        .unwrap_or(&ARGV[argv_index])
        .to_string_lossy()
        .into_owned()
});

static UTILITY_NAME_OVERRIDE: OnceLock<String> = OnceLock::new();

/// Set the name used in diagnostics before dispatching a utility.
/// The first explicit name is retained for the lifetime of the process.
pub fn set_utility_name(name: String) {
    let _ = UTILITY_NAME_OVERRIDE.set(name);
}

/// Derive the utility name.
pub fn util_name() -> &'static str {
    UTILITY_NAME_OVERRIDE
        .get()
        .map_or_else(|| &*UTIL_NAME, String::as_str)
}

static EXECUTION_PHRASE: LazyLock<String> = LazyLock::new(|| {
    if get_utility_is_second_arg() {
        ARGV.iter()
            .take(2)
            .map(|os_str| os_str.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        ARGV[0].to_string_lossy().into_owned()
    }
});

/// Derive the complete execution phrase for "usage".
pub fn execution_phrase() -> &'static str {
    &EXECUTION_PHRASE
}

/// Args contains arguments passed to the utility.
/// It is a trait that extends `Iterator<Item = OsString>`.
/// It provides utility functions to collect the arguments into a `Vec<String>`.
/// The collected `Vec<String>` can be lossy or ignore invalid encoding.
pub trait Args: Iterator<Item = OsString> + Sized {
    /// Collects the iterator into a `Vec<String>`, lossily converting the `OsString`s to `Strings`.
    fn collect_lossy(self) -> Vec<String> {
        self.map(|s| s.to_string_lossy().into_owned()).collect()
    }

    /// Collects the iterator into a `Vec<String>`, removing any elements that contain invalid encoding.
    fn collect_ignore(self) -> Vec<String> {
        self.filter_map(|s| s.into_string().ok()).collect()
    }
}

impl<T: Iterator<Item = OsString> + Sized> Args for T {}

/// Returns an iterator over the command line arguments as `OsString`s.
/// [`args_os()`] can be expensive to call
pub fn args_os() -> impl Iterator<Item = OsString> {
    ARGV.iter().cloned()
}

/// Returns an iterator over the command line arguments as `OsString`s, filtering out empty arguments.
/// This is useful for handling cases where extra whitespace or empty arguments are present.
/// [`args_os_filtered()`] can be expensive to call
pub fn args_os_filtered() -> impl Iterator<Item = OsString> {
    ARGV.iter().filter(|arg| !arg.is_empty()).cloned()
}

/// Read a line from stdin and check whether the first character is `'y'` or `'Y'`
pub fn read_yes() -> bool {
    let mut s = String::new();
    std::io::stdin().read_line(&mut s).is_ok() && matches!(s.chars().next(), Some('y' | 'Y'))
}

/// Return `io::stdout()`, or, if stdout was closed at startup (Rust then
/// reopens it as `/dev/null`), a line-buffered writer that fails with EBADF.
/// Flush it at the end, or the error of a partial last line is lost.
pub fn stdout_writer() -> Box<dyn std::io::Write> {
    #[cfg(all(has_signals, unix))]
    if signals::stdout_was_closed() {
        /// A writer that fails like a closed file descriptor.
        struct ClosedStdout;

        impl std::io::Write for ClosedStdout {
            fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::from_raw_os_error(libc::EBADF))
            }

            // With no output, a closed stdout is not an error.
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        return Box::new(std::io::LineWriter::new(ClosedStdout));
    }
    Box::new(std::io::stdout())
}

#[derive(Debug, thiserror::Error)]
#[error("{}", translate!(
    "error-non-utf8-os-str",
    "input" => os_display::Quotable::quote(.input_lossy_string.as_str())
))]
pub struct NonUtf8OsStrError {
    input_lossy_string: String,
}

impl error::UError for NonUtf8OsStrError {}

/// Converts an `OsStr` to a UTF-8 `&[u8]`.
///
/// This always succeeds on unix platforms,
/// and fails on other platforms if the string can't be coerced to UTF-8.
#[cfg_attr(any(unix, target_os = "wasi"), expect(clippy::unnecessary_wraps))]
pub fn os_str_as_bytes(os_string: &OsStr) -> Result<&[u8], NonUtf8OsStrError> {
    #[cfg(any(unix, target_os = "wasi"))]
    return Ok(os_string.as_encoded_bytes());

    #[cfg(not(any(unix, target_os = "wasi")))]
    os_string
        .to_str()
        .ok_or_else(|| NonUtf8OsStrError {
            input_lossy_string: os_string.to_string_lossy().into_owned(),
        })
        .map(str::as_bytes)
}

/// Performs a potentially lossy conversion from `OsStr` to UTF-8 bytes.
///
/// This is always lossless on unix platforms,
/// and wraps [`OsStr::to_string_lossy`] on non-unix platforms.
pub fn os_str_as_bytes_lossy(os_string: &OsStr) -> Cow<'_, [u8]> {
    #[cfg(any(unix, target_os = "wasi"))]
    return Cow::from(os_string.as_encoded_bytes());

    #[cfg(not(any(unix, target_os = "wasi")))]
    match os_string.to_string_lossy() {
        Cow::Borrowed(slice) => Cow::from(slice.as_bytes()),
        Cow::Owned(owned) => Cow::from(owned.into_bytes()),
    }
}

/// Converts a `&[u8]` to an `&OsStr`.
///
/// This always succeeds on Unix and WASI platforms,
/// and fails on other platforms if the bytes can't be parsed as UTF-8.
#[cfg_attr(any(unix, target_os = "wasi"), expect(clippy::unnecessary_wraps))]
pub fn os_str_from_bytes(bytes: &[u8]) -> error::UResult<&OsStr> {
    #[cfg(unix)]
    return Ok(OsStr::from_bytes(bytes));

    #[cfg(target_os = "wasi")]
    // TODO: switch to `OsStr::from_bytes` once the `wasip2`/`wasip3` std
    // features stabilise and `std::os::wasi::ffi::OsStrExt` is usable.
    // SAFETY: on WASI `OsStr` is a plain byte string with no encoding
    // invariant, so every byte sequence is a valid `OsStr`.
    return Ok(unsafe { OsStr::from_encoded_bytes_unchecked(bytes) });

    #[cfg(not(any(unix, target_os = "wasi")))]
    Ok(OsStr::new(str::from_utf8(bytes).map_err(|_| {
        error::UUsageError::new(1, "Unable to transform bytes into OsStr")
    })?))
}

/// Converts a `Vec<u8>` into an `OsString`, parsing as UTF-8 on non-unix platforms.
///
/// This always succeeds on Unix and WASI platforms,
/// and fails on other platforms if the bytes can't be parsed as UTF-8.
#[cfg_attr(any(unix, target_os = "wasi"), expect(clippy::unnecessary_wraps))]
pub fn os_string_from_vec(vec: Vec<u8>) -> error::UResult<OsString> {
    #[cfg(unix)]
    return Ok(OsString::from_vec(vec));

    #[cfg(target_os = "wasi")]
    // TODO: switch to `OsString::from_vec` once the `wasip2`/`wasip3` std
    // features stabilise and `std::os::wasi::ffi::OsStringExt` is usable.
    // SAFETY: on WASI `OsString` is a plain byte string with no encoding
    // invariant, so every byte sequence is a valid `OsString`.
    return Ok(unsafe { OsString::from_encoded_bytes_unchecked(vec) });

    #[cfg(not(any(unix, target_os = "wasi")))]
    Ok(OsString::from(String::from_utf8(vec).map_err(|_| {
        error::UUsageError::new(1, "invalid UTF-8 was detected in one or more arguments")
    })?))
}

/// Converts an `OsString` into a `Vec<u8>`, parsing as UTF-8 on non-unix platforms.
///
/// This always succeeds on Unix and WASI platforms,
/// and fails on other platforms if the bytes can't be parsed as UTF-8.
#[cfg_attr(any(unix, target_os = "wasi"), expect(clippy::unnecessary_wraps))]
pub fn os_string_to_vec(s: OsString) -> error::UResult<Vec<u8>> {
    #[cfg(unix)]
    let v = s.into_vec();
    #[cfg(target_os = "wasi")]
    let v = s.into_encoded_bytes();
    #[cfg(not(any(unix, target_os = "wasi")))]
    let v = s
        .into_string()
        .map_err(|_| {
            error::UUsageError::new(1, "invalid UTF-8 was detected in one or more arguments")
        })?
        .into();

    Ok(v)
}

/// Equivalent to `std::BufRead::lines` which outputs each line as a `Vec<u8>`,
/// which avoids panicking on non UTF-8 input.
fn read_byte_lines<R: std::io::Read>(
    mut buf_reader: BufReader<R>,
) -> impl Iterator<Item = error::UResult<Vec<u8>>> {
    iter::from_fn(move || {
        let mut buf = Vec::with_capacity(256);

        match buf_reader.read_until(b'\n', &mut buf) {
            Ok(0) => None,
            Err(e) => Some(Err(e.into())),
            Ok(_) => {
                // Trim (\r)\n
                if buf.ends_with(b"\n") {
                    buf.pop();
                    if buf.ends_with(b"\r") {
                        buf.pop();
                    }
                }

                Some(Ok(buf))
            }
        }
    })
}

/// Equivalent to `std::BufRead::lines` which outputs each line as an `OsString`.
///
/// On platforms where `OsString` cannot contain arbitrary bytes,
/// non-UTF8 inputs are reported as an error.
pub fn read_os_string_lines<R: std::io::Read>(
    buf_reader: BufReader<R>,
) -> impl Iterator<Item = error::UResult<OsString>> {
    read_byte_lines(buf_reader).map(|byte_line_res| byte_line_res.and_then(os_string_from_vec))
}

/// Prompt the user with a formatted string and returns `true` if they reply `'y'` or `'Y'`
///
/// This macro functions accepts the same syntax as `format!`. The prompt is written to
/// `stderr`. A space is also printed at the end for nice spacing between the prompt and
/// the user input. Any input starting with `'y'` or `'Y'` is interpreted as `yes`.
///
/// # Examples
/// ```
/// use uucore::prompt_yes;
/// let file = "foo.rs";
/// prompt_yes!("Do you want to delete '{file}'?");
/// ```
/// will print something like below to `stderr` (with `util_name` substituted by the actual
/// util name) and will wait for user input.
/// ```txt
/// util_name: Do you want to delete 'foo.rs'?
/// ```
#[macro_export]
macro_rules! prompt_yes(
    ($($args:tt)+) => ({
        use std::io::Write;
        eprint!("{}: ", uucore::util_name());
        eprint!($($args)+);
        eprint!(" ");
        let res = std::io::stderr().flush().map_err(|err| {
            $crate::error::USimpleError::new(1, err.to_string())
        });
        uucore::show_if_err!(res);
        uucore::read_yes()
    })
);

/// Represent either a character or a byte.
/// Used to iterate on partially valid UTF-8 data
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CharByte {
    Char(char),
    Byte(u8),
}

impl From<char> for CharByte {
    fn from(value: char) -> Self {
        Self::Char(value)
    }
}

impl From<u8> for CharByte {
    fn from(value: u8) -> Self {
        Self::Byte(value)
    }
}

impl From<&u8> for CharByte {
    fn from(value: &u8) -> Self {
        Self::Byte(*value)
    }
}

struct Utf8ChunkIterator<'a> {
    iter: Box<dyn Iterator<Item = CharByte> + 'a>,
}

impl Iterator for Utf8ChunkIterator<'_> {
    type Item = CharByte;

    fn next(&mut self) -> Option<Self::Item> {
        self.iter.next()
    }
}

impl<'a> From<Utf8Chunk<'a>> for Utf8ChunkIterator<'a> {
    fn from(chk: Utf8Chunk<'a>) -> Self {
        Self {
            iter: Box::new(
                chk.valid()
                    .chars()
                    .map(CharByte::from)
                    .chain(chk.invalid().iter().map(CharByte::from)),
            ),
        }
    }
}

/// Iterates on the valid and invalid parts of a byte sequence with regard to
/// the UTF-8 encoding.
pub struct CharByteIterator<'a> {
    iter: Box<dyn Iterator<Item = CharByte> + 'a>,
}

impl<'a> CharByteIterator<'a> {
    /// Make a `CharByteIterator` from a byte slice.
    /// [`CharByteIterator`]
    pub fn new(input: &'a [u8]) -> Self {
        Self {
            iter: Box::new(input.utf8_chunks().flat_map(Utf8ChunkIterator::from)),
        }
    }
}

impl Iterator for CharByteIterator<'_> {
    type Item = CharByte;

    fn next(&mut self) -> Option<Self::Item> {
        self.iter.next()
    }
}

pub trait IntoCharByteIterator<'a> {
    fn iter_char_bytes(self) -> CharByteIterator<'a>;
}

impl<'a> IntoCharByteIterator<'a> for &'a [u8] {
    fn iter_char_bytes(self) -> CharByteIterator<'a> {
        CharByteIterator::new(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    fn make_os_vec(os_str: &OsStr) -> Vec<OsString> {
        vec![
            OsString::from("test"),
            OsString::from("สวัสดี"), // spell-checker:disable-line
            os_str.to_os_string(),
        ]
    }

    #[cfg(unix)]
    fn test_invalid_utf8_args_lossy(os_str: &OsStr) {
        // assert our string is invalid utf8
        assert!(os_str.to_os_string().into_string().is_err());
        let test_vec = make_os_vec(os_str);
        let collected_to_str = test_vec.clone().into_iter().collect_lossy();
        // conservation of length - when accepting lossy conversion no arguments may be dropped
        assert_eq!(collected_to_str.len(), test_vec.len());
        // first indices identical
        for index in 0..2 {
            assert_eq!(collected_to_str[index], test_vec[index].to_str().unwrap());
        }
        // lossy conversion for string with illegal encoding is done
        assert_eq!(
            *collected_to_str[2],
            os_str.to_os_string().to_string_lossy()
        );
    }

    #[cfg(unix)]
    fn test_invalid_utf8_args_ignore(os_str: &OsStr) {
        // assert our string is invalid utf8
        assert!(os_str.to_os_string().into_string().is_err());
        let test_vec = make_os_vec(os_str);
        let collected_to_str = test_vec.clone().into_iter().collect_ignore();
        // assert that the broken entry is filtered out
        assert_eq!(collected_to_str.len(), test_vec.len() - 1);
        // assert that the unbroken indices are converted as expected
        for index in 0..2 {
            assert_eq!(
                collected_to_str.get(index).unwrap(),
                test_vec.get(index).unwrap().to_str().unwrap()
            );
        }
    }

    #[test]
    fn valid_utf8_encoding_args() {
        // create a vector containing only correct encoding
        let test_vec = make_os_vec(&OsString::from("test2"));
        // expect complete conversion without losses, even when lossy conversion is accepted
        let _ = test_vec.into_iter().collect_lossy();
    }

    #[cfg(unix)]
    #[test]
    fn invalid_utf8_args_unix() {
        use std::os::unix::ffi::OsStrExt;

        let source = [0x66, 0x6f, 0x80, 0x6f];
        let os_str = OsStr::from_bytes(&source[..]);
        test_invalid_utf8_args_lossy(os_str);
        test_invalid_utf8_args_ignore(os_str);
    }

    #[cfg(windows)]
    #[test]
    fn invalid_utf8_line_returns_invalid_data() {
        let input = BufReader::new(&b"valid\ninvalid \xff\n"[..]);
        let mut lines = read_os_string_lines(input);

        assert_eq!(lines.next().unwrap().unwrap(), OsStr::new("valid"));
        assert!(lines.next().unwrap().is_err());
        assert!(lines.next().is_none());
    }

    /// On byte-oriented platforms — Unix and every WASI environment — the
    /// `OsString` helpers must round-trip arbitrary bytes, including sequences
    /// that are not valid UTF-8. This regressed on wasm32-wasip2 and
    /// wasm32-wasip3, where the conversions fell back to the UTF-8-validating
    /// path and returned an error instead.
    #[cfg(any(unix, target_os = "wasi"))]
    #[test]
    fn os_string_from_vec_roundtrips_non_utf8() {
        let source = vec![0x66, 0x6f, 0x80, 0x6f];

        let os_string = os_string_from_vec(source.clone()).unwrap();
        // The value really does hold bytes that are not valid UTF-8.
        assert!(os_string.to_str().is_none());
        assert_eq!(os_string_to_vec(os_string).unwrap(), source);
    }

    /// Same invariant for the borrowed `OsStr` conversions, which must agree
    /// with `os_string_from_vec` on what is representable.
    #[cfg(any(unix, target_os = "wasi"))]
    #[test]
    fn os_str_from_bytes_roundtrips_non_utf8() {
        let source = [0x66, 0x6f, 0x80, 0x6f];

        let os_str = os_str_from_bytes(&source).unwrap();
        assert!(os_str.to_str().is_none());
        assert_eq!(os_str_as_bytes(os_str).unwrap(), &source);
        assert_eq!(os_str_as_bytes_lossy(os_str).into_owned(), source);
    }

    #[test]
    fn test_format_usage() {
        assert_eq!(format_usage("expr EXPRESSION"), "expr EXPRESSION");
        assert_eq!(
            format_usage("expr EXPRESSION\nexpr OPTION"),
            "expr EXPRESSION\n       expr OPTION"
        );
    }
}
