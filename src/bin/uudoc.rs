// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore mangen tldr mandoc uppercasing uppercased manpages DESTDIR

use std::{
    collections::HashMap,
    ffi::OsString,
    fs::{self, File},
    io::{self, Read, Seek, Write},
    path::Path,
    process,
};

use clap::{Arg, Command};
use clap_complete::Shell;
use clap_mangen::Man;
use fluent_syntax::{
    ast::{
        Entry, Expression, InlineExpression, Message, Pattern,
        PatternElement::{Placeable, TextElement},
    },
    parser,
};
use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use regex::Regex;
use zip::ZipArchive;

use coreutils::validation;
use uucore::locale::get_message;

type UtilityMap = phf::OrderedMap<&'static str, fn() -> Command>;

#[allow(clippy::too_many_lines, clippy::unreadable_literal)]
fn util_map() -> UtilityMap {
    include!(concat!(env!("OUT_DIR"), "/uudoc_map.rs"))
}

// These utilities have no argument parser. Only the documentation tools
// need a Command describing their two informational options.
#[cfg(any(feature = "true", feature = "false"))]
fn status_command(name: &'static str, about: &str) -> Command {
    use uucore::HelpVersion as _;

    Command::new(name)
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template(name))
        .about(get_message(about))
        .help_version()
}

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Post-process a generated manpage to fix mandoc lint issues
///
/// This function:
/// - Fixes the TH header by uppercasing command names and adding a proper date
/// - Removes trailing whitespace from all lines
/// - Fixes redundant .br paragraph macros that cause mandoc warnings
/// - Removes .br before empty lines to avoid "br before sp" warnings
/// - Removes .br after empty lines to avoid "br after sp" warnings
/// - Fixes escape sequences (e.g., \\\\0 to \\0) to avoid "undefined escape" warnings
fn post_process_manpage(manpage: String, date: &str) -> String {
    // Only match TH headers that have at least a command name on the same line
    // Use [ \t] instead of \s to avoid matching newlines
    // Use a date format that satisfies mandoc (YYYY-MM-DD)

    let th_regex = Regex::new(r"(?m)^\.TH[ \t]+([^ \t\n]+)(?:[ \t]+[^\n]*)?$").unwrap();
    let mut result = th_regex
        .replace_all(&manpage, |caps: &regex::Captures| {
            // Add date to satisfy mandoc - date must be quoted
            format!(".TH {} 1 \"{date}\"", caps[1].to_uppercase())
        })
        .to_string();

    // Process lines: remove trailing whitespace and fix .br issues in a single pass
    let lines: Vec<&str> = result.lines().map(str::trim_end).collect();
    let mut fixed_lines: Vec<&str> = Vec::with_capacity(lines.len());

    for (i, &line) in lines.iter().enumerate() {
        if line == ".br" {
            let preceded_by_empty_line = lines.get(i - 1).is_some_and(|l| l.is_empty());
            let line_next = lines.get(i + 1);
            let followed_by_empty_line = line_next.is_some_and(|l| l.is_empty());
            let followed_by_br = line_next == Some(&".br");

            if preceded_by_empty_line || followed_by_empty_line || followed_by_br {
                // skip this ".br"
                continue;
            }
        }

        fixed_lines.push(line);
    }

    result = fixed_lines.join("\n");

    // Fix escape sequence issues
    // \\\\0 appears when trying to represent literal \0 string
    // In man pages, use \e for literal backslash
    result = result.replace("\\\\\\\\0", "\\e0");
    result = result.replace("\\\\0", "\\e0");

    if !result.ends_with('\n') {
        result.push('\n');
    }

    result
}

/// Print usage information for uudoc
fn usage(utils: &UtilityMap) {
    println!("uudoc - Documentation generator for uutils coreutils");
    println!();
    println!("Usage: uudoc [command] [args]");
    println!();
    println!("Commands:");
    println!("  (no command)                   Generate mdbook documentation (default)");
    println!("  manpage <utility>              Generate manpage for a utility");
    println!("  completion <utility> <shell>   Generate shell completions for a utility");
    println!();
    println!("Available utilities:");
    let all_utilities = validation::get_all_utilities(utils);
    let display_list = all_utilities.join(", ");
    println!("{}", validation::format_utility_list(&display_list));
}

/// Generates the coreutils app for the utility map
fn gen_coreutils_app(util_map: &UtilityMap) -> Command {
    let mut command = Command::new("coreutils");
    for (name, sub_app) in util_map {
        // Recreate a small subcommand with only the relevant info
        // (name & short description)
        let about = sub_app()
            .get_about()
            .expect("Could not get the 'about'")
            .to_string();
        let sub_app = Command::new(name).about(about);
        command = command.subcommand(sub_app);
    }
    command
}

