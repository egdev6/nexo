//! The per-source cache (docs/private-sources.md section 5).
//!
//! Each source has `private-sources/<id>/cache.json` and an `images/` directory under the app
//! data directory. `cache.json` holds the verbatim catalog, its signature and `verifiedAt`,
//! replaced as one atomic rename like the official cache, and it is verified again against the
//! pinned key on every read: a copy that does not verify counts as never loaded. Private
//! documents never enter the official cache, and nothing here is reachable from the webview.
use super::entry::valid_source_id;
use super::key::PinnedKey;
use super::verify::{self, Verified};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::{ErrorKind, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const CACHE_NAME: &str = "cache.json";
/// The most a cache file may have: a catalog and a signature, each possibly escaped in JSON.
const MAX_CACHE_BYTES: u64 = 8 * 1024 * 1024;
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CacheFile {
    catalog: String,
    signature: String,
    verified_at: String,
}

/// A cached copy that verified against the pinned key when it was read.
#[derive(Clone, Debug)]
pub(crate) struct CachedCopy {
    pub verified: Verified,
    /// When this copy was accepted, as written: informational.
    pub verified_at: String,
}

pub(crate) struct Cache {
    root: PathBuf,
}

impl Cache {
    /// `root` is `private-sources` under the app data directory.
    pub(crate) fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// A source's directory, or `None` for anything that is not an id Nexo generates: an id never
    /// comes from the user or the network, and no other text becomes a path component.
    pub(crate) fn source_dir(&self, id: &str) -> Option<PathBuf> {
        valid_source_id(id).then(|| self.root.join(id))
    }

    pub(crate) fn images_dir(&self, id: &str) -> Option<PathBuf> {
        self.source_dir(id).map(|dir| dir.join("images"))
    }

    /// The cached copy, verified again now, or `None` when there is none, it cannot be read or
    /// parsed, or it does not verify against `key`. Nothing is deleted for failing to verify.
    pub(crate) fn read(&self, id: &str, key: &PinnedKey) -> Option<CachedCopy> {
        let path = self.source_dir(id)?.join(CACHE_NAME);
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(MAX_CACHE_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_CACHE_BYTES {
            return None;
        }
        let file: CacheFile = serde_json::from_slice(&bytes).ok()?;
        nexo_catalog::parse_generated_at(&file.verified_at).ok()?;
        let verified = verify::reverify(key, &file.catalog, &file.signature)?;
        Some(CachedCopy {
            verified,
            verified_at: file.verified_at,
        })
    }

    /// Replace the cached copy as one atomic rename. On any failure the previous copy stays.
    pub(crate) fn write(
        &self,
        id: &str,
        verified: &Verified,
        verified_at: &str,
    ) -> Result<(), String> {
        let directory = self.source_dir(id).ok_or("nexo.privateSource.refused")?;
        let text = serde_json::to_vec(&CacheFile {
            catalog: verified.text.clone(),
            signature: verified.signature.clone(),
            verified_at: verified_at.to_owned(),
        })
        .map_err(|error| error.to_string())?;
        std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        let temporary = directory.join(format!(
            ".cache-{}-{}.tmp",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        let mut created = false;
        let result = (|| -> std::io::Result<()> {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            created = true;
            file.write_all(&text)?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&temporary, directory.join(CACHE_NAME))
        })();
        if result.is_err() && created {
            let _ = std::fs::remove_file(&temporary);
        }
        result.map_err(|error| error.to_string())
    }

    /// Delete a source's directory: the cache and its images. A directory that is not there is
    /// not an error.
    pub(crate) fn remove(&self, id: &str) -> Result<(), String> {
        let directory = self.source_dir(id).ok_or("nexo.privateSource.refused")?;
        match std::fs::remove_dir_all(directory) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }

    /// Delete the directories of sources that no entry owns (an add or a remove that stopped
    /// half way), and only those: files and directories with other names are not Nexo's.
    pub(crate) fn remove_orphans(&self, keep: &HashSet<String>) -> Result<usize, String> {
        let listing = match std::fs::read_dir(&self.root) {
            Ok(listing) => listing,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(0),
            Err(error) => return Err(error.to_string()),
        };
        let mut removed = 0;
        for entry in listing {
            let entry = entry.map_err(|error| error.to_string())?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let is_directory = entry.file_type().is_ok_and(|kind| kind.is_dir());
            if is_directory && valid_source_id(name) && !keep.contains(name) {
                self.remove(name)?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}

#[cfg(test)]
#[path = "cache_tests.rs"]
mod tests;
