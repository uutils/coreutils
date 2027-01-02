// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore tvos watchos visionos

use cfg_aliases::cfg_aliases;
use std::env;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    cfg_aliases! {
        // Directory open flags that grant search but not read access.
        // tests/by-util/test_install.rs repeats the union of these targets.
        has_o_path: { any(target_os = "linux", target_os = "android") },
        has_o_search: { any(
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "illumos",
            target_os = "solaris",
            target_vendor = "apple"
        ) },
        // Targets that build the signals module.
        has_signals: { any(
            windows,
            target_vendor = "apple",
            target_os = "aix",
            target_os = "android",
            target_os = "cygwin",
            target_os = "freebsd",
            target_os = "haiku",
            target_os = "hurd",
            target_os = "illumos",
            target_os = "linux",
            target_os = "netbsd",
            target_os = "openbsd",
            target_os = "redox",
            target_os = "solaris"
        ) },
        // The C library reports the locale's grouping separator. musl always
        // returns an empty one, so it goes through ICU instead.
        libc_grouping_separator: { any(
            all(target_os = "linux", not(target_env = "musl")),
            target_os = "freebsd",
            target_os = "dragonfly",
            target_os = "illumos",
            target_os = "solaris"
        ) },
    }

    let out_dir = env::var("OUT_DIR")?;

    let mut embedded_file = File::create(Path::new(&out_dir).join("embedded_locales.rs"))?;
    writeln!(embedded_file, "// Generated at compile time - do not edit")?;
    writeln!(
        embedded_file,
        "// This file contains embedded English locale files"
    )?;
    writeln!(embedded_file)?;
    // No imports needed for match-based lookup
    writeln!(embedded_file)?;

    // Generate optimized lookup function instead of HashMap
    writeln!(embedded_file, "#[allow(clippy::match_same_arms)]")?; // needed for dir and vdir aliases for ls
    writeln!(
        embedded_file,
        "pub fn get_embedded_locale(key: &str) -> Option<&'static str> {{"
    )?;
    writeln!(embedded_file, "    match key {{")?;

    // Try to detect if we're building for a specific utility by checking build configuration
    // This attempts to identify individual utility builds vs multicall binary builds
    let target_utility = detect_target_utility();
    println!("cargo:rerun-if-env-changed=LANG");
    let locales_to_embed = get_locales_to_embed(env::var("LANG").ok());

    match target_utility {
        Some(util_name) => {
            // Embed only the specific utility's locale (cat.ftl for cat for example)
            embed_single_utility_locale(
                &mut embedded_file,
                &project_root()?,
                &util_name,
                &locales_to_embed,
            )?;
        }
        None => {
            // Embed all utility locales (multicall binary or fallback)
            embed_all_utility_locales(&mut embedded_file, &project_root()?, &locales_to_embed)?;
        }
    }

    writeln!(embedded_file, "        _ => None,")?;
    writeln!(embedded_file, "    }}")?;
    writeln!(embedded_file, "}}")?;

    embed_uucore_message_ids(&mut embedded_file)?;
    write_available_locales(&mut embedded_file, &project_root()?)?;

    embedded_file.flush()?;
    Ok(())
}

/// Index uucore's English message ids so a missing id never needs runtime parsing.
fn embed_uucore_message_ids(embedded_file: &mut File) -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let mut ids = std::collections::BTreeSet::new();
    for relative_path in ["locales/en-US.ftl", "locales/errors/en-US.ftl"] {
        let path = manifest_dir.join(relative_path);
        println!("cargo:rerun-if-changed={}", path.display());
        let content = std::fs::read_to_string(&path)?;
        let resource =
            fluent_syntax::parser::parse_runtime(content.as_str()).map_err(|(_, errors)| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("Invalid Fluent resource '{}': {errors:?}", path.display()),
                )
            })?;
        for entry in resource.body {
            if let fluent_syntax::ast::Entry::Message(message) = entry
                && message.value.is_some()
            {
                ids.insert(message.id.name.to_string());
            }
        }
    }

    writeln!(embedded_file)?;
    writeln!(
        embedded_file,
        "fn embedded_uucore_message_exists(id: &str) -> bool {{"
    )?;
    if ids.is_empty() {
        writeln!(embedded_file, "    false")?;
    } else {
        writeln!(embedded_file, "    matches!(id,")?;
        for (index, id) in ids.into_iter().enumerate() {
            let separator = if index == 0 { "" } else { "| " };
            writeln!(embedded_file, "        {separator}{id:?}")?;
        }
        writeln!(embedded_file, "    )")?;
    }
    writeln!(embedded_file, "}}")?;
    Ok(())
}

