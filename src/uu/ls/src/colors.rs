// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use super::PathData;
use lscolors::{Indicator, LsColors, Style};
use rustc_hash::FxHashMap;
use std::borrow::Cow;
use std::env;
use std::ffi::OsString;
use std::fs::{self, Metadata};
#[cfg(unix)]
use std::os::unix::fs::{FileTypeExt, MetadataExt};

/// ANSI CSI (Control Sequence Introducer)
const ANSI_CSI: &str = "\x1b[";
const ANSI_SGR_END: &str = "m";
const ANSI_RESET: &str = "\x1b[0m";
const ANSI_CLEAR_EOL: &str = "\x1b[K";
const EMPTY_STYLE: &str = "\x1b[m";

#[cfg(unix)]
mod mode {
    // Unix file mode bits
    pub const SETUID: u32 = 0o4000;
    pub const SETGID: u32 = 0o2000;
    pub const EXECUTABLE: u32 = 0o0111;
    pub const STICKY_OTHER_WRITABLE: u32 = 0o1002;
    pub const OTHER_WRITABLE: u32 = 0o0002;
    pub const STICKY: u32 = 0o1000;
}

enum RawIndicatorStyle {
    Empty,
    Code(Indicator),
}

struct ExtensionCode {
    suffix: String,
    value: String,
    has_del: bool,
    case_sensitive: bool,
}

/// We need this struct to be able to store the previous style.
/// This because we need to check the previous value in case we don't need
/// the reset
pub(crate) struct StyleManager<'a> {
    /// last style that is applied, if `None` that means reset is applied.
    pub(crate) current_style: Option<Style>,
    /// `true` if the initial reset is applied
    pub(crate) initial_reset_is_done: bool,
    pub(crate) colors: &'a LsColors,
    /// raw indicator codes as specified in `LS_COLORS` (if available)
    indicator_codes: FxHashMap<Indicator, String>,
    /// extension codes tracked when `LS_COLORS` contains a `^?` (DEL) escape
    extension_codes: Vec<ExtensionCode>,
    /// whether ln=target is active
    ln_color_from_target: bool,
    /// Length of the escape sequence the last `apply_*` call prepended to the
    /// name. Used by `--dired` to skip it.
    last_style_prefix_len: usize,
}

impl<'a> StyleManager<'a> {
    pub(crate) fn new(colors: &'a LsColors) -> Self {
        let (indicator_codes, extension_codes, ln_color_from_target) = parse_indicator_codes();
        Self {
            initial_reset_is_done: false,
            current_style: None,
            colors,
            indicator_codes,
            extension_codes,
            ln_color_from_target,
            last_style_prefix_len: 0,
        }
    }

    pub(crate) fn apply_style(
        &mut self,
        new_style: Option<&Style>,
        path: Option<&PathData>,
        name: OsString,
        wrap: bool,
    ) -> OsString {
        let mut style_code = String::new();
        let mut force_suffix_reset: bool = false;
        let mut applied_raw_code = false;

        if self.is_reset()
            && let Some(norm_sty) = self.get_normal_style().copied()
        {
            style_code.push_str(&self.get_style_code(&norm_sty));
        }

        if let Some(path) = path {
            // Fast-path: apply LS_COLORS raw SGR codes verbatim,
            // bypassing LsColors fallbacks so the entry from LS_COLORS
            // is honored exactly as specified.
            let raw_indicator = self.raw_indicator_style_for_path(path);
            let raw_ext = match raw_indicator {
                None | Some(RawIndicatorStyle::Code(Indicator::RegularFile)) => {
                    self.raw_extension_code_for_path(path).cloned()
                }
                _ => None,
            };
            if let Some(raw) = raw_ext {
                style_code.push_str(&self.build_raw_style_code(&raw));
                applied_raw_code = true;
                self.current_style = None;
                force_suffix_reset = true;
            } else {
                match raw_indicator {
                    Some(RawIndicatorStyle::Empty) => {
                        // An explicit empty entry (e.g. "or=") disables coloring and
                        // bypasses fallbacks, matching GNU ls behavior.
                        return self.apply_empty_style(name, wrap);
                    }
                    Some(RawIndicatorStyle::Code(indicator)) => {
                        self.append_raw_style_code_for_indicator(indicator, &mut style_code);
                        applied_raw_code = true;
                        self.current_style = None;
                        force_suffix_reset = true;
                    }
                    None => {}
                }
            }
        }

        if !applied_raw_code {
            self.append_style_code_for_style(new_style, &mut style_code, &mut force_suffix_reset);
        }

        // we need this clear to eol code in some terminals, for instance if the
        // text is in the last row of the terminal meaning the terminal need to
        // scroll up in order to print new text in this situation if the clear
        // to eol code is not present the background of the text would stretch
        // till the end of line
        let clear_to_eol = if wrap { ANSI_CLEAR_EOL } else { "" };

        self.last_style_prefix_len = style_code.len();
        let mut ret: OsString = style_code.into();
        ret.push(name);
        ret.push(self.reset(force_suffix_reset));
        ret.push(clear_to_eol);
        ret
    }

