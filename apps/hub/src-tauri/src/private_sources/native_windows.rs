//! The Windows file dialog and the real disk for file sources. Everything platform-neutral is
//! tested through fakes; this is only the thin system layer, which mirrors `local_apps::windows`.
use super::commands::PickKind;
use super::files::{ReadError, SourceFiles};
use crate::local_apps::windows::SystemFs;
use crate::local_apps::{ExecutableFs, FileKind, FsError};
use std::io::Read;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT},
    UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OFN_DONTADDTORECENT, OFN_FILEMUSTEXIST,
        OFN_NOCHANGEDIR, OFN_NODEREFERENCELINKS, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    },
};

/// The fixed-drive checks of local apps, and a read that never follows a link.
pub(crate) struct SystemFiles;

impl ExecutableFs for SystemFiles {
    fn fixed_disk(&self, root: &str) -> bool {
        SystemFs.fixed_disk(root)
    }

    fn inspect(&self, path: &str) -> Result<FileKind, FsError> {
        SystemFs.inspect(path)
    }
}

impl SourceFiles for SystemFiles {
    fn read(&self, path: &str, limit: u64) -> Result<Vec<u8>, ReadError> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    ReadError::Missing
                } else {
                    ReadError::Io
                }
            })?;
        let metadata = file.metadata().map_err(|_| ReadError::Io)?;
        if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(ReadError::Refused);
        }
        let mut bytes = Vec::new();
        file.take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| ReadError::Io)?;
        if bytes.len() as u64 > limit {
            return Err(ReadError::TooLarge);
        }
        Ok(bytes)
    }
}

/// Ask for one file. `Ok(None)` is the user cancelling.
pub(crate) fn pick_path(owner: isize, kind: PickKind) -> Result<Option<String>, String> {
    let filter: Vec<u16> = match kind {
        PickKind::Catalog => "Catalog (*.json)\0*.json\0All files\0*.*\0\0",
        PickKind::Key => "Public key (*.pub)\0*.pub\0All files\0*.*\0\0",
    }
    .encode_utf16()
    .collect();
    let mut path = vec![0_u16; 32768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as _,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        Flags: OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_NODEREFERENCELINKS
            | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return if unsafe { CommDlgExtendedError() } == 0 {
            Ok(None)
        } else {
            Err("nexo.privateSource.dialogFailed".into())
        };
    }
    let length = path
        .iter()
        .position(|word| *word == 0)
        .ok_or("nexo.privateSource.refused")?;
    Ok(Some(
        String::from_utf16(&path[..length]).map_err(|_| "nexo.privateSource.refused")?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(std::path::PathBuf);
    impl Scratch {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "nexo-private-sources-native-{}",
                std::process::id()
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reads_are_bounded_and_report_what_they_could_not_do() {
        let scratch = Scratch::new();
        let file = scratch.0.join("catalog.json");
        std::fs::write(&file, b"catalog").unwrap();
        let path = file.to_str().unwrap();
        assert_eq!(SystemFiles.read(path, 7), Ok(b"catalog".to_vec()));
        assert_eq!(SystemFiles.read(path, 6), Err(ReadError::TooLarge));
        let missing = scratch.0.join("missing.json");
        assert_eq!(
            SystemFiles.read(missing.to_str().unwrap(), 100),
            Err(ReadError::Missing)
        );
    }
}
