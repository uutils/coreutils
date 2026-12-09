// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore IOCTL FSCTL DISMOUNT

//! Reading and writing a Windows disk or volume such as `\\.\PhysicalDrive1`.
//!
//! Windows transfers whole sectors only, from aligned memory, and reports the
//! end of a disk as an error; [`Disk`] hides that. It also refuses writes to
//! the sectors of a mounted volume, so before writing to a disk every volume
//! on it is locked and dismounted; the locks last as long as the handles
//! [`lock_volumes`] returns.

use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Foundation::{ERROR_DISK_FULL, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_DEVICE_DISK, FILE_SHARE_READ, FILE_SHARE_WRITE, FindFirstVolumeW, FindNextVolumeW,
    FindVolumeClose, GetVolumePathNamesForVolumeNameW, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    DISK_EXTENT, DISK_GEOMETRY, FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, GET_LENGTH_INFORMATION,
    IOCTL_DISK_GET_DRIVE_GEOMETRY, IOCTL_DISK_GET_LENGTH_INFO, IOCTL_STORAGE_GET_DEVICE_NUMBER,
    STORAGE_DEVICE_NUMBER,
};

/// The most transferred in one request, and the size of the buffer every
/// transfer goes through.
const CHUNK: usize = 4 << 20;

/// The memory alignment of that buffer, more than any disk asks for.
const ALIGN: usize = 4096;

/// A disk or volume, read and written like a file.
///
/// Every transfer goes through an aligned buffer and covers whole sectors. A
/// write that covers part of a sector keeps the rest of it, as a block device
/// does on Linux. Reads stop at the end of the disk, and writes there fail
/// with `ERROR_DISK_FULL`.
pub struct Disk {
    file: File,
    len: u64,
    sector: u64,
    pos: u64,
    buffer: Vec<u8>,
    /// Where the aligned part of `buffer` starts.
    start: usize,
}

impl Disk {
    /// Wrap `file` if it is a disk or volume opened for reading, or give it
    /// back.
    pub fn new(file: File) -> Result<Self, File> {
        let mut length = GET_LENGTH_INFORMATION { Length: 0 };
        let mut geometry = DISK_GEOMETRY {
            Cylinders: 0,
            MediaType: 0,
            TracksPerCylinder: 0,
            SectorsPerTrack: 0,
            BytesPerSector: 0,
        };
        if ioctl(&file, IOCTL_DISK_GET_LENGTH_INFO, Some(&mut length)).is_err()
            || ioctl(&file, IOCTL_DISK_GET_DRIVE_GEOMETRY, Some(&mut geometry)).is_err()
        {
            return Err(file);
        }
        let sector = u64::from(geometry.BytesPerSector);
        let Ok(len) = u64::try_from(length.Length) else {
            return Err(file);
        };
        // Sector sizes are powers of two from 512 to 4096, which divide both
        // the buffer and the disk.
        if !sector.is_power_of_two() || sector > ALIGN as u64 || len % sector != 0 {
            return Err(file);
        }
        let buffer = vec![0; CHUNK + ALIGN];
        let start = buffer.as_ptr().align_offset(ALIGN);
        Ok(Self {
            file,
            len,
            sector,
            pos: 0,
            buffer,
            start,
        })
    }

    pub fn sync_all(&self) -> io::Result<()> {
        self.file.sync_all()
    }

    /// The whole sectors to transfer for the `len` bytes at the current
    /// position, up to a buffer's worth: their offset on the disk, and where
    /// the bytes start within them.
    fn span(&self, len: usize) -> (u64, usize, usize) {
        let first = self.pos - self.pos % self.sector;
        let end = (self.pos + len as u64)
            .next_multiple_of(self.sector)
            .min(first + CHUNK as u64);
        // Both fit in `CHUNK`.
        (first, (self.pos - first) as usize, (end - first) as usize)
    }

    /// How many of `len` bytes fit before the end of the disk.
    fn clamp(&self, len: usize) -> usize {
        usize::try_from(self.len.saturating_sub(self.pos)).map_or(len, |left| len.min(left))
    }
}