    fn raw_extension_code_for_path(&self, path: &PathData) -> Option<&String> {
        if self.extension_codes.is_empty() {
            return None;
        }
        let is_file = path.file_type().is_some_and(fs::FileType::is_file);
        if !is_file {
            return None;
        }
        let name = path.p_buf.file_name()?.to_str()?;
        let nb = name.as_bytes();
        let entry = self.extension_codes.iter().rev().find(|entry| {
            let sb = entry.suffix.as_bytes();
            if nb.len() < sb.len() {
                return false;
            }
            let tail = &nb[nb.len() - sb.len()..];
            if entry.case_sensitive {
                tail == sb
            } else {
                tail.eq_ignore_ascii_case(sb)
            }
        })?;
        entry.has_del.then_some(&entry.value)
    }

    fn raw_indicator_style_for_path(&self, path: &PathData) -> Option<RawIndicatorStyle> {
        let indicator = self.indicator_for_raw_code(path)?;
        let should_skip = indicator == Indicator::SymbolicLink
            && self.ln_color_from_target
            && path.path().exists();

        if should_skip {
            return None;
        }

        let raw = self.indicator_codes.get(&indicator)?;
        if raw.is_empty() {
            Some(RawIndicatorStyle::Empty)
        } else {
            Some(RawIndicatorStyle::Code(indicator))
        }
    }

    // Append a raw SGR sequence for a validated LS_COLORS indicator.
    fn append_raw_style_code_for_indicator(
        &mut self,
        indicator: Indicator,
        style_code: &mut String,
    ) {
        if let Some(raw) = self.indicator_codes.get(&indicator).cloned() {
            debug_assert!(!raw.is_empty());
            style_code.push_str(self.reset(!self.initial_reset_is_done));
            style_code.push_str(ANSI_CSI);
            style_code.push_str(&raw);
            style_code.push_str(ANSI_SGR_END);
        }
    }

    fn build_raw_style_code(&mut self, raw: &str) -> String {
        let mut style_code = String::new();
        style_code.push_str(self.reset(!self.initial_reset_is_done));
        style_code.push_str(ANSI_CSI);
        style_code.push_str(raw);
        style_code.push_str(ANSI_SGR_END);
        style_code
    }

    fn append_style_code_for_style(
        &mut self,
        new_style: Option<&Style>,
        style_code: &mut String,
        force_suffix_reset: &mut bool,
    ) {
        if let Some(new_style) = new_style {
            // we only need to apply a new style if it's not the same as the current
            // style for example if normal is the current style and a file with
            // normal style is to be printed we could skip printing new color
            // codes
            if !self.is_current_style(new_style) {
                style_code.push_str(self.reset(!self.initial_reset_is_done));
                style_code.push_str(&self.get_style_code(new_style));
            }
        }
        // if new style is None and current style is Normal we should reset it
        else if matches!(self.get_normal_style().copied(), Some(norm_style) if self.is_current_style(&norm_style))
        {
            style_code.push_str(self.reset(false));
            // even though this is an unnecessary reset for gnu compatibility we allow it here
            *force_suffix_reset = true;
        }
    }

