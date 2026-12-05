//! The pictures of private sources (docs/private-sources.md section 4).
//!
//! After a document is verified and accepted, native code downloads the `iconUrl` and `artUrl` of
//! its apps, checks them and serves each as a data URL on demand; the webview never requests
//! these URLs. A rejected document, or the add preview, triggers no request.
//!
//! - Transport: the hub's HTTPS client (HTTPS only, no redirects, no credentials), 8 seconds per
//!   picture, at most 4 at once; the URL names a DNS host, not an IP literal or `localhost`.
//! - Type: from the first bytes, never from `Content-Type` or the URL: PNG, JPEG or WebP. SVG and
//!   anything else is rejected because it can carry script and external references.
//! - Size: icons 512 KiB and 512 by 512, art 1 MiB and 2048 by 2048, 16 MiB and at most 128
//!   pictures per source. A source that is full asks for nothing more. Dimensions come from the
//!   header and nothing is decoded.
//! - Cache: per source, removed with it; a picture is downloaded again only if its URL changed or
//!   its file is missing. One bad picture never fails the source.
//! - Staleness: a sync is background work that outlives the call that started it, so every change
//!   to a source's folder goes through a [`Guard`] that checks the source is still the one the
//!   work was planned for.
use super::cache::Cache;
use super::join::{Job as Task, join_all};
use crate::image_formats::{self, Image};
use crate::install_download::Network;
use crate::install_feed::{FeedError, read_bounded};
use nexo_catalog::PrivateCatalog;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use url::{Host, Url};

pub(crate) const ICON_BYTES: u64 = 512 * 1024;
pub(crate) const ICON_DIMENSION: u32 = 512;
pub(crate) const ART_BYTES: u64 = 1024 * 1024;
pub(crate) const ART_DIMENSION: u32 = 2048;
pub(crate) const SOURCE_BYTES: u64 = 16 * 1024 * 1024;
/// Most pictures a source asks for. A signed catalog can list as many apps as fit in 2 MiB, and
/// every picture is a request from this PC to a host the catalog names. A private source is its
/// owner's own handful of apps, so 128 covers 64 apps with an icon and art, or 128 with one; an app
/// past that shows its initial, as one whose picture failed does.
pub(crate) const MAX_JOBS: usize = 128;
pub(crate) const IMAGE_TIMEOUT: Duration = Duration::from_secs(8);
pub(crate) const PARALLEL: usize = 4;
const MAX_URL_BYTES: usize = 2048;
const EXTENSIONS: [&str; 3] = ["png", "jpg", "webp"];
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Kind {
    Icon,
    Art,
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Icon => "icon",
            Self::Art => "art",
        }
    }

    fn max_bytes(self) -> u64 {
        match self {
            Self::Icon => ICON_BYTES,
            Self::Art => ART_BYTES,
        }
    }

    fn max_dimension(self) -> u32 {
        match self {
            Self::Icon => ICON_DIMENSION,
            Self::Art => ART_DIMENSION,
        }
    }
}

/// One picture of one app of a source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Job {
    pub app_id: String,
    pub kind: Kind,
    /// As the catalog wrote it: the cache is keyed by this text.
    pub url: String,
}

/// What became of one picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// A valid file for this URL was already there: nothing was requested.
    AlreadyCached,
    Stored,
    /// The URL is not one that is requested.
    Refused,
    /// The request failed, was answered with anything but a plain 200, or took too long.
    Unavailable,
    /// What arrived is not a PNG, JPEG or WebP within the limits, or is too large.
    Invalid,
    /// Keeping it would take the source past its total, or the source is already full.
    OverBudget,
    /// The source asks for more than [`MAX_JOBS`] pictures: this one is past the last it fetches.
    TooMany,
    /// The source is no longer stored as this work was planned (it was removed, replaced under
    /// the same id or its key changed), or newer work for it replaced this one. Nothing was
    /// stored and nothing deleted for it.
    Superseded,
    StorageFailed,
}

/// What a picture sync needs from its caller to stay correct while it waits for the network.
///
/// The source a sync was planned for can be removed, replaced under the same id or checked again
/// before a picture arrives. Every change to the source's folder therefore happens inside
/// [`Guard::while_current`], never between a check and its use.
pub(crate) trait Guard {
    /// Run `action` only if the work is still the newest for the source as it is stored, and keep
    /// it so until `action` returns: nothing may remove, replace or add the source meanwhile.
    /// `None` means it is not, and `action` did not run.
    fn while_current<T>(&self, action: impl FnOnce() -> T) -> Option<T>;
}