impl Read for Disk {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let want = self.clamp(buf.len());
        let mut done = 0;
        while done < want {
            let (offset, skip, size) = self.span(want - done);
            let sectors = &mut self.buffer[self.start..self.start + size];
            if let Err(e) = read_exact_at(&self.file, sectors, offset) {
                // Report what was read; the next read fails again.
                return if done == 0 { Err(e) } else { Ok(done) };
            }
            let n = (size - skip).min(want - done);
            buf[done..done + n].copy_from_slice(&sectors[skip..skip + n]);
            done += n;
            self.pos += n as u64;
        }
        Ok(done)
    }
}

impl Write for Disk {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !buf.is_empty() && self.pos >= self.len {
            return Err(io::Error::from_raw_os_error(ERROR_DISK_FULL as i32));
        }
        let want = self.clamp(buf.len());
        let mut done = 0;
        while done < want {
            let (offset, skip, size) = self.span(want - done);
            let n = (size - skip).min(want - done);
            let sector = self.sector as usize;
            let sectors = &mut self.buffer[self.start..self.start + size];
            let result = (|| {
                // Keep the parts of the first and last sectors not written.
                if skip > 0 {
                    read_exact_at(&self.file, &mut sectors[..sector], offset)?;
                }
                if skip + n < size {
                    let last = size - sector;
                    read_exact_at(&self.file, &mut sectors[last..], offset + last as u64)?;
                }
                sectors[skip..skip + n].copy_from_slice(&buf[done..done + n]);
                write_all_at(&self.file, sectors, offset)
            })();
            if let Err(e) = result {
                return if done == 0 { Err(e) } else { Ok(done) };
            }
            done += n;
            self.pos += n as u64;
        }
        Ok(done)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Disk {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let pos = match pos {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
        };
        self.pos = pos.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

fn read_exact_at(file: &File, mut buf: &mut [u8], mut offset: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match file.seek_read(buf, offset)? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            n => {
                buf = &mut buf[n..];
                offset += n as u64;
            }
        }
    }
    Ok(())
}

fn write_all_at(file: &File, mut buf: &[u8], mut offset: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match file.seek_write(buf, offset)? {
            0 => return Err(io::ErrorKind::WriteZero.into()),
            n => {
                buf = &buf[n..];
                offset += n as u64;
            }
        }
    }
    Ok(())
}

/// A volume on the disk that could not be locked, usually because a file on
/// it is open.
pub struct LockError {
    /// The volume's mount points, or its `\\?\Volume{...}` name if it has none.
    pub volume: String,
    pub error: io::Error,
}

/// If `path` is a whole disk, lock and dismount every volume on it and return
/// the handles that hold the locks. Returns no handles for anything else.
pub fn lock_volumes(path: &Path) -> Result<Vec<File>, LockError> {
    let Some(disk) = disk_number(path) else {
        return Ok(Vec::new());
    };
    let mut locked = Vec::new();
    for volume in volumes().map_err(|error| LockError {
        volume: path.display().to_string(),
        error,
    })? {
        if !volume_is_on_disk(&volume, disk) {
            continue;
        }
        let lock = || -> io::Result<File> {
            let handle = OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .open(&volume)?;
            // Locking fails if a file on the volume is open, and makes the
            // dismount safe: no one else has the volume open.
            ioctl::<()>(&handle, FSCTL_LOCK_VOLUME, None)?;
            ioctl::<()>(&handle, FSCTL_DISMOUNT_VOLUME, None)?;
            Ok(handle)
        };
        locked.push(lock().map_err(|error| LockError {
            volume: display_name(&volume),
            error,
        })?);
    }
    Ok(locked)
}

/// The disk number of `path` if it is a whole disk rather than a partition,
/// volume or other device.
fn disk_number(path: &Path) -> Option<u32> {
    // No access rights are needed to ask for the device number.
    let device = OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(path)
        .ok()?;
    let mut number = STORAGE_DEVICE_NUMBER::default();
    ioctl(&device, IOCTL_STORAGE_GET_DEVICE_NUMBER, Some(&mut number)).ok()?;
    (number.DeviceType == FILE_DEVICE_DISK && number.PartitionNumber == 0)
        .then_some(number.DeviceNumber)
}

