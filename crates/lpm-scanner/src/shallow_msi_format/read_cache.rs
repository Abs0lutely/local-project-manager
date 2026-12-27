use std::{
    cell::Cell,
    io::{self, Read, Seek, SeekFrom},
};

const WINDOW_BYTES: usize = 512;
const MINI_SECTOR_BYTES: usize = 64;

/// Buffers small reads on a newly opened, pinned regular file. Only bytes
/// already saved by a cache hit can fund read-ahead. The caller's cumulative
/// logical byte budget therefore bounds the underlying reads as well.
pub(super) struct ReadCache<'a, F> {
    file: &'a mut F,
    logical_bytes: &'a Cell<u64>,
    physical_bytes: u64,
    position: u64,
    file_position: u64,
    window_start: u64,
    window_len: usize,
    window: [u8; WINDOW_BYTES],
}

impl<'a, F> ReadCache<'a, F> {
    pub(super) fn new(file: &'a mut F, logical_bytes: &'a Cell<u64>) -> Self {
        Self {
            file,
            logical_bytes,
            physical_bytes: 0,
            position: 0,
            file_position: 0,
            window_start: 0,
            window_len: 0,
            window: [0; WINDOW_BYTES],
        }
    }
}

impl<F: Read + Seek> Read for ReadCache<'_, F> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() {
            return Ok(0);
        }
        let offset = self.position.checked_sub(self.window_start);
        if let Some(offset) = offset.filter(|&n| n < self.window_len as u64) {
            let start = offset as usize;
            let count = output.len().min(self.window_len - start);
            output[..count].copy_from_slice(&self.window[start..start + count]);
            self.position += count as u64;
            return Ok(count);
        }

        // A virtual seek that never leads to a read needs no file I/O.
        if self.file_position != self.position {
            self.file.seek(SeekFrom::Start(self.position))?;
            self.file_position = self.position;
        }
        if offset != Some(self.window_len as u64) || output.len() > WINDOW_BYTES - self.window_len {
            self.window_start = self.position;
            self.window_len = 0;
        }
        if output.len() >= WINDOW_BYTES {
            self.window_len = 0;
            let read = self.file.read(output)?;
            self.physical_bytes += read as u64;
            self.file_position += read as u64;
            self.position += read as u64;
            return Ok(read);
        }

        let start = self.window_len;
        let credit = self.logical_bytes.get().saturating_sub(self.physical_bytes) as usize;
        // Speculative bytes stay in the same CFB mini-sector. A parser
        // request that spans sectors is still read in full.
        let sector_left = MINI_SECTOR_BYTES - (self.position % MINI_SECTOR_BYTES as u64) as usize;
        let requested = output.len();
        let limit = (requested + credit)
            .min(sector_left.max(requested))
            .min(WINDOW_BYTES - start);
        let read = match self.file.read(&mut self.window[start..start + limit]) {
            Err(error) if limit > requested && error.kind() != io::ErrorKind::Interrupted => {
                // A speculative read must not turn an otherwise readable
                // metadata request into a content-unavailable decision.
                self.file.read(&mut self.window[start..start + requested])?
            }
            result => result?,
        };
        self.physical_bytes += read as u64;
        self.file_position += read as u64;
        self.window_len += read;
        let count = requested.min(read);
        output[..count].copy_from_slice(&self.window[start..start + count]);
        self.position += count as u64;
        Ok(count)
    }
}

impl<F: Seek> Seek for ReadCache<'_, F> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let offset = match position {
            SeekFrom::Start(offset) => offset,
            SeekFrom::Current(delta) => self
                .position
                .checked_add_signed(delta)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid MSI seek"))?,
            SeekFrom::End(_) => {
                let offset = self.file.seek(position)?;
                self.file_position = offset;
                // When the physical cursor is set inside a cached window,
                // do not leave it behind a subsequent sequential cache hit.
                if offset
                    .checked_sub(self.window_start)
                    .is_some_and(|n| n < self.window_len as u64)
                {
                    self.window_len = 0;
                }
                offset
            }
        };
        self.position = offset;
        Ok(offset)
    }
}
