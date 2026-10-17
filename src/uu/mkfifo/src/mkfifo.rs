// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use clap::{Arg, ArgAction, Command, value_parser};
use rustix::fs::RawMode;
use std::ffi::OsString;
use uucore::display::Quotable;
use uucore::error::{ExitCode, UResult, USimpleError, strip_errno};
use uucore::translate;

use uucore::{format_usage, show, show_warning};

mod options {
    pub static MODE: &str = "mode";
    pub static SECURITY_CONTEXT: &str = "Z";
    pub static CONTEXT: &str = "context";
    pub static FIFO: &str = "fifo";
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let args: Vec<OsString> = args.collect();
    // Kept for the caret in mode diagnostics, which needs the mode as typed.
    let diag_args = uucore::diagnostics::operands(&args);
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let mode = calculate_mode(matches.get_one::<String>(options::MODE)).map_err(|err| {
        let message = translate!("mkfifo-error-invalid-mode", "error" => err.to_string());
        if let Some(args) = &diag_args
            && let Some(mode) = matches.get_one::<String>(options::MODE)
            && err.render_mode_value(args, mode, 0, &message)
        {
            // The diagnostic is already on stderr; exit quietly.
            return ExitCode::new(1);
        }
        USimpleError::new(1, message)
    })?;

    // Check if mode contains special bits
    let non_file_permission_bits = 0o7000; // setuid, setgid, sticky bits
    if mode & non_file_permission_bits != 0 {
        return Err(USimpleError::new(
            1,
            translate!("mkfifo-error-non-file-permission"),
        ));
    }

    #[allow(clippy::unwrap_used, reason = "set as required by clap")]
    let fifos: Vec<String> = matches
        .get_many::<String>(options::FIFO)
        .unwrap()
        .cloned()
        .collect();

    let context = matches.get_one::<String>(options::CONTEXT);
    #[cfg(all(feature = "selinux", any(target_os = "android", target_os = "linux")))]
    let selinux_enabled = uucore::selinux::is_selinux_enabled();
    #[cfg(not(all(feature = "selinux", any(target_os = "android", target_os = "linux"))))]
    let selinux_enabled = false;
    #[cfg(all(feature = "smack", target_os = "linux"))]
    let smack_enabled = uucore::smack::is_smack_enabled();
    #[cfg(not(all(feature = "smack", target_os = "linux")))]
    let smack_enabled = false;

    if context.is_some() && !selinux_enabled && !smack_enabled {
        show_warning!("{}", translate!("mkfifo-warning-context-ignored"));
    }

    for f in fifos {
        // Label the FIFO at creation, as GNU does; relabelling after leaves a window.
        #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
        let _selinux_guard = {
            let set_security_context = matches.get_flag(options::SECURITY_CONTEXT);
            if (set_security_context || context.is_some()) && selinux_enabled {
                let mode = uucore::libc::S_IFIFO | mode as uucore::libc::mode_t;
                match uucore::selinux::FsCreateContext::new(
                    std::path::Path::new(&f),
                    Some(mode),
                    context,
                ) {
                    Ok(guard) => Some(guard),
                    Err(e) => return Err(USimpleError::new(1, e.to_string())),
                }
            } else {
                None
            }
        };

        // Clear umask around mkfifo so the kernel applies the exact
        // requested mode atomically. Skipping the path-based chmod
        // that used to follow this call closes the TOCTOU window an
        // attacker could use to swap the FIFO for a symlink between
        // mkfifo and chmod (issue #10020).
        let mkfifo_result =
            uucore::mode::with_umask(0, || create_fifo(f.as_str(), mode as RawMode));

        if let Err(e) = mkfifo_result {
            show!(USimpleError::new(
                1,
                translate!(
                    "mkfifo-error-cannot-create-fifo",
                    "path" => f.quote(),
                    "error" => strip_errno(&e)
                ),
            ));
        } else {
            // Apply SMACK context if requested
            #[cfg(all(feature = "smack", target_os = "linux"))]
            {
                let set_security_context = matches.get_flag(options::SECURITY_CONTEXT);
                if set_security_context || context.is_some() {
                    uucore::smack::set_smack_label_and_cleanup(&f, context, |p| {
                        std::fs::remove_file(p)
                    })?;
                }
            }
        }
    }

    Ok(())
}

pub fn uu_app() -> Command {
    Command::new("mkfifo")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("mkfifo"))
        .override_usage(format_usage(&translate!("mkfifo-usage")))
        .about(translate!("mkfifo-about"))
        .infer_long_args(true)
        .args_override_self(true)
        .arg(
            Arg::new(options::MODE)
                .short('m')
                .long(options::MODE)
                .help(translate!("mkfifo-help-mode"))
                .value_name("MODE")
                .allow_hyphen_values(true),
        )
        .arg(
            Arg::new(options::SECURITY_CONTEXT)
                .short('Z')
                .help(translate!("mkfifo-help-selinux"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::CONTEXT)
                .long(options::CONTEXT)
                .value_name("CTX")
                .value_parser(value_parser!(String))
                .num_args(0..=1)
                .require_equals(true)
                .help(translate!("mkfifo-help-context")),
        )
        .arg(
            Arg::new(options::FIFO)
                .hide(true)
                .action(ArgAction::Append)
                .required(true)
                .value_hint(clap::ValueHint::AnyPath),
        )
}

// `rustix::fs::mkfifoat` is unavailable on Apple targets, so fall back to
// libc's path-based `mkfifo` there. Both rely on the caller having cleared
// the umask so the requested mode is applied atomically (see issue #10020).
#[cfg(not(target_vendor = "apple"))]
fn create_fifo(path: &str, mode: RawMode) -> std::io::Result<()> {
    use rustix::fs;
    fs::mkfifoat(fs::CWD, path, fs::Mode::from_bits_truncate(mode)).map_err(Into::into)
}

#[cfg(target_vendor = "apple")]
fn create_fifo(path: &str, mode: RawMode) -> std::io::Result<()> {
    use std::ffi::CString;
    let c_path =
        CString::new(path).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    // SAFETY: `c_path` is a valid NUL-terminated C string and `mode` is a
    // standard mode_t bit pattern.
    let rc = unsafe { libc::mkfifo(c_path.as_ptr(), mode as libc::mode_t) };
    if rc == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn calculate_mode(mode_option: Option<&String>) -> Result<u32, uucore::mode::ModeError> {
    let umask = uucore::mode::get_umask();
    let mode = 0o666; // Default mode for FIFOs

    if let Some(m) = mode_option {
        uucore::mode::parse_chmod(mode, m, false, umask)
    } else {
        Ok(mode & !umask) // Apply umask if no mode is specified
    }
}
