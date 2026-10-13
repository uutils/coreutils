// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore parenb parodd cmspar hupcl cstopb cread clocal crtscts CSIZE
// spell-checker:ignore ignbrk brkint ignpar parmrk inpck istrip inlcr igncr icrnl ixoff ixon iuclc ixany imaxbel iutf
// spell-checker:ignore opost olcuc ocrnl onlcr onocr onlret ofdel nldly crdly tabdly bsdly vtdly ffdly
// spell-checker:ignore isig icanon iexten echoe crterase echok echonl noflsh xcase tostop echoprt prterase echoctl ctlecho echoke crtkill flusho extproc
// spell-checker:ignore lnext rprnt susp swtch vdiscard veof veol verase vintr vkill vlnext vquit vreprint vstart vstop vsusp vswtc vwerase werase
// spell-checker:ignore sigquit sigtstp
// spell-checker:ignore cbreak decctlq evenp litout oddp

use crate::Flag;

use rustix::termios::{
    ControlModes as C, InputModes as I, LocalModes as L, OutputModes as O, SpecialCodeIndex as S,
};

#[derive(Debug)]
#[cfg_attr(test, derive(PartialEq))]
pub enum BaudType {
    Input,
    Output,
    Both,
}

#[derive(Debug)]
#[cfg_attr(test, derive(PartialEq))]
pub enum AllFlags<'a> {
    Baud(u32, BaudType),
    ControlFlags((&'a Flag<C>, bool)),
    InputFlags((&'a Flag<I>, bool)),
    LocalFlags((&'a Flag<L>, bool)),
    OutputFlags((&'a Flag<O>, bool)),
}

pub const CONTROL_FLAGS: &[Flag<C>] = &[
    Flag::new("parenb", C::PARENB),
    Flag::new("parodd", C::PARODD),
    #[cfg(any(
        target_os = "android",
        all(target_os = "linux", not(target_arch = "mips"))
    ))]
    Flag::new("cmspar", C::CMSPAR),
    Flag::new_grouped("cs5", C::CS5, C::CSIZE),
    Flag::new_grouped("cs6", C::CS6, C::CSIZE),
    Flag::new_grouped("cs7", C::CS7, C::CSIZE),
    Flag::new_grouped("cs8", C::CS8, C::CSIZE).sane(),
    Flag::new("hupcl", C::HUPCL),
    Flag::new("cstopb", C::CSTOPB),
    Flag::new("cread", C::CREAD).sane(),
    Flag::new("clocal", C::CLOCAL),
    #[cfg(not(target_os = "redox"))]
    Flag::new("crtscts", C::CRTSCTS),
];

pub const INPUT_FLAGS: &[Flag<I>] = &[
    Flag::new("ignbrk", I::IGNBRK),
    Flag::new("brkint", I::BRKINT).sane(),
    Flag::new("ignpar", I::IGNPAR),
    Flag::new("parmrk", I::PARMRK),
    Flag::new("inpck", I::INPCK),
    Flag::new("istrip", I::ISTRIP),
    Flag::new("inlcr", I::INLCR),
    Flag::new("igncr", I::IGNCR),
    Flag::new("icrnl", I::ICRNL).sane(),
    Flag::new("ixoff", I::IXOFF),
    Flag::new("tandem", I::IXOFF),
    Flag::new("ixon", I::IXON),
    // not supported by nix
    // Flag::new("iuclc", I::IUCLC),
    #[cfg(not(target_os = "redox"))]
    Flag::new("ixany", I::IXANY),
    #[cfg(not(any(target_os = "haiku", target_os = "redox")))]
    Flag::new("imaxbel", I::IMAXBEL).sane(),
    #[cfg(any(target_vendor = "apple", target_os = "android", target_os = "linux"))]
    Flag::new("iutf8", I::IUTF8),
];

pub const OUTPUT_FLAGS: &[Flag<O>] = &[
    Flag::new("opost", O::OPOST).sane(),
    #[cfg(any(
        target_os = "android",
        target_os = "haiku",
        target_os = "linux",
        target_os = "openbsd"
    ))]
    Flag::new("olcuc", O::OLCUC),
    Flag::new("ocrnl", O::OCRNL),
    Flag::new("onlcr", O::ONLCR).sane(),
    Flag::new("onocr", O::ONOCR),
    Flag::new("onlret", O::ONLRET),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new("ofdel", O::OFDEL),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("nl0", O::NL0, O::NLDLY).sane(),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("nl1", O::NL1, O::NLDLY),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("cr0", O::CR0, O::CRDLY).sane(),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("cr1", O::CR1, O::CRDLY),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("cr2", O::CR2, O::CRDLY),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("cr3", O::CR3, O::CRDLY),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("tab0", O::TAB0, O::TABDLY).sane(),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("tab1", O::TAB1, O::TABDLY),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("tab2", O::TAB2, O::TABDLY),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("tab3", O::TAB3, O::TABDLY),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("bs0", O::BS0, O::BSDLY).sane(),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("bs1", O::BS1, O::BSDLY),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("vt0", O::VT0, O::VTDLY).sane(),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("vt1", O::VT1, O::VTDLY),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("ff0", O::FF0, O::FFDLY).sane(),
    #[cfg(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "haiku",
        target_os = "linux"
    ))]
    Flag::new_grouped("ff1", O::FF1, O::FFDLY),
];