    /// Resets the current style and returns the default ANSI reset code to
    /// reset all text formatting attributes. If `force` is true, the reset is
    /// done even if the reset has been applied before.
    pub(crate) fn reset(&mut self, force: bool) -> &'static str {
        // todo:
        // We need to use style from `Indicator::Reset` but as of now ls colors
        // uses a fallback mechanism and because of that if `Indicator::Reset`
        // is not specified it would fallback to `Indicator::Normal` which seems
        // to be non compatible with gnu
        if self.current_style.is_some() || force {
            self.initial_reset_is_done = true;
            self.current_style = None;
            return ANSI_RESET;
        }
        ""
    }

    pub(crate) fn get_style_code(&mut self, new_style: &Style) -> String {
        self.current_style = Some(*new_style);
        let mut nu_a_style = new_style.to_nu_ansi_term_style();
        nu_a_style.prefix_with_reset = false;
        // `prefix()` yields the escape sequence on its own, and an empty string
        // for a style without any attribute, so there is no trailing reset to strip
        nu_a_style.prefix().to_string()
    }

    pub(crate) fn is_current_style(&self, new_style: &Style) -> bool {
        matches!(&self.current_style, Some(style) if style == new_style)
    }

    pub(crate) fn is_reset(&self) -> bool {
        self.current_style.is_none()
    }

    pub(crate) fn get_normal_style(&self) -> Option<&Style> {
        self.colors.style_for_indicator(Indicator::Normal)
    }
    pub(crate) fn apply_normal(&mut self) -> String {
        if let Some(sty) = self.get_normal_style().copied() {
            return self.get_style_code(&sty);
        }
        String::new()
    }

    /// See [`StyleManager::last_style_prefix_len`].
    pub(crate) fn last_style_prefix_len(&self) -> usize {
        self.last_style_prefix_len
    }

    pub(crate) fn apply_style_based_on_metadata(
        &mut self,
        path: &PathData,
        md_option: Option<&Metadata>,
        name: OsString,
        wrap: bool,
    ) -> OsString {
        let style = self
            .colors
            .style_for_path_with_metadata(&path.p_buf, md_option);
        self.apply_style(style, Some(path), name, wrap)
    }

    pub(crate) fn apply_style_for_path(
        &mut self,
        path: &PathData,
        name: OsString,
        wrap: bool,
    ) -> OsString {
        let style = self.colors.style_for(path);
        self.apply_style(style, Some(path), name, wrap)
    }

    pub(crate) fn apply_indicator_style(
        &mut self,
        indicator: Indicator,
        name: OsString,
        wrap: bool,
    ) -> OsString {
        if let Some(raw) = self.indicator_codes.get(&indicator).cloned() {
            if raw.is_empty() {
                return self.apply_empty_style(name, wrap);
            }

            let style_code = self.build_raw_style_code(&raw);
            self.last_style_prefix_len = style_code.len();
            let mut ret: OsString = style_code.into();
            ret.push(name);
            ret.push(self.reset(true));
            if wrap {
                ret.push(ANSI_CLEAR_EOL);
            }
            ret
        } else {
            let style = self.colors.style_for_indicator(indicator);
            self.apply_style(style, None, name, wrap)
        }
    }

    pub(crate) fn has_indicator_style(&self, indicator: Indicator) -> bool {
        self.indicator_codes.contains_key(&indicator)
            || self.colors.has_explicit_style_for(indicator)
    }

    pub(crate) fn apply_orphan_link_style(&mut self, name: OsString, wrap: bool) -> OsString {
        if self.has_indicator_style(Indicator::OrphanedSymbolicLink) {
            self.apply_indicator_style(Indicator::OrphanedSymbolicLink, name, wrap)
        } else {
            self.apply_indicator_style(Indicator::MissingFile, name, wrap)
        }
    }

    pub(crate) fn apply_missing_target_style(&mut self, name: OsString, wrap: bool) -> OsString {
        if self.has_indicator_style(Indicator::MissingFile) {
            self.apply_indicator_style(Indicator::MissingFile, name, wrap)
        } else {
            self.apply_indicator_style(Indicator::OrphanedSymbolicLink, name, wrap)
        }
    }

    fn apply_empty_style(&mut self, name: OsString, wrap: bool) -> OsString {
        let mut style_code = String::new();
        style_code.push_str(self.reset(!self.initial_reset_is_done));
        style_code.push_str(EMPTY_STYLE);

        self.last_style_prefix_len = style_code.len();
        let mut ret: OsString = style_code.into();
        ret.push(name);
        ret.push(self.reset(true));
        if wrap {
            ret.push(ANSI_CLEAR_EOL);
        }
        ret
    }

    fn color_symlink_name(
        &mut self,
        path: &PathData,
        name: OsString,
        wrap: bool,
    ) -> Option<OsString> {
        if !self.ln_color_from_target {
            return None;
        }
        if path.must_dereference && path.metadata().is_none() {
            return None;
        }
        let mut target = path.path().read_link().ok()?;
        if target.is_relative()
            && let Some(parent) = path.path().parent()
        {
            target = parent.join(target);
        }

        match fs::metadata(&target) {
            Ok(metadata) => {
                let style = self
                    .colors
                    .style_for_path_with_metadata(&target, Some(&metadata));
                Some(self.apply_style(style, None, name, wrap))
            }
            Err(_) => {
                if self.has_indicator_style(Indicator::OrphanedSymbolicLink) {
                    Some(self.apply_orphan_link_style(name, wrap))
                } else {
                    None
                }
            }
        }
    }

    fn indicator_for_raw_code(&self, path: &PathData) -> Option<Indicator> {
        if self.indicator_codes.is_empty() {
            return None;
        }

        let mut existence_cache: Option<bool> = None;
        let mut entry_exists =
            || -> bool { *existence_cache.get_or_insert_with(|| path.path().exists()) };

        let Some(file_type) = path.file_type() else {
            if self.has_indicator_style(Indicator::MissingFile) && !entry_exists() {
                return Some(Indicator::MissingFile);
            }
            return None;
        };

        if file_type.is_symlink() {
            return self.indicator_for_symlink(&mut entry_exists);
        }

        // Metadata already fetched proves the entry exists: don't stat it again.
        let metadata_cached = matches!(path.md.get(), Some(Some(_)));
        if self.has_indicator_style(Indicator::MissingFile) && !metadata_cached && !entry_exists() {
            return Some(Indicator::MissingFile);
        }

        if file_type.is_file() {
            self.indicator_for_file(path)
        } else if file_type.is_dir() {
            self.indicator_for_directory(path)
        } else {
            self.indicator_for_special_file(*file_type)
        }
    }

    fn indicator_for_symlink(&self, entry_exists: &mut dyn FnMut() -> bool) -> Option<Indicator> {
        let orphan_enabled = self.has_indicator_style(Indicator::OrphanedSymbolicLink);
        let missing_enabled = self.has_indicator_style(Indicator::MissingFile);
        let needs_target_state = self.ln_color_from_target || orphan_enabled;
        let target_missing = needs_target_state && !entry_exists();

        if target_missing {
            let orphan_raw = self.indicator_codes.get(&Indicator::OrphanedSymbolicLink);
            let orphan_raw_is_empty = orphan_raw.is_some_and(String::is_empty);
            if orphan_enabled && (!orphan_raw_is_empty || self.ln_color_from_target) {
                return Some(Indicator::OrphanedSymbolicLink);
            }
            if self.ln_color_from_target && missing_enabled {
                return Some(Indicator::MissingFile);
            }
        }
        if self.has_indicator_style(Indicator::SymbolicLink) {
            return Some(Indicator::SymbolicLink);
        }
        None
    }

    #[cfg(unix)]
    fn indicator_for_file(&self, path: &PathData) -> Option<Indicator> {
        if self.needs_file_metadata()
            && let Some(metadata) = path.metadata()
        {
            let mode = metadata.mode();
            if self.has_indicator_style(Indicator::Setuid) && mode & mode::SETUID != 0 {
                return Some(Indicator::Setuid);
            }
            if self.has_indicator_style(Indicator::Setgid) && mode & mode::SETGID != 0 {
                return Some(Indicator::Setgid);
            }
            if self.has_indicator_style(Indicator::ExecutableFile) && mode & mode::EXECUTABLE != 0 {
                return Some(Indicator::ExecutableFile);
            }
            if self.has_indicator_style(Indicator::MultipleHardLinks) && metadata.nlink() > 1 {
                return Some(Indicator::MultipleHardLinks);
            }
        }

        if self.has_indicator_style(Indicator::RegularFile) {
            Some(Indicator::RegularFile)
        } else {
            None
        }
    }

    #[cfg(not(unix))]
    fn indicator_for_file(&self, _path: &PathData) -> Option<Indicator> {
        if self.has_indicator_style(Indicator::RegularFile) {
            Some(Indicator::RegularFile)
        } else {
            None
        }
    }

    #[cfg(unix)]
    fn indicator_for_directory(&self, path: &PathData) -> Option<Indicator> {
        if self.needs_dir_metadata()
            && let Some(metadata) = path.metadata()
        {
            let mode = metadata.mode();
            if self.has_indicator_style(Indicator::StickyAndOtherWritable)
                && mode & mode::STICKY_OTHER_WRITABLE == mode::STICKY_OTHER_WRITABLE
            {
                return Some(Indicator::StickyAndOtherWritable);
            }
            if self.has_indicator_style(Indicator::OtherWritable)
                && mode & mode::OTHER_WRITABLE != 0
            {
                return Some(Indicator::OtherWritable);
            }
            if self.has_indicator_style(Indicator::Sticky) && mode & mode::STICKY != 0 {
                return Some(Indicator::Sticky);
            }
        }

        if self.has_indicator_style(Indicator::Directory) {
            Some(Indicator::Directory)
        } else {
            None
        }
    }

    #[cfg(not(unix))]
    fn indicator_for_directory(&self, _path: &PathData) -> Option<Indicator> {
        if self.has_indicator_style(Indicator::Directory) {
            Some(Indicator::Directory)
        } else {
            None
        }
    }

    #[cfg(unix)]
    fn indicator_for_special_file(&self, file_type: fs::FileType) -> Option<Indicator> {
        if file_type.is_fifo() && self.has_indicator_style(Indicator::FIFO) {
            return Some(Indicator::FIFO);
        }
        if file_type.is_socket() && self.has_indicator_style(Indicator::Socket) {
            return Some(Indicator::Socket);
        }
        if file_type.is_block_device() && self.has_indicator_style(Indicator::BlockDevice) {
            return Some(Indicator::BlockDevice);
        }
        if file_type.is_char_device() && self.has_indicator_style(Indicator::CharacterDevice) {
            return Some(Indicator::CharacterDevice);
        }
        None
    }

    #[cfg(not(unix))]
    fn indicator_for_special_file(&self, _file_type: fs::FileType) -> Option<Indicator> {
        None
    }

    #[cfg(unix)]
    fn needs_file_metadata(&self) -> bool {
        self.has_indicator_style(Indicator::Setuid)
            || self.has_indicator_style(Indicator::Setgid)
            || self.has_indicator_style(Indicator::ExecutableFile)
            || self.has_indicator_style(Indicator::MultipleHardLinks)
    }

    #[cfg(unix)]
    fn needs_dir_metadata(&self) -> bool {
        self.has_indicator_style(Indicator::StickyAndOtherWritable)
            || self.has_indicator_style(Indicator::OtherWritable)
            || self.has_indicator_style(Indicator::Sticky)
    }
}

