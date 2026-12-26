// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore clocale tabsize dired uerror

//! The runtime schema also provides option spellings and value counts for help,
//! manual pages, completions, and the legacy Clap configuration adapter.

use crate::{options, options::QUOTING_STYLE};
use clap::{Arg, ArgAction};
use uucore::parser::{
    gnu::{OptionSpec, Schema},
    shortcut_value_parser::{ShortcutValueParser, ValueChoice},
};
use uucore::quoting_style::parser::{QUOTING_STYLE_HELP, QUOTING_STYLES};

// Diagnostic order is independent of the order of options in --help.
// Reuse the schema names so the list cannot introduce a new spelling.
pub(crate) static GNU_LONG_OPTIONS: &[&str] = &[
    options::files::ALL,
    options::quoting::ESCAPE,
    options::DIRECTORY,
    options::DIRED,
    options::FULL_TIME,
    options::GROUP_DIRECTORIES_FIRST,
    options::size::HUMAN_READABLE,
    options::INODE,
    options::size::KIBIBYTES,
    options::format::LONG_NUMERIC_UID_GID,
    options::NO_GROUP,
    options::HIDE_CONTROL_CHARS,
    options::REVERSE,
    options::size::ALLOCATION_SIZE,
    options::WIDTH,
    options::files::ALMOST_ALL,
    options::IGNORE_BACKUPS,
    options::indicator_style::CLASSIFY,
    options::indicator_style::FILE_TYPE,
    options::size::SI,
    options::dereference::ARGS,
    options::dereference::DIR_ARGS,
    options::HIDE,
    options::IGNORE,
    options::INDICATOR_STYLE,
    options::dereference::ALL,
    options::quoting::LITERAL,
    options::quoting::C,
    QUOTING_STYLE,
    options::RECURSIVE,
    options::FORMAT,
    options::SHOW_CONTROL_CHARS,
    options::SORT,
    options::format::TAB_SIZE,
    options::TIME,
    options::TIME_STYLE,
    options::ZERO,
    options::COLOR,
    options::HYPERLINK,
    options::size::BLOCK_SIZE,
    options::CONTEXT,
    options::AUTHOR,
    options::HELP,
    "version",
];