pub const LOCAL_FLAGS: &[Flag<L>] = &[
    Flag::new("isig", L::ISIG).sane(),
    Flag::new("icanon", L::ICANON).sane(),
    Flag::new("iexten", L::IEXTEN).sane(),
    Flag::new("echo", L::ECHO).sane(),
    Flag::new("echoe", L::ECHOE).sane(),
    Flag::new("crterase", L::ECHOE).hidden().sane(),
    Flag::new("echok", L::ECHOK).sane(),
    Flag::new("echonl", L::ECHONL),
    Flag::new("noflsh", L::NOFLSH),
    // Not supported by nix
    // Flag::new("xcase", L::XCASE),
    Flag::new("tostop", L::TOSTOP),
    #[cfg(not(any(target_os = "cygwin", target_os = "redox")))]
    Flag::new("echoprt", L::ECHOPRT),
    #[cfg(not(any(target_os = "cygwin", target_os = "redox")))]
    Flag::new("prterase", L::ECHOPRT).hidden(),
    #[cfg(not(target_os = "redox"))]
    Flag::new("echoctl", L::ECHOCTL).sane(),
    #[cfg(not(target_os = "redox"))]
    Flag::new("ctlecho", L::ECHOCTL).sane().hidden(),
    #[cfg(not(target_os = "redox"))]
    Flag::new("echoke", L::ECHOKE).sane(),
    #[cfg(not(target_os = "redox"))]
    Flag::new("crtkill", L::ECHOKE).sane().hidden(),
    #[cfg(not(target_os = "redox"))]
    Flag::new("flusho", L::FLUSHO),
    #[cfg(not(any(target_os = "cygwin", target_os = "haiku", target_os = "redox")))]
    Flag::new("extproc", L::EXTPROC),
];

/// Control characters for the stty command.
///
/// This constant provides a mapping between the names of control characters
/// and their corresponding values in the `S` enum.
pub const CONTROL_CHARS: &[(&str, S)] = &[
    // Sends an interrupt signal (SIGINT).
    ("intr", S::VINTR),
    // Sends a quit signal (SIGQUIT).
    ("quit", S::VQUIT),
    // Deletes the last typed character.
    ("erase", S::VERASE),
    // Deletes the current line.
    ("kill", S::VKILL),
    // Signals the end of input.
    ("eof", S::VEOF),
    // Signals the end of line.
    ("eol", S::VEOL),
    // Alternate end-of-line character.
    ("eol2", S::VEOL2),
    // Switch character (only on Linux).
    #[cfg(target_os = "linux")]
    ("swtch", S::VSWTC),
    // Starts output after it has been stopped.
    ("start", S::VSTART),
    // Stops output.
    ("stop", S::VSTOP),
    // Sends a suspend signal (SIGTSTP).
    ("susp", S::VSUSP),
    // Reprints the current line.
    #[cfg(not(target_os = "haiku"))]
    ("rprnt", S::VREPRINT),
    // Deletes the last word typed.
    #[cfg(not(target_os = "haiku"))]
    ("werase", S::VWERASE),
    // Enters literal mode (next character is taken literally).
    #[cfg(not(target_os = "haiku"))]
    ("lnext", S::VLNEXT),
    // Discards the current line.
    #[cfg(not(target_os = "haiku"))]
    ("discard", S::VDISCARD),
];