/// `VOLUME_DISK_EXTENTS` with room for more than one extent: a count, then
/// the extents, laid out as in C.
#[repr(C)]
#[derive(Default)]
struct VolumeDiskExtents {
    count: u32,
    extents: [DISK_EXTENT; 32],
}

/// Whether any part of `volume` lies on disk number `disk`.
fn volume_is_on_disk(volume: &OsStr, disk: u32) -> bool {
    let Ok(handle) = OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(volume)
    else {
        return false;
    };
    let mut extents = VolumeDiskExtents::default();
    // Fails for CD-ROM drives and other volumes without disk extents. It also
    // fails with `ERROR_MORE_DATA` for a volume spanning more than 32 extents;
    // such a volume is left mounted, and writing over it fails as before.
    if ioctl(
        &handle,
        IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
        Some(&mut extents),
    )
    .is_err()
    {
        return false;
    }
    extents
        .extents
        .iter()
        .take(extents.count as usize)
        .any(|extent| extent.DiskNumber == disk)
}

/// The names of all volumes, as `\\?\Volume{...}` without a trailing separator.
fn volumes() -> io::Result<Vec<OsString>> {
    let mut name = [0u16; 64];
    // SAFETY: `name` is a writable buffer of the length passed.
    let find = unsafe { FindFirstVolumeW(name.as_mut_ptr(), name.len() as u32) };
    if find == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let mut volumes = Vec::new();
    loop {
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        // Opening `\\?\Volume{...}\` would open the root directory; without
        // the separator it opens the volume itself.
        let len = if name[..len].ends_with(&[u16::from(b'\\')]) {
            len - 1
        } else {
            len
        };
        volumes.push(OsString::from_wide(&name[..len]));
        // SAFETY: `find` is the open search handle; `name` is as above.
        if unsafe { FindNextVolumeW(find, name.as_mut_ptr(), name.len() as u32) } == 0 {
            break;
        }
    }
    // SAFETY: `find` is the open search handle, closed exactly once.
    unsafe { FindVolumeClose(find) };
    Ok(volumes)
}

/// The mount points of `volume` (such as `E:\`), or its name if it has none.
fn display_name(volume: &OsStr) -> String {
    let mut wide: Vec<u16> = volume.encode_wide().collect();
    wide.extend([u16::from(b'\\'), 0]);
    let mut paths = [0u16; 512];
    let mut len = 0;
    // SAFETY: `wide` is NUL-terminated; `paths` is a writable buffer of the
    // length passed and `len` a valid out-parameter.
    let ok = unsafe {
        GetVolumePathNamesForVolumeNameW(
            wide.as_ptr(),
            paths.as_mut_ptr(),
            paths.len() as u32,
            &raw mut len,
        )
    };
    // The result is a list of NUL-terminated strings ending in an empty one.
    let names: Vec<String> = if ok == 0 {
        Vec::new()
    } else {
        paths[..len as usize]
            .split(|&c| c == 0)
            .filter(|name| !name.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    };
    if names.is_empty() {
        volume.to_string_lossy().into_owned()
    } else {
        names.join(", ")
    }
}

/// Send a device control code with no input to `file`, filling `output` if
/// the code returns a structure.
fn ioctl<T>(file: &File, code: u32, output: Option<&mut T>) -> io::Result<()> {
    let (buffer, len) = output.map_or((std::ptr::null_mut(), 0), |output| {
        (std::ptr::from_mut(output).cast(), size_of::<T>() as u32)
    });
    let mut returned = 0;
    // SAFETY: `file` is an open handle. There is no input buffer. `buffer` is
    // null with a zero length, or points to a `T` of the length passed, which
    // the callers only use with `repr(C)` integer structures that any bytes
    // the system writes leave valid. `returned` is a valid out-parameter, and
    // the call is synchronous because no handle here is opened for overlapped
    // I/O.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle().cast(),
            code,
            std::ptr::null(),
            0,
            buffer,
            len,
            &raw mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
