//! The file dialog and the disk on platforms without them: private sources from a URL work
//! everywhere the hub runs, a file source needs the Windows dialog and file system.
use super::commands::PickKind;
use super::files::{ReadError, SourceFiles};
use crate::local_apps::{ExecutableFs, FileKind, FsError};

/// Refuses every path: there is no fixed-drive file policy to apply.
pub(crate) struct SystemFiles;

impl ExecutableFs for SystemFiles {
    fn fixed_disk(&self, _root: &str) -> bool {
        false
    }

    fn inspect(&self, _path: &str) -> Result<FileKind, FsError> {
        Err(FsError::Refused)
    }
}

impl SourceFiles for SystemFiles {
    fn read(&self, _path: &str, _limit: u64) -> Result<Vec<u8>, ReadError> {
        Err(ReadError::Refused)
    }
}

pub(crate) fn pick_path(_owner: isize, _kind: PickKind) -> Result<Option<String>, String> {
    Err("nexo.privateSource.dialogFailed".into())
}