pub(crate) static OPTIONS: Schema = Schema::new(&[
    OptionSpec::flag(options::HELP, &[], &[options::HELP], "ls-help-print-help"),
    OptionSpec::required(
        options::FORMAT,
        &[],
        &[options::FORMAT],
        "ls-help-set-display-format",
        "format",
    )
    .default_value_name(),
    OptionSpec::flag(
        options::format::COLUMNS,
        &['C'],
        &[],
        "ls-help-display-files-columns",
    ),
    OptionSpec::flag(
        options::format::LONG,
        &['l'],
        &[options::format::LONG],
        "ls-help-display-detailed-info",
    ),
    OptionSpec::flag(
        options::format::ACROSS,
        &['x'],
        &[],
        "ls-help-list-entries-rows",
    ),
    OptionSpec::required(
        options::format::TAB_SIZE,
        &['T'],
        &[options::format::TAB_SIZE],
        "ls-help-assume-tab-stops",
        "COLS",
    )
    .short_required_equals(),
    OptionSpec::flag(
        options::format::COMMAS,
        &['m'],
        &[],
        "ls-help-list-entries-commas",
    ),
    OptionSpec::flag(
        options::ZERO,
        &[],
        &[options::ZERO],
        "ls-help-list-entries-nul",
    ),
    OptionSpec::flag(
        options::DIRED,
        &['D'],
        &[options::DIRED],
        "ls-help-generate-dired-output",
    ),
    OptionSpec::optional(
        options::HYPERLINK,
        &[],
        &[options::HYPERLINK],
        "ls-help-hyperlink-filenames",
        "always",
        "WHEN",
    ),
    OptionSpec::flag(
        options::format::ONE_LINE,
        &['1'],
        &[],
        "ls-help-list-one-file-per-line",
    ),
    OptionSpec::flag(
        options::format::LONG_NO_GROUP,
        &['o'],
        &[],
        "ls-help-long-format-no-group",
    ),
    OptionSpec::flag(
        options::format::LONG_NO_OWNER,
        &['g'],
        &[],
        "ls-help-long-no-owner",
    ),
    OptionSpec::flag(
        options::format::LONG_NUMERIC_UID_GID,
        &['n'],
        &[options::format::LONG_NUMERIC_UID_GID],
        "ls-help-long-numeric-uid-gid",
    ),
    OptionSpec::required(
        QUOTING_STYLE,
        &[],
        &[QUOTING_STYLE],
        QUOTING_STYLE_HELP,
        "quoting-style",
    )
    .default_value_name(),
    OptionSpec::flag(
        options::quoting::LITERAL,
        &['N'],
        &[options::quoting::LITERAL, "l"],
        "ls-help-literal-quoting-style",
    ),
    OptionSpec::flag(
        options::quoting::ESCAPE,
        &['b'],
        &[options::quoting::ESCAPE],
        "ls-help-escape-quoting-style",
    ),
    OptionSpec::flag(
        options::quoting::C,
        &['Q'],
        &[options::quoting::C],
        "ls-help-c-quoting-style",
    ),
    OptionSpec::flag(
        options::HIDE_CONTROL_CHARS,
        &['q'],
        &[options::HIDE_CONTROL_CHARS],
        "ls-help-replace-control-chars",
    ),
    OptionSpec::flag(
        options::SHOW_CONTROL_CHARS,
        &[],
        &[options::SHOW_CONTROL_CHARS],
        "ls-help-show-control-chars",
    ),
    OptionSpec::required(
        options::TIME,
        &[],
        &[options::TIME],
        "ls-help-time-type",
        "type",
    ),
    OptionSpec::flag(options::time::CHANGE, &['c'], &[], "ls-help-time-change"),
    OptionSpec::flag(options::time::ACCESS, &['u'], &[], "ls-help-time-access"),
    OptionSpec::required(
        options::HIDE,
        &[],
        &[options::HIDE],
        "ls-help-hide-pattern",
        "PATTERN",
    ),
    OptionSpec::required(
        options::IGNORE,
        &['I'],
        &[options::IGNORE],
        "ls-help-ignore-pattern",
        "PATTERN",
    )
    .short_required_equals(),
    OptionSpec::flag(
        options::IGNORE_BACKUPS,
        &['B'],
        &[options::IGNORE_BACKUPS],
        "ls-help-ignore-backups",
    ),
    OptionSpec::required(
        options::SORT,
        &[],
        &[options::SORT],
        "ls-help-sort-by-field",
        "field",
    ),
    OptionSpec::flag(options::sort::SIZE, &['S'], &[], "ls-help-sort-by-size"),
    OptionSpec::flag(options::sort::TIME, &['t'], &[], "ls-help-sort-by-time"),
    OptionSpec::flag(
        options::sort::VERSION,
        &['v'],
        &[],
        "ls-help-sort-by-version",
    ),
    OptionSpec::flag(
        options::sort::EXTENSION,
        &['X'],
        &[],
        "ls-help-sort-by-extension",
    ),
    OptionSpec::flag(options::sort::NONE, &['U'], &[], "ls-help-sort-none"),
    OptionSpec::flag(
        options::dereference::ALL,
        &['L'],
        &[options::dereference::ALL],
        "ls-help-dereference-all",
    ),
    OptionSpec::flag(
        options::dereference::DIR_ARGS,
        &[],
        &[options::dereference::DIR_ARGS],
        "ls-help-dereference-dir-args",
    ),
    OptionSpec::flag(
        options::dereference::ARGS,
        &['H'],
        &[options::dereference::ARGS],
        "ls-help-dereference-args",
    ),
    OptionSpec::flag(
        options::NO_GROUP,
        &['G'],
        &[options::NO_GROUP],
        "ls-help-no-group",
    ),
    OptionSpec::flag(options::AUTHOR, &[], &[options::AUTHOR], "ls-help-author"),
    OptionSpec::flag(
        options::files::ALL,
        &['a'],
        &[options::files::ALL],
        "ls-help-all-files",
    ),
    OptionSpec::flag(
        options::files::ALMOST_ALL,
        &['A'],
        &[options::files::ALMOST_ALL],
        "ls-help-almost-all",
    ),
    OptionSpec::flag(
        options::files::UNSORTED_ALL,
        &['f'],
        &[],
        "ls-help-unsorted-all",
    ),
    OptionSpec::flag(
        options::DIRECTORY,
        &['d'],
        &[options::DIRECTORY],
        "ls-help-directory",
    ),
    OptionSpec::flag(
        options::size::HUMAN_READABLE,
        &['h'],
        &[options::size::HUMAN_READABLE],
        "ls-help-human-readable",
    ),
    OptionSpec::flag(
        options::size::KIBIBYTES,
        &['k'],
        &[options::size::KIBIBYTES],
        "ls-help-kibibytes",
    ),
    OptionSpec::flag(options::size::SI, &[], &[options::size::SI], "ls-help-si"),
    OptionSpec::required(
        options::size::BLOCK_SIZE,
        &[],
        &[options::size::BLOCK_SIZE],
        "ls-help-block-size",
        "BLOCK_SIZE",
    ),
    OptionSpec::flag(
        options::INODE,
        &['i'],
        &[options::INODE],
        "ls-help-print-inode",
    ),
    OptionSpec::flag(
        options::REVERSE,
        &['r'],
        &[options::REVERSE],
        "ls-help-reverse-sort",
    ),
    OptionSpec::flag(
        options::RECURSIVE,
        &['R'],
        &[options::RECURSIVE],
        "ls-help-recursive",
    ),
    OptionSpec::required(
        options::WIDTH,
        &['w'],
        &[options::WIDTH],
        "ls-help-terminal-width",
        "COLS",
    )
    .short_required_equals(),
    OptionSpec::flag(
        options::size::ALLOCATION_SIZE,
        &['s'],
        &[options::size::ALLOCATION_SIZE],
        "ls-help-allocation-size",
    ),
    OptionSpec::optional(
        options::COLOR,
        &[],
        &[options::COLOR],
        "ls-help-color-output",
        "always",
        "color",
    )
    .default_value_name(),
    OptionSpec::required(
        options::INDICATOR_STYLE,
        &[],
        &[options::INDICATOR_STYLE],
        "ls-help-indicator-style",
        "indicator-style",
    )
    .default_value_name(),
    OptionSpec::optional(
        options::indicator_style::CLASSIFY,
        &['F'],
        &[options::indicator_style::CLASSIFY],
        "ls-help-classify",
        "always",
        "when",
    )
    .short_optional_equals(),
    OptionSpec::flag(
        options::indicator_style::FILE_TYPE,
        &[],
        &[options::indicator_style::FILE_TYPE],
        "ls-help-file-type",
    ),
    OptionSpec::flag(
        options::indicator_style::SLASH,
        &['p'],
        &[],
        "ls-help-slash-directories",
    ),
    OptionSpec::required(
        options::TIME_STYLE,
        &[],
        &[options::TIME_STYLE],
        "ls-help-time-style",
        "TIME_STYLE",
    ),
    OptionSpec::flag(
        options::FULL_TIME,
        &[],
        &[options::FULL_TIME],
        "ls-help-full-time",
    ),
    OptionSpec::flag(
        options::CONTEXT,
        &['Z'],
        &[options::CONTEXT],
        "ls-help-context",
    ),
    OptionSpec::flag(
        options::GROUP_DIRECTORIES_FIRST,
        &[],
        &[options::GROUP_DIRECTORIES_FIRST],
        "ls-help-group-directories-first",
    ),
    #[cfg(feature = "json")]
    OptionSpec::required(
        uucore::json::OUTPUT_FORMAT,
        &[],
        &[uucore::json::OUTPUT_FORMAT],
        "ls-help-output-format",
        "FORMAT",
    ),
    OptionSpec::flag("version", &['V'], &["version"], "").help_literal("Print version"),
]);

