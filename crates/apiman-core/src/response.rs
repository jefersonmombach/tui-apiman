//! Response models and bounded body storage.

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tempfile::{NamedTempFile, TempPath};

use crate::error::CoreError;

/// The default RAM limit of one response body.
pub const DEFAULT_RAM_LIMIT: u64 = 10 * 1024 * 1024;

/// Receives a response body in chunks. It moves the data to a file above the RAM limit.
pub struct ResponseBodyWriter {
    ram_limit: u64,
    body_limit: Option<u64>,
    temp_dir: Option<PathBuf>,
    buffer: Vec<u8>,
    file: Option<NamedTempFile>,
    length: u64,
}

impl ResponseBodyWriter {
    /// `temp_dir` of `None` selects the system temporary directory.
    pub fn new(ram_limit: u64, temp_dir: Option<&Path>) -> Self {
        Self {
            ram_limit,
            body_limit: None,
            temp_dir: temp_dir.map(Path::to_path_buf),
            buffer: Vec::new(),
            file: None,
            length: 0,
        }
    }

    /// Sets the maximum size of the body. `None` means no limit.
    pub fn with_body_limit(mut self, body_limit: Option<u64>) -> Self {
        self.body_limit = body_limit;
        self
    }

    /// Adds one chunk. A chunk that goes above the body limit gives an error before the write.
    pub fn write_chunk(&mut self, chunk: &[u8]) -> Result<(), CoreError> {
        let length = self.length + chunk.len() as u64;
        if let Some(limit) = self.body_limit
            && length > limit
        {
            return Err(CoreError::BodyTooLarge { limit });
        }
        if self.file.is_none() && length <= self.ram_limit {
            self.reserve(chunk.len());
            self.buffer.extend_from_slice(chunk);
        } else {
            self.write_to_file(chunk)?;
        }
        self.length = length;
        Ok(())
    }

    /// Grows the buffer, but never beyond the RAM limit.
    fn reserve(&mut self, additional: usize) {
        let needed = self.buffer.len() + additional;
        if needed > self.buffer.capacity() {
            let limit = usize::try_from(self.ram_limit).unwrap_or(usize::MAX);
            let target = self
                .buffer
                .capacity()
                .saturating_mul(2)
                .max(needed)
                .min(limit);
            self.buffer.reserve_exact(target - self.buffer.len());
        }
    }

    fn write_to_file(&mut self, chunk: &[u8]) -> Result<(), CoreError> {
        let directory = self.temp_dir.clone().unwrap_or_else(std::env::temp_dir);
        let fail = |error: io::Error| CoreError::io(&directory, &error);
        let file = match &mut self.file {
            Some(file) => file,
            empty => {
                // `tempfile` creates the file with access for the current user only.
                let mut file = NamedTempFile::new_in(&directory).map_err(fail)?;
                file.write_all(&self.buffer).map_err(fail)?;
                self.buffer = Vec::new();
                empty.insert(file)
            }
        };
        file.write_all(chunk).map_err(fail)
    }

    /// Completes the body.
    pub fn finish(self) -> Result<ResponseBody, CoreError> {
        let storage = match self.file {
            // The file is closed here. The path keeps the file until the body is dropped.
            Some(file) => Storage::Disk {
                file: file.into_temp_path(),
                length: self.length,
            },
            None => Storage::Memory(self.buffer),
        };
        Ok(ResponseBody(storage))
    }
}

/// The bytes of one response, in RAM or in a temporary file. A drop deletes the file.
pub struct ResponseBody(Storage);

enum Storage {
    Memory(Vec<u8>),
    /// The file is closed, so a body on disk holds no open file (FR-023).
    Disk {
        file: TempPath,
        length: u64,
    },
}

impl ResponseBody {
    /// The number of bytes.
    pub fn len(&self) -> u64 {
        match &self.0 {
            Storage::Memory(bytes) => bytes.len() as u64,
            Storage::Disk { length, .. } => *length,
        }
    }

    /// True for a body without bytes.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// True when the bytes are in a temporary file.
    pub fn is_on_disk(&self) -> bool {
        matches!(self.0, Storage::Disk { .. })
    }