/// Move the after-help text into DESCRIPTION, since `clap_mangen` would put it
/// in a trailing EXTRA section, and leave the after-help slot for tldr examples.
fn description_from_after_help(cmd: Command) -> Command {
    let Some(after_help) = cmd.get_after_help().map(ToString::to_string) else {
        return cmd;
    };
    let description = match cmd.get_about() {
        Some(about) => format!("{about}\n\n{after_help}"),
        None => after_help,
    };
    cmd.long_about(description).after_help(None::<&str>)
}

/// Generate the manpage for the utility in the first parameter
fn gen_manpage(
    tldr: &mut Option<ZipArchive<File>>,
    args: impl Iterator<Item = OsString>,
    util_map: &UtilityMap,
) -> ! {
    uucore::set_utility_is_second_arg();
    let all_utilities = validation::get_all_utilities(util_map);

    let matches = Command::new("manpage")
        .about("Prints manpage to stdout")
        .arg(
            Arg::new("utility")
                .value_parser(clap::builder::PossibleValuesParser::new(&all_utilities))
                .required(true),
        )
        .get_matches_from(std::iter::once(OsString::from("manpage")).chain(args));

    let utility = matches.get_one::<String>("utility").unwrap();
    let command = if utility == "coreutils" {
        gen_coreutils_app(util_map)
    } else {
        validation::setup_localization_or_exit(utility);
        let mut cmd = util_map.get(utility).unwrap()();
        cmd.set_bin_name(utility.clone());
        let mut cmd = description_from_after_help(cmd.display_name(utility));
        if let Some(zip) = tldr
            && let Ok(examples) = write_zip_examples(zip, utility, false)
        {
            cmd = cmd.after_help(examples);
        }
        cmd
    };

    // Generate the manpage to a buffer first so we can post-process it
    let mut buffer = Vec::new();
    let man = Man::new(command.version(VERSION));
    man.render(&mut buffer).expect("Man page generation failed");

    // Convert to string for processing
    let manpage = String::from_utf8(buffer).expect("Invalid UTF-8 in manpage");

    // Use `SOURCE_DATE_EPOCH` for reproducible builds if set and valid; otherwise use the current time.
    let now = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.parse().ok())
        .and_then(|s| Timestamp::new(s, 0).ok())
        .map_or_else(ZonedDateTime::now, |t| t.to_zoned_datetime(TimeZone::UTC));

    // Post-process the manpage to fix mandoc lint issues
    let date = now.strftime("%Y-%m-%d").to_string();
    let processed_manpage = post_process_manpage(manpage, &date);

    // Write the processed manpage to stdout
    io::stdout()
        .write_all(processed_manpage.as_bytes())
        .unwrap();
    io::stdout().flush().unwrap();
    process::exit(0);
}

/// Generate shell completions for the utility in the first parameter
fn gen_completions(args: impl Iterator<Item = OsString>, util_map: &UtilityMap) -> ! {
    let all_utilities = validation::get_all_utilities(util_map);

    let matches = Command::new("completion")
        .about("Prints completions to stdout")
        .arg(
            Arg::new("utility")
                .value_parser(clap::builder::PossibleValuesParser::new(&all_utilities))
                .required(true),
        )
        .arg(
            Arg::new("shell")
                .value_parser(clap::builder::EnumValueParser::<Shell>::new())
                .required(true),
        )
        .get_matches_from(std::iter::once(OsString::from("completion")).chain(args));

    let utility = matches.get_one::<String>("utility").unwrap();
    let shell = *matches.get_one::<Shell>("shell").unwrap();

    let mut command = if utility == "coreutils" {
        gen_coreutils_app(util_map)
    } else {
        validation::setup_localization_or_exit(utility);
        util_map.get(utility).unwrap()()
    };
    let bin_name = std::env::var("PROG_PREFIX").unwrap_or_default() + utility;

    clap_complete::generate(shell, &mut command, bin_name, &mut io::stdout());
    io::stdout().flush().unwrap();
    process::exit(0);
}

