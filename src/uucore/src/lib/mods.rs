// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// mods ~ cross-platforms modules (core/bundler file)

#[cfg(feature = "clap")]
pub mod clap_localization;
pub mod display;
pub mod error;
pub mod io;
pub mod line_ending;
pub mod locale;
pub mod panic;
pub mod posix;
#[cfg(feature = "status-help")]
pub mod status_help;