/// Write `AVAILABLE_LOCALES`, the locales that have a `.ftl` file in the source
/// tree. It is `None` when there is no source tree to scan (crates.io builds),
/// so every locale is looked up at runtime there.
///
/// # Errors
///
/// Returns an error if a locales directory cannot be read or if writing to
/// `embedded_file` fails.
fn write_available_locales(
    embedded_file: &mut File,
    project_root: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    use std::collections::BTreeSet;
    use std::fs;

    let src_uu_dir = project_root.join("src/uu");
    if !src_uu_dir.exists() {
        writeln!(
            embedded_file,
            "pub const AVAILABLE_LOCALES: Option<&[&str]> = None;"
        )?;
        return Ok(());
    }

    let mut locale_dirs = vec![project_root.join("src/uucore/locales")];
    for entry in fs::read_dir(&src_uu_dir)? {
        locale_dirs.push(entry?.path().join("locales"));
    }

    let mut locales = BTreeSet::new();
    for dir in locale_dirs.iter().filter(|dir| dir.is_dir()) {
        // A new translation adds a file here, so the list must be rebuilt
        println!("cargo:rerun-if-changed={}", dir.display());
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|ext| ext == "ftl")
                && let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
            {
                locales.insert(stem.to_string());
            }
        }
    }

    let locales: Vec<_> = locales.into_iter().collect();
    writeln!(
        embedded_file,
        "pub const AVAILABLE_LOCALES: Option<&[&str]> = Some(&{locales:?});"
    )?;
    Ok(())
}

/// Get the project root directory
///
/// # Errors
///
/// Returns an error if the `CARGO_MANIFEST_DIR` environment variable is not set
/// or if the current directory structure does not allow determining the project root.
fn project_root() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let manifest_dir = env::var("CARGO_MANIFEST_DIR")?;
    let uucore_path = Path::new(&manifest_dir);

    // Navigate from src/uucore to project root
    let project_root = uucore_path
        .parent() // src/
        .and_then(|p| p.parent()) // project root
        .ok_or("Could not determine project root")?;

    Ok(project_root.to_path_buf())
}

/// Attempt to detect which specific utility is being built
fn detect_target_utility() -> Option<String> {
    use std::fs;

    // Tell Cargo to rerun if this environment variable changes
    println!("cargo:rerun-if-env-changed=UUCORE_TARGET_UTIL");

    // First check if an explicit environment variable was set
    if let Some(target_util) = env::var("UUCORE_TARGET_UTIL")
        .ok()
        .filter(|t| !t.is_empty())
    {
        return Some(target_util);
    }

    // Auto-detect utility name from CARGO_PKG_NAME if it's a uu_* package
    if let Some(util_name) = env::var("CARGO_PKG_NAME")
        .ok()
        .and_then(|pkg| pkg.strip_prefix("uu_").map(String::from))
    {
        println!("cargo:warning=Auto-detected utility name: {util_name}");
        return Some(util_name);
    }

    // Check for a build configuration file in the target directory
    if let Ok(target_dir) = env::var("CARGO_TARGET_DIR") {
        let config_path = Path::new(&target_dir).join("uucore_target_util.txt");
        if let Ok(content) = fs::read_to_string(&config_path) {
            let util_name = content.trim();
            if !util_name.is_empty() && util_name != "multicall" {
                return Some(util_name.to_string());
            }
        }
    }

    // Fallback: Check the default target directory
    if let Ok(project_root) = project_root() {
        let config_path = project_root.join("target/uucore_target_util.txt");
        if let Ok(content) = fs::read_to_string(&config_path) {
            let util_name = content.trim();
            if !util_name.is_empty() && util_name != "multicall" {
                return Some(util_name.to_string());
            }
        }
    }

    // If no configuration found, assume multicall build
    None
}

/// Embed locale for a single specific utility
///
/// # Errors
///
/// Returns an error if the locales for `util_name` or `uucore` cannot be found
/// or if writing to the `embedded_file` fails.
fn embed_single_utility_locale(
    embedded_file: &mut File,
    project_root: &Path,
    util_name: &str,
    locales_to_embed: &(String, Option<String>),
) -> Result<(), Box<dyn std::error::Error>> {
    // Embed utility-specific locales
    embed_component_locales(embedded_file, locales_to_embed, util_name, |locale| {
        project_root
            .join("src/uu")
            .join(util_name)
            .join(format!("locales/{locale}.ftl"))
    })?;

    if util_name.ends_with("sum") {
        embed_component_locales(
            embedded_file,
            locales_to_embed,
            "checksum_common",
            |locale| project_root.join(format!("src/uu/checksum_common/locales/{locale}.ftl")),
        )?;
    }

    // Always embed uucore locale file if it exists
    embed_component_locales(embedded_file, locales_to_embed, "uucore", |locale| {
        project_root.join(format!("src/uucore/locales/{locale}.ftl"))
    })?;

    embed_error_locales(embedded_file, project_root, locales_to_embed)?;

    Ok(())
}