/// Colors the provided name based on the style determined for the given path
pub(crate) fn color_name(
    name: OsString,
    path: &PathData,
    style_manager: &mut StyleManager,
    target_symlink: Option<&PathData>,
    wrap: bool,
) -> OsString {
    // Check if the file has capabilities
    #[cfg(any(
        target_os = "freebsd",
        target_os = "hurd",
        target_os = "linux",
        target_os = "netbsd"
    ))]
    {
        // Skip checking capabilities if LS_COLORS=ca=:
        let has_capabilities = style_manager
            .colors
            .has_explicit_style_for(Indicator::Capabilities)
            && uucore::fsxattr::has_security_cap_acl(&path.p_buf, path.must_dereference);

        // If the file has capabilities, use a specific style for `ca` (capabilities)
        if has_capabilities {
            let capabilities = style_manager
                .colors
                .style_for_indicator(Indicator::Capabilities);
            return style_manager.apply_style(capabilities, Some(path), name, wrap);
        }
    }

    if target_symlink.is_none()
        && path.file_type().is_some_and(fs::FileType::is_symlink)
        && let Some(colored) = style_manager.color_symlink_name(path, name.clone(), wrap)
    {
        return colored;
    }

    if let Some(target) = target_symlink {
        // use the optional target_symlink
        // Use fn symlink_metadata directly instead of get_metadata() here because ls
        // should not exit with an err, if we are unable to obtain the target_metadata
        return style_manager.apply_style_for_path(target, name, wrap);
    }

    if !path.must_dereference {
        // If we need to dereference (follow) a symlink, we will need to get the metadata
        // There is a DirEntry, we don't need to get the metadata for the color
        return style_manager.apply_style_for_path(path, name, wrap);
    }

    let md_option: Option<Metadata> = path
        .metadata()
        .cloned()
        .or_else(|| path.p_buf.symlink_metadata().ok());

    style_manager.apply_style_based_on_metadata(path, md_option.as_ref(), name, wrap)
}

