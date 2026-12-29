// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! The two informational options shared by true and false.

use crate::locale::get_message;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{self, Write};

/// Both utilities recognize only a single, exact --help or --version.
/// An output error other than a broken pipe makes even true fail.
#[cold]
pub fn help_version(
    flag: OsString,
    name: &str,
    about: &str,
    version_line: &str,
    status: i32,
) -> i32 {
    let result = if flag == "--help" {
        print_help(name, about)
    } else if flag == "--version" {
        // Write the complete line at once. A buffered prefix would be
        // retried by the standalone wrapper after a failed write.
        io::stdout().write_all(version_line.as_bytes())
    } else {
        return status;
    };
    if let Err(e) = result
        && e.kind() != io::ErrorKind::BrokenPipe
    {
        crate::show_error!("{}", crate::error::strip_errno(&e));
        return 1;
    }
    status
}

fn print_help(name: &str, about: &str) -> io::Result<()> {
    let _ = crate::locale::setup_localization(name);
    let width = terminal_size::terminal_size()
        .map(|(w, _)| usize::from(w.0))
        .or_else(|| std::env::var("COLUMNS").ok()?.parse().ok())
        .unwrap_or(100);
    let text = render_help(name, &get_message(about), width);
    anstream::AutoStream::auto(io::stdout().lock()).write_all(text.as_bytes())
}

fn render_help(name: &str, about: &str, width: usize) -> String {
    const BOLD: &str = "\x1b[1m";
    const HEADING: &str = "\x1b[1m\x1b[4m";
    const RESET: &str = "\x1b[0m";
    const INLINE: &str = "                 ";
    const BELOW: &str = "          ";

    let mut out = String::with_capacity(about.len() + 256);
    wrap(&mut out, about, width, "");
    out.push_str("\n\n");
    let usage = get_message("common-usage");
    if crate::help_colors_enabled() {
        write!(out, "{HEADING}{usage}:{RESET}").unwrap();
    } else {
        write!(out, "{usage}:").unwrap();
    }
    writeln!(out, " {BOLD}{name}{RESET}\n\n{HEADING}Options:{RESET}").unwrap();

    let help = get_message("help-flag-help");
    let version = get_message("help-flag-version");
    // Keep the existing two-column layout unless the names take over
    // 40% of the terminal and a description would wrap.
    let column = INLINE.len();
    let below = width >= column
        && column * 5 > width.saturating_mul(2)
        && help.chars().count().max(version.chars().count()) > width - column;
    for (flag, description) in [("--help", help), ("--version", version)] {
        write!(out, "      {BOLD}{flag}{RESET}").unwrap();
        if below {
            out.push('\n');
            out.push_str(BELOW);
        } else {
            out.push_str(&INLINE[6 + flag.len()..]);
        }
        wrap(
            &mut out,
            &description,
            width,
            if below { BELOW } else { INLINE },
        );
        out.push('\n');
    }
    out
}

// Break at ASCII spaces, keeping explicit newlines, indentation and long
// words intact. Width is measured in characters, not UTF-8 bytes.
fn wrap(out: &mut String, text: &str, width: usize, padding: &str) {
    let available = width.saturating_sub(padding.len());
    for (i, line) in text.split("{n}").flat_map(|s| s.split('\n')).enumerate() {
        if i != 0 {
            out.push('\n');
            out.push_str(padding);
        }
        let body = line.trim_start_matches(' ');
        let leading = &line[..line.len() - body.len()];
        out.push_str(leading);
        let mut used = leading.len();
        let mut spaces = 0;
        for word in body.split(' ') {
            if !word.is_empty() {
                let len = word.chars().count();
                if spaces > 0 && used + spaces + len > available {
                    out.push('\n');
                    out.push_str(padding);
                    out.push_str(leading);
                    used = leading.len();
                } else {
                    out.extend(std::iter::repeat_n(' ', spaces));
                    used += spaces;
                }
                out.push_str(word);
                used += len;
                spaces = 0;
            }
            spaces += 1;
        }
    }
}

#[cfg(all(test, feature = "clap"))]
mod tests {
    use super::*;
    use crate::HelpVersion as _;

    #[test]
    fn matches_localized_command_help() {
        for name in ["true", "false"] {
            let template = crate::localized_help_template(name);
            let about = get_message(&format!("{name}-about"));
            for width in [1, 16, 17, 30, 41, 42, 43, 80, 100] {
                let expected = clap::Command::new(name)
                    .version(crate::crate_version!())
                    .help_template(template.clone())
                    .about(about.clone())
                    .help_version()
                    .term_width(width)
                    .render_help();
                assert_eq!(
                    render_help(name, &about, width),
                    expected.ansi().to_string(),
                    "{name}, width {width}"
                );
            }
        }
    }
}