/// Embed the strings only an error path asks for.
///
/// They are embedded like any other component but parsed only when something
/// actually looks one up, so the common bundle every utility builds at startup
/// stays small.
///
/// # Errors
///
/// Returns an error if writing to the `embedded_file` fails.
fn embed_error_locales(
    embedded_file: &mut File,
    project_root: &Path,
    locales_to_embed: &(String, Option<String>),
) -> Result<(), Box<dyn std::error::Error>> {
    embed_component_locales(embedded_file, locales_to_embed, "uucore-errors", |locale| {
        project_root.join(format!("src/uucore/locales/errors/{locale}.ftl"))
    })
}

/// Embed locale files for all utilities (multicall binary).
///
/// # Errors
///
/// Returns an error if the `src/uu` directory cannot be read, if any utility
/// locales cannot be embedded, or if flushing the `embedded_file` fails.
fn embed_all_utility_locales(
    embedded_file: &mut File,
    project_root: &Path,
    locales_to_embed: &(String, Option<String>),
) -> Result<(), Box<dyn std::error::Error>> {
    use std::fs;

    // Discover all uu_* directories
    let src_uu_dir = project_root.join("src/uu");
    if !src_uu_dir.exists() {
        // When src/uu doesn't exist (e.g., standalone uucore from crates.io),
        // embed a static list of utility locales that are commonly used
        embed_static_utility_locales(embedded_file, locales_to_embed)?;
        return Ok(());
    }

    let mut util_dirs = Vec::new();
    for entry in fs::read_dir(&src_uu_dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir()
            && let Some(dir_name) = entry.file_name().to_str()
        {
            util_dirs.push(dir_name.to_string());
        }
    }
    util_dirs.sort();

    // Embed locale files for each utility
    for util_name in &util_dirs {
        embed_component_locales(embedded_file, locales_to_embed, util_name, |locale| {
            src_uu_dir
                .join(util_name)
                .join(format!("locales/{locale}.ftl"))
        })?;
    }

    // Also embed uucore locale file if it exists
    embed_component_locales(embedded_file, locales_to_embed, "uucore", |locale| {
        project_root.join(format!("src/uucore/locales/{locale}.ftl"))
    })?;

    embed_error_locales(embedded_file, project_root, locales_to_embed)?;

    embedded_file.flush()?;
    Ok(())
}

/// Embed static utility locales for crates.io builds.
///
/// # Errors
///
/// Returns an error if the directory containing the crate cannot be read or
/// if writing to the `embedded_file` fails.
fn embed_static_utility_locales(
    embedded_file: &mut File,
    locales_to_embed: &(String, Option<String>),
) -> Result<(), Box<dyn std::error::Error>> {
    use std::env;

    writeln!(
        embedded_file,
        "        // Static utility locales for crates.io builds"
    )?;

    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let Some(registry_dir) = Path::new(&manifest_dir).parent() else {
        return Ok(()); // nothing to scan
    };

    // Which utilities we embed here depends on the crates unpacked next to us
    // in the registry, i.e. on what the consumer depends on. Cargo only knows
    // about the files we declare, so without watching the consumer's lock file
    // a utility added after the first build would keep printing raw message
    // ids until uucore is rebuilt by hand.
    if let Some(lock_file) = consumer_lock_file(env::var_os("OUT_DIR").as_deref()) {
        println!("cargo:rerun-if-changed={}", lock_file.display());
    }

    // First, try to embed uucore locales - critical for common translations like "Usage:"
    embed_component_locales(embedded_file, locales_to_embed, "uucore", |locale| {
        Path::new(&manifest_dir).join(format!("locales/{locale}.ftl"))
    })?;

    embed_component_locales(embedded_file, locales_to_embed, "uucore-errors", |locale| {
        Path::new(&manifest_dir).join(format!("locales/errors/{locale}.ftl"))
    })?;

    // Collect and sort for deterministic builds
    let mut entries: Vec<_> = std::fs::read_dir(registry_dir)?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);

    for entry in entries {
        let file_name = entry.file_name();
        if let Some(dir_name) = file_name.to_str() &&
            // Match uu_<util>-<version>
            let Some((util_part, _)) = dir_name.split_once('-') &&
                let Some(util_name) = util_part.strip_prefix("uu_")
        {
            embed_component_locales(embedded_file, locales_to_embed, util_name, |locale| {
                entry.path().join(format!("locales/{locale}.ftl"))
            })?;
        }
    }

    Ok(())
}