/// # Errors
/// Returns an error if the writer fails.
#[allow(clippy::too_many_lines)]
fn main() -> io::Result<()> {
    let args: Vec<OsString> = uucore::args_os_filtered().collect();

    let mut tldr_zip = File::open("docs/tldr.zip")
        .ok()
        .and_then(|f| ZipArchive::new(f).ok());

    // Check for manpage/completion commands first
    if args.len() > 1 {
        let command = args.get(1).and_then(|s| s.to_str()).unwrap_or_default();
        match command {
            "manpage" => {
                let args_iter = args.into_iter().skip(2);
                gen_manpage(&mut tldr_zip, args_iter, &util_map());
            }
            "completion" => {
                let args_iter = args.into_iter().skip(2);
                gen_completions(args_iter, &util_map());
            }
            "--help" | "-h" => {
                usage(&util_map());
                process::exit(0);
            }
            _ => {
                eprintln!("Unknown command: {command}");
                eprintln!("Use 'uudoc --help' for usage information.");
                process::exit(1);
            }
        }
    }
    let utils = util_map();
    // Initialize localization for uucore common strings (used by tldr example attribution)
    let _ = uucore::locale::setup_localization("uudoc");
    match fs::create_dir("docs/src/utils/") {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        x => x,
    }?;

    println!("Writing initial info to SUMMARY.md");
    let mut summary = File::create("docs/src/SUMMARY.md")?;

    let _ = write!(
        summary,
        "# Summary\n\
        \n\
        [Introduction](index.md)\n\
        * [Installation](installation.md)\n\
        * [Build from source](build.md)\n\
        * [Platform support](platforms.md)\n\
        * [Contributing](CONTRIBUTING.md)\n\
        \t* [Development](DEVELOPMENT.md)\n\
        \t* [Code of Conduct](CODE_OF_CONDUCT.md)\n\
        \t* [Localization](l10n.md)\n\
        * [GNU test coverage](test_coverage.md)\n\
        * [Extensions](extensions.md)\n\
        \t* [Error diagnostics](extensions-errors.md)\n\
        \t* [JSON output](json-output.md)\n\
        \n\
        # Reference\n\
        * [Multi-call binary](multicall.md)\n",
    );

    println!("Gathering utils per platform");
    let utils_per_platform = {
        let mut map = HashMap::new();
        for (platform, features) in [
            ("unix", "feat_os_unix"),
            ("windows", "feat_os_windows"),
            ("unix_android", "feat_os_unix_android"),
            ("linux", "feat_os_unix,feat_selinux"),
        ] {
            let output = process::Command::new("cargo")
                .args([
                    "tree",
                    "--depth",
                    "1",
                    "--format",
                    "{lib}",
                    "--features",
                    features,
                    "--prefix",
                    "none",
                ])
                .output()?;
            if !output.status.success() {
                return Err(io::Error::other(String::from_utf8_lossy(&output.stderr)));
            }
            let platform_utils: Vec<String> = String::from_utf8(output.stdout)
                .unwrap()
                .lines()
                .filter_map(|l| l.trim().strip_prefix("uu_").map(ToString::to_string))
                .collect();
            map.insert(platform, platform_utils);
        }

        map
    };

    let mut utils = utils.entries().collect::<Vec<_>>();
    utils.sort();

    println!("Writing util per platform table");
    {
        let mut platform_table_file = File::create("docs/src/platform_table.md").unwrap();

        // sum, cksum, b2sum, etc. are all available on all platforms, but not in the data structure
        // otherwise, we check the map for the util name.
        let check_supported = |name: &str, platform: &str| {
            if name.ends_with("sum") || utils_per_platform[platform].iter().any(|u| u == name) {
                "✓"
            } else {
                " "
            }
        };
        writeln!(
            platform_table_file,
            "| util             | Linux | macOS | Windows | FreeBSD | Android |\n\
             | ---------------- | ----- | ----- | ------- | ------- | ------- |"
        )?;
        for &(&name, _) in &utils {
            if name == "[" {
                continue;
            }
            // The alignment is not necessary, but makes the output a bit more
            // pretty when viewed as plain markdown.
            writeln!(
                platform_table_file,
                "| {:<16} | {:<5} | {:<5} | {:<7} | {:<7} | {:<7} |",
                format!("**{name}**"),
                check_supported(name, "linux"),
                check_supported(name, "unix"),
                check_supported(name, "windows"),
                check_supported(name, "unix"),
                check_supported(name, "unix_android"),
            )?;
        }
    }

    // Keys of every utility, so that keys shared across crates (e.g. sha224sum
    // using ck-common-help-* from checksum_common) resolve too.
    let shared_fluent = load_all_ftl("src/uu");

    println!("Writing to utils");
    for (&name, command) in utils {
        let (utils_name, usage_name, command) = match name {
            "[" => {
                continue;
            }
            n => (n, n, command),
        };
        let p = format!("docs/src/utils/{usage_name}.md");

        let fluent = fs::read_to_string(format!("src/uu/{utils_name}/locales/en-US.ftl"))
            .map(|content| parse_fluent(&content))
            .unwrap_or_default();

        if let Ok(f) = File::create(&p) {
            MDWriter {
                w: Box::new(f),
                command: command(),
                name: usage_name,
                tldr_zip: &mut tldr_zip,
                utils_per_platform: &utils_per_platform,
                fluent,
                shared_fluent: &shared_fluent,
                fluent_key: utils_name.to_string(),
            }
            .markdown()?;
            println!("Wrote to '{p}'");
        } else {
            println!("Error writing to {p}");
        }
        writeln!(summary, "* [{usage_name}](utils/{usage_name}.md)")?;
    }
    Ok(())
}

/// Fluent keys mapped to their text.
type FluentMap = HashMap<String, String>;

