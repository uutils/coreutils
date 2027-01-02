// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use std::io;
use std::path::{Path, PathBuf};
use uucore::display::Quotable;
use uucore::error::{FromIo, UError, USimpleError, strip_errno};
use uucore::translate;

#[derive(Debug, thiserror::Error)]
pub enum MvError {
    #[error("{}", translate!("mv-error-no-such-file", "path" => .0))]
    NoSuchFile(String),
    #[error("{}", translate!("mv-error-cannot-stat-not-directory", "path" => .0))]
    CannotStatNotADirectory(String),
    #[error("{}", translate!("mv-error-same-file", "source" => .0, "target" => .1))]
    SameFile(String, String),
    #[error("{}", translate!("mv-error-self-target-subdirectory", "source" => .0, "target" => .1))]
    SelfTargetSubdirectory(String, String),
    #[error("{}", translate!("mv-error-directory-to-non-directory", "path" => .0, "source" => .1))]
    DirectoryToNonDirectory(String, String),
    #[error("{}", translate!("mv-error-non-directory-to-directory", "source" => .0, "target" => .1))]
    NonDirectoryToDirectory(String, String),
    #[error("{}", translate!("mv-error-not-directory", "path" => .0))]
    NotADirectory(String),
    #[error("{}", translate!("mv-error-target-not-directory", "path" => .0))]
    TargetNotADirectory(String),
    #[error("{}", translate!("mv-error-failed-access-not-directory", "path" => .0))]
    FailedToAccessNotADirectory(String),
}

impl UError for MvError {}

pub type RenameResult<T = ()> = Result<T, Box<RenameError>>;

#[derive(Debug, thiserror::Error)]
pub enum RenameError {
    /// A raw I/O error from `fs::rename` (or general failure) that should be
    /// contextualized as "cannot move 'source' to 'target': {err}" or
    /// "cannot overwrite 'target': Directory not empty".
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("")]
    PromptDeclined,
    #[error(
        "{}",
        translate!(
            "mv-error-inter-device-move-failed",
            "from" => .from.quote(),
            "to" => .to.quote(),
            "err" => strip_errno(.err)
        )
    )]
    InterDeviceMoveFailed {
        from: PathBuf,
        to: PathBuf,
        err: io::Error,
    },
    #[error(
        "{}",
        translate!(
            "mv-error-cannot-open-for-reading",
            "from" => .path.quote(),
            "err" => strip_errno(.err)
        )
    )]
    CannotOpenForReading { path: PathBuf, err: io::Error },
    #[error(
        "{}",
        translate!(
            "mv-error-cannot-create-regular-file",
            "to" => .path.quote(),
            "err" => strip_errno(.err)
        )
    )]
    CannotCreateRegularFile { path: PathBuf, err: io::Error },
    #[error(
        "{}",
        translate!(
            "mv-error-cannot-create-directory",
            "path" => .path.quote(),
            "err" => strip_errno(.err)
        )
    )]
    CannotCreateDirectory { path: PathBuf, err: io::Error },
    #[error(
        "{}",
        translate!(
            "mv-error-cannot-access",
            "path" => .path.quote(),
            "err" => strip_errno(.err)
        )
    )]
    CannotAccess { path: PathBuf, err: io::Error },
    #[cfg(unix)]
    #[error(
        "{}",
        translate!(
            "mv-error-error-writing",
            "to" => .path.quote(),
            "err" => strip_errno(.err)
        )
    )]
    ErrorWriting { path: PathBuf, err: io::Error },
    #[error(
        "{}",
        translate!(
            "mv-error-cannot-remove",
            "from" => .path.quote(),
            "err" => strip_errno(.err)
        )
    )]
    CannotRemove { path: PathBuf, err: io::Error },
}

impl From<io::Error> for Box<RenameError> {
    fn from(err: io::Error) -> Self {
        Self::new(RenameError::Io(err))
    }
}

impl RenameError {
    pub fn inter_device_move_failed<'a>(
        from: &'a Path,
        to: &'a Path,
    ) -> impl FnOnce(io::Error) -> Box<Self> + 'a {
        move |err| {
            Box::new(Self::InterDeviceMoveFailed {
                from: from.to_path_buf(),
                to: to.to_path_buf(),
                err,
            })
        }
    }

    pub fn cannot_open_for_reading(path: &Path) -> impl FnOnce(io::Error) -> Box<Self> + '_ {
        move |err| {
            Box::new(Self::CannotOpenForReading {
                path: path.to_path_buf(),
                err,
            })
        }
    }

    pub fn cannot_create_regular_file(path: &Path) -> impl FnOnce(io::Error) -> Box<Self> + '_ {
        move |err| {
            Box::new(Self::CannotCreateRegularFile {
                path: path.to_path_buf(),
                err,
            })
        }
    }

    pub fn cannot_create_directory(path: &Path) -> impl FnOnce(io::Error) -> Box<Self> + '_ {
        move |err| {
            Box::new(Self::CannotCreateDirectory {
                path: path.to_path_buf(),
                err,
            })
        }
    }

    pub fn cannot_access(path: &Path) -> impl FnOnce(io::Error) -> Box<Self> + '_ {
        move |err| {
            Box::new(Self::CannotAccess {
                path: path.to_path_buf(),
                err,
            })
        }
    }

    #[cfg(unix)]
    pub fn error_writing(path: &Path) -> impl FnOnce(io::Error) -> Box<Self> + '_ {
        move |err| {
            Box::new(Self::ErrorWriting {
                path: path.to_path_buf(),
                err,
            })
        }
    }

    pub fn cannot_remove(path: &Path) -> impl FnOnce(io::Error) -> Box<Self> + '_ {
        move |err| {
            Box::new(Self::CannotRemove {
                path: path.to_path_buf(),
                err,
            })
        }
    }

    pub fn into_uerror(self, source: &Path, target: &Path) -> Box<dyn UError> {
        match self {
            Self::PromptDeclined => USimpleError::new(1, ""),
            Self::Io(e) => {
                if e.kind() == io::ErrorKind::DirectoryNotEmpty {
                    e.map_err_context(|| {
                        translate!(
                            "mv-error-cannot-overwrite-non-empty-directory",
                            "target" => target.quote()
                        )
                    })
                } else if e.raw_os_error().is_some() {
                    e.map_err_context(|| {
                        translate!(
                            "mv-error-cannot-move",
                            "source" => source.quote(),
                            "target" => target.quote()
                        )
                    })
                } else {
                    USimpleError::new(1, format!("{e}"))
                }
            }
            other => USimpleError::new(1, other.to_string()),
        }
    }
}