    /// The bytes of a body in RAM. A body on disk gives `None`.
    pub fn bytes(&self) -> Option<&[u8]> {
        match &self.0 {
            Storage::Memory(bytes) => Some(bytes),
            Storage::Disk { .. } => None,
        }
    }

    /// Reads the body from the start.
    pub fn reader(&self) -> Result<Box<dyn Read + Send + '_>, CoreError> {
        match &self.0 {
            Storage::Memory(bytes) => Ok(Box::new(bytes.as_slice())),
            Storage::Disk { file, .. } => Ok(Box::new(open(file)?)),
        }
    }

    /// Reads bytes from an offset into the buffer. The result 0 means the end of the body: the
    /// offset is at or past the end, or the buffer is empty. A read fills the buffer unless the
    /// body ends first. A body on disk opens its file for this call only.
    pub fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<usize, CoreError> {
        if offset >= self.len() || buffer.is_empty() {
            return Ok(0);
        }
        match &self.0 {
            Storage::Memory(bytes) => {
                let start = usize::try_from(offset).unwrap_or(usize::MAX);
                let available = &bytes[start..];
                let count = available.len().min(buffer.len());
                buffer[..count].copy_from_slice(&available[..count]);
                Ok(count)
            }
            Storage::Disk { file, .. } => {
                let mut handle = open(file)?;
                handle
                    .seek(SeekFrom::Start(offset))
                    .map_err(|error| CoreError::io(file, &error))?;
                let mut filled = 0;
                while filled < buffer.len() {
                    match handle.read(&mut buffer[filled..]) {
                        Ok(0) => break,
                        Ok(count) => filled += count,
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                        Err(error) => return Err(CoreError::io(file, &error)),
                    }
                }
                Ok(filled)
            }
        }
    }
}

fn open(path: &Path) -> Result<File, CoreError> {
    File::open(path).map_err(|error| CoreError::io(path, &error))
}

impl fmt::Debug for ResponseBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResponseBody")
            .field("length", &self.len())
            .field("on_disk", &self.is_on_disk())
            .finish()
    }
}

/// The result of one request.
pub struct ResponseModel {
    /// The protocol crate selects the code.
    pub status: u32,
    /// Names and values. Repeated headers stay.
    pub headers: Vec<(String, String)>,
    pub elapsed: Duration,
    pub byte_size: u64,
    pub body: ResponseBody,
}

impl ResponseModel {
    /// Creates a response. The byte size is the body size.
    pub fn new(
        status: u32,
        headers: Vec<(String, String)>,
        elapsed: Duration,
        body: ResponseBody,
    ) -> Self {
        Self {
            status,
            headers,
            elapsed,
            byte_size: body.len(),
            body,
        }
    }
}

impl fmt::Debug for ResponseModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.headers.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("ResponseModel")
            .field("status", &self.status)
            .field("header_names", &names)
            .field("elapsed", &self.elapsed)
            .field("body", &self.body)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_capacity_stays_within_the_limit() {
        let mut writer = ResponseBodyWriter::new(100, None);
        for _ in 0..10 {
            writer.write_chunk(&[0; 10]).unwrap();
            assert!(writer.buffer.capacity() <= 100);
        }
        assert!(writer.file.is_none());
        writer.write_chunk(&[0; 1]).unwrap();
        assert_eq!(writer.buffer.capacity(), 0);
        assert_eq!(writer.finish().unwrap().len(), 101);
    }

    #[test]
    fn model_takes_the_size_of_the_body() {
        let mut writer = ResponseBodyWriter::new(DEFAULT_RAM_LIMIT, None);
        writer.write_chunk(b"abc").unwrap();
        let body = writer.finish().unwrap();
        let headers = vec![("Set-Cookie".to_owned(), "s3cret".to_owned())];
        let response = ResponseModel::new(200, headers, Duration::ZERO, body);
        assert_eq!(response.byte_size, 3);
        assert!(!format!("{response:?}").contains("s3cret"));
    }
}