#[derive(Debug)]
pub(crate) enum LsColorsParseError {
    UnrecognizedPrefix(String),
    InvalidSyntax,
}

pub(crate) fn validate_ls_colors_env() -> Result<(), LsColorsParseError> {
    let Ok(ls_colors) = env::var("LS_COLORS") else {
        return Ok(());
    };

    if ls_colors.is_empty() {
        return Ok(());
    }

    validate_ls_colors(&ls_colors)
}

// GNU-like parser: ensure LS_COLORS has valid labels and well-formed escapes.
fn validate_ls_colors(ls_colors: &str) -> Result<(), LsColorsParseError> {
    const VALID_PREFIXES: &[&[u8; 2]] = &[
        b"lc", b"rc", b"ec", b"rs", b"no", b"fi", b"di", b"ln", b"pi", b"so", b"bd", b"cd", b"mi",
        b"or", b"ex", b"do", b"su", b"sg", b"st", b"ow", b"tw", b"ca", b"mh", b"cl",
    ];

    let bytes = ls_colors.as_bytes();
    let mut idx = 0;

    while let Some(&byte) = bytes.get(idx) {
        match byte {
            b':' => {
                idx += 1;
            }
            b'*' => {
                idx += 1;
                idx = parse_funky_string(bytes, idx, true)?;
                if bytes.get(idx) != Some(&b'=') {
                    return Err(LsColorsParseError::InvalidSyntax);
                }
                idx += 1;
                idx = parse_funky_string(bytes, idx, false)?;
                if bytes.get(idx) == Some(&b':') {
                    idx += 1;
                }
            }
            _ => {
                let Some(&byte_next) = bytes.get(idx + 1) else {
                    return Err(LsColorsParseError::InvalidSyntax);
                };
                let label = &[byte, byte_next];
                idx += 2;
                if bytes.get(idx) != Some(&b'=') {
                    return Err(LsColorsParseError::InvalidSyntax);
                }
                if !VALID_PREFIXES.contains(&label) {
                    let prefix = String::from_utf8_lossy(label).into_owned();
                    return Err(LsColorsParseError::UnrecognizedPrefix(prefix));
                }
                idx += 1;
                idx = parse_funky_string(bytes, idx, false)?;
                if bytes.get(idx) == Some(&b':') {
                    idx += 1;
                }
            }
        }
    }

    Ok(())
}

