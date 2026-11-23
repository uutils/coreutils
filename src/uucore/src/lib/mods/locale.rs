// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:disable

use crate::error::UError;

use fluent::{FluentArgs, FluentBundle, FluentResource};
use fluent_syntax::parser::ParserError;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Mutex, OnceLock, PoisonError};

use os_display::Quotable;
use unic_langid::LanguageIdentifier;

#[derive(Debug, thiserror::Error)]
pub enum LocalizationError {
    #[error("I/O error loading '{path}': {source}")]
    Io {
        source: std::io::Error,
        path: PathBuf,
    },
    #[error("Parse-locale error: {0}")]
    ParseLocale(String),
    #[error("Resource parse error at '{snippet}': {error:?}")]
    ParseResource {
        #[source]
        error: ParserError,
        snippet: String,
    },
    #[error("Bundle error: {0}")]
    Bundle(String),
    #[error("Locales directory not found: {0}")]
    LocalesDirNotFound(String),
    #[error("Path resolution error: {0}")]
    PathResolution(String),
}

impl From<std::io::Error> for LocalizationError {
    fn from(error: std::io::Error) -> Self {
        Self::Io {
            source: error,
            path: PathBuf::from("<unknown>"),
        }
    }
}

// Add a generic way to convert LocalizationError to UError
impl UError for LocalizationError {
    fn code(&self) -> i32 {
        1
    }
}

pub const DEFAULT_LOCALE: &str = "en-US";

// Include embedded locale files as fallback
include!(concat!(env!("OUT_DIR"), "/embedded_locales.rs"));

// A struct to handle localization with optional English fallback
struct Localizer {
    primary_bundle: FluentBundle<&'static FluentResource>,
    fallback_bundle: Option<FluentBundle<&'static FluentResource>>,
    is_default: bool,
}

impl Localizer {
    fn new(primary_bundle: FluentBundle<&'static FluentResource>) -> Self {
        Self {
            primary_bundle,
            fallback_bundle: None,
            is_default: false,
        }
    }

    fn with_fallback(mut self, fallback_bundle: FluentBundle<&'static FluentResource>) -> Self {
        self.fallback_bundle = Some(fallback_bundle);
        self
    }

    fn format(&self, id: &str, args: Option<&FluentArgs>) -> String {
        // Try primary bundle first
        if let Some(message) = self.primary_bundle.get_message(id).and_then(|m| m.value()) {
            let mut errs = Vec::new();
            return self
                .primary_bundle
                .format_pattern(message, args, &mut errs)
                .to_string();
        }

        // Fall back to English bundle if available
        if let Some(ref fallback) = self.fallback_bundle
            && let Some(message) = fallback.get_message(id).and_then(|m| m.value())
        {
            let mut errs = Vec::new();
            return fallback
                .format_pattern(message, args, &mut errs)
                .to_string();
        }

        // Only now, once nothing common has matched, is it worth parsing the
        // strings that only an error path asks for.
        if self.is_default && !embedded_uucore_message_exists(id) {
            return id.to_string();
        }
        if let Some(message) = errors_message(self.primary_bundle.locales.as_slice(), id, args) {
            return message;
        }

        // Return the key ID if not found anywhere
        id.to_string()
    }
}

/// Look `id` up among the strings only an error path ever asks for.
///
/// Their resource is deliberately not part of the bundle every utility builds
/// at startup: parsing it costs every binary, while almost no run reads one of
/// these. It is parsed here instead, on the first lookup that reaches it, and
/// kept for the rest of the process.
fn errors_message(
    locales: &[LanguageIdentifier],
    id: &str,
    args: Option<&FluentArgs>,
) -> Option<String> {
    let lookup = |cell: &OnceLock<Option<FluentBundle<FluentResource>>>, component: &str| {
        let bundle = cell
            .get_or_init(|| {
                build_errors_bundle_with(locales, |locale| errors_resource(locale, component))
            })
            .as_ref()?;
        let message = bundle.get_message(id)?.value()?;
        let mut errs = Vec::new();
        Some(bundle.format_pattern(message, args, &mut errs).to_string())
    };
    // Looking up an ordinary error must not parse the argument scanner's messages.
    if id.starts_with("parser-error-") {
        PARSER_ERRORS_BUNDLE.with_borrow(|cell| lookup(cell, "parser"))
    } else {
        ERRORS_BUNDLE.with_borrow(|cell| lookup(cell, "errors"))
    }
}

/// The error strings for `locale`, from the locales directory when there is
/// one to read and from the embedded copy otherwise.
fn errors_resource(locale: &LanguageIdentifier, component: &str) -> Option<String> {
    let from_disk = get_locales_dir("uucore")
        .ok()
        .and_then(|dir| fs::read_to_string(dir.join(component).join(format!("{locale}.ftl"))).ok());
    from_disk.or_else(|| {
        get_embedded_locale(&format!("uucore-{component}/{locale}.ftl")).map(str::to_owned)
    })
}

/// Build the bundle behind [`errors_message`]: English underneath, so a locale
/// that has not translated one of these still says something, and the
/// requested locale over the top of it.
fn build_errors_bundle_with(
    locales: &[LanguageIdentifier],
    mut resource_for: impl FnMut(&LanguageIdentifier) -> Option<String>,
) -> Option<FluentBundle<FluentResource>> {
    let default_locale = LanguageIdentifier::from_str(DEFAULT_LOCALE)
        .expect("Default locale should always be valid");
    let locale = locales.first().unwrap_or(&default_locale).clone();

    // Own the resources in this thread-local bundle so one thread's requested
    // locale cannot populate a process-wide cache used by another locale.
    let mut bundle: FluentBundle<FluentResource> = FluentBundle::new(vec![locale.clone()]);
    bundle.set_use_isolating(false);

    let mut any = false;
    if let Some(content) = resource_for(&default_locale)
        && let Ok(resource) = parse_fluent_resource_owned(&content)
    {
        bundle.add_resource_overriding(resource);
        any = true;
    }
    if locale != default_locale
        && let Some(content) = resource_for(&locale)
        && let Ok(resource) = parse_fluent_resource_owned(&content)
    {
        bundle.add_resource_overriding(resource);
        any = true;
    }

    any.then_some(bundle)
}

// Cache localizer. FluentResource cannot be shared between threads while FluentBundle can be shared
static UUCORE_FLUENT: OnceLock<FluentResource> = OnceLock::new();
static CHECKSUM_FLUENT: OnceLock<FluentResource> = OnceLock::new();
// Other resources, keyed by their source (a file path or an embedded key). A
// process can host several utilities (e.g. nushell) and switch between them, so
// each source is parsed and leaked once instead of on every switch
static RESOURCES: Mutex<BTreeMap<String, &'static FluentResource>> = Mutex::new(BTreeMap::new());
thread_local! {
    // A selected utility without a localizer means its embedded English
    // resources are waiting for the first translation request.
    static LOCALIZED_UTIL: RefCell<Option<String>> = const { RefCell::new(None) };
    static LOCALIZER: RefCell<Option<Localizer>> = const { RefCell::new(None) };
    /// Built on the first lookup that misses every ordinary bundle; `None`
    /// when there are no error strings to be found at all.
    static ERRORS_BUNDLE: RefCell<OnceLock<Option<FluentBundle<FluentResource>>>> =
        const { RefCell::new(OnceLock::new()) };
    /// Argument scanner errors are separate so other utilities do not parse them.
    static PARSER_ERRORS_BUNDLE: RefCell<OnceLock<Option<FluentBundle<FluentResource>>>> =
        const { RefCell::new(OnceLock::new()) };
}

/// Helper function to find the uucore locales directory from a utility's locales directory
fn find_uucore_locales_dir(utility_locales_dir: &Path) -> Option<PathBuf> {
    // Normalize the path to get absolute path
    let normalized_dir = utility_locales_dir
        .canonicalize()
        .unwrap_or_else(|_| utility_locales_dir.to_path_buf());

    // In the source tree, walk up: locales -> printenv -> uu -> src
    let in_source_tree = normalized_dir
        .parent() // printenv
        .and_then(Path::parent) // uu
        .and_then(Path::parent) // src
        .map(|src| src.join("uucore").join("locales"));

    // Next to an installed binary, the directory sits beside the one of the
    // utility: <locales>/printenv -> <locales>/uucore
    let installed = normalized_dir
        .parent()
        .map(|locales| locales.join("uucore"));

    // Only return a directory that actually exists
    [in_source_tree, installed]
        .into_iter()
        .flatten()
        .find(|dir| dir.exists())
}

/// Create a bundle that combines common and utility-specific strings
fn create_bundle(
    locale: &LanguageIdentifier,
    locales_dir: &Path,
    util_name: &str,
) -> Result<FluentBundle<&'static FluentResource>, LocalizationError> {
    let mut bundle: FluentBundle<&'static FluentResource> = FluentBundle::new(vec![locale.clone()]);

    // Disable Unicode directional isolate characters
    bundle.set_use_isolating(false);

    let mut try_add_resource_from = |dir_opt: Option<PathBuf>| -> bool {
        let Some(locale_path) = dir_opt.map(|dir| dir.join(format!("{locale}.ftl"))) else {
            return false;
        };
        let resource = cached_resource(
            locale_path.to_string_lossy().into_owned(),
            || -> Result<_, ()> {
                let ftl = fs::read_to_string(&locale_path).map_err(|_| ())?;
                // On parse errors, use the partial resource which contains all
                // successfully parsed messages
                Ok(FluentResource::try_new(ftl).unwrap_or_else(|(partial, _)| partial))
            },
        );
        if let Ok(resource) = resource {
            bundle.add_resource_overriding(resource);
            true
        } else {
            false
        }
    };

    // Load common strings from uucore locales directory
    try_add_resource_from(find_uucore_locales_dir(locales_dir));
    // Then, try to load utility-specific strings from the utility's locale directory
    let util_loaded = try_add_resource_from(get_locales_dir(util_name).ok());

    // checksum binaries also require fluent files from the checksum_common crate
    if [
        "cksum",
        "b2sum",
        "md5sum",
        "sha1sum",
        "sha224sum",
        "sha256sum",
        "sha384sum",
        "sha512sum",
    ]
    .contains(&util_name)
    {
        try_add_resource_from(get_locales_dir("checksum_common").ok());
    }

    // Require that the utility locale file was actually loaded.
    // If only common strings were loaded (but utility strings weren't),
    // return Err so init_localization can fall back to embedded locales.
    if util_loaded
        && (bundle.has_message("common-error") || bundle.has_message(&format!("{util_name}-about")))
    {
        Ok(bundle)
    } else {
        Err(LocalizationError::LocalesDirNotFound(format!(
            "No localization strings found for {locale} and utility {util_name}"
        )))
    }
}

