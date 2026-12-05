//! Native catalog source for installation authorization.
//!
//! The v5 feed is read first and the frozen v4 feed is the fallback, mirroring the webview
//! loader. This is not an authorization by itself. A transaction must obtain a new catalog
//! at the action boundary and another immediately before spawning, then revalidate its
//! selection. Cache contents and renderer-provided documents cannot construct this type.

use crate::install_download::{Body, Network, ResponseKind};
use nexo_catalog::{Catalog, CatalogApp};
use std::time::Duration;

/// Preferred feed: v4 plus the app-scoped widget actions.
pub const OFFICIAL_V5_FEED: &str = "https://egdev6.github.io/nexo-catalog/v5/catalog.json";
/// Frozen at the Nexo 0.3.0 contract: installed 0.3.x clients read only this one.
pub const OFFICIAL_V4_FEED: &str = "https://egdev6.github.io/nexo-catalog/v4/catalog.json";
pub const FEED_LIMIT: u64 = 2 * 1024 * 1024;
/// One budget for the whole fetch, including the v4 fallback.
pub const FEED_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedError {
    Network,
    Timeout,
    InvalidResponse,
    TooLarge,
    LengthMismatch,
    InvalidCatalog,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionError {
    NotOfficial,
    MissingKey,
    UnsupportedInstaller,
    Changed,
}

/// The catalog's keyed-release contract is limited to x64 Tauri NSIS setup assets.
/// URL trust is validated separately by the catalog and the download stage.
pub(crate) fn is_x64_nsis_asset(input: &str) -> bool {
    url::Url::parse(input).ok().is_some_and(|url| {
        url.path_segments()
            .and_then(|mut segments| segments.next_back())
            .is_some_and(|asset| asset.ends_with("_x64-setup.exe"))
    })
}

#[derive(Debug)]
pub struct FreshCatalog {
    catalog: Catalog,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    app: CatalogApp,
}

impl FreshCatalog {
    /// The complete fresh catalog is needed to preserve shared-match detection semantics.
    #[cfg(any(windows, test))]
    pub(crate) fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// Select by official ID only. Validated v4 entries without keys remain display-only.
    pub fn select(&self, id: &str) -> Result<Selection, SelectionError> {
        let app = self
            .catalog
            .apps
            .iter()
            .find(|app| app.id == id)
            .ok_or(SelectionError::NotOfficial)?;
        if app.updater_public_key.is_none() {
            return Err(SelectionError::MissingKey);
        }
        if !is_x64_nsis_asset(&app.installer_url) {
            return Err(SelectionError::UnsupportedInstaller);
        }
        Ok(Selection { app: app.clone() })
    }
}

impl Selection {
    pub fn app(&self) -> &CatalogApp {
        &self.app
    }

    /// Recheck the selected release and detection identity against a new successful fetch.
    pub fn revalidate(&self, current: &FreshCatalog) -> Result<Selection, SelectionError> {
        let selection = current
            .select(&self.app.id)
            .map_err(|_| SelectionError::Changed)?;
        let before = &self.app;
        let after = &selection.app;
        if before.installer_url != after.installer_url
            || before.updater_public_key != after.updater_public_key
            || before.version != after.version
            || before.detection != after.detection
        {
            return Err(SelectionError::Changed);
        }
        Ok(selection)
    }
}

pub trait CatalogFeed: Sync {
    fn fetch(&self) -> impl std::future::Future<Output = Result<FreshCatalog, FeedError>> + Send;
}

pub struct NativeFeed<N> {
    network: N,
    platform: Option<String>,
}

impl<N> NativeFeed<N> {
    pub fn new(network: N) -> Self {
        Self {
            network,
            platform: crate::platform::platform_key(),
        }
    }

    #[cfg(test)]
    pub(crate) fn for_platform(network: N, platform: Option<&str>) -> Self {
        Self {
            network,
            platform: platform.map(str::to_owned),
        }
    }
}

/// The server answered, but not with a usable catalog of that feed's version, so the other
/// feed may still be fine. No answer at all (network failure, timeout) says nothing about v5.
fn unusable(error: FeedError) -> bool {
    matches!(
        error,
        FeedError::InvalidResponse
            | FeedError::TooLarge
            | FeedError::LengthMismatch
            | FeedError::InvalidCatalog
    )
}

/// Read one whole response from exactly `url`, bounded to `limit` bytes.
///
/// The request must be answered with a plain 200 from that same URL: a redirect, another status
/// or a different final URL is an invalid response, and a body that is larger than `limit` or
/// disagrees with its declared length is refused as it streams, never buffered whole first.
/// Shared by the official feed and by private sources, which differ only in the limit.
pub(crate) async fn read_bounded<N: Network>(
    network: &N,
    url: &str,
    limit: u64,
) -> Result<Vec<u8>, FeedError> {
    let response = network.get(url).await.map_err(|_| FeedError::Network)?;
    if response.effective_url != url {
        return Err(FeedError::InvalidResponse);
    }
    let ResponseKind::Ok { length, mut body } = response.kind else {
        return Err(FeedError::InvalidResponse);
    };
    if length.is_some_and(|length| length > limit) {
        return Err(FeedError::TooLarge);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = body.next().await.map_err(|_| FeedError::Network)? {
        if chunk.is_empty() {
            return Err(FeedError::InvalidResponse);
        }
        let received = (bytes.len() as u64)
            .checked_add(chunk.len() as u64)
            .ok_or(FeedError::TooLarge)?;
        if received > limit {
            return Err(FeedError::TooLarge);
        }
        if length.is_some_and(|length| received > length) {
            return Err(FeedError::LengthMismatch);
        }
        bytes.extend_from_slice(&chunk);
    }
    if length.is_some_and(|length| length != bytes.len() as u64) {
        return Err(FeedError::LengthMismatch);
    }
    Ok(bytes)
}

impl<N: Network> NativeFeed<N> {
    /// Read one whole response from exactly `url`, bounded in size, as UTF-8 text.
    async fn download(&self, url: &str) -> Result<String, FeedError> {
        let bytes = read_bounded(&self.network, url, FEED_LIMIT).await?;
        String::from_utf8(bytes).map_err(|_| FeedError::InvalidCatalog)
    }

    async fn fetch_v5(&self) -> Result<Catalog, FeedError> {
        let text = self.download(OFFICIAL_V5_FEED).await?;
        let document =
            nexo_catalog::parse_catalog_v5(&text).map_err(|_| FeedError::InvalidCatalog)?;
        Ok(nexo_catalog::project_catalog_v5(
            &document,
            self.platform_key(),
        ))
    }

    async fn fetch_v4(&self) -> Result<Catalog, FeedError> {
        let text = self.download(OFFICIAL_V4_FEED).await?;
        let document =
            nexo_catalog::parse_catalog_v4(&text).map_err(|_| FeedError::InvalidCatalog)?;
        Ok(nexo_catalog::project_catalog_v4(
            &document,
            self.platform_key(),
        ))
    }

    fn platform_key(&self) -> &str {
        self.platform.as_deref().unwrap_or("")
    }
}

impl<N: Network> CatalogFeed for NativeFeed<N> {
    async fn fetch(&self) -> Result<FreshCatalog, FeedError> {
        let fetch = async {
            let catalog = match self.fetch_v5().await {
                // Each fetch starts at v5 again; the fallback is never remembered.
                Err(error) if unusable(error) => self.fetch_v4().await?,
                other => other?,
            };
            Ok(FreshCatalog { catalog })
        };
        tokio::time::timeout(FEED_TIMEOUT, fetch)
            .await
            .map_err(|_| FeedError::Timeout)?
    }
}

#[cfg(test)]
#[path = "install_feed_tests.rs"]
mod tests;