/// Find the `Cargo.lock` of the project we are being built for, by walking up
/// from `OUT_DIR` (`<target>/<profile>/build/uucore-<hash>/out`) until a lock
/// file shows up next to a target directory.
///
/// Returns `None` when there is none to watch, e.g. for a build with a target
/// directory outside of the project.
fn consumer_lock_file(out_dir: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    Path::new(out_dir?)
        .ancestors()
        .map(|dir| dir.join("Cargo.lock"))
        .find(|lock| lock.is_file())
}

/// Determines which locales to embed into the binary.
///
/// To support localized messages in installed binaries (e.g., via `cargo install`),
/// this function identifies the user's current locale from the `LANG` environment
/// variable.
///
/// It always includes "en-US" to ensure that a fallback is available if the
/// system locale's translation file is missing or if `LANG` is not set.
fn get_locales_to_embed(env: Option<String>) -> (String, Option<String>) {
    let system_locale = env
        .as_deref()
        .and_then(|s| s.split('.').next())
        .map(|s| s.replace('_', "-"))
        .filter(|s| !s.is_empty() && s != "en-US");

    ("en-US".to_string(), system_locale)
}

/// Helper function to iterate over the locales to embed.
///
/// # Errors
///
/// Returns an error if the provided closure `f` returns an error when called
/// on either the primary or system locale.
fn for_each_locale<F>(
    locales: &(String, Option<String>),
    mut f: F,
) -> Result<(), Box<dyn std::error::Error>>
where
    F: FnMut(&str) -> Result<(), Box<dyn std::error::Error>>,
{
    f(&locales.0)?;
    if let Some(ref system_locale) = locales.1 {
        f(system_locale)?;
    }
    Ok(())
}

/// Helper function to embed a single locale file.
///
/// # Errors
///
/// Returns an error if the file at `locale_path` cannot be read or if
/// writing to `embedded_file` fails.
fn embed_locale_file(
    embedded_file: &mut File,
    locale_path: &Path,
    locale_key: &str,
    locale: &str,
    component: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    use std::fs;

    if locale_path.exists() || locale_path.is_file() {
        let content = fs::read_to_string(locale_path)?;
        writeln!(
            embedded_file,
            "        // Locale for {component} ({locale})"
        )?;
        // Never a raw string: `r#"..."#` ends at `"#`, so content holding that
        // pair closes the literal and the rest is compiled as Rust. `{:?}`
        // escapes every quote and has no terminator the content can reach.
        writeln!(
            embedded_file,
            "        {locale_key:?} => Some({content:?}),"
        )?;

        // Tell Cargo to rerun if this file changes
        println!("cargo:rerun-if-changed={}", locale_path.display());
    }
    Ok(())
}

/// Higher-level helper to embed locale files for a component with a path pattern.
///
/// This eliminates the repetitive `for_each_locale` + `embed_locale_file` pattern.
///
/// # Errors
///
/// Returns an error if `for_each_locale` fails, which typically happens if
/// reading a locale file or writing to the `embedded_file` fails.
/// Check if we are cross-compiling for WASI (build.rs runs on the host,
/// so `#[cfg(target_os = "wasi")]` does not work here).
fn is_wasi_target() -> bool {
    env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "wasi")
}

/// For WASI/WASM builds, embed ALL available .ftl files in a locale
/// directory so the playground can switch languages at runtime.
fn embed_all_locales_for_component<F>(
    embedded_file: &mut File,
    component_name: &str,
    path_builder: &F,
) -> Result<(), Box<dyn std::error::Error>>
where
    F: Fn(&str) -> PathBuf,
{
    let en_path = path_builder("en-US");
    if let Some(locale_dir) = en_path.parent().filter(|l| l.exists()) {
        for entry in std::fs::read_dir(locale_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "ftl")
                && let Some(locale) = path.file_stem().and_then(|s| s.to_str())
            {
                embed_locale_file(
                    embedded_file,
                    &path,
                    &format!("{component_name}/{locale}.ftl"),
                    locale,
                    component_name,
                )?;
            }
        }
    }
    Ok(())
}