/// Initialize localization with common strings in addition to utility-specific strings
fn init_localization(
    locale: &LanguageIdentifier,
    locales_dir: &Path,
    util_name: &str,
) -> Result<(), LocalizationError> {
    let default_locale = LanguageIdentifier::from_str(DEFAULT_LOCALE)
        .expect("Default locale should always be valid");

    // Try to create a bundle that combines common and utility-specific strings
    let english_bundle: FluentBundle<&'static FluentResource> =
        create_bundle(&default_locale, locales_dir, util_name).or_else(|_| {
            // Fallback to embedded utility-specific and common strings
            create_english_bundle_from_embedded(&default_locale, util_name)
        })?;

    let loc = if locale == &default_locale {
        // If requesting English, just use English as primary (no fallback needed)
        Localizer::new(english_bundle)
    } else {
        // Try to load the requested locale with common strings
        if let Ok(primary_bundle) = create_bundle(locale, locales_dir, util_name) {
            // Successfully loaded requested locale, load English as fallback
            Localizer::new(primary_bundle).with_fallback(english_bundle)
        } else {
            // Failed to load requested locale, just use English as primary
            Localizer::new(english_bundle)
        }
    };

    set_localizer(loc);
    Ok(())
}

fn parse_fluent_resource_owned(content: &str) -> Result<FluentResource, LocalizationError> {
    FluentResource::try_new(content.to_string()).map_err(
        |(_partial_resource, errs): (FluentResource, Vec<ParserError>)| {
            if let Some(first_err) = errs.into_iter().next() {
                let snippet = first_err
                    .slice
                    .clone()
                    .and_then(|range| content.get(range))
                    .unwrap_or("")
                    .to_string();
                LocalizationError::ParseResource {
                    error: first_err,
                    snippet,
                }
            } else {
                LocalizationError::LocalesDirNotFound("Parse error without details".to_string())
            }
        },
    )
}

/// Helper function to parse [`FluentResource`] from content string
fn parse_fluent_resource(
    content: &str,
    cache: &'static OnceLock<FluentResource>,
) -> Result<&'static FluentResource, LocalizationError> {
    // global cache breaks unit tests
    #[cfg(not(test))]
    if let Some(res) = cache.get() {
        return Ok(res);
    }

    let resource = parse_fluent_resource_owned(content)?;
    // global cache breaks unit tests
    if cfg!(not(test)) {
        Ok(cache.get_or_init(|| resource))
    } else {
        Ok(Box::leak(Box::new(resource)))
    }
}

/// Return the resource cached under `key`, parsing and caching it on first use.
/// Bundles shared between threads need `&'static` resources, so they are leaked.
fn cached_resource<E>(
    key: String,
    parse: impl FnOnce() -> Result<FluentResource, E>,
) -> Result<&'static FluentResource, E> {
    let mut cache = RESOURCES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(res) = cache.get(&key) {
        return Ok(res);
    }
    let resource: &'static FluentResource = Box::leak(Box::new(parse()?));
    cache.insert(key, resource);
    Ok(resource)
}

/// Create a bundle from embedded English locale files with common uucore strings
fn create_english_bundle_from_embedded(
    locale: &LanguageIdentifier,
    util_name: &str,
) -> Result<FluentBundle<&'static FluentResource>, LocalizationError> {
    // Only support English from embedded files
    if *locale != "en-US" {
        return Err(LocalizationError::LocalesDirNotFound(
            "Embedded locales only support en-US".to_string(),
        ));
    }

    let mut bundle: FluentBundle<&'static FluentResource> = FluentBundle::new(vec![locale.clone()]);
    bundle.set_use_isolating(false);

    // First, try to load common uucore strings
    if let Some(uucore_content) = get_embedded_locale("uucore/en-US.ftl") {
        let uucore_resource = parse_fluent_resource(uucore_content, &UUCORE_FLUENT)?;
        bundle.add_resource_overriding(uucore_resource);
    }

    // Checksum algorithms need locale messages from checksum_common
    if util_name.ends_with("sum")
        && let Some(uucore_content) = get_embedded_locale("checksum_common/en-US.ftl")
    {
        let uucore_resource = parse_fluent_resource(uucore_content, &CHECKSUM_FLUENT)?;
        bundle.add_resource_overriding(uucore_resource);
    }

    // Then, try to load utility-specific strings
    let locale_key = format!("{util_name}/en-US.ftl");
    if util_name != "uucore"
        && let Some(ftl_content) = get_embedded_locale(&locale_key)
    {
        let resource = cached_resource(format!("embedded:{locale_key}"), || {
            parse_fluent_resource_owned(ftl_content)
        })?;
        bundle.add_resource_overriding(resource);
    }

    // Return the bundle if we have at least common or utility-specific strings.
    // For embedded locales this is the last resort, so accept partial bundles
    // rather than failing entirely.
    if bundle.has_message("common-error") || bundle.has_message(&format!("{util_name}-about")) {
        Ok(bundle)
    } else {
        Err(LocalizationError::LocalesDirNotFound(format!(
            "No embedded locale found for {util_name} and no common strings found"
        )))
    }
}

/// Create a bundle from embedded locale files for any locale on WASI.
/// Resources are cached per key, so it can be called for multiple locales
/// in the same process.
#[cfg(target_os = "wasi")]
fn create_wasi_bundle_from_embedded(
    locale: &LanguageIdentifier,
    util_name: &str,
) -> Result<FluentBundle<&'static FluentResource>, LocalizationError> {
    let locale_str = locale.to_string();
    let mut bundle: FluentBundle<&'static FluentResource> = FluentBundle::new(vec![locale.clone()]);
    bundle.set_use_isolating(false);

    let mut try_add = |key: &str| {
        if let Some(content) = get_embedded_locale(key)
            && let Ok(resource) = cached_resource(format!("embedded:{key}"), || {
                FluentResource::try_new(content.to_string()).map_err(|_| ())
            })
        {
            bundle.add_resource_overriding(resource);
        }
    };

    try_add(&format!("uucore/{locale_str}.ftl"));
    if util_name.ends_with("sum") {
        try_add(&format!("checksum_common/{locale_str}.ftl"));
    }
    try_add(&format!("{util_name}/{locale_str}.ftl"));

    if bundle.has_message("common-error") || bundle.has_message(&format!("{util_name}-about")) {
        Ok(bundle)
    } else {
        Err(LocalizationError::LocalesDirNotFound(format!(
            "No embedded locale found for {util_name}/{locale_str}"
        )))
    }
}

fn set_localizer(localizer: Localizer) {
    LOCALIZER.with_borrow_mut(|slot| {
        if slot
            .as_ref()
            .is_some_and(|old| old.primary_bundle.locales != localizer.primary_bundle.locales)
        {
            // A fallback lookup may have cached English before explicit setup.
            ERRORS_BUNDLE.with_borrow_mut(|cell| {
                cell.take();
            });
            PARSER_ERRORS_BUNDLE.with_borrow_mut(|cell| {
                cell.take();
            });
        }
        *slot = Some(localizer);
    });
}

fn get_message_internal(id: &str, args: Option<FluentArgs>) -> String {
    if let Some(message) =
        LOCALIZER.with_borrow(|slot| slot.as_ref().map(|loc| loc.format(id, args.as_ref())))
    {
        return message;
    }
    if let Some(message) = LOCALIZED_UTIL.with_borrow(|util| {
        let util = util.as_deref()?;
        let locale = LanguageIdentifier::from_str(DEFAULT_LOCALE).ok()?;
        let bundle = create_english_bundle_from_embedded(&locale, util).ok()?;
        let localizer = Localizer::new(bundle);
        let message = localizer.format(id, args.as_ref());
        set_localizer(localizer);
        Some(message)
    }) {
        return message;
    }
    // A utility may request its own strings before setting up localization.
    // Those ids cannot use the uucore fallback, so leave its resources unparsed.
    if !embedded_uucore_message_exists(id) {
        return id.to_string();
    }
    LOCALIZER.with_borrow_mut(|slot| {
        // Nothing set a localizer up; a library consumer still reads text, not an id.
        slot.get_or_insert_with(default_localizer)
            .format(id, args.as_ref())
    })
}

/// What a process that never called [`setup_localization`] reads: uucore's own strings.
fn default_localizer() -> Localizer {
    let locale = LanguageIdentifier::from_str(DEFAULT_LOCALE)
        .expect("Default locale should always be valid");
    // Use an empty bundle if loading the embedded English strings fails.
    let bundle = create_english_bundle_from_embedded(&locale, "uucore")
        .unwrap_or_else(|_| FluentBundle::new(vec![locale]));
    let mut localizer = Localizer::new(bundle);
    localizer.is_default = true;
    localizer
}