// For the public Clap adapter, the last option in each group wins.
// Keep the independent modifiers (-1, -f, -k, etc.) out of these groups.
static OVERRIDE_GROUPS: &[&[&str]] = &[
    &[
        options::FORMAT,
        options::format::COLUMNS,
        options::format::LONG,
        options::format::ACROSS,
        options::format::COMMAS,
    ],
    &[
        QUOTING_STYLE,
        options::quoting::LITERAL,
        options::quoting::ESCAPE,
        options::quoting::C,
    ],
    &[options::HIDE_CONTROL_CHARS, options::SHOW_CONTROL_CHARS],
    &[options::TIME, options::time::ACCESS, options::time::CHANGE],
    &[
        options::SORT,
        options::sort::SIZE,
        options::sort::TIME,
        options::sort::NONE,
        options::sort::VERSION,
        options::sort::EXTENSION,
    ],
    &[
        options::dereference::ALL,
        options::dereference::DIR_ARGS,
        options::dereference::ARGS,
    ],
    &[options::files::ALL, options::files::ALMOST_ALL],
    &[
        options::size::HUMAN_READABLE,
        options::size::BLOCK_SIZE,
        options::size::SI,
    ],
    &[
        options::indicator_style::FILE_TYPE,
        options::indicator_style::SLASH,
        options::indicator_style::CLASSIFY,
        options::INDICATOR_STYLE,
    ],
];