/// Parse `.ftl` content into a [`FluentMap`]. Entries that fail to parse are
/// skipped, and the first definition of a key wins.
fn parse_fluent(content: &str) -> FluentMap {
    let resource = parser::parse(content).unwrap_or_else(|(resource, _)| resource);
    let mut map = FluentMap::new();
    for entry in resource.body {
        if let Entry::Message(Message {
            id,
            value: Some(Pattern { elements }),
            ..
        }) = entry
        {
            // Simple text extraction: variables are only known at runtime, so
            // keep them as `{ $name }` rather than leaving a gap.
            let mut result = String::new();
            for element in elements {
                match element {
                    TextElement { value }
                    | Placeable {
                        expression: Expression::Inline(InlineExpression::StringLiteral { value }),
                    } => result.push_str(value),
                    Placeable {
                        expression: Expression::Inline(InlineExpression::VariableReference { id }),
                    } => result.extend(["{ $", id.name, " }"]),
                    Placeable { .. } => {}
                }
            }
            map.entry(id.name.to_string()).or_insert(result);
        }
    }
    map
}

/// Parse the `en-US.ftl` files of every utility under `uu_dir`, in sorted
/// directory order so that a key defined in several files always resolves
/// to the same text.
fn load_all_ftl(uu_dir: &str) -> FluentMap {
    let mut dirs: Vec<_> = fs::read_dir(Path::new(uu_dir))
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    dirs.sort();
    let mut map = FluentMap::new();
    for dir in dirs {
        if let Ok(content) = fs::read_to_string(dir.join("locales/en-US.ftl")) {
            for (key, value) in parse_fluent(&content) {
                map.entry(key).or_insert(value);
            }
        }
    }
    map
}

