//! Changes to a closed file that must preserve its identity and permissions.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::Path;

pub struct EditFile {
    file: File,
    original: Vec<u8>,
}

impl EditFile {
    /// Check and write on the same handle. Reopening the path could truncate
    /// a different file or recreate a deleted one.
    pub fn open(path: &Path, max_bytes: u64) -> io::Result<Self> {
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file() {
            return Err(io::Error::other("Not a regular file"));
        }
        if meta.permissions().readonly() {
            return Err(io::Error::other("File is read-only"));
        }
        let mut options = OpenOptions::new();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            };
            options
                .share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let mut file = options.read(true).write(true).open(path)?;
        file.try_lock()?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() > max_bytes {
            return Err(io::Error::other("File changed on disk"));
        }
        let mut original = Vec::new();
        (&mut file)
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut original)?;
        if original.len() as u64 > max_bytes {
            return Err(io::Error::other("File changed on disk"));
        }
        Ok(Self { file, original })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.original
    }

    pub fn replace(mut self, bytes: &[u8]) -> io::Result<()> {
        if let Err(error) = overwrite(&mut self.file, bytes) {
            if let Err(restore) = overwrite(&mut self.file, &self.original) {
                return Err(io::Error::other(format!(
                    "{error}. Could not restore the original: {restore}"
                )));
            }
            return Err(error);
        }
        Ok(())
    }
}

fn overwrite(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    file.rewind()?;
    file.write_all(bytes)?;
    file.set_len(bytes.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_binary_replacement_trims_the_tail_and_keeps_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo");
        fs::write(&path, [0, 0xFE, 0xFF, 5]).unwrap();
        let permissions = fs::metadata(&path).unwrap().permissions();
        assert!(EditFile::open(&path, 3).is_err());
        let file = EditFile::open(&path, 4).unwrap();
        assert_eq!(file.bytes(), [0, 0xFE, 0xFF, 5]);
        file.replace(&[0xFF, 3]).unwrap();
        assert_eq!(fs::read(&path).unwrap(), [0xFF, 3]);
        assert_eq!(fs::metadata(&path).unwrap().permissions(), permissions);
    }
}