// Parse a value with GNU-compatible escape sequences, returning the index of the terminator.
fn parse_funky_string(
    bytes: &[u8],
    idx: usize,
    equals_end: bool,
) -> Result<usize, LsColorsParseError> {
    walk_funky_string(bytes, idx, equals_end, None).map(|(end, _)| end)
}

fn walk_funky_string(
    bytes: &[u8],
    mut idx: usize,
    equals_end: bool,
    mut out: Option<&mut Vec<u8>>,
) -> Result<(usize, bool), LsColorsParseError> {
    enum State {
        Ground,
        Backslash,
        Octal(u8),
        Hex(u8),
        Caret,
    }

    let mut state = State::Ground;
    let mut saw_del = false;
    loop {
        let byte = bytes.get(idx).unwrap_or(&0);
        match state {
            State::Ground => match byte {
                b':' | 0 => return Ok((idx, saw_del)),
                b'=' if equals_end => return Ok((idx, saw_del)),
                b'\\' => {
                    if let Some(buf) = out.as_mut() {
                        buf.push(b'\\');
                    }
                    state = State::Backslash;
                    idx += 1;
                }
                b'^' => {
                    state = State::Caret;
                    idx += 1;
                }
                _ => {
                    if let Some(buf) = out.as_mut() {
                        buf.push(*byte);
                    }
                    idx += 1;
                }
            },
            State::Backslash => match byte {
                0 => return Err(LsColorsParseError::InvalidSyntax),
                b'0'..=b'7' => {
                    if let Some(buf) = out.as_mut() {
                        buf.push(*byte);
                    }
                    state = State::Octal(byte - b'0');
                    idx += 1;
                }
                b'x' | b'X' => {
                    if let Some(buf) = out.as_mut() {
                        buf.push(*byte);
                    }
                    state = State::Hex(0);
                    idx += 1;
                }
                _ => {
                    if let Some(buf) = out.as_mut() {
                        buf.push(*byte);
                    }
                    state = State::Ground;
                    idx += 1;
                }
            },
            State::Octal(num) => match byte {
                b'0'..=b'7' => {
                    if let Some(buf) = out.as_mut() {
                        buf.push(*byte);
                    }
                    state = State::Octal(num.wrapping_mul(8).wrapping_add(byte - b'0'));
                    idx += 1;
                }
                _ => state = State::Ground,
            },
            State::Hex(num) => match byte {
                b'0'..=b'9' => {
                    if let Some(buf) = out.as_mut() {
                        buf.push(*byte);
                    }
                    state = State::Hex(num.wrapping_mul(16).wrapping_add(byte - b'0'));
                    idx += 1;
                }
                b'a'..=b'f' => {
                    if let Some(buf) = out.as_mut() {
                        buf.push(*byte);
                    }
                    state = State::Hex(num.wrapping_mul(16).wrapping_add(byte - b'a' + 10));
                    idx += 1;
                }
                b'A'..=b'F' => {
                    if let Some(buf) = out.as_mut() {
                        buf.push(*byte);
                    }
                    state = State::Hex(num.wrapping_mul(16).wrapping_add(byte - b'A' + 10));
                    idx += 1;
                }
                _ => state = State::Ground,
            },
            State::Caret => match byte {
                b'?' => {
                    if let Some(buf) = out.as_mut() {
                        buf.push(0x7f);
                    }
                    saw_del = true;
                    state = State::Ground;
                    idx += 1;
                }
                b'@'..=b'~' => {
                    if let Some(buf) = out.as_mut() {
                        buf.push(b'^');
                        buf.push(*byte);
                    }
                    state = State::Ground;
                    idx += 1;
                }
                _ => return Err(LsColorsParseError::InvalidSyntax),
            },
        }
    }
}