/// This constant lists all possible combination settings, using a bool to represent if the setting is negatable
pub const COMBINATION_SETTINGS: &[(&str, bool)] = &[
    ("LCASE", true),
    ("lcase", true),
    ("cbreak", true),
    ("cooked", true),
    ("crt", false),
    ("dec", false),
    ("decctlq", true),
    ("ek", false),
    ("evenp", true),
    ("litout", true),
    ("nl", true),
    ("oddp", true),
    ("parity", true),
    ("pass8", true),
    ("raw", true),
    ("sane", false),
    ("tabs", true),
];

// `rustix` omits some flags <https://docs.rs/rustix/latest/rustix/termios/struct.ControlModes.html>
#[cfg(any(target_os = "android", target_os = "linux"))]
pub fn encoded_baud(b: u32) -> libc::speed_t {
    match b {
        0 => libc::B0,
        50 => libc::B50,
        75 => libc::B75,
        110 => libc::B110,
        134 => libc::B134,
        150 => libc::B150,
        200 => libc::B200,
        300 => libc::B300,
        600 => libc::B600,
        1_200 => libc::B1200,
        1_800 => libc::B1800,
        2_400 => libc::B2400,
        4_800 => libc::B4800,
        9_600 => libc::B9600,
        19_200 => libc::B19200,
        38_400 => libc::B38400,
        57_600 => libc::B57600,
        115_200 => libc::B115200,
        230_400 => libc::B230400,
        460_800 => libc::B460800,
        500_000 => libc::B500000,
        576_000 => libc::B576000,
        921_600 => libc::B921600,
        1_000_000 => libc::B1000000,
        1_152_000 => libc::B1152000,
        1_500_000 => libc::B1500000,
        2_000_000 => libc::B2000000,
        #[cfg(not(target_arch = "sparc64"))]
        2_500_000 => libc::B2500000,
        #[cfg(not(target_arch = "sparc64"))]
        3_000_000 => libc::B3000000,
        #[cfg(not(target_arch = "sparc64"))]
        3_500_000 => libc::B3500000,
        #[cfg(not(target_arch = "sparc64"))]
        4_000_000 => libc::B4000000,
        _ => libc::BOTHER,
    }
}

// Count of cc flags used by kernel with `rustix`'s linux_raw backend.
// Otherwise, `libc::NCCS`.
const NCCS: usize = {
    let nccs = size_of::<rustix::termios::SpecialCodes>() / size_of::<libc::cc_t>();
    // <https://docs.rs/linux-raw-sys/latest/linux_raw_sys/general/constant.NCCS.html>
    assert!(nccs == libc::NCCS || (cfg!(target_os = "linux") && nccs == 19 && nccs < libc::NCCS));
    nccs
};

pub(crate) trait CcRaw {
    fn cc_raw_iter(&self) -> impl ExactSizeIterator<Item = &libc::cc_t>;
    fn cc_raw_iter_mut(&mut self) -> impl ExactSizeIterator<Item = &mut libc::cc_t>;
}

impl CcRaw for rustix::termios::Termios {
    fn cc_raw_iter(&self) -> impl ExactSizeIterator<Item = &libc::cc_t> {
        let cc_ptr = (&raw const self.special_codes).cast::<[libc::cc_t; NCCS]>();
        debug_assert_eq!(
            size_of_val(&self.special_codes) / size_of::<libc::cc_t>(),
            NCCS
        );
        // SAFETY: `SpecialCodes` is #[repr(transparent)] of [cc_t; NCCS]
        let cc_array = unsafe { &*cc_ptr };
        #[cfg(target_os = "linux")]
        {
            debug_assert_eq!(self.special_codes[S::VINTR], cc_array[libc::VINTR]);
            debug_assert_eq!(self.special_codes[S::VEOL2], cc_array[libc::VEOL2]);
        }
        cc_array.iter()
    }
    fn cc_raw_iter_mut(&mut self) -> impl ExactSizeIterator<Item = &mut libc::cc_t> {
        let cc_ptr = (&raw mut self.special_codes).cast::<[libc::cc_t; NCCS]>();
        // SAFETY: `SpecialCodes` is #[repr(transparent)] of [cc_t; NCCS]
        // exclusively borrowed via `&mut self`.
        unsafe { &mut *cc_ptr }.iter_mut()
    }
}