fn embed_component_locales<F>(
    embedded_file: &mut File,
    locales: &(String, Option<String>),
    component_name: &str,
    path_builder: F,
) -> Result<(), Box<dyn std::error::Error>>
where
    F: Fn(&str) -> PathBuf,
{
    if is_wasi_target() {
        return embed_all_locales_for_component(embedded_file, component_name, &path_builder);
    }

    for_each_locale(locales, |locale| {
        let locale_path = path_builder(locale);
        embed_locale_file(
            embedded_file,
            &locale_path,
            &format!("{component_name}/{locale}.ftl"),
            locale,
            component_name,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consumer_lock_file_found_above_target_dir() {
        let tmp = std::env::temp_dir().join(format!("uucore-build-{}", std::process::id()));
        let out_dir = tmp.join("target/debug/build/uucore-1234/out");
        std::fs::create_dir_all(&out_dir).unwrap();
        assert_eq!(consumer_lock_file(Some(out_dir.as_os_str())), None);

        let lock = tmp.join("Cargo.lock");
        std::fs::write(&lock, "").unwrap();
        assert_eq!(consumer_lock_file(Some(out_dir.as_os_str())), Some(lock));

        assert_eq!(consumer_lock_file(None), None);
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn get_locales_to_embed_no_lang() {
        let (en_locale, system_locale) = get_locales_to_embed(None);
        assert_eq!(en_locale, "en-US");
        assert_eq!(system_locale, None);

        let (en_locale, system_locale) = get_locales_to_embed(Some(String::new().into()));
        assert_eq!(en_locale, "en-US");
        assert_eq!(system_locale, None);

        let (en_locale, system_locale) = get_locales_to_embed(Some("en_US.UTF-8".to_string()));
        assert_eq!(en_locale, "en-US");
        assert_eq!(system_locale, None);
    }

    #[test]
    fn get_locales_to_embed_with_lang() {
        let (en_locale, system_locale) = get_locales_to_embed(Some("fr_FR.UTF-8".to_string()));
        assert_eq!(en_locale, "en-US");
        assert_eq!(system_locale, Some("fr-FR".to_string()));

        let (en_locale, system_locale) = get_locales_to_embed(Some("zh_CN.UTF-8".to_string()));
        assert_eq!(en_locale, "en-US");
        assert_eq!(system_locale, Some("zh-CN".to_string()));

        let (en_locale, system_locale) = get_locales_to_embed(Some("de".to_string()));
        assert_eq!(en_locale, "en-US");
        assert_eq!(system_locale, Some("de".to_string()));
    }

    #[test]
    fn get_locales_to_embed_invalid_lang() {
        // invalid locale format
        let (en_locale, system_locale) = get_locales_to_embed(Some("invalid".to_string()));
        assert_eq!(en_locale, "en-US");
        assert_eq!(system_locale, Some("invalid".to_string()));

        // numeric values
        let (en_locale, system_locale) = get_locales_to_embed(Some("123".to_string()));
        assert_eq!(en_locale, "en-US");
        assert_eq!(system_locale, Some("123".to_string()));

        // special characters
        let (en_locale, system_locale) = get_locales_to_embed(Some("@@@@".to_string()));
        assert_eq!(en_locale, "en-US");
        assert_eq!(system_locale, Some("@@@@".to_string()));

        // malformed locale (no country code but with encoding)
        let (en_locale, system_locale) = get_locales_to_embed(Some("en.UTF-8".to_string()));
        assert_eq!(en_locale, "en-US");
        assert_eq!(system_locale, Some("en".to_string()));

        // valid format but unusual locale
        let (en_locale, system_locale) = get_locales_to_embed(Some("XX_YY.UTF-8".to_string()));
        assert_eq!(en_locale, "en-US");
        assert_eq!(system_locale, Some("XX-YY".to_string()));
    }

    #[test]
    fn for_each_locale_basic() {
        let locales = ("en-US".to_string(), Some("fr-FR".to_string()));
        let mut collected = Vec::new();

        for_each_locale(&locales, |locale| {
            collected.push(locale.to_string());
            Ok(())
        })
        .unwrap();

        assert_eq!(collected, vec!["en-US", "fr-FR"]);
    }

    #[test]
    fn for_each_locale_no_system_locale() {
        let locales = ("en-US".to_string(), None);
        let mut collected = Vec::new();

        for_each_locale(&locales, |locale| {
            collected.push(locale.to_string());
            Ok(())
        })
        .unwrap();

        assert_eq!(collected, vec!["en-US"]);
    }

    #[test]
    fn for_each_locale_error_handling() {
        let locales = ("en-US".to_string(), Some("fr-FR".to_string()));

        let result = for_each_locale(&locales, |_locale| Err("test error".into()));

        assert!(result.is_err());
    }
}
