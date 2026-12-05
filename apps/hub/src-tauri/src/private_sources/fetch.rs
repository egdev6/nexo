//! Fetching a source's `catalog.json` and `catalog.json.sig` (docs/private-sources.md section 2,
//! step 1).
//!
//! The limits are the installer's: 2 MiB for the catalog, 16 KiB for the signature, one 8 second
//! budget for the exchange, no redirects and a final URL equal to the requested one. The bounded
//! read is the one the official feed uses. Nothing is parsed here.
use super::entry::Location;
use super::files::{ReadError, SourceFiles, read_file};
use crate::install_download::{Network, SIGNATURE_LIMIT};
use crate::install_feed::{FEED_LIMIT, FEED_TIMEOUT, FeedError, read_bounded};
use std::time::Duration;

pub(crate) const CATALOG_LIMIT: u64 = FEED_LIMIT;
pub(crate) const SIGNATURE_BYTES: u64 = SIGNATURE_LIMIT;
pub(crate) const FETCH_TIMEOUT: Duration = FEED_TIMEOUT;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Fetched {
    /// `catalog.json` could not be read (network, timeout, HTTP error, redirect, over the limit,
    /// file missing or refused) or the signature request got no answer: nothing to judge.
    Unreadable,
    /// The catalog arrived. `signature` is `None` when the signature was answered with nothing
    /// usable (not found, a redirect, too large, refused by the file policy); otherwise it is the
    /// file's bytes without surrounding whitespace, which is not part of the base64.
    Pair {
        catalog: Vec<u8>,
        signature: Option<Vec<u8>>,
    },
}

fn trimmed(bytes: Vec<u8>) -> Vec<u8> {
    bytes.trim_ascii().to_vec()
}

/// Fetch both files of a source. Never fails: every failure is a [`Fetched`] value.
pub(crate) async fn fetch<N: Network>(
    network: &N,
    files: &impl SourceFiles,
    location: &Location,
) -> Fetched {
    match location {
        Location::Url(_) => fetch_url(network, location).await,
        Location::File(_) => fetch_file(files, location),
    }
}

async fn fetch_url<N: Network>(network: &N, location: &Location) -> Fetched {
    let signature_location = location.signature();
    let (Location::Url(catalog_url), Location::Url(signature_url)) =
        (location, &signature_location)
    else {
        return Fetched::Unreadable;
    };
    // Both requests share one budget and run together, so neither waits for the other.
    let exchange = async {
        tokio::join!(
            read_bounded(network, catalog_url, CATALOG_LIMIT),
            read_bounded(network, signature_url, SIGNATURE_BYTES),
        )
    };
    let Ok((catalog, signature)) = tokio::time::timeout(FETCH_TIMEOUT, exchange).await else {
        return Fetched::Unreadable;
    };
    let Ok(catalog) = catalog else {
        return Fetched::Unreadable;
    };
    match signature {
        Ok(bytes) => Fetched::Pair {
            catalog,
            signature: Some(trimmed(bytes)),
        },
        // No answer at all says nothing about the signature.
        Err(FeedError::Network | FeedError::Timeout) => Fetched::Unreadable,
        Err(_) => Fetched::Pair {
            catalog,
            signature: None,
        },
    }
}

fn fetch_file(files: &impl SourceFiles, location: &Location) -> Fetched {
    let Ok(catalog) = read_file(files, location, CATALOG_LIMIT) else {
        return Fetched::Unreadable;
    };
    match read_file(files, &location.signature(), SIGNATURE_BYTES) {
        Ok(bytes) => Fetched::Pair {
            catalog,
            signature: Some(trimmed(bytes)),
        },
        Err(ReadError::Io) => Fetched::Unreadable,
        Err(_) => Fetched::Pair {
            catalog,
            signature: None,
        },
    }
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