/// The pictures to fetch for the apps a catalog serves on this platform: each app's icon, then
/// its art, for at most [`MAX_JOBS`] pictures: the first apps win.
pub(crate) fn plan(catalog: &PrivateCatalog) -> Vec<Job> {
    let mut jobs = Vec::new();
    for app in &catalog.apps {
        for (kind, url) in [(Kind::Icon, &app.icon_url), (Kind::Art, &app.art_url)] {
            let Some(url) = url else { continue };
            if jobs.len() == MAX_JOBS {
                return jobs;
            }
            jobs.push(Job {
                app_id: app.id.clone(),
                kind,
                url: url.clone(),
            });
        }
    }
    jobs
}

/// 64-bit FNV-1a: a cache key, not a security measure. The catalog's author is the one the user
/// trusts, so nothing here has to resist a collision.
fn fnv1a(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// The file name without its extension. It holds neither the app id nor the URL: ids such as
/// `con` are reserved device names on Windows, and a URL is not a file name.
fn stem(job: &Job) -> String {
    format!(
        "{:016x}-{}-{:016x}",
        fnv1a(&job.app_id),
        job.kind.name(),
        fnv1a(&job.url)
    )
}

/// The URL to request, in the form the client reports back (the fetch requires the final URL to
/// equal the requested one), or `None` for anything that is not requested: HTTPS only, no
/// credentials, at most 2048 bytes, and a DNS host: not an IP literal, in any notation, and not
/// `localhost`. A name that resolves to a private address is not stopped.
fn request_url(url: &str) -> Option<String> {
    if url.len() > MAX_URL_BYTES {
        return None;
    }
    let parsed = Url::parse(url).ok()?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let Some(Host::Domain(domain)) = parsed.host() else {
        return None;
    };
    let domain = domain.trim_end_matches('.').to_ascii_lowercase();
    if domain.is_empty() || domain == "localhost" || domain.ends_with(".localhost") {
        return None;
    }
    Some(parsed.to_string())
}

/// A stored picture, read and checked again: bounded read, then the same validation as a download.
fn read_valid(directory: &Path, job: &Job) -> Option<(Vec<u8>, Image)> {
    let stem = stem(job);
    for extension in EXTENSIONS {
        let Ok(file) = std::fs::File::open(directory.join(format!("{stem}.{extension}"))) else {
            continue;
        };
        let mut bytes = Vec::new();
        if file
            .take(job.kind.max_bytes() + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.len() as u64 > job.kind.max_bytes()
        {
            continue;
        }
        if let Some(image) = image_formats::detect(&bytes, job.kind.max_dimension()) {
            return Some((bytes, image));
        }
    }
    None
}

/// One validated picture as a data URL, typed by its bytes, or `None`.
pub(crate) fn data_url(cache: &Cache, source_id: &str, job: &Job) -> Option<String> {
    let directory = cache.images_dir(source_id)?;
    let (bytes, image) = read_valid(&directory, job)?;
    Some(image_formats::data_url(&bytes, image.format.mime()))
}

async fn download<N: Network>(network: &N, job: &Job) -> Result<(Vec<u8>, Image), Outcome> {
    let url = request_url(&job.url).ok_or(Outcome::Refused)?;
    let read = tokio::time::timeout(
        IMAGE_TIMEOUT,
        read_bounded(network, &url, job.kind.max_bytes()),
    );
    let bytes = match read.await {
        Err(_) => return Err(Outcome::Unavailable),
        Ok(Err(FeedError::TooLarge)) => return Err(Outcome::Invalid),
        Ok(Err(_)) => return Err(Outcome::Unavailable),
        Ok(Ok(bytes)) => bytes,
    };
    let image = image_formats::detect(&bytes, job.kind.max_dimension()).ok_or(Outcome::Invalid)?;
    Ok((bytes, image))
}

/// Write a picture as one atomic rename, replacing any variant of the same stem.
fn store(directory: &Path, job: &Job, bytes: &[u8], extension: &str) -> std::io::Result<()> {
    let stem = stem(job);
    let temporary = directory.join(format!(
        ".{stem}-{}-{}.tmp",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        for other in EXTENSIONS.iter().filter(|other| **other != extension) {
            let _ = std::fs::remove_file(directory.join(format!("{stem}.{other}")));
        }
        std::fs::rename(&temporary, directory.join(format!("{stem}.{extension}")))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

/// Remove every file of the images directory that is not a kept picture: pictures of URLs that
/// changed or apps that left the catalog, and leftovers of an interrupted write.
fn prune(directory: &Path, keep: &HashSet<String>) {
    let Ok(listing) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in listing.flatten() {
        let name = entry.file_name();
        let kept = name
            .to_str()
            .and_then(|name| name.rsplit_once('.'))
            .is_some_and(|(stem, extension)| {
                keep.contains(stem) && EXTENSIONS.contains(&extension)
            });
        if !kept && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Bring a source's pictures in line with `jobs`: keep what is valid, download the rest (four at
/// a time, each within 8 seconds), keep the total within 16 MiB in plan order, and drop what no
/// job refers to. One bad picture never stops the others.
///
/// Downloads run without any lock, but nothing is written, made or deleted outside `guard`: the
/// folder is made inside it, each window of results is stored inside it and the final clean-up
/// runs inside it. Once the guard says the work is stale, the rest of the work is dropped and
/// nothing more is touched, so a removed source gets no folder back and a source added under its
/// id never receives the pictures of the one that was there before.
///
/// Nothing is requested once the source holds 16 MiB, nor for pictures past [`MAX_JOBS`].
pub(crate) async fn sync<N: Network>(
    network: &N,
    cache: &Cache,
    source_id: &str,
    jobs: &[Job],
    guard: &impl Guard,
) -> Vec<(Job, Outcome)> {
    let all = |outcome: Outcome| jobs.iter().map(|job| (job.clone(), outcome)).collect();
    let (Some(source), Some(directory)) =
        (cache.source_dir(source_id), cache.images_dir(source_id))
    else {
        return all(Outcome::StorageFailed);
    };
    // The folder is made only while the source is stored as planned: a removal cannot slip in
    // between the check and the creation and leave a folder behind.
    match guard.while_current(|| source.is_dir() && std::fs::create_dir_all(&directory).is_ok()) {
        None => return all(Outcome::Superseded),
        Some(false) => return all(Outcome::StorageFailed),
        Some(true) => {}
    }
    let mut results: Vec<Option<Outcome>> = vec![None; jobs.len()];
    let mut used = 0_u64;
    let mut missing = Vec::new();
    for (index, job) in jobs.iter().enumerate() {
        if index >= MAX_JOBS {
            results[index] = Some(Outcome::TooMany);
        } else if request_url(&job.url).is_none() {
            results[index] = Some(Outcome::Refused);
        } else if let Some((bytes, _)) = read_valid(&directory, job) {
            used += bytes.len() as u64;
            results[index] = Some(Outcome::AlreadyCached);
        } else {
            missing.push(index);
        }
    }
    let mut superseded = false;
    let mut pending = missing.as_slice();
    while !pending.is_empty() {
        // A full source asks for nothing more, now or on any later pass.
        if used >= SOURCE_BYTES {
            for &index in pending {
                results[index] = Some(Outcome::OverBudget);
            }
            break;
        }
        let (window, rest) = pending.split_at(PARALLEL.min(pending.len()));
        pending = rest;
        let downloads: Vec<Result<(Vec<u8>, Image), Outcome>> = join_all(
            window
                .iter()
                .map(|&index| Box::pin(download(network, &jobs[index])) as Task<'_, _>)
                .collect(),
        )
        .await;
        // The results are applied in plan order, so the budget does not depend on who finished
        // first, and in one guarded step, so the source cannot change between a check and a store.
        let applied = guard.while_current(|| {
            let mut applied = Vec::with_capacity(window.len());
            for (&index, downloaded) in window.iter().zip(downloads) {
                let outcome = match downloaded {
                    Err(outcome) => outcome,
                    Ok((bytes, image)) => {
                        let length = bytes.len() as u64;
                        if used + length > SOURCE_BYTES {
                            Outcome::OverBudget
                        } else if store(&directory, &jobs[index], &bytes, image.format.extension())
                            .is_ok()
                        {
                            used += length;
                            Outcome::Stored
                        } else {
                            Outcome::StorageFailed
                        }
                    }
                };
                applied.push((index, outcome));
            }
            applied
        });
        let Some(applied) = applied else {
            superseded = true;
            for &index in window.iter().chain(pending) {
                results[index] = Some(Outcome::Superseded);
            }
            break;
        };
        for (index, outcome) in applied {
            results[index] = Some(outcome);
        }
    }
    // A stale sync does not prune: what it did not keep may be what newer work just stored.
    if !superseded {
        let keep: HashSet<String> = jobs
            .iter()
            .zip(&results)
            .filter(|(_, outcome)| {
                matches!(outcome, Some(Outcome::AlreadyCached | Outcome::Stored))
            })
            .map(|(job, _)| stem(job))
            .collect();
        guard.while_current(|| prune(&directory, &keep));
    }
    jobs.iter()
        .cloned()
        .zip(results)
        .map(|(job, outcome)| (job, outcome.expect("every job has an outcome")))
        .collect()
}

#[cfg(test)]
#[path = "images_tests.rs"]
mod tests;
