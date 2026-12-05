//! The effective catalog (docs/private-sources.md section 6): the official catalog and the apps
//! the private sources serve, merged by identity.
//!
//! An app's identity is its bare `id`. The official catalog comes first, then the private sources
//! in the order they were added; the first occurrence of an id wins and a later one is ignored
//! whole (no merged fields, news, actions or pictures). The rule is evaluated every time it is
//! read and never stored, so it follows the data: a private app starts losing when the official
//! catalog adds its id and returns when it drops it.
//!
//! Only read-only paths use this (detection, open, duplicate candidates and the widget's list).
//! Install and update never do: they work on the official `FreshCatalog`, and the private apps
//! here are [`EffectiveApp`] values, not the official `CatalogApp`, so they cannot reach that path.
use super::cache::{Cache, CachedCopy};
use super::entry::PrivateSource;
use crate::config::Store;
use nexo_catalog::{
    Catalog, CatalogAction, CatalogApp, Detection, PrivateApp, project_private_catalog_v5,
};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

/// Who provides an app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Provider {
    /// The official catalog.
    Official,
    /// A private source: the id Nexo generated for it and the user's label.
    Source { id: String, label: String },
}

/// What a source declares, for the precedence rule: who it is and the ids of its apps.
pub(crate) struct Candidate<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub apps: Vec<&'a str>,
}

/// Apply the precedence rule. For each candidate, in the order given, one verdict per app: `None`
/// when the app is served, or the provider that already had its id when it is ignored. The
/// official ids come first, so they always win.
pub(crate) fn resolve(
    official: &[String],
    sources: &[Candidate<'_>],
) -> Vec<Vec<Option<Provider>>> {
    let mut owners: HashMap<&str, Provider> = official
        .iter()
        .map(|id| (id.as_str(), Provider::Official))
        .collect();
    let mut verdicts = Vec::with_capacity(sources.len());
    for source in sources {
        let mut verdict = Vec::with_capacity(source.apps.len());
        for &id in &source.apps {
            match owners.get(id) {
                Some(owner) => verdict.push(Some(owner.clone())),
                None => {
                    owners.insert(
                        id,
                        Provider::Source {
                            id: source.id.to_owned(),
                            label: source.label.to_owned(),
                        },
                    );
                    verdict.push(None);
                }
            }
        }
        verdicts.push(verdict);
    }
    verdicts
}

/// One app a source's copy lists for this platform, and what the rule decided.
#[derive(Clone, Debug)]
pub(crate) struct Resolved {
    pub app: PrivateApp,
    /// `None` when served; otherwise who already provides the id.
    pub ignored: Option<Provider>,
}

/// A source with its verified copy and the apps that copy lists for this platform.
#[derive(Clone, Debug)]
pub(crate) struct Layer {
    pub source: PrivateSource,
    /// The verified copy that serves, or `None` when there is none (never loaded, lost, or no
    /// longer verifying against the pinned key).
    pub copy: Option<CachedCopy>,
    /// Every app the copy lists for this platform, in the document's order.
    pub apps: Vec<Resolved>,
}

impl Layer {
    /// The apps this source serves: those not ignored.
    pub(crate) fn served(&self) -> impl Iterator<Item = &PrivateApp> {
        self.apps
            .iter()
            .filter(|resolved| resolved.ignored.is_none())
            .map(|resolved| &resolved.app)
    }
}

/// Who would own each of `apps` if a source listing them came right after `before` (in the
/// order given): one verdict per app, as for [`resolve`]. A new source goes after every stored
/// one; a source whose key is being reviewed goes after those before it.
pub(crate) fn owners_after(
    official: &[String],
    before: &[Layer],
    apps: &[&str],
) -> Vec<Option<Provider>> {
    let mut candidates: Vec<Candidate<'_>> = before
        .iter()
        .map(|layer| Candidate {
            id: &layer.source.id,
            label: &layer.source.label,
            apps: layer
                .apps
                .iter()
                .map(|resolved| resolved.app.id.as_str())
                .collect(),
        })
        .collect();
    // Last in the order, it never wins anything: its own name is never reported.
    candidates.push(Candidate {
        id: "",
        label: "",
        apps: apps.to_vec(),
    });
    resolve(official, &candidates).pop().unwrap_or_default()
}

/// Read every source's verified copy and apply the rule over `official`, the ids the official
/// catalog serves on this platform.
pub(crate) fn read(
    cache: &Cache,
    platform: &str,
    official: &[String],
    sources: Vec<PrivateSource>,
) -> Vec<Layer> {
    let loaded: Vec<(PrivateSource, Option<CachedCopy>, Vec<PrivateApp>)> = sources
        .into_iter()
        .map(|source| {
            let copy = cache.read(&source.id, &source.key);
            let apps = copy
                .as_ref()
                .map(|copy| project_private_catalog_v5(&copy.verified.document, platform).apps)
                .unwrap_or_default();
            (source, copy, apps)
        })
        .collect();
    let verdicts = {
        let candidates: Vec<Candidate<'_>> = loaded
            .iter()
            .map(|(source, _, apps)| Candidate {
                id: &source.id,
                label: &source.label,
                apps: apps.iter().map(|app| app.id.as_str()).collect(),
            })
            .collect();
        resolve(official, &candidates)
    };
    loaded
        .into_iter()
        .zip(verdicts)
        .map(|((source, copy, apps), verdicts)| Layer {
            source,
            copy,
            apps: apps
                .into_iter()
                .zip(verdicts)
                .map(|(app, ignored)| Resolved { app, ignored })
                .collect(),
        })
        .collect()
}

/// The valid sources of the stored configuration, in the order added. A configuration that cannot
/// be read counts as having none: the official catalog never depends on it.
pub(crate) fn stored(store: &Store) -> Vec<PrivateSource> {
    store
        .private_sources_raw()
        .map(|raw| super::entry::sources(&raw))
        .unwrap_or_default()
}

/// The ids of the apps the official cache serves on `platform`. A cache that is missing,
/// unreadable or invalid serves none.
pub(crate) fn official_ids(directory: &Path, platform: &str) -> Vec<String> {
    crate::catalog_cache::read_cache(directory)
        .ok()
        .flatten()
        .and_then(|text| nexo_catalog::parse_catalog_document(&text).ok())
        .map(|document| {
            document
                .project(platform)
                .apps
                .into_iter()
                .map(|app| app.id)
                .collect()
        })
        .unwrap_or_default()
}

/// One app of the effective catalog, narrowed to what the read-only paths use: matching it
/// against the registry, opening it and listing it in the widget. It is not the official
/// `CatalogApp`: it has no install fields, so nothing can install or update from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EffectiveApp {
    pub id: String,
    pub name: String,
    pub detection: Option<Detection>,
    pub provider: Provider,
    /// As the catalog wrote it. For an official app an https address the widget may show; for a
    /// private one only the address its picture was cached under, never handed to a webview.
    pub icon_url: Option<String>,
    pub actions: Option<Vec<CatalogAction>>,
}