fn fix_usage(name: &str, usage: String) -> String {
    match name {
        "test" => {
            // replace to [ but not the first two line
            usage
                .lines()
                .enumerate()
                .map(|(i, l)| {
                    if i > 1 {
                        l.replace("test", "[")
                    } else {
                        l.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => usage,
    }
}

struct MDWriter<'a, 'b> {
    w: Box<dyn Write>,
    command: Command,
    name: &'a str,
    tldr_zip: &'b mut Option<ZipArchive<File>>,
    utils_per_platform: &'b HashMap<&'b str, Vec<String>>,
    /// Keys of this utility's own `.ftl` file.
    fluent: FluentMap,
    /// Keys of every utility, used when the key is not in `fluent`.
    shared_fluent: &'b FluentMap,
    fluent_key: String,
}

impl MDWriter<'_, '_> {
    /// # Errors
    /// Returns an error if the writer fails.
    fn markdown(&mut self) -> io::Result<()> {
        write!(self.w, "# {}\n\n", self.name)?;
        self.additional()?;
        self.usage()?;
        self.about()?;
        self.options()?;
        self.after_help()?;
        self.examples()
    }

    /// Look up a Fluent key, in the utility's own file first.
    fn extract_fluent_value(&self, key: &str) -> Option<String> {
        self.fluent
            .get(key)
            .or_else(|| self.shared_fluent.get(key))
            .cloned()
    }

    /// # Errors
    /// Returns an error if the writer fails.
    fn additional(&mut self) -> io::Result<()> {
        writeln!(self.w, "<div class=\"additional\">")?;
        self.platforms()?;
        self.version()?;
        writeln!(self.w, "</div>")
    }

    /// # Errors
    /// Returns an error if the writer fails.
    fn platforms(&mut self) -> io::Result<()> {
        writeln!(self.w, "<div class=\"platforms\">")?;
        for (feature, icon) in [
            ("linux", "linux"),
            // freebsd is disabled for now because mdbook does not use font-awesome 5 yet.
            // ("unix", "freebsd"),
            // macOS uses the same feature set as generic Unix.
            ("unix", "apple"),
            ("windows", "windows"),
        ] {
            if self.name.contains("sum")
                || self.utils_per_platform[feature]
                    .iter()
                    .any(|u| u == self.name)
            {
                writeln!(self.w, "<i class=\"fa-brands fa-{icon}\"></i>")?;
            }
        }
        writeln!(self.w, "</div>")?;

        Ok(())
    }

    /// # Errors
    /// Returns an error if the writer fails.
    fn version(&mut self) -> io::Result<()> {
        writeln!(self.w, "<div class=\"version\">v{VERSION}</div>")
    }

    /// # Errors
    /// Returns an error if the writer fails.
    fn usage(&mut self) -> io::Result<()> {
        if let Some(usage) = self.extract_fluent_value(&format!("{}-usage", self.fluent_key)) {
            let usage = fix_usage(self.name, usage);
            writeln!(self.w, "\n```")?;
            writeln!(self.w, "{usage}")?;
            writeln!(self.w, "```")
        } else {
            Ok(())
        }
    }

    /// # Errors
    /// Returns an error if the writer fails.
    fn about(&mut self) -> io::Result<()> {
        if let Some(about) = self.extract_fluent_value(&format!("{}-about", self.fluent_key)) {
            writeln!(self.w, "{about}")
        } else {
            Ok(())
        }
    }

    /// # Errors
    /// Returns an error if the writer fails.
    fn after_help(&mut self) -> io::Result<()> {
        if let Some(after_help) =
            self.extract_fluent_value(&format!("{}-after-help", self.fluent_key))
        {
            writeln!(self.w, "\n\n{after_help}")
        } else {
            Ok(())
        }
    }

    /// # Errors
    /// Returns an error if the writer fails.
    fn examples(&mut self) -> io::Result<()> {
        if let Some(zip) = self.tldr_zip
            && let Ok(examples) = write_zip_examples(zip, self.name, true)
        {
            writeln!(self.w, "{examples}")?;
        }
        Ok(())
    }

    /// # Errors
    /// Returns an error if the writer fails.
    fn options(&mut self) -> io::Result<()> {
        writeln!(self.w)?;
        writeln!(self.w, "## Options")?;
        writeln!(self.w)?;
        write!(self.w, "<dl>")?;
        for arg in self.command.get_arguments() {
            write!(self.w, "<dt>")?;
            let mut first = true;
            for l in arg.get_long_and_visible_aliases().unwrap_or_default() {
                if first {
                    first = false;
                } else {
                    write!(self.w, ", ")?;
                }
                write!(self.w, "<code>")?;
                write!(self.w, "--{l}")?;
                if let Some(names) = arg.get_value_names() {
                    write!(
                        self.w,
                        "={}",
                        names
                            .iter()
                            .map(|x| format!("&lt;{x}&gt;"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )?;
                }
                write!(self.w, "</code>")?;
            }
            for s in arg.get_short_and_visible_aliases().unwrap_or_default() {
                if first {
                    first = false;
                } else {
                    write!(self.w, ", ")?;
                }
                write!(self.w, "<code>")?;
                write!(self.w, "-{s}")?;
                if let Some(names) = arg.get_value_names() {
                    write!(
                        self.w,
                        " {}",
                        names
                            .iter()
                            .map(|x| format!("&lt;{x}&gt;"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )?;
                }
                write!(self.w, "</code>")?;
            }
            writeln!(self.w, "</dt>")?;
            let help_text = arg.get_help().unwrap_or_default().to_string();
            // Resolve the help text as a Fluent key, or use it as-is. Shared keys
            // (e.g. "base-common-help-*") lack the utility prefix.
            let resolved_help = self.extract_fluent_value(&help_text).unwrap_or(help_text);
            writeln!(
                self.w,
                "<dd>\n\n{}\n\n</dd>",
                resolved_help.replace('\n', "<br />")
            )?;
        }
        writeln!(self.w, "</dl>\n")
    }
}

/// # Panics
/// Panics if the archive is not ok
fn get_zip_content(archive: &mut ZipArchive<impl Read + Seek>, name: &str) -> Option<String> {
    let mut s = String::new();
    archive.by_name(name).ok()?.read_to_string(&mut s).unwrap();
    Some(s)
}

/// Extract examples for tldr.zip. The file docs/tldr.zip must exists
///
/// ```sh
/// curl https://tldr.sh/assets/tldr.zip -o docs/tldr.zip
/// ```
///
/// # Errors
///
/// Returns an error if the tldr.zip file cannot be opened or read
fn write_zip_examples(
    archive: &mut ZipArchive<impl Read + Seek>,
    name: &str,
    output_markdown: bool,
) -> io::Result<String> {
    // Linux pages for these utilities can describe other implementations or shell builtins.
    let platforms = if matches!(name, "hostname" | "kill" | "more" | "uptime") {
        ["common", "linux"]
    } else {
        // Prefer GNU-specific examples over generic POSIX examples.
        ["linux", "common"]
    };
    let content = platforms
        .into_iter()
        .find_map(|platform| get_zip_content(archive, &format!("pages/{platform}/{name}.md")))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("Could not find tldr examples for {name}"),
            )
        })?;

    match format_examples(content, output_markdown) {
        Err(e) => Err(io::Error::other(format!(
            "Failed to format the tldr examples of {name}: {e}"
        ))),
        Ok(s) => Ok(s),
    }
}

/// Format examples using [`std::fmt::Write`]
fn format_examples(content: String, output_markdown: bool) -> Result<String, std::fmt::Error> {
    use std::fmt::Write;
    let mut s = String::new();
    writeln!(s)?;
    writeln!(s, "## Examples")?;
    writeln!(s)?;
    for line in content.lines().skip_while(|l| !l.starts_with('-')) {
        if let Some(l) = line.strip_prefix("- ") {
            writeln!(s, "{l}")?;
        } else if line.starts_with('`') {
            if output_markdown {
                writeln!(s, "```shell\n{}\n```", line.trim_matches('`'))?;
            } else {
                writeln!(s, "{}", line.trim_matches('`'))?;
            }
        } else if line.is_empty() {
            writeln!(s)?;
        } else {
            // println!("Not sure what to do with this line:");
            // println!("{line}");
        }
    }
    writeln!(s)?;
    writeln!(s, "> {}", get_message("uudoc-tldr-attribution"))?;
    writeln!(s, ">")?;
    writeln!(s, "> {}", get_message("uudoc-tldr-disclaimer"))?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[rstest::rstest]
    #[case("head", &["common", "linux"], "linux")]
    #[case("head", &["linux"], "linux")]
    #[case("head", &["common"], "common")]
    #[case("hostname", &["common", "linux"], "common")]
    #[case("kill", &["common", "linux"], "common")]
    #[case("more", &["common", "linux"], "common")]
    #[case("uptime", &["common", "linux"], "common")]
    #[case("uptime", &["linux"], "linux")]
    #[case("uptime", &["common"], "common")]
    fn test_tldr_page_selection(
        #[case] name: &str,
        #[case] platforms: &[&str],
        #[case] expected: &str,
        #[values(false, true)] markdown: bool,
    ) {
        let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        for platform in platforms {
            zip.start_file(
                format!("pages/{platform}/{name}.md"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            writeln!(zip, "- {platform} example:\n\n`{name} file`").unwrap();
        }
        let mut archive = ZipArchive::new(zip.finish().unwrap()).unwrap();
        let output = write_zip_examples(&mut archive, name, markdown).unwrap();
        assert!(output.contains(&format!("{expected} example:")), "{output}");
        let other = if expected == "linux" {
            "common"
        } else {
            "linux"
        };
        assert!(!output.contains(&format!("{other} example:")), "{output}");
    }

    #[test]
    fn test_post_process_manpage_fixes_th_header() {
        // Test that command names are uppercased and date is removed
        let input =
            ".TH cat 1 \"cat (uutils coreutils) 0.7.0\"\n.SH NAME\ncat - concatenate files\n";
        let expected = ".TH CAT 1 \"2024-01-01\"\n.SH NAME\ncat - concatenate files\n";

        let result = post_process_manpage(input.to_string(), "2024-01-01");
        assert_eq!(result, expected);
    }

    #[test]
    fn test_post_process_manpage_removes_trailing_whitespace() {
        // Test that trailing whitespace is removed from lines
        let input = ".TH TEST 1  \nSome text with trailing spaces   \n.SH SECTION  \n";
        let expected = ".TH TEST 1 \"2024-01-01\"\nSome text with trailing spaces\n.SH SECTION\n";

        let result = post_process_manpage(input.to_string(), "2024-01-01");
        assert_eq!(result, expected);
    }

    #[test]
    fn test_post_process_manpage_fixes_double_br() {
        // Test that redundant .br macros are removed
        let input = ".TH TEST 1\n.br\n.br\nSome text\n";
        let expected = ".TH TEST 1 \"2024-01-01\"\n.br\nSome text\n";

        let result = post_process_manpage(input.to_string(), "2024-01-01");
        assert_eq!(result, expected);
    }

    #[test]
    fn test_post_process_manpage_fixes_br_with_empty_line() {
        // Test that .br with empty line patterns are fixed
        // Both .br macros should be removed (first because followed by empty, second because preceded by empty)
        let input = ".TH TEST 1\n.br\n\n.br\nSome text\n";
        let expected = ".TH TEST 1 \"2024-01-01\"\n\nSome text\n";

        let result = post_process_manpage(input.to_string(), "2024-01-01");
        assert_eq!(result, expected);
    }

    #[test]
    fn test_post_process_manpage_preserves_single_br() {
        // Test that single .br macros are preserved
        let input = ".TH TEST 1\nLine 1\n.br\nLine 2\n";
        let expected = ".TH TEST 1 \"2024-01-01\"\nLine 1\n.br\nLine 2\n";

        let result = post_process_manpage(input.to_string(), "2024-01-01");
        assert_eq!(result, expected);
    }

    #[test]
    fn test_post_process_manpage_handles_mixed_case_command() {
        // Test that mixed case command names are uppercased
        let input = ".TH CaT 1 \"some version info\"\nContent\n";
        let expected = ".TH CAT 1 \"2024-01-01\"\nContent\n";

        let result = post_process_manpage(input.to_string(), "2024-01-01");
        assert_eq!(result, expected);
    }

    #[test]
    fn test_post_process_manpage_handles_no_th_header() {
        // Test that manpages without TH headers are handled gracefully
        let input = ".SH NAME\ntest - a test utility\n";
        let expected = ".SH NAME\ntest - a test utility\n";

        let result = post_process_manpage(input.to_string(), "2024-01-01");
        assert_eq!(result, expected);
    }

    #[test]
    fn test_post_process_manpage_complex_br_pattern() {
        // Test complex .br patterns with multiple occurrences
        let input =
            ".TH TEST 1\nSection 1\n.br\n\n.br\nMiddle\n.br\n.br\nSection 2\n.br\n\n.br\nEnd\n";
        // .br followed/preceded by empty lines should be removed, consecutive .br should have one removed
        let expected = ".TH TEST 1 \"2024-01-01\"\nSection 1\n\nMiddle\n.br\nSection 2\n\nEnd\n";

        let result = post_process_manpage(input.to_string(), "2024-01-01");
        assert_eq!(result, expected);
    }

    #[test]
    fn test_post_process_manpage_malformed_th_header() {
        // Test that malformed TH headers don't cause panics and are handled gracefully
        let input1 = ".TH\nContent\n"; // Missing command name
        let expected1 = ".TH\nContent\n";
        let result1 = post_process_manpage(input1.to_string(), "2024-01-01");
        assert_eq!(result1, expected1);

        // TH header with special characters
        let input2 = ".TH test-cmd 1 \"version 1.0\"\nContent\n";
        let expected2 = ".TH TEST-CMD 1 \"2024-01-01\"\nContent\n";
        let result2 = post_process_manpage(input2.to_string(), "2024-01-01");
        assert_eq!(result2, expected2);

        // TH header at end of file without newline
        let input3 = "Content\n.TH test 1";
        let expected3 = "Content\n.TH TEST 1 \"2024-01-01\"\n";
        let result3 = post_process_manpage(input3.to_string(), "2024-01-01");
        assert_eq!(result3, expected3);

        // Multiple TH headers (only first should be processed due to ^anchor)
        let input4 = ".TH first 1\nMiddle\n.TH second 1\n";
        let expected4 = ".TH FIRST 1 \"2024-01-01\"\nMiddle\n.TH SECOND 1 \"2024-01-01\"\n";
        let result4 = post_process_manpage(input4.to_string(), "2024-01-01");
        assert_eq!(result4, expected4);
    }

    #[test]
    fn test_post_process_manpage_removes_br_before_empty_line() {
        // Test that .br is removed when followed by empty line (which becomes .sp)
        let input = ".TH TEST 1\nSome text\n.br\n\nMore text\n";
        let expected = ".TH TEST 1 \"2024-01-01\"\nSome text\n\nMore text\n";

        let result = post_process_manpage(input.to_string(), "2024-01-01");
        assert_eq!(result, expected);
    }

    #[test]
    fn test_post_process_manpage_complex_br_before_empty() {
        // Test multiple .br before empty line patterns
        let input = ".TH TEST 1\nSection 1\n.br\n\nSection 2\n.br\n\nSection 3\n";
        let expected = ".TH TEST 1 \"2024-01-01\"\nSection 1\n\nSection 2\n\nSection 3\n";

        let result = post_process_manpage(input.to_string(), "2024-01-01");
        assert_eq!(result, expected);
    }

    #[test]
    fn test_post_process_manpage_removes_br_after_empty_line() {
        // Test that .br is removed when preceded by empty line (which becomes .sp)
        let input = ".TH TEST 1\nSome text\n\n.br\nMore text\n";
        let expected = ".TH TEST 1 \"2024-01-01\"\nSome text\n\nMore text\n";

        let result = post_process_manpage(input.to_string(), "2024-01-01");
        assert_eq!(result, expected);
    }

    #[test]
    fn test_post_process_manpage_fixes_escape_sequences() {
        // Test that \\\\0 and \\0 are fixed to \e0 (literal backslash-zero)
        let input = ".TH TEST 1\nText with \\\\\\\\0 and \\\\0 escape\n";
        let expected = ".TH TEST 1 \"2024-01-01\"\nText with \\e0 and \\e0 escape\n";

        let result = post_process_manpage(input.to_string(), "2024-01-01");
        assert_eq!(result, expected);
    }

    /// Create an `MDWriter` with the given own and shared FTL content.
    fn make_test_writer(
        own_ftl: &str,
        shared_ftl: &str,
        fluent_key: &str,
    ) -> MDWriter<'static, 'static> {
        // Leak the borrowed fields to get 'static references (fine in tests)
        let platforms: &'static HashMap<&'static str, Vec<String>> =
            Box::leak(Box::new(HashMap::new()));
        let tldr_zip: &'static mut Option<ZipArchive<File>> = Box::leak(Box::new(None));
        let shared_fluent: &'static FluentMap = Box::leak(Box::new(parse_fluent(shared_ftl)));
        MDWriter {
            w: Box::new(Vec::new()),
            command: Command::new("test"),
            name: "test",
            tldr_zip,
            utils_per_platform: platforms,
            fluent: parse_fluent(own_ftl),
            shared_fluent,
            fluent_key: fluent_key.to_string(),
        }
    }

    #[test]
    fn test_extract_fluent_value_resolves_utility_specific_keys() {
        let ftl = "base32-about = encode/decode data and print to standard output\n\
                    base32-usage = base32 [OPTION]... [FILE]\n";
        let writer = make_test_writer(ftl, "", "base32");

        assert_eq!(
            writer.extract_fluent_value("base32-about"),
            Some("encode/decode data and print to standard output".to_string())
        );
        assert_eq!(
            writer.extract_fluent_value("base32-usage"),
            Some("base32 [OPTION]... [FILE]".to_string())
        );
    }

    #[test]
    fn test_extract_fluent_value_returns_none_for_missing_keys() {
        let writer = make_test_writer("base32-about = encode/decode data\n", "", "base32");
        assert_eq!(writer.extract_fluent_value("nonexistent-key"), None);

        let writer = make_test_writer("", "", "test");
        assert_eq!(writer.extract_fluent_value("any-key"), None);
    }

    #[test]
    fn test_extract_fluent_value_own_key_wins() {
        let writer = make_test_writer(
            "shared-key = from the utility\n",
            "shared-key = from another crate\n",
            "test",
        );

        assert_eq!(
            writer.extract_fluent_value("shared-key"),
            Some("from the utility".to_string())
        );
    }

    #[test]
    fn test_parse_fluent_skips_malformed_entries() {
        let map = parse_fluent(
            "base32-about = encode/decode data\n\
             broken-key has no equals sign\n\
             ck-common-help-check = read checksums from the FILEs and check them\n",
        );

        assert_eq!(map.get("base32-about").unwrap(), "encode/decode data");
        assert_eq!(
            map.get("ck-common-help-check").unwrap(),
            "read checksums from the FILEs and check them"
        );
    }

    #[test]
    fn test_parse_fluent_keeps_variables() {
        let map = parse_fluent("wrap = wrap after COLS (default {$default}, 0 to disable)\n");
        assert_eq!(
            map.get("wrap").unwrap(),
            "wrap after COLS (default { $default }, 0 to disable)"
        );
    }

    #[test]
    fn test_parse_fluent_first_definition_wins() {
        let map = parse_fluent("shared-key = first\nshared-key = second\n");
        assert_eq!(map.get("shared-key").unwrap(), "first");
    }

    /// A shared buffer that implements Write for use in tests.
    #[derive(Clone)]
    struct SharedBuf(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl SharedBuf {
        fn new() -> Self {
            Self(std::sync::Arc::new(std::sync::Mutex::new(Vec::new())))
        }
        fn contents(&self) -> String {
            String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
        }
    }

    impl Write for SharedBuf {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn test_options_resolves_cross_crate_fluent_keys() {
        // Like sha224sum: its own FTL only has sha224sum-about/usage, while
        // its options use ck-common-help-* keys from checksum_common's FTL.
        let own_ftl = "\
sha224sum-about = Print or check the SHA224 checksums
sha224sum-usage = sha224sum [OPTIONS] [FILE]...
";
        let shared_ftl = "\
ck-common-help-check = read checksums from the FILEs and check them
ck-common-help-warn = warn about improperly formatted checksum lines
ck-common-help-status = don't output anything, status code shows success
";
        let buf = SharedBuf::new();
        let mut writer = make_test_writer(own_ftl, shared_ftl, "sha224sum");
        writer.w = Box::new(buf.clone());
        writer.command = Command::new("sha224sum")
            .arg(
                Arg::new("check")
                    .short('c')
                    .long("check")
                    .help("ck-common-help-check")
                    .action(clap::ArgAction::SetTrue),
            )
            .arg(
                Arg::new("warn")
                    .short('w')
                    .long("warn")
                    .help("ck-common-help-warn")
                    .action(clap::ArgAction::SetTrue),
            )
            .arg(
                Arg::new("status")
                    .long("status")
                    .help("ck-common-help-status")
                    .action(clap::ArgAction::SetTrue),
            );

        writer.options().unwrap();
        let html = buf.contents();

        for text in [
            "read checksums from the FILEs and check them",
            "warn about improperly formatted checksum lines",
            "don't output anything, status code shows success",
        ] {
            assert!(html.contains(text), "Expected {text:?}, got:\n{html}");
        }
        assert!(
            !html.contains("ck-common-help-"),
            "Raw Fluent keys should not appear, got:\n{html}"
        );
    }

    #[test]
    fn test_load_all_ftl_combines_files_in_sorted_order() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path();

        for (util, ftl) in [
            ("util_b", "key-b = value B\nshared = from B\n"),
            ("util_a", "key-a = value A\nshared = from A\n"),
        ] {
            let locales = tmp.join(util).join("locales");
            fs::create_dir_all(&locales).unwrap();
            fs::write(locales.join("en-US.ftl"), ftl).unwrap();
        }

        let map = load_all_ftl(tmp.to_str().unwrap());

        assert_eq!(map.get("key-a").unwrap(), "value A");
        assert_eq!(map.get("key-b").unwrap(), "value B");
        assert_eq!(map.get("shared").unwrap(), "from A");
    }

    #[test]
    fn test_load_all_ftl_handles_missing_dir() {
        assert!(load_all_ftl("/nonexistent/path").is_empty());
    }
}
