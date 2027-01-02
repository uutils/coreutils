// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use std::fmt;
use std::io::Write;

use uucore::error::{UResult, USimpleError};
use uucore::translate;

/// Returns `offset + n`, or an error if the sum does not fit in an `i64`
/// (offsets are signed 64-bit file positions).
pub fn checked_offset_add(offset: u64, n: u64) -> UResult<u64> {
    let sum = offset.saturating_add(n);
    i64::try_from(sum)
        .map(|_| sum)
        .map_err(|_| USimpleError::new(1, translate!("od-error-offset-overflow")))
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Radix {
    Decimal,
    Hexadecimal,
    Octal,
    NoPrefix,
}

/// provides the byte offset printed at the left margin
pub struct InputOffset {
    /// The radix to print the byte offset. [`Radix::NoPrefix`] will not print a byte offset,
    /// unless a label is used.
    radix: Radix,
    /// The current position. Initialize at `new`, increase using `increase_position`.
    byte_pos: u64,
    /// An optional label printed in parentheses, typically different from `byte_pos`,
    /// but will increase with the same value if `byte_pos` in increased.
    /// Like GNU od, [`Radix::NoPrefix`] prints `byte_pos` in parentheses instead.
    label: Option<u64>,
}

impl InputOffset {
    /// creates a new `InputOffset` using the provided values.
    pub fn new(radix: Radix, byte_pos: u64, label: Option<u64>) -> Self {
        Self {
            radix,
            byte_pos,
            label,
        }
    }

    /// Increase `byte_pos` and `label` if a label is used.
    /// Fails if `byte_pos` would go past the largest offset.
    pub fn increase_position(&mut self, n: u64) -> UResult<()> {
        self.byte_pos = checked_offset_add(self.byte_pos, n)?;
        if let Some(l) = self.label {
            // Saturate so that a label past `i64::MAX` is still caught by `check_label`.
            self.label = Some(l.saturating_add(n));
        }
        Ok(())
    }

    /// Fails if the label has grown past `i64::MAX`, the largest pseudo-address
    /// GNU od accepts. Like GNU od, the byte offset of the line is still printed first.
    /// With [`Radix::NoPrefix`] the label is not printed, so it cannot be too large.
    pub fn check_label(&self, writer: &mut impl Write) -> UResult<()> {
        match self.label {
            Some(l) if i64::try_from(l).is_err() && self.radix != Radix::NoPrefix => {
                let offset = Self::new(self.radix, self.byte_pos, None);
                write!(writer, "{offset} ")?;
                // so the offset shows up before the error message
                writer.flush()?;
                Err(USimpleError::new(
                    1,
                    translate!("od-error-pseudo-address-too-large"),
                ))
            }
            _ => Ok(()),
        }
    }

    #[cfg(test)]
    fn set_radix(&mut self, radix: Radix) {
        self.radix = radix;
    }

    /// returns a string with the current byte offset
    pub fn format_byte_offset(&self) -> String {
        self.to_string()
    }

    /// Prints the byte offset followed by a newline, or nothing at all if
    /// both `Radix::NoPrefix` was set and no label (--traditional) is used.
    pub fn write_final_offset(&self, writer: &mut impl Write) -> UResult<()> {
        self.check_label(writer)?;
        if self.radix != Radix::NoPrefix || self.label.is_some() {
            writeln!(writer, "{}", self.format_byte_offset())?;
        }
        Ok(())
    }
}

/// Writes the current byte offset, as [`InputOffset::format_byte_offset`] returns it.
impl fmt::Display for InputOffset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.radix, self.label) {
            (Radix::Decimal, None) => write!(f, "{:07}", self.byte_pos),
            (Radix::Decimal, Some(l)) => write!(f, "{:07} ({l:07})", self.byte_pos),
            (Radix::Hexadecimal, None) => write!(f, "{:06x}", self.byte_pos),
            (Radix::Hexadecimal, Some(l)) => write!(f, "{:06x} ({l:06x})", self.byte_pos),
            (Radix::Octal, None) => write!(f, "{:07o}", self.byte_pos),
            (Radix::Octal, Some(l)) => write!(f, "{:07o} ({l:07o})", self.byte_pos),
            (Radix::NoPrefix, None) => Ok(()),
            (Radix::NoPrefix, Some(_)) => write!(f, "({:07o})", self.byte_pos),
        }
    }
}

#[test]
fn test_input_offset() {
    let mut sut = InputOffset::new(Radix::Hexadecimal, 10, None);
    assert_eq!("00000a", &sut.format_byte_offset());
    sut.increase_position(10).unwrap();
    assert_eq!("000014", &sut.format_byte_offset());

    // note normally the radix will not change after initialization
    sut.set_radix(Radix::Decimal);
    assert_eq!("0000020", &sut.format_byte_offset());

    sut.set_radix(Radix::Hexadecimal);
    assert_eq!("000014", &sut.format_byte_offset());

    sut.set_radix(Radix::Octal);
    assert_eq!("0000024", &sut.format_byte_offset());

    sut.set_radix(Radix::NoPrefix);
    assert_eq!("", &sut.format_byte_offset());

    sut.increase_position(10).unwrap();
    sut.set_radix(Radix::Octal);
    assert_eq!("0000036", &sut.format_byte_offset());
}

#[test]
fn test_input_offset_label_too_large() {
    let mut sut = InputOffset::new(Radix::Hexadecimal, 0, Some(i64::MAX as u64));
    let mut out = Vec::new();
    sut.check_label(&mut out).unwrap();
    assert!(out.is_empty());

    sut.increase_position(16).unwrap();
    sut.check_label(&mut out).unwrap_err();
    assert_eq!(b"000010 ", &out[..]);

    // a label is not printed without an address radix, so it cannot be too large
    sut.set_radix(Radix::NoPrefix);
    sut.check_label(&mut out).unwrap();
}

#[test]
fn test_input_offset_with_label() {
    let mut sut = InputOffset::new(Radix::Hexadecimal, 10, Some(20));
    assert_eq!("00000a (000014)", &sut.format_byte_offset());
    sut.increase_position(10).unwrap();
    assert_eq!("000014 (00001e)", &sut.format_byte_offset());

    // note normally the radix will not change after initialization
    sut.set_radix(Radix::Decimal);
    assert_eq!("0000020 (0000030)", &sut.format_byte_offset());

    sut.set_radix(Radix::Hexadecimal);
    assert_eq!("000014 (00001e)", &sut.format_byte_offset());

    sut.set_radix(Radix::Octal);
    assert_eq!("0000024 (0000036)", &sut.format_byte_offset());

    // like GNU od, the byte offset is shown instead of the label
    sut.set_radix(Radix::NoPrefix);
    assert_eq!("(0000024)", &sut.format_byte_offset());

    sut.increase_position(10).unwrap();
    sut.set_radix(Radix::Octal);
    assert_eq!("0000036 (0000050)", &sut.format_byte_offset());
}

#[test]
fn test_increase_position_overflow() {
    let max = i64::MAX as u64;
    let mut sut = InputOffset::new(Radix::Decimal, max - 16, None);
    assert!(sut.increase_position(16).is_ok());
    assert_eq!(max.to_string(), sut.format_byte_offset());
    assert!(sut.increase_position(1).is_err());
    assert!(checked_offset_add(u64::MAX, 1).is_err());
}
