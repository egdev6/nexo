//! Reading a file source: the local-file policy (docs/private-sources.md D8) and bounded reads.
//!
//! A file source follows the same policy as a local app's executable or icon: an absolute path on
//! a fixed drive, no UNC path and no link anywhere in it, with every ancestor inspected and no
//! path canonicalized through a link. The path is re-checked at every read, never trusted from
//! the last time.
use super::entry::Location;
use crate::local_apps::{ExecutableFs, FileKind, FsError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadError {
    /// Something on the path, or the file, does not exist.
    Missing,
    /// The policy refuses the path, or it is not a plain file.
    Refused,
    /// The file is longer than the limit.
    TooLarge,
    /// The file could not be read.
    Io,
}

/// The disk, as a source needs it. `inspect` and `fixed_disk` are the local apps' file system.
pub(crate) trait SourceFiles: ExecutableFs + Sync {
    /// Read the whole file, or `TooLarge` when it is longer than `limit` bytes. An implementation
    /// must open the exact path it is given without following a link and read at most
    /// `limit + 1` bytes.
    fn read(&self, path: &str, limit: u64) -> Result<Vec<u8>, ReadError>;
}

/// The policy: a fixed drive, then every component inspected from the root, none of them a link,
/// every ancestor a directory and the last a plain file.
pub(crate) fn checked_path(fs: &impl ExecutableFs, path: &str) -> Result<(), ReadError> {
    let root = path.get(..3).ok_or(ReadError::Refused)?;
    if !fs.fixed_disk(root) {
        return Err(ReadError::Refused);
    }
    match fs.inspect(root) {
        Ok(FileKind::Directory) => {}
        Err(FsError::Missing) => return Err(ReadError::Missing),
        _ => return Err(ReadError::Refused),
    }
    let parts: Vec<&str> = path[3..].split('\\').collect();
    let mut current = root.to_owned();
    for (index, part) in parts.iter().enumerate() {
        if index != 0 {
            current.push('\\');
        }
        current.push_str(part);
        let last = index + 1 == parts.len();
        match fs.inspect(&current) {
            Err(FsError::Missing) => return Err(ReadError::Missing),
            Err(FsError::Refused) | Ok(FileKind::Reparse) => return Err(ReadError::Refused),
            Ok(FileKind::Directory) if last => return Err(ReadError::Refused),
            Ok(FileKind::File) if !last => return Err(ReadError::Refused),
            Ok(FileKind::Directory | FileKind::File) => {}
        }
    }
    Ok(())
}

/// Read a file location through the policy, at most `limit` bytes.
pub(crate) fn read_file(
    files: &impl SourceFiles,
    location: &Location,
    limit: u64,
) -> Result<Vec<u8>, ReadError> {
    let Location::File(path) = location else {
        return Err(ReadError::Refused);
    };
    checked_path(files, path)?;
    files.read(path, limit)
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