pub(crate) fn presentation(spec: &OptionSpec) -> Arg {
    let mut arg = spec.arg();
    let values = choices(spec.id);
    if !values.is_empty() {
        arg = arg.value_parser(ShortcutValueParser::new(
            values.iter().map(ValueChoice::possible_value),
        ));
    }
    if let Some(group) = OVERRIDE_GROUPS
        .iter()
        .find(|group| group.contains(&spec.id))
    {
        arg = arg.overrides_with_all(group.iter().copied());
    }
    match spec.id {
        id if id == options::HELP => arg.action(ArgAction::Help),
        "version" => arg.action(ArgAction::Version),
        #[cfg(feature = "json")]
        uucore::json::OUTPUT_FORMAT => arg.value_parser(["text", "json"]),
        id if id == options::FORMAT || id == options::TIME => arg.hide_possible_values(true),
        id if id == options::format::TAB_SIZE => arg.env("TABSIZE"),
        id if id == options::TIME_STYLE => arg.env("TIME_STYLE").overrides_with(id),
        id if id == options::ZERO || id == options::FULL_TIME => arg.overrides_with(id),
        id if id == options::HYPERLINK => arg.default_value("never"),
        id if id == options::HIDE || id == options::IGNORE => arg.action(ArgAction::Append),
        _ => arg,
    }
}

const WHEN: &[ValueChoice] = &[
    ValueChoice {
        name: "always",
        aliases: &["yes", "force"],
    },
    ValueChoice {
        name: "auto",
        aliases: &["tty", "if-tty"],
    },
    ValueChoice {
        name: "never",
        aliases: &["no", "none"],
    },
];
const FORMATS: &[ValueChoice] = &[
    ValueChoice::new("long"),
    ValueChoice::new("verbose"),
    ValueChoice::new("single-column"),
    ValueChoice::new("columns"),
    ValueChoice::new("vertical"),
    ValueChoice::new("across"),
    ValueChoice::new("horizontal"),
    ValueChoice::new("commas"),
];
const TIMES: &[ValueChoice] = &[
    ValueChoice {
        name: "atime",
        aliases: &["access", "use"],
    },
    ValueChoice {
        name: "ctime",
        aliases: &["status"],
    },
    ValueChoice {
        name: "mtime",
        aliases: &["modification"],
    },
    ValueChoice {
        name: "birth",
        aliases: &["creation"],
    },
];
const SORTS: &[ValueChoice] = &[
    ValueChoice::new("name"),
    ValueChoice::new("none"),
    ValueChoice::new("time"),
    ValueChoice::new("size"),
    ValueChoice::new("version"),
    ValueChoice::new("extension"),
    ValueChoice::new("width"),
];
const INDICATORS: &[ValueChoice] = &[
    ValueChoice::new("none"),
    ValueChoice::new("slash"),
    ValueChoice::new("file-type"),
    ValueChoice::new("classify"),
];
fn is_when(id: &str) -> bool {
    [
        options::COLOR,
        options::HYPERLINK,
        options::indicator_style::CLASSIFY,
    ]
    .contains(&id)
}

