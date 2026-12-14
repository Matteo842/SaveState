//! The file that holds a QCOW2 image: a real file, or bytes in memory for
//! tests and fuzzing. Offsets are host offsets (positions in the `.qcow2`
//! file), never guest disk offsets.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};

pub trait HostFile {
    /// Current length in bytes.
    ///
    /// # Errors
    /// The system cannot tell.
    fn host_len(&mut self) -> io::Result<u64>;

    /// Fills `buffer` from `offset`. Returns how many bytes were read: less
    /// than asked only at the end of the file.
    ///
    /// # Errors
    /// The read failed.
    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> io::Result<usize>;

    /// Writes all of `data` at `offset`; writing at the end makes the file
    /// longer.
    ///
    /// # Errors
    /// The write failed.
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()>;

    /// Cuts (or extends with zeros) the file to `len` bytes.
    ///
    /// # Errors
    /// The system refused.
    fn set_len(&mut self, len: u64) -> io::Result<()>;

    /// Waits until everything written is on the disk (`fsync`).
    ///
    /// # Errors
    /// The system reported a write failure.
    fn sync(&mut self) -> io::Result<()>;
}

impl HostFile for File {
    fn host_len(&mut self) -> io::Result<u64> {
        Ok(self.metadata()?.len())
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> io::Result<usize> {
        self.seek(SeekFrom::Start(offset))?;
        let mut filled = 0;
        while filled < buffer.len() {
            match self.read(&mut buffer[filled..]) {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(filled)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        self.seek(SeekFrom::Start(offset))?;
        self.write_all(data)
    }

    fn set_len(&mut self, len: u64) -> io::Result<()> {
        File::set_len(self, len)
    }

    fn sync(&mut self) -> io::Result<()> {
        self.flush()?;
        self.sync_all()
    }
}

/// An image held in memory.
impl HostFile for Vec<u8> {
    fn host_len(&mut self) -> io::Result<u64> {
        Ok(self.as_slice().len() as u64)
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> io::Result<usize> {
        let start = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(self.as_slice().len());
        let available = &self[start..];
        let count = available.len().min(buffer.len());
        buffer[..count].copy_from_slice(&available[..count]);
        Ok(count)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        let start = usize::try_from(offset).map_err(io::Error::other)?;
        let end = start
            .checked_add(data.len())
            .ok_or_else(|| io::Error::other("write past the address space"))?;
        if end > self.as_slice().len() {
            self.resize(end, 0);
        }
        self[start..end].copy_from_slice(data);
        Ok(())
    }

    fn set_len(&mut self, len: u64) -> io::Result<()> {
        let len = usize::try_from(len).map_err(io::Error::other)?;
        self.resize(len, 0);
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }
}