fn decode_del_escape(value: &str) -> Option<String> {
    let mut out = Vec::with_capacity(value.len());
    let (_, saw_del) = walk_funky_string(value.as_bytes(), 0, false, Some(&mut out)).ok()?;
    saw_del.then(|| String::from_utf8(out).ok()).flatten()
}

fn parse_indicator_codes() -> (FxHashMap<Indicator, String>, Vec<ExtensionCode>, bool) {
    let mut indicator_codes = FxHashMap::default();
    let mut raw_extensions: Vec<ExtensionCode> = Vec::new();
    let mut has_del_extension = false;
    let mut ln_color_from_target = false;

    // LS_COLORS validity is checked before enabling color output, so parse
    // entries directly here for raw indicator overrides.
    if let Ok(ls_colors) = env::var("LS_COLORS") {
        for entry in ls_colors.split(':') {
            if entry.is_empty() {
                continue;
            }
            let Some((key, value)) = entry.split_once('=') else {
                continue;
            };

            if let Some(suffix) = key.strip_prefix('*') {
                let decoded = decode_del_escape(value);
                let has_del = decoded.is_some();
                has_del_extension |= has_del;
                raw_extensions.push(ExtensionCode {
                    suffix: suffix.to_string(),
                    value: decoded.unwrap_or_else(|| value.to_string()),
                    has_del,
                    case_sensitive: false,
                });
                continue;
            }

            if let Some(indicator) = Indicator::from(key) {
                if indicator == Indicator::SymbolicLink && value == "target" {
                    ln_color_from_target = true;
                    continue;
                }
                if indicator_value_is_disabled(indicator, value) {
                    if value.is_empty()
                        && matches!(
                            indicator,
                            Indicator::OrphanedSymbolicLink | Indicator::MissingFile
                        )
                    {
                        indicator_codes.insert(indicator, String::new());
                    }
                    continue;
                }
                let decoded = decode_del_escape(value);
                let raw = decoded.as_deref().unwrap_or(value);
                indicator_codes.insert(indicator, canonicalize_indicator_value(raw).into_owned());
            }
        }
    }

    let extension_codes = if has_del_extension {
        let mut last_by_exact: FxHashMap<String, String> = FxHashMap::default();
        for entry in &raw_extensions {
            last_by_exact.insert(entry.suffix.clone(), entry.value.clone());
        }
        let mut value_by_lower: FxHashMap<String, Option<String>> = FxHashMap::default();
        for (suffix, value) in &last_by_exact {
            let lower = suffix.to_ascii_lowercase();
            value_by_lower
                .entry(lower)
                .and_modify(|seen| {
                    if seen.as_deref() != Some(value.as_str()) {
                        *seen = None;
                    }
                })
                .or_insert_with(|| Some(value.clone()));
        }
        for entry in &mut raw_extensions {
            let lower = entry.suffix.to_ascii_lowercase();
            entry.case_sensitive = matches!(value_by_lower.get(&lower), Some(None));
        }
        raw_extensions
    } else {
        Vec::new()
    };

    (indicator_codes, extension_codes, ln_color_from_target)
}