impl EffectiveApp {
    fn official(app: CatalogApp) -> Self {
        Self {
            id: app.id,
            name: app.name,
            detection: app.detection,
            provider: Provider::Official,
            icon_url: app.icon_url,
            actions: app.actions,
        }
    }

    fn private(source: &PrivateSource, app: &PrivateApp) -> Self {
        Self {
            id: app.id.clone(),
            name: app.name.clone(),
            detection: app.detection.clone(),
            provider: Provider::Source {
                id: source.id.clone(),
                label: source.label.clone(),
            },
            icon_url: app.icon_url.clone(),
            actions: app.actions.clone(),
        }
    }
}

/// Every app the read-only paths see, once each: the official catalog first, then what each
/// source serves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Effective {
    pub apps: Vec<EffectiveApp>,
}

impl Effective {
    /// Merge the official catalog as projected for this platform with the sources' apps. A
    /// missing or unreadable official cache (an `Err`) counts as an empty official catalog: the
    /// private apps must not vanish because the official one has not loaded.
    pub(crate) fn build(
        official: Result<Catalog, String>,
        cache: &Cache,
        platform: &str,
        sources: Vec<PrivateSource>,
    ) -> Self {
        let official = official.map(|catalog| catalog.apps).unwrap_or_default();
        let ids: Vec<String> = official.iter().map(|app| app.id.clone()).collect();
        let layers = read(cache, platform, &ids, sources);
        let mut apps: Vec<EffectiveApp> =
            official.into_iter().map(EffectiveApp::official).collect();
        for layer in &layers {
            apps.extend(
                layer
                    .served()
                    .map(|app| EffectiveApp::private(&layer.source, app)),
            );
        }
        Self { apps }
    }
}

#[cfg(test)]
#[path = "effective_tests.rs"]
mod tests;