/// Retrieves a localized message by its identifier.
///
/// Looks up a message with the given ID in the current locale bundle and returns
/// the localized text. If the message ID is not found in the current locale,
/// it will fall back to English. If the message is not found in English either,
/// returns the message ID itself.
///
/// Without [`setup_localization`], uucore's own English strings are still read.
///
/// # Arguments
///
/// * `id` - The message identifier in the Fluent resources
///
/// # Returns
///
/// A `String` containing the localized message, or the message ID if not found
///
/// # Examples
///
/// ```
/// use uucore::locale::get_message;
///
/// // Get a localized greeting (from .ftl files)
/// let greeting = get_message("greeting");
/// println!("{greeting}");
/// ```
pub fn get_message(id: &str) -> String {
    get_message_internal(id, None)
}

/// Retrieves a localized message with variable substitution.
///
/// Looks up a message with the given ID in the current locale bundle,
/// substitutes variables from the provided arguments map, and returns the
/// localized text. If the message ID is not found in the current locale,
/// it will fall back to English. If the message is not found in English either,
/// returns the message ID itself.
///
/// Without [`setup_localization`], uucore's own English strings are still read.
///
/// # Arguments
///
/// * `id` - The message identifier in the Fluent resources
/// * `ftl_args` - Key-value pairs for variable substitution in the message
///
/// # Returns
///
/// A `String` containing the localized message with variable substitution, or the message ID if not found
///
/// # Examples
///
/// ```
/// use uucore::locale::get_message_with_args;
/// use fluent::FluentArgs;
///
/// // For a Fluent message like: "Hello, { $name }! You have { $count } notifications."
/// let mut args = FluentArgs::new();
/// args.set("name".to_string(), "Alice".to_string());
/// args.set("count".to_string(), 3);
///
/// let message = get_message_with_args("notification", args);
/// println!("{message}");
/// ```
pub fn get_message_with_args(id: &str, ftl_args: FluentArgs) -> String {
    get_message_internal(id, Some(ftl_args))
}

/// The value as an `i64` when Fluent can represent it exactly, else `None`.
#[doc(hidden)]
pub fn exact_fluent_integer(s: &str) -> Option<i64> {
    // Fluent stores numbers as f64, which represents integers exactly only up
    // to 2^53. Anything beyond that has to travel as a string.
    const MAX_EXACT: i64 = 1 << 53;
    s.parse::<i64>().ok().filter(|n| n.abs() <= MAX_EXACT)
}