fn canonicalize_indicator_value(value: &str) -> Cow<'_, str> {
    if let [first] = value.as_bytes()
        && first.is_ascii_digit()
    {
        let mut canonical = String::with_capacity(2);
        canonical.push('0');
        canonical.push_str(value);
        Cow::Owned(canonical)
    } else {
        Cow::Borrowed(value)
    }
}

fn indicator_value_is_disabled(indicator: Indicator, value: &str) -> bool {
    if value.is_empty() {
        !matches!(
            indicator,
            Indicator::OrphanedSymbolicLink | Indicator::MissingFile
        )
    } else {
        value.chars().all(|c| c == '0')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style_manager(
        colors: &LsColors,
        indicator_codes: FxHashMap<Indicator, String>,
    ) -> StyleManager<'_> {
        StyleManager {
            current_style: None,
            initial_reset_is_done: false,
            colors,
            indicator_codes,
            extension_codes: Vec::new(),
            ln_color_from_target: false,
            last_style_prefix_len: 0,
        }
    }

    #[test]
    fn decode_del_escape_handles_caret_question_and_escapes() {
        assert_eq!(decode_del_escape("^?"), Some("\x7f".to_string()));
        assert_eq!(decode_del_escape("01;^?"), Some("01;\x7f".to_string()));
        assert_eq!(decode_del_escape(r"\^?"), None);
        assert_eq!(decode_del_escape("^^?"), None);
        assert_eq!(decode_del_escape("01;32"), None);
    }

    #[test]
    fn has_indicator_style_ignores_fallback_styles() {
        let colors = LsColors::from_string("ex=00:fi=32");
        let manager = style_manager(&colors, FxHashMap::default());
        assert!(!manager.has_indicator_style(Indicator::ExecutableFile));
    }

    #[test]
    fn has_indicator_style_detects_explicit_styles() {
        let colors = LsColors::from_string("ex=01;32");
        let manager = style_manager(&colors, FxHashMap::default());
        assert!(manager.has_indicator_style(Indicator::ExecutableFile));
    }

    #[test]
    fn has_indicator_style_detects_raw_codes() {
        let colors = LsColors::empty();
        let mut indicator_codes = FxHashMap::default();
        indicator_codes.insert(Indicator::Directory, "01;34".to_string());
        let manager = style_manager(&colors, indicator_codes);
        assert!(manager.has_indicator_style(Indicator::Directory));
    }
}