fn choices(id: &str) -> &'static [ValueChoice] {
    if is_when(id) {
        WHEN
    } else if id == options::FORMAT {
        FORMATS
    } else if id == options::TIME {
        TIMES
    } else if id == options::SORT {
        SORTS
    } else if id == options::INDICATOR_STYLE {
        INDICATORS
    } else if id == QUOTING_STYLE {
        QUOTING_STYLES
    } else {
        &[]
    }
}

pub(crate) fn resolve_value(
    option: &uucore::parser::gnu::Occurrence,
    diag_args: Option<&[std::ffi::OsString]>,
) -> uucore::error::UResult<&'static str> {
    let choices = choices(option.id);
    if choices.is_empty() {
        return Ok("");
    }
    let input = option.value.as_deref().and_then(std::ffi::OsStr::to_str);
    if let Some(input) = input {
        if let Some(choice) = choices
            .iter()
            .find(|choice| choice.name == input || choice.aliases.contains(&input))
        {
            return Ok(choice.name);
        }
        let mut candidates = choices.iter().filter(|choice| {
            std::iter::once(choice.name)
                .chain(choice.aliases.iter().copied())
                .any(|name| name.starts_with(input))
        });
        if let Some(choice) = candidates.next()
            && candidates.next().is_none()
        {
            return Ok(choice.name);
        }
    }
    if uucore::parser::gnu::plain_diagnostics() {
        return Err(plain_choice_error(option, choices));
    }
    let valid: Vec<&str> = choices.iter().map(|choice| choice.name).collect();
    Err(
        uucore::parser::gnu::ParseError::invalid_value(option, &valid)
            .to_uerror_with_args(1, diag_args),
    )
}

/// Group synonyms for diagnostics while leaving the public Clap value order
/// and the scanner's exact/prefix acceptance rules alone.
#[cold]
fn plain_choice_error(
    option: &uucore::parser::gnu::Occurrence,
    choices: &[ValueChoice],
) -> Box<dyn uucore::error::UError> {
    let mut groups: Vec<Vec<&str>> = choices
        .iter()
        .map(|choice| {
            std::iter::once(choice.name)
                .chain(choice.aliases.iter().copied())
                .collect()
        })
        .collect();
    let order: &[&str] = match option.id {
        id if id == options::SORT => &[
            "none",
            "size",
            "time",
            "version",
            "extension",
            "name",
            "width",
        ],
        id if id == QUOTING_STYLE => &[
            "literal",
            "shell",
            "shell-always",
            "shell-escape",
            "shell-escape-always",
            "c",
            "c-maybe",
            "escape",
            "locale",
            "clocale",
        ],
        id if id == options::FORMAT => {
            // Keep the GNU vocabulary in suggestions, but explain an
            // ambiguity with the uutils "columns" alias when it applies.
            let mut vertical = vec!["vertical"];
            if option
                .value
                .as_deref()
                .and_then(std::ffi::OsStr::to_str)
                .is_some_and(|prefix| "columns".starts_with(prefix))
            {
                vertical.push("columns");
            }
            groups = vec![
                vec!["verbose", "long"],
                vec!["commas"],
                vec!["horizontal", "across"],
                vertical,
                vec!["single-column"],
            ];
            &[]
        }
        id if is_when(id) => &["always", "never", "auto"],
        _ => &[],
    };
    if !order.is_empty() {
        groups.sort_by_key(|group| {
            order
                .iter()
                .position(|name| *name == group[0])
                .unwrap_or(order.len())
        });
    }
    uucore::parser::gnu::plain_choice_error(option, &groups)
}