/// Whether `s` is a plain decimal integer literal, with an optional sign.
///
/// Used by [`translate!`] to tell an integer that Fluent cannot hold exactly
/// from a genuine float, so the former can bypass Fluent's number type.
#[doc(hidden)]
pub fn is_integer_literal(s: &str) -> bool {
    let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Function to detect system locale from environment variables
fn detect_system_locale() -> Result<LanguageIdentifier, LocalizationError> {
    let locale_str = std::env::var("LANG")
        .unwrap_or_else(|_| DEFAULT_LOCALE.to_string())
        .split('.')
        .next()
        .unwrap_or(DEFAULT_LOCALE)
        .to_string();
    LanguageIdentifier::from_str(&locale_str).map_err(|_| {
        LocalizationError::ParseLocale(format!("Failed to parse locale: {locale_str}"))
    })
}

/// Sets up localization using the system locale with English fallback.
/// Always loads common strings in addition to utility-specific strings.
///
/// This function initializes the localization system based on the system's locale
/// preferences (via the LANG environment variable) or falls back to English
/// if the system locale cannot be determined or the locale file doesn't exist.
/// English is always loaded as a fallback.
///
/// # Arguments
///
/// * `p` - Path to the directory containing localization (.ftl) files
///
/// # Returns
///
/// * `Ok(())` if initialization succeeds
/// * `Err(LocalizationError)` if initialization fails
///
/// # Errors
///
/// Returns a `LocalizationError` if:
/// * The en-US.ftl file cannot be read (English is required)
/// * The files contain invalid Fluent syntax
/// * The bundle cannot be initialized properly
///
/// # Examples
///
/// ```
/// use uucore::locale::setup_localization;
///
/// // Initialize localization using files in the "locales" directory
/// // Make sure you have at least an "en-US.ftl" file in this directory
/// // Other locale files like "fr-FR.ftl" are optional
/// match setup_localization("./locales") {
///     Ok(_) => println!("Localization initialized successfully"),
///     Err(e) => eprintln!("Failed to initialize localization: {e}"),
/// }
/// ```
pub fn setup_localization(p: &str) -> Result<(), LocalizationError> {
    // Avoid duplicated and high-cost localizer setup
    if LOCALIZED_UTIL.with_borrow(|util| util.as_deref() == Some(p)) {
        return Ok(());
    }

    let locale = detect_system_locale().unwrap_or_else(|_| {
        LanguageIdentifier::from_str(DEFAULT_LOCALE).expect("Default locale should always be valid")
    });

    // English is embedded at build time, so there is no need to look for
    // the locales directory (a readlink and several stats) or read files
    let has_embedded_strings = get_embedded_locale(&format!("{p}/{DEFAULT_LOCALE}.ftl")).is_some();
    if locale == DEFAULT_LOCALE && has_embedded_strings {
        // On a fresh thread, defer parsing build-validated English resources
        // until a translation is actually used. Switching an active localizer
        // still goes through set_localizer to invalidate its error caches.
        if LOCALIZER.with_borrow(Option::is_some) {
            set_localizer(Localizer::new(create_english_bundle_from_embedded(
                &locale, p,
            )?));
        }
        LOCALIZED_UTIL.with_borrow_mut(|util| *util = Some(p.to_string()));
        return Ok(());
    }

    let locales_dir = get_locales_dir(p);
    // Callers such as the help template pass the invoked name (`dir`, `[`,
    // a prefixed binary name...), which has no strings of its own: keep the
    // utility that is already set up instead of switching to nothing
    if LOCALIZED_UTIL.with_borrow(Option::is_some) && locales_dir.is_err() && !has_embedded_strings
    {
        return Ok(());
    }

    // Load common strings along with utility-specific strings
    if let Ok(locales_dir) = locales_dir {
        // Load both utility-specific and common strings
        init_localization(&locale, &locales_dir, p)?;
    } else {
        // No locales directory found, use embedded locales
        let default_locale = LanguageIdentifier::from_str(DEFAULT_LOCALE)
            .expect("Default locale should always be valid");

        #[cfg(target_os = "wasi")]
        let localizer = {
            let english_bundle = create_wasi_bundle_from_embedded(&default_locale, p)?;
            if locale == default_locale {
                Localizer::new(english_bundle)
            } else if let Ok(localized) = create_wasi_bundle_from_embedded(&locale, p) {
                Localizer::new(localized).with_fallback(english_bundle)
            } else {
                Localizer::new(english_bundle)
            }
        };

        #[cfg(not(target_os = "wasi"))]
        let localizer = {
            let english_bundle = create_english_bundle_from_embedded(&default_locale, p)?;
            Localizer::new(english_bundle)
        };

        set_localizer(localizer);
    }
    LOCALIZED_UTIL.with_borrow_mut(|util| *util = Some(p.to_string()));
    Ok(())
}

#[cfg(not(debug_assertions))]
fn resolve_locales_dir_from_exe_dir(exe_dir: &Path, p: &str) -> Option<PathBuf> {
    // 1. <bindir>/locales/<prog>
    let coreutils = exe_dir.join("locales").join(p);
    if coreutils.is_dir() {
        return Some(coreutils);
    }

    // 2. <prefix>/share/locales/<prog>
    if let Some(prefix) = exe_dir.parent() {
        let fhs = prefix.join("share").join("locales").join(p);
        if fhs.is_dir() {
            return Some(fhs);
        }
    }

    // 3. <bindir>/<prog>   (legacy fall-back)
    let fallback = exe_dir.join(p);
    if fallback.is_dir() {
        return Some(fallback);
    }

    None
}

/// Helper function to get the locales directory based on the build configuration
fn get_locales_dir(p: &str) -> Result<PathBuf, LocalizationError> {
    #[cfg(debug_assertions)]
    {
        // During development, use the project's locales directory
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        if p == "uucore" {
            let uucore_path = PathBuf::from(manifest_dir).join("locales");
            if uucore_path.exists() {
                return Ok(uucore_path);
            }
        }

        // from uucore path, load the locales directory from the program directory
        let dev_path = PathBuf::from(manifest_dir)
            .join("../uu")
            .join(p)
            .join("locales");

        if dev_path.exists() {
            return Ok(dev_path);
        }

        // Fallback for development if the expected path doesn't exist
        let fallback_dev_path = PathBuf::from(manifest_dir).join(p);
        if fallback_dev_path.exists() {
            return Ok(fallback_dev_path);
        }

        Err(LocalizationError::LocalesDirNotFound(format!(
            "Development locales directory not found at {} or {}",
            dev_path.quote(),
            fallback_dev_path.quote()
        )))
    }

    #[cfg(not(debug_assertions))]
    {
        use std::env;
        // In release builds, look relative to executable
        let exe_path = env::current_exe().map_err(|e| {
            LocalizationError::PathResolution(format!("Failed to get executable path: {e}"))
        })?;

        let exe_dir = exe_path.parent().ok_or_else(|| {
            LocalizationError::PathResolution("Failed to get executable directory".to_string())
        })?;

        if let Some(dir) = resolve_locales_dir_from_exe_dir(exe_dir, p) {
            return Ok(dir);
        }

        Err(LocalizationError::LocalesDirNotFound(format!(
            "Release locales directory not found starting from {}",
            exe_dir.quote()
        )))
    }
}

/// Macro for retrieving localized messages, substituting arguments as text.
///
/// [`translate!`] hands Fluent a number whenever an argument parses as one,
/// and the locale then formats it: a length of `123456` comes back as
/// `123 456` wherever thousands are grouped. Use this macro instead whenever
/// the argument is text the user typed or a value that must be echoed
/// unchanged — a file name, an escape, a width — and [`translate!`] when the
/// value really is a number the reader should see in their own conventions,
/// or when a plural selector needs one.
///
/// # Arguments
///
/// * `$id` - The message identifier string
/// * Key-value pairs in the format `"key" => value`, each substituted with
///   its [`ToString`] rendering
///
/// # Examples
///
/// ```
/// use uucore::translate_text;
/// use fluent::FluentArgs;
///
/// // '17' stays '17', whatever the locale does to numbers
/// let error = translate_text!("checksum-error-invalid-length", "length" => "17");
/// ```
#[macro_export]
macro_rules! translate_text {
    ($id:expr, $($key:expr => $value:expr),+ $(,)?) => {
        {
            let mut args = fluent::FluentArgs::new();
            $(
                args.set($key, $value.to_string());
            )+
            $crate::locale::get_message_with_args($id, args)
        }
    };
}

/// Macro for retrieving localized messages with optional arguments.
///
/// This macro provides a unified interface for both simple message retrieval
/// and message retrieval with variable substitution. It accepts a message ID
/// and optionally key-value pairs using the `"key" => value` syntax.
///
/// An argument that parses as a number is handed to Fluent as one, so the
/// locale formats it — grouping its digits, for instance. When the value has
/// to come back exactly as it went in, reach for [`translate_text!`].
///
/// # Arguments
///
/// * `$id` - The message identifier string
/// * Optional key-value pairs in the format `"key" => value`
///
/// # Examples
///
/// ```
/// use uucore::translate;
/// use fluent::FluentArgs;
///
/// // Simple message without arguments
/// let greeting = translate!("greeting");
///
/// // Message with one argument
/// let welcome = translate!("welcome", "name" => "Alice");
///
/// // Message with multiple arguments
/// let username = "user name";
/// let item_count = 2;
/// let notification = translate!(
///     "user-stats",
///     "name" => username,
///     "count" => item_count,
///     "status" => "active"
/// );
/// ```
#[macro_export]
macro_rules! translate {
    // Case 1: Message ID only (no arguments)
    ($id:expr) => {
        $crate::locale::get_message($id)
    };

    // Case 2: Message ID with key-value arguments
    ($id:expr, $($key:expr => $value:expr),+ $(,)?) => {
        {
            let mut args = fluent::FluentArgs::new();
            $(
                let value_str = $value.to_string();
                if let Some(num_val) = $crate::locale::exact_fluent_integer(&value_str) {
                    args.set($key, num_val);
                } else if $crate::locale::is_integer_literal(&value_str) {
                    // An integer Fluent cannot hold exactly. Its number type is
                    // f64-backed, so setting it as a number would round it; keep
                    // the exact decimal string instead.
                    args.set($key, value_str);
                } else if let Ok(float_val) = value_str.parse::<f64>() {
                    args.set($key, float_val);
                } else {
                    // Keep as string if not a number
                    args.set($key, value_str);
                }
            )+
            $crate::locale::get_message_with_args($id, args)
        }
    };
}

// Re-export the macros for easier access
pub use translate;
pub use translate_text;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_locales_follow_build_lang() {
        // Run with LANG=C, fr_FR.UTF-8, then C in the same target directory to catch stale output.
        let lang = option_env!("LANG").unwrap_or_default();
        let french = matches!(lang.split('.').next(), Some("fr_FR" | "fr-FR"));
        assert!(get_embedded_locale("uucore/en-US.ftl").is_some());
        assert_eq!(
            get_embedded_locale("uucore/fr-FR.ftl").is_some(),
            cfg!(target_os = "wasi") || french
        );
    }

    #[test]
    fn embedded_locales_are_escaped_not_raw() {
        // `.ftl` content is untrusted: translations sync into the tree from a
        // public translation platform. A raw string ends at `"#`, so content
        // holding that pair would close the literal and be compiled as Rust.
        let generated = include_str!(concat!(env!("OUT_DIR"), "/embedded_locales.rs"));
        assert!(
            !generated.contains("Some(r\""),
            "locale table uses a raw string; content containing `\"#` becomes code"
        );
    }
    use std::fs;
    use std::path::PathBuf;
    use tempfile::TempDir;

    #[test]
    fn integers_beyond_f64_precision_stay_exact() {
        // Fluent's number type is f64-backed, so values past 2^53 must travel
        // as strings to survive intact.
        assert_eq!(exact_fluent_integer("3"), Some(3));
        assert_eq!(exact_fluent_integer("-3"), Some(-3));
        assert_eq!(exact_fluent_integer("9007199254740992"), Some(1 << 53));
        assert_eq!(exact_fluent_integer("9007199254740993"), None);
        assert_eq!(exact_fluent_integer("-9007199254740993"), None);
        assert_eq!(exact_fluent_integer("18446744073709551615"), None);
        assert_eq!(exact_fluent_integer("1.5"), None);

        assert!(is_integer_literal("18446744073709551615"));
        assert!(is_integer_literal("-7"));
        assert!(is_integer_literal("+7"));
        assert!(!is_integer_literal("1.5"));
        assert!(!is_integer_literal(""));
        assert!(!is_integer_literal("-"));
        assert!(!is_integer_literal("12a"));
    }

    /// Test-specific helper function to create a bundle from test directory only
    #[cfg(test)]
    fn create_test_bundle(
        locale: &LanguageIdentifier,
        test_locales_dir: &Path,
    ) -> Result<FluentBundle<&'static FluentResource>, LocalizationError> {
        let mut bundle: FluentBundle<&'static FluentResource> =
            FluentBundle::new(vec![locale.clone()]);
        bundle.set_use_isolating(false);

        // Only load from the test directory - no common strings or utility-specific paths
        let locale_path = test_locales_dir.join(format!("{locale}.ftl"));
        if let Ok(ftl_content) = fs::read_to_string(&locale_path) {
            let resource = parse_fluent_resource(&ftl_content, &UUCORE_FLUENT)?;
            bundle.add_resource_overriding(resource);
            return Ok(bundle);
        }

        Err(LocalizationError::LocalesDirNotFound(format!(
            "No localization strings found for {locale} in {}",
            test_locales_dir.quote()
        )))
    }

    /// Test-specific initialization function for test directories
    #[cfg(test)]
    fn init_test_localization(
        locale: &LanguageIdentifier,
        test_locales_dir: &Path,
    ) -> Result<(), LocalizationError> {
        let default_locale = LanguageIdentifier::from_str(DEFAULT_LOCALE)
            .expect("Default locale should always be valid");

        // Create English bundle from test directory
        let english_bundle = create_test_bundle(&default_locale, test_locales_dir)?;

        let loc = if locale == &default_locale {
            // If requesting English, just use English as primary
            Localizer::new(english_bundle)
        } else {
            // Try to load the requested locale from test directory
            if let Ok(primary_bundle) = create_test_bundle(locale, test_locales_dir) {
                // Successfully loaded requested locale, load English as fallback
                Localizer::new(primary_bundle).with_fallback(english_bundle)
            } else {
                // Failed to load requested locale, just use English as primary
                Localizer::new(english_bundle)
            }
        };

        set_localizer(loc);
        Ok(())
    }

    /// Helper function to create a temporary directory with test locale files
    fn create_test_locales_dir() -> TempDir {
        let temp_dir = TempDir::new().expect("Failed to create temp directory");

        // Create en-US.ftl
        let en_content = r"
greeting = Hello, world!
welcome = Welcome, { $name }!
count-items = You have { $count ->
    [one] { $count } item
   *[other] { $count } items
}
missing-in-other = This message only exists in English
";

        // Create fr-FR.ftl
        let fr_content = r"
greeting = Bonjour, le monde!
welcome = Bienvenue, { $name }!
count-items = Vous avez { $count ->
    [one] { $count } élément
   *[other] { $count } éléments
}
";

        // Create ja-JP.ftl (Japanese)
        let ja_content = r"
greeting = こんにちは、世界！
welcome = ようこそ、{ $name }さん！
count-items = { $count }個のアイテムがあります
";

        // Create ar-SA.ftl (Arabic - Right-to-Left)
        let ar_content = r"
greeting = أهلاً بالعالم！
welcome = أهلاً وسهلاً، { $name }！
count-items = لديك { $count ->
    [zero] لا عناصر
    [one] عنصر واحد
    [two] عنصران
    [few] { $count } عناصر
   *[other] { $count } عنصر
}
";

        // Create es-ES.ftl with invalid syntax
        let es_invalid_content = r"
greeting = Hola, mundo!
invalid-syntax = This is { $missing
";

        fs::write(temp_dir.path().join("en-US.ftl"), en_content)
            .expect("Failed to write en-US.ftl");
        fs::write(temp_dir.path().join("fr-FR.ftl"), fr_content)
            .expect("Failed to write fr-FR.ftl");
        fs::write(temp_dir.path().join("ja-JP.ftl"), ja_content)
            .expect("Failed to write ja-JP.ftl");
        fs::write(temp_dir.path().join("ar-SA.ftl"), ar_content)
            .expect("Failed to write ar-SA.ftl");
        fs::write(temp_dir.path().join("es-ES.ftl"), es_invalid_content)
            .expect("Failed to write es-ES.ftl");

        temp_dir
    }

    #[test]
    fn test_create_bundle_success() {
        let temp_dir = create_test_locales_dir();
        let locale = LanguageIdentifier::from_str("en-US").unwrap();

        let result = create_test_bundle(&locale, temp_dir.path());
        assert!(result.is_ok());

        let bundle = result.unwrap();
        assert!(bundle.get_message("greeting").is_some());
    }

    #[test]
    fn test_create_bundle_file_not_found() {
        let temp_dir = TempDir::new().unwrap();
        let locale = LanguageIdentifier::from_str("de-DE").unwrap();

        let result = create_test_bundle(&locale, temp_dir.path());
        assert!(result.is_err());

        if let Err(LocalizationError::LocalesDirNotFound(_)) = result {
            // Expected - no localization strings found
        } else {
            panic!("Expected LocalesDirNotFound error");
        }
    }

    #[test]
    fn test_create_bundle_invalid_syntax() {
        let temp_dir = create_test_locales_dir();
        let locale = LanguageIdentifier::from_str("es-ES").unwrap();

        let result = create_test_bundle(&locale, temp_dir.path());

        // The result should be an error due to invalid syntax
        match result {
            Err(LocalizationError::ParseResource {
                error: _parser_err,
                snippet: _,
            }) => {
                // Expected ParseResource variant - test passes
            }
            Ok(_) => {
                panic!("Expected ParseResource error, but bundle was created successfully");
            }
            Err(other) => {
                panic!("Expected ParseResource error, but got: {other:?}");
            }
        }
    }

    /// Regression test: fallback bundle is correctly constructed on missing
    /// utility-specific locales.
    ///
    /// Before the fix, `create_bundle` returned `Ok` whenever common uucore
    /// strings were loaded — even if the utility-specific locale file was
    /// missing.  This prevented `init_localization` from falling back to
    /// embedded locales, so utility-specific message keys (e.g.
    /// `wc-error-failed-to-print-result`) were returned verbatim instead of
    /// being translated.
    ///
    /// After the fix, `create_bundle` requires the utility locale file to
    /// have been loaded (`util_loaded`) and returns `Err` otherwise, allowing
    /// the embedded-locale fallback path to kick in.
    ///
    /// <https://github.com/uutils/coreutils/issues/11854>
    #[test]
    fn test_create_bundle_returns_err_when_util_locale_missing() {
        // Build a temporary directory structure that mimics the repo layout
        // so `find_uucore_locales_dir` can walk up and find common strings:
        //
        //   <temp>/uu/fake_util/locales/    <- locales_dir passed to create_bundle
        //   <temp>/uucore/locales/en-US.ftl <- common strings (common-error)
        let temp_dir = TempDir::new().expect("Failed to create temp directory");
        let temp_root = temp_dir.path();

        fs::create_dir_all(temp_root.join("uu").join("fake_util").join("locales"))
            .expect("Failed to create fake util locales dir");
        fs::create_dir_all(temp_root.join("uucore").join("locales"))
            .expect("Failed to create fake uucore locales dir");

        fs::write(
            temp_root.join("uucore").join("locales").join("en-US.ftl"),
            "common-error = error\n",
        )
        .expect("Failed to write en-US.ftl");

        let locales_dir = temp_root.join("uu").join("fake_util").join("locales");
        let locale = LanguageIdentifier::from_str(DEFAULT_LOCALE).unwrap();

        // "fake_util" doesn't exist under src/uu/, so get_locales_dir fails
        // and no utility-specific strings are loaded.  Common strings ARE
        // loaded from the temp uucore locales dir above.
        let result = create_bundle(&locale, &locales_dir, "fake_util");

        assert!(
            result.is_err(),
            "create_bundle should return Err when the utility locale file is missing, \
             even if common strings were loaded"
        );

        match result {
            Err(LocalizationError::LocalesDirNotFound(msg)) => {
                assert!(
                    msg.contains("fake_util"),
                    "error message should mention the utility name, got: {msg}"
                );
            }
            Err(other) => panic!("Expected LocalesDirNotFound error, got: {other:?}"),
            Ok(_) => panic!("Expected error, but create_bundle returned Ok"),
        }
    }

    /// The common strings also have to be found next to an installed binary,
    /// where there is no source tree to walk up and the uucore directory sits
    /// beside the one of the utility.
    #[test]
    fn test_find_uucore_locales_dir_installed_layout() {
        //   <temp>/share/locales/fake_util/ <- locales directory of the utility
        //   <temp>/share/locales/uucore/    <- common strings
        let temp_dir = TempDir::new().expect("Failed to create temp directory");
        let locales = temp_dir.path().join("share").join("locales");
        let util_dir = locales.join("fake_util");
        let uucore_dir = locales.join("uucore");

        fs::create_dir_all(&util_dir).expect("Failed to create fake util locales dir");
        assert_eq!(find_uucore_locales_dir(&util_dir), None);

        fs::create_dir_all(&uucore_dir).expect("Failed to create fake uucore locales dir");
        assert_eq!(
            find_uucore_locales_dir(&util_dir),
            Some(uucore_dir.canonicalize().unwrap())
        );
    }

    #[test]
    fn test_localizer_format_primary_bundle() {
        let temp_dir = create_test_locales_dir();
        let en_bundle: FluentBundle<&'static FluentResource> = create_test_bundle(
            &LanguageIdentifier::from_str("en-US").unwrap(),
            temp_dir.path(),
        )
        .unwrap();

        let localizer = Localizer::new(en_bundle);
        let result = localizer.format("greeting", None);
        assert_eq!(result, "Hello, world!");
    }

    #[test]
    fn test_localizer_format_with_args() {
        use fluent::FluentArgs;
        let temp_dir = create_test_locales_dir();
        let en_bundle = create_test_bundle(
            &LanguageIdentifier::from_str("en-US").unwrap(),
            temp_dir.path(),
        )
        .unwrap();

        let localizer = Localizer::new(en_bundle);
        let mut args = FluentArgs::new();
        args.set("name", "Alice");

        let result = localizer.format("welcome", Some(&args));
        assert_eq!(result, "Welcome, Alice!");
    }

    #[test]
    fn test_localizer_fallback_to_english() {
        let temp_dir = create_test_locales_dir();
        let fr_bundle = create_test_bundle(
            &LanguageIdentifier::from_str("fr-FR").unwrap(),
            temp_dir.path(),
        )
        .unwrap();
        let en_bundle = create_test_bundle(
            &LanguageIdentifier::from_str("en-US").unwrap(),
            temp_dir.path(),
        )
        .unwrap();

        let localizer = Localizer::new(fr_bundle).with_fallback(en_bundle);

        // This message exists in French
        let result1 = localizer.format("greeting", None);
        assert_eq!(result1, "Bonjour, le monde!");

        // This message only exists in English, should fallback
        let result2 = localizer.format("missing-in-other", None);
        assert_eq!(result2, "This message only exists in English");
    }

    #[test]
    fn test_localizer_format_message_not_found() {
        let temp_dir = create_test_locales_dir();
        let en_bundle = create_test_bundle(
            &LanguageIdentifier::from_str("en-US").unwrap(),
            temp_dir.path(),
        )
        .unwrap();

        let localizer = Localizer::new(en_bundle);
        let result = localizer.format("nonexistent-message", None);
        assert_eq!(result, "nonexistent-message");
    }

    #[test]
    fn test_init_localization_english_only() {
        // Run in a separate thread to avoid conflicts with other tests
        std::thread::spawn(|| {
            let temp_dir = create_test_locales_dir();
            let locale = LanguageIdentifier::from_str("en-US").unwrap();

            let result = init_test_localization(&locale, temp_dir.path());
            assert!(result.is_ok());

            // Test that we can get messages
            let message = get_message("greeting");
            assert_eq!(message, "Hello, world!");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_init_localization_with_fallback() {
        std::thread::spawn(|| {
            let temp_dir = create_test_locales_dir();
            let locale = LanguageIdentifier::from_str("fr-FR").unwrap();

            let result = init_test_localization(&locale, temp_dir.path());
            assert!(result.is_ok());

            // Test French message
            let message1 = get_message("greeting");
            assert_eq!(message1, "Bonjour, le monde!");

            // Test fallback to English
            let message2 = get_message("missing-in-other");
            assert_eq!(message2, "This message only exists in English");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_init_localization_invalid_locale_falls_back_to_english() {
        std::thread::spawn(|| {
            let temp_dir = create_test_locales_dir();
            let locale = LanguageIdentifier::from_str("de-DE").unwrap(); // No German file

            let result = init_test_localization(&locale, temp_dir.path());
            assert!(result.is_ok());

            // Should use English as primary since German failed to load
            let message = get_message("greeting");
            assert_eq!(message, "Hello, world!");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_init_localization_twice_replaces_localizer() {
        std::thread::spawn(|| {
            let temp_dir = create_test_locales_dir();
            let en_us = LanguageIdentifier::from_str("en-US").unwrap();
            let fr_fr = LanguageIdentifier::from_str("fr-FR").unwrap();

            init_test_localization(&en_us, temp_dir.path()).unwrap();
            assert_eq!(get_message("greeting"), "Hello, world!");

            init_test_localization(&fr_fr, temp_dir.path()).unwrap();
            assert_eq!(get_message("greeting"), "Bonjour, le monde!");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_get_message() {
        std::thread::spawn(|| {
            let temp_dir = create_test_locales_dir();
            let locale = LanguageIdentifier::from_str("fr-FR").unwrap();

            init_test_localization(&locale, temp_dir.path()).unwrap();

            let message = get_message("greeting");
            assert_eq!(message, "Bonjour, le monde!");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_get_message_with_args() {
        use fluent::FluentArgs;
        std::thread::spawn(|| {
            let temp_dir = create_test_locales_dir();
            let locale = LanguageIdentifier::from_str("en-US").unwrap();

            init_test_localization(&locale, temp_dir.path()).unwrap();

            let mut args = FluentArgs::new();
            args.set("name".to_string(), "Bob".to_string());

            let message = get_message_with_args("welcome", args);
            assert_eq!(message, "Welcome, Bob!");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_get_message_with_args_pluralization() {
        use fluent::FluentArgs;
        std::thread::spawn(|| {
            let temp_dir = create_test_locales_dir();
            let locale = LanguageIdentifier::from_str("en-US").unwrap();

            init_test_localization(&locale, temp_dir.path()).unwrap();

            // Test singular
            let mut args1 = FluentArgs::new();
            args1.set("count", 1);
            let message1 = get_message_with_args("count-items", args1);
            assert_eq!(message1, "You have 1 item");

            // Test plural
            let mut args2 = FluentArgs::new();
            args2.set("count", 5);
            let message2 = get_message_with_args("count-items", args2);
            assert_eq!(message2, "You have 5 items");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_thread_local_isolation() {
        use std::thread;

        let temp_dir = create_test_locales_dir();

        // Initialize in main thread with French
        let temp_path_main = temp_dir.path().to_path_buf();
        let main_handle = thread::spawn(move || {
            let locale = LanguageIdentifier::from_str("fr-FR").unwrap();
            init_test_localization(&locale, &temp_path_main).unwrap();
            let main_message = get_message("greeting");
            assert_eq!(main_message, "Bonjour, le monde!");
        });
        main_handle.join().unwrap();

        // Test in a different thread - should not be initialized
        let temp_path = temp_dir.path().to_path_buf();
        let handle = thread::spawn(move || {
            // This thread should have its own uninitialized LOCALIZER
            let thread_message = get_message("greeting");
            assert_eq!(thread_message, "greeting"); // Returns ID since not initialized

            // Initialize in this thread with English
            let en_locale = LanguageIdentifier::from_str("en-US").unwrap();
            init_test_localization(&en_locale, &temp_path).unwrap();
            let thread_message_after_init = get_message("greeting");
            assert_eq!(thread_message_after_init, "Hello, world!");
        });

        handle.join().unwrap();

        // Test another thread to verify French doesn't persist across threads
        let final_handle = thread::spawn(move || {
            // Should be uninitialized again
            let final_message = get_message("greeting");
            assert_eq!(final_message, "greeting");
        });
        final_handle.join().unwrap();
    }

    #[test]
    fn test_japanese_localization() {
        use fluent::FluentArgs;
        std::thread::spawn(|| {
            let temp_dir = create_test_locales_dir();
            let locale = LanguageIdentifier::from_str("ja-JP").unwrap();

            let result = init_test_localization(&locale, temp_dir.path());
            assert!(result.is_ok());

            // Test Japanese greeting
            let message = get_message("greeting");
            assert_eq!(message, "こんにちは、世界！");

            // Test Japanese with arguments
            let mut args = FluentArgs::new();
            args.set("name".to_string(), "田中".to_string());
            let welcome = get_message_with_args("welcome", args);
            assert_eq!(welcome, "ようこそ、田中さん！");

            // Test Japanese count (no pluralization)
            let mut count_args = FluentArgs::new();
            count_args.set("count".to_string(), "5".to_string());
            let count_message = get_message_with_args("count-items", count_args);
            assert_eq!(count_message, "5個のアイテムがあります");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_arabic_localization() {
        use fluent::FluentArgs;
        std::thread::spawn(|| {
            let temp_dir = create_test_locales_dir();
            let locale = LanguageIdentifier::from_str("ar-SA").unwrap();

            let result = init_test_localization(&locale, temp_dir.path());
            assert!(result.is_ok());

            // Test Arabic greeting (RTL text)
            let message = get_message("greeting");
            assert_eq!(message, "أهلاً بالعالم！");

            // Test Arabic with arguments
            let mut args = FluentArgs::new();
            args.set("name", "أحمد".to_string());
            let welcome = get_message_with_args("welcome", args);
            assert_eq!(welcome, "أهلاً وسهلاً، أحمد！");

            // Test Arabic pluralization (zero case)
            let mut args_zero = FluentArgs::new();
            args_zero.set("count", 0);
            let message_zero = get_message_with_args("count-items", args_zero);
            assert_eq!(message_zero, "لديك لا عناصر");

            // Test Arabic pluralization (one case)
            let mut args_one = FluentArgs::new();
            args_one.set("count", 1);
            let message_one = get_message_with_args("count-items", args_one);
            assert_eq!(message_one, "لديك عنصر واحد");

            // Test Arabic pluralization (two case)
            let mut args_two = FluentArgs::new();
            args_two.set("count", 2);
            let message_two = get_message_with_args("count-items", args_two);
            assert_eq!(message_two, "لديك عنصران");

            // Test Arabic pluralization (few case - 3-10)
            let mut args_few = FluentArgs::new();
            args_few.set("count", 5);
            let message_few = get_message_with_args("count-items", args_few);
            assert_eq!(message_few, "لديك 5 عناصر");

            // Test Arabic pluralization (other case - 11+)
            let mut args_many = FluentArgs::new();
            args_many.set("count", 15);
            let message_many = get_message_with_args("count-items", args_many);
            assert_eq!(message_many, "لديك 15 عنصر");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_arabic_localization_with_macro() {
        std::thread::spawn(|| {
            let temp_dir = create_test_locales_dir();
            let locale = LanguageIdentifier::from_str("ar-SA").unwrap();

            let result = init_test_localization(&locale, temp_dir.path());
            assert!(result.is_ok());

            // Test Arabic greeting (RTL text)
            let message = translate!("greeting");
            assert_eq!(message, "أهلاً بالعالم！");

            // Test Arabic with arguments
            let welcome = translate!("welcome", "name" => "أحمد");
            assert_eq!(welcome, "أهلاً وسهلاً، أحمد！");

            // Test Arabic pluralization (zero case)
            let message_zero = translate!("count-items", "count" => 0);
            assert_eq!(message_zero, "لديك لا عناصر");

            // Test Arabic pluralization (one case)
            let message_one = translate!("count-items", "count" => 1);
            assert_eq!(message_one, "لديك عنصر واحد");

            // Test Arabic pluralization (two case)
            let message_two = translate!("count-items", "count" => 2);
            assert_eq!(message_two, "لديك عنصران");

            // Test Arabic pluralization (few case - 3-10)
            let message_few = translate!("count-items", "count" => 5);
            assert_eq!(message_few, "لديك 5 عناصر");

            // Test Arabic pluralization (other case - 11+)
            let message_many = translate!("count-items", "count" => 15);
            assert_eq!(message_many, "لديك 15 عنصر");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_mixed_script_fallback() {
        std::thread::spawn(|| {
            let temp_dir = create_test_locales_dir();
            let locale = LanguageIdentifier::from_str("ar-SA").unwrap();

            let result = init_test_localization(&locale, temp_dir.path());
            assert!(result.is_ok());

            // Test Arabic message exists
            let arabic_message = get_message("greeting");
            assert_eq!(arabic_message, "أهلاً بالعالم！");

            // Test fallback to English for missing message
            let fallback_message = get_message("missing-in-other");
            assert_eq!(fallback_message, "This message only exists in English");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_unicode_directional_isolation_disabled() {
        use fluent::FluentArgs;
        std::thread::spawn(|| {
            let temp_dir = create_test_locales_dir();
            let locale = LanguageIdentifier::from_str("ar-SA").unwrap();

            init_test_localization(&locale, temp_dir.path()).unwrap();

            // Test that Latin script names are NOT isolated in RTL context
            // since we disabled Unicode directional isolation
            let mut args = FluentArgs::new();
            args.set("name".to_string(), "John Smith".to_string());
            let message = get_message_with_args("welcome", args);

            // The Latin name should NOT be wrapped in directional isolate characters
            assert!(!message.contains("\u{2068}John Smith\u{2069}"));
            assert_eq!(message, "أهلاً وسهلاً، John Smith！");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_parse_resource_error_includes_snippet() {
        let temp_dir = create_test_locales_dir();
        let locale = LanguageIdentifier::from_str("es-ES").unwrap();

        let result = create_test_bundle(&locale, temp_dir.path());
        assert!(result.is_err());

        if let Err(LocalizationError::ParseResource {
            error: _err,
            snippet,
        }) = result
        {
            // The snippet should contain exactly the invalid text from es-ES.ftl
            assert!(
                snippet.contains("This is { $missing"),
                "snippet was `{snippet}` but did not include the invalid text"
            );
        } else {
            panic!("Expected LocalizationError::ParseResource with snippet");
        }
    }

    const PARSER_ERROR_KEYS: [&str; 5] = [
        "parser-error-unknown-option",
        "parser-error-ambiguous-option",
        "parser-error-missing-value",
        "parser-error-unexpected-value",
        "parser-error-invalid-value",
    ];

    fn parser_error_source(locale: &LanguageIdentifier) -> Option<String> {
        match locale.to_string().as_str() {
            "en-US" => Some(include_str!("../../../locales/parser/en-US.ftl").to_owned()),
            "fr-FR" => Some(include_str!("../../../locales/parser/fr-FR.ftl").to_owned()),
            _ => None,
        }
    }

    fn parser_error_args(french: bool) -> FluentArgs<'static> {
        let mut args = FluentArgs::new();
        args.set("option", "'--sample'");
        args.set("candidates", "'--sample-one', '--sample-two'");
        args.set("value", "'wrong'");
        args.set("error_word", if french { "erreur" } else { "error" });
        args
    }

    fn parser_error_expected(french: bool) -> [&'static str; 5] {
        if french {
            [
                "option non reconnue '--sample'",
                "l'option '--sample' est ambiguë ; possibilités : '--sample-one', '--sample-two'",
                "l'option '--sample' nécessite un argument",
                "l'option '--sample' ne permet pas d'argument",
                "erreur : valeur invalide 'wrong' pour '--sample'",
            ]
        } else {
            [
                "unrecognized option '--sample'",
                "option '--sample' is ambiguous; possibilities: '--sample-one', '--sample-two'",
                "option '--sample' requires an argument",
                "option '--sample' doesn't allow an argument",
                "error: invalid value 'wrong' for '--sample'",
            ]
        }
    }

    #[test]
    fn parser_error_resources_are_deferred() {
        for (locale, common, errors) in [
            (
                "en-US",
                include_str!("../../../locales/en-US.ftl"),
                include_str!("../../../locales/errors/en-US.ftl"),
            ),
            (
                "fr-FR",
                include_str!("../../../locales/fr-FR.ftl"),
                include_str!("../../../locales/errors/fr-FR.ftl"),
            ),
        ] {
            let locale = LanguageIdentifier::from_str(locale).unwrap();
            let parser = parser_error_source(&locale).unwrap();
            let mut resources = vec![("source", common, errors, parser.as_str())];
            if let Some(common) = get_embedded_locale(&format!("uucore/{locale}.ftl")) {
                let errors = get_embedded_locale(&format!("uucore-errors/{locale}.ftl")).unwrap();
                let parser = get_embedded_locale(&format!("uucore-parser/{locale}.ftl")).unwrap();
                resources.push(("embedded", common, errors, parser));
            } else {
                assert_eq!(locale.to_string(), "fr-FR", "English must be embedded");
                assert!(
                    !option_env!("LANG").is_some_and(|lang| {
                        lang.split('.')
                            .next()
                            .is_some_and(|locale| ["fr_FR", "fr-FR"].contains(&locale))
                    }),
                    "French build must embed its common and error resources"
                );
            }
            for (source, common, errors, parser) in resources {
                for (component, content) in [("common", common), ("errors", errors)] {
                    let resource = parse_fluent_resource_owned(content).unwrap();
                    let mut bundle = FluentBundle::new(vec![locale.clone()]);
                    bundle.add_resource(resource).unwrap();
                    for key in PARSER_ERROR_KEYS {
                        assert!(
                            !bundle.has_message(key),
                            "{locale} {source} {component} contains {key}"
                        );
                    }
                }
                let resource = parse_fluent_resource_owned(parser).unwrap();
                let mut bundle = FluentBundle::new(vec![locale.clone()]);
                bundle.add_resource(resource).unwrap();
                for key in PARSER_ERROR_KEYS {
                    assert!(
                        bundle.has_message(key),
                        "{locale} {source} lazy resource is missing {key}"
                    );
                }
            }
        }
    }

    #[test]
    fn parser_error_lazy_resources_translate_and_fall_back() {
        for embedded in [false, true] {
            for locale in ["en-US", "fr-FR", "de-DE"] {
                let locale = LanguageIdentifier::from_str(locale).unwrap();
                let french = locale == "fr-FR"
                    && (!embedded || get_embedded_locale("uucore-parser/fr-FR.ftl").is_some());
                let bundle = build_errors_bundle_with(&[locale], |locale| {
                    if embedded {
                        get_embedded_locale(&format!("uucore-parser/{locale}.ftl"))
                            .map(str::to_owned)
                    } else {
                        parser_error_source(locale)
                    }
                })
                .unwrap();
                let args = parser_error_args(french);
                for (key, expected) in PARSER_ERROR_KEYS
                    .into_iter()
                    .zip(parser_error_expected(french))
                {
                    let message = bundle.get_message(key).unwrap().value().unwrap();
                    let mut errors = Vec::new();
                    assert_eq!(
                        bundle.format_pattern(message, Some(&args), &mut errors),
                        expected
                    );
                    assert!(errors.is_empty());
                }
            }
        }
    }

    #[cfg(not(target_os = "wasi"))]
    #[test]
    fn parser_error_lookup_initializes_only_its_bundle() {
        // A fresh thread gives each requested locale its own empty lazy cache.
        for (locale, ordinary_error_first) in ["en-US", "fr-FR", "de-DE"]
            .into_iter()
            .flat_map(|locale| [false, true].map(|first| (locale, first)))
        {
            std::thread::spawn(move || {
                let locale = LanguageIdentifier::from_str(locale).unwrap();
                let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("locales");
                let english = LanguageIdentifier::from_str(DEFAULT_LOCALE).unwrap();
                let primary = create_test_bundle(&locale, &directory)
                    .unwrap_or_else(|_| FluentBundle::new(vec![locale.clone()]));
                let fallback = create_test_bundle(&english, &directory).unwrap();
                let localizer = Localizer::new(primary).with_fallback(fallback);
                let french = locale == "fr-FR";
                let args = parser_error_args(french);
                ERRORS_BUNDLE.with_borrow(|cell| assert!(cell.get().is_none()));
                PARSER_ERRORS_BUNDLE.with_borrow(|cell| assert!(cell.get().is_none()));
                assert_eq!(
                    localizer.format("common-error", None),
                    if french { "erreur" } else { "error" }
                );
                ERRORS_BUNDLE.with_borrow(|cell| assert!(cell.get().is_none()));
                if ordinary_error_first {
                    assert_ne!(
                        localizer.format("format-error-invalid-argument", None),
                        "format-error-invalid-argument"
                    );
                    ERRORS_BUNDLE.with_borrow(|cell| assert!(cell.get().is_some()));
                }
                PARSER_ERRORS_BUNDLE.with_borrow(|cell| assert!(cell.get().is_none()));
                for (key, expected) in PARSER_ERROR_KEYS
                    .into_iter()
                    .zip(parser_error_expected(french))
                {
                    assert_eq!(localizer.format(key, Some(&args)), expected);
                }
                PARSER_ERRORS_BUNDLE.with_borrow(|cell| assert!(cell.get().is_some()));
                ERRORS_BUNDLE.with_borrow(|cell| {
                    assert_eq!(cell.get().is_some(), ordinary_error_first);
                });
            })
            .join()
            .unwrap();
        }
    }

    #[test]
    fn test_lazy_error_resources_follow_runtime_locale() {
        fn resource_for(locale: &LanguageIdentifier) -> Option<String> {
            match locale.to_string().as_str() {
                "en-US" => Some(include_str!("../../../locales/errors/en-US.ftl").to_string()),
                "fr-FR" => Some(include_str!("../../../locales/errors/fr-FR.ftl").to_string()),
                _ => None,
            }
        }

        fn message_for(locale: &str, id: &str) -> String {
            let locale = LanguageIdentifier::from_str(locale).unwrap();
            let bundle = build_errors_bundle_with(&[locale], resource_for).unwrap();
            let message = bundle
                .get_message(id)
                .and_then(|message| message.value())
                .unwrap();
            let mut errors = Vec::new();
            bundle
                .format_pattern(message, None, &mut errors)
                .to_string()
        }

        assert_eq!(
            message_for("en-US", "size-diag-label-invalid-suffix"),
            "not a known unit"
        );
        assert_eq!(
            message_for("fr-FR", "size-diag-label-invalid-suffix"),
            "unité inconnue"
        );
        assert_eq!(
            message_for("en-US", "checksum-error-need-algorithm-to-hash"),
            "Needs an algorithm to hash with.\nUse --help for more information."
        );
        assert_eq!(
            message_for("fr-FR", "checksum-error-need-algorithm-to-hash"),
            "Un algorithme de hachage est nécessaire.\nUtilisez --help pour plus d'informations."
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn test_uucore_locale_directory_in_development() {
        assert_eq!(
            get_locales_dir("uucore").unwrap(),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("locales")
        );
    }

    #[test]
    fn test_localization_error_from_io_error() {
        let io_error = std::io::Error::new(std::io::ErrorKind::NotFound, "File not found");
        let loc_error = LocalizationError::from(io_error);

        match loc_error {
            LocalizationError::Io { source: _, path } => {
                assert_eq!(path, PathBuf::from("<unknown>"));
            }
            _ => panic!("Expected IO error variant"),
        }
    }

    #[test]
    fn test_localization_error_uerror_impl() {
        let error = LocalizationError::Bundle("some error".to_string());
        assert_eq!(error.code(), 1);
    }

    #[test]
    fn test_get_message_not_initialized() {
        std::thread::spawn(|| {
            let message = get_message("greeting");
            assert_eq!(message, "greeting"); // Should return the ID itself
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_default_message_lookup_matches_embedded_resources() {
        for key in ["uucore/en-US.ftl", "uucore-errors/en-US.ftl"] {
            let content = get_embedded_locale(key).unwrap();
            let resource = FluentResource::try_new(content.to_string()).unwrap();
            for entry in resource.entries() {
                if let fluent_syntax::ast::Entry::Message(message) = entry
                    && message.value.is_some()
                {
                    assert!(embedded_uucore_message_exists(message.id.name));
                }
            }
        }
        for id in [
            "",
            "common",
            "common-error-extra",
            "common-error ",
            "ls-about",
        ] {
            assert!(
                !embedded_uucore_message_exists(id),
                "unexpected message: {id}"
            );
        }
    }

    #[test]
    fn test_unknown_messages_do_not_initialize_default_resources() {
        std::thread::spawn(|| {
            for id in ["ls-about", "cat-usage", "nonexistent-message"] {
                assert_eq!(get_message(id), id);
            }
            LOCALIZER.with_borrow(|slot| assert!(slot.is_none()));
            ERRORS_BUNDLE.with_borrow(|cell| assert!(cell.get().is_none()));

            assert_eq!(get_message("common-error"), "error");
            assert_eq!(get_message("ls-about"), "ls-about");
            ERRORS_BUNDLE.with_borrow(|cell| assert!(cell.get().is_none()));

            setup_localization("ls").unwrap();
            assert_ne!(get_message("ls-about"), "ls-about");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_uucore_strings_survive_a_missing_localizer() {
        // A library consumer never calls `setup_localization`; it still reads text.
        std::thread::spawn(|| {
            let mut args = FluentArgs::new();
            args.set("operator", "x");
            assert_eq!(
                get_message_with_args("mode-error-invalid-operator", args),
                "invalid operator (expected +, -, or =, but found x)"
            );

            // The strings only an error path asks for are found too
            let mut args = FluentArgs::new();
            args.set("spec", "q");
            assert_eq!(
                get_message_with_args("format-error-invalid-spec", args),
                "%q: invalid conversion specification"
            );

            // A utility's own string still needs the utility name
            assert_eq!(get_message("ls-about"), "ls-about");
        })
        .join()
        .unwrap();
    }

    #[cfg(debug_assertions)]
    #[test]
    fn test_setup_replaces_default_error_locale() {
        std::thread::spawn(|| {
            assert_eq!(
                get_message("format-error-wrong-spec-type"),
                "wrong % directive type was given"
            );
            assert_eq!(
                get_message_with_args(PARSER_ERROR_KEYS[0], parser_error_args(false)),
                parser_error_expected(false)[0]
            );
            let temp_dir = create_test_locales_dir();
            let locale = LanguageIdentifier::from_str("fr-FR").unwrap();
            init_test_localization(&locale, temp_dir.path()).unwrap();
            assert_eq!(
                get_message("format-error-wrong-spec-type"),
                "type de directive % incorrect"
            );
            assert_eq!(
                get_message_with_args(PARSER_ERROR_KEYS[0], parser_error_args(true)),
                parser_error_expected(true)[0]
            );
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_detect_system_locale_from_lang_env() {
        // Test locale parsing logic directly instead of relying on environment variables
        // which can have race conditions in multi-threaded test environments

        // Test parsing logic with UTF-8 encoding
        let locale_with_encoding = "fr-FR.UTF-8";
        let parsed = locale_with_encoding.split('.').next().unwrap();
        let lang_id = LanguageIdentifier::from_str(parsed).unwrap();
        assert_eq!(lang_id.to_string(), "fr-FR");

        // Test parsing logic without encoding
        let locale_without_encoding = "es-ES";
        let lang_id = LanguageIdentifier::from_str(locale_without_encoding).unwrap();
        assert_eq!(lang_id.to_string(), "es-ES");

        // Test that DEFAULT_LOCALE is valid
        let default_lang_id = LanguageIdentifier::from_str(DEFAULT_LOCALE).unwrap();
        assert_eq!(default_lang_id.to_string(), "en-US");
    }

    #[test]
    fn test_detect_system_locale_no_lang_env() {
        temp_env::with_var_unset("LANG", || {
            let result = detect_system_locale();
            assert!(result.is_ok());
            assert_eq!(result.unwrap().to_string(), "en-US");
        });
    }

    #[test]
    fn test_setup_localization_success() {
        std::thread::spawn(|| {
            // Use English since we have embedded resources for "test"
            temp_env::with_var("LANG", Some("en-US.UTF-8"), || {
                let result = setup_localization("test");
                assert!(result.is_ok());
            });

            // Test that we can get messages (should use embedded English for "test" utility)
            let message = get_message("test-about");
            // Since we're using embedded resources, we should get the expected message
            assert!(!message.is_empty());
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_setup_localization_falls_back_to_english() {
        std::thread::spawn(|| {
            // German file doesn't exist, should fallback
            temp_env::with_var("LANG", Some("de-DE.UTF-8"), || {
                let result = setup_localization("test");
                assert!(result.is_ok());
            });

            // Should fall back to English embedded resources
            let message = get_message("test-about");
            assert!(!message.is_empty()); // Should get something, not just the key
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_setup_localization_fallback_to_embedded() {
        std::thread::spawn(|| {
            // Test with a utility name that has embedded locales
            // This should fall back to embedded English when filesystem files aren't found
            let result = temp_env::with_var("LANG", Some("en-US"), || setup_localization("test"));
            if let Err(e) = &result {
                eprintln!("Setup localization failed: {e}");
            }
            assert!(result.is_ok());

            // Verify we can get messages (using embedded English)
            let message = get_message("test-about");
            assert_eq!(message, "Check file types and compare values."); // Should use embedded English
        })
        .join()
        .unwrap();
    }

    #[test]
    fn embedded_english_waits_for_first_lookup() {
        std::thread::spawn(|| {
            temp_env::with_var("LANG", Some("en-US"), || {
                setup_localization("test").unwrap();
                setup_localization("whoami").unwrap();
                LOCALIZER.with_borrow(|slot| assert!(slot.is_none()));
            });
            // Use the last selected utility even after LANG changes.
            assert_eq!(get_message("whoami-about"), "Print the current username.");
            LOCALIZER.with_borrow(|slot| assert!(slot.is_some()));
            assert_eq!(get_message("test-about"), "test-about");
            assert_eq!(get_message("common-error"), "error");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_setup_localization_second_util_on_same_thread() {
        // A process hosting several utilities (e.g. nushell) sets them up one
        // after another on the same thread
        std::thread::spawn(|| {
            temp_env::with_var("LANG", Some("en-US"), || {
                setup_localization("test").unwrap();
                assert_eq!(
                    get_message("test-about"),
                    "Check file types and compare values."
                );

                setup_localization("whoami").unwrap();
                assert_eq!(get_message("whoami-about"), "Print the current username.");
            });
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_setup_localization_keeps_util_for_name_without_strings() {
        // e.g. `dir` or a prefixed binary name passed by the help template
        std::thread::spawn(|| {
            temp_env::with_var("LANG", Some("en-US"), || {
                setup_localization("test").unwrap();
                setup_localization("no-such-util").unwrap();
            });
            assert_eq!(
                get_message("test-about"),
                "Check file types and compare values."
            );
        })
        .join()
        .unwrap();
    }

    #[test]
    fn test_bundles_reuse_cached_resources() {
        // Switching utilities rebuilds bundles; the resources must come from
        // the cache instead of being parsed and leaked again
        fn assert_cached(key: String) {
            cached_resource(key, || -> Result<FluentResource, ()> {
                panic!("resource is not cached")
            })
            .unwrap();
        }
        let en_us = LanguageIdentifier::from_str("en-US").unwrap();

        let bundle = create_english_bundle_from_embedded(&en_us, "whoami").unwrap();
        assert!(bundle.has_message("whoami-about"));
        assert_cached("embedded:whoami/en-US.ftl".to_string());

        let locales_dir = get_locales_dir("test").unwrap();
        let bundle = create_bundle(&en_us, &locales_dir, "test").unwrap();
        assert!(bundle.has_message("test-about"));
        assert_cached(locales_dir.join("en-US.ftl").to_string_lossy().into_owned());
    }

    #[test]
    fn test_error_display() {
        let io_error = LocalizationError::Io {
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "File not found"),
            path: PathBuf::from("/test/path.ftl"),
        };
        let error_string = format!("{io_error}");
        assert!(error_string.contains("I/O error loading"));
        assert!(error_string.contains("/test/path.ftl"));

        let bundle_error = LocalizationError::Bundle("Bundle creation failed".to_string());
        let bundle_string = format!("{bundle_error}");
        assert!(bundle_string.contains("Bundle error: Bundle creation failed"));
    }

    #[test]
    fn test_clap_localization_fallbacks() {
        std::thread::spawn(|| {
            // Test the scenario where localization isn't properly initialized
            // and we need fallbacks for clap error handling

            // First, test when localizer is not initialized
            // uucore ships English for the strings it owns, so these are text now
            let error_msg = get_message("common-error");
            assert_eq!(error_msg, "error");

            let tip_msg = get_message("common-tip");
            assert_eq!(tip_msg, "tip");

            // Now initialize with setup_localization
            let result = setup_localization("comm");
            if result.is_err() {
                // If setup fails (e.g., no embedded locales for comm), try with a known utility
                let _ = setup_localization("test");
            }

            // Test that common strings are available after initialization
            let error_after_init = get_message("common-error");
            // Should either be translated or return the key (but not panic)
            assert!(!error_after_init.is_empty());

            let tip_after_init = get_message("common-tip");
            assert!(!tip_after_init.is_empty());

            // Test that clap error keys work with fallbacks
            let unknown_arg_key = get_message("clap-error-unexpected-argument");
            assert!(!unknown_arg_key.is_empty());

            // Test usage key fallback
            let usage_key = get_message("common-usage");
            assert!(!usage_key.is_empty());
        })
        .join()
        .unwrap();
    }
}

#[cfg(all(test, not(debug_assertions)))]
mod fhs_tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn resolves_fhs_share_locales_layout() {
        // 1. Set up a fake installation prefix in a temp directory
        let prefix = TempDir::new().unwrap(); // e.g.  /tmp/xyz
        let bin_dir = prefix.path().join("bin"); //        /tmp/xyz/bin
        let share_dir = prefix.path().join("share").join("locales").join("cut"); // /tmp/xyz/share/locales/cut
        std::fs::create_dir_all(&share_dir).unwrap();
        std::fs::create_dir_all(&bin_dir).unwrap();

        // 2. Pretend the executable lives in <prefix>/bin
        let exe_dir = bin_dir.as_path();

        // 3. Ask the helper to resolve the locales dir
        let result = resolve_locales_dir_from_exe_dir(exe_dir, "cut")
            .expect("should find locales via FHS path");

        assert_eq!(result, share_dir);
    }
}
