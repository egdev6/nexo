//! Public, maintainer-curated catalog formats.
//!
//! Validate v4 wire documents with [`parse_catalog_v4`], then project them with
//! [`project_catalog_v4`]. v5 is v4 plus optional app-scoped `actions`: use
//! [`parse_catalog_v5`] and [`project_catalog_v5`]. v4 stays frozen at the Nexo 0.3.0
//! contract and rejects `actions`. [`parse_catalog_document`] reads either wire version.
//! [`parse_catalog`] retains the flat v1–v3 formats.
//!
//! A catalog a user adds on purpose and signs with their own key is a separate contract, the
//! private profile of v5: [`parse_private_catalog_v5`] and [`project_private_catalog_v5`]. It runs
//! through the same validation helpers as the official parsers, but the official parsers never
//! accept it and it never accepts an official document (`private-catalog.schema.json`).

use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, Datelike, Utc};
use semver::Version;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, HashSet};
use thiserror::Error;
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Catalog {
    pub schema_version: u64,
    pub apps: Vec<CatalogApp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CatalogApp {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub description: String,
    pub tags: Vec<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub icon_url: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub art_url: Option<String>,
    pub installer_url: String,
    pub latest_json_url: String,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub updater_public_key: Option<String>,
    pub integration_level: IntegrationLevel,
    pub released_at: String,
    pub featured: bool,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub version: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub links: Option<DiscoveryLinks>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub detection: Option<Detection>,
    pub news: Vec<NewsEntry>,
    /// Present only on projected v5 apps.
    #[serde(
        default,
        deserialize_with = "optional_actions",
        skip_serializing_if = "Option::is_none"
    )]
    pub actions: Option<Vec<CatalogAction>>,
}

/// The v4 wire document, before selecting a platform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CatalogV4 {
    pub schema_version: u64,
    pub apps: Vec<CatalogAppV4>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CatalogAppV4 {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub description: String,
    pub tags: Vec<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub icon_url: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub art_url: Option<String>,
    pub integration_level: IntegrationLevel,
    pub featured: bool,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub links: Option<DiscoveryLinks>,
    pub news: Vec<NewsEntry>,
    pub platforms: BTreeMap<String, PlatformEntry>,
}

/// The v5 wire document: v4 plus optional app-scoped `actions`.
///
/// It is published at a separate endpoint because Nexo 0.3.0 parses v4 with
/// `deny_unknown_fields`, so v4 documents can never carry `actions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CatalogV5 {
    pub schema_version: u64,
    pub apps: Vec<CatalogAppV5>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CatalogAppV5 {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub description: String,
    pub tags: Vec<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub icon_url: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub art_url: Option<String>,
    pub integration_level: IntegrationLevel,
    pub featured: bool,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub links: Option<DiscoveryLinks>,
    pub news: Vec<NewsEntry>,
    pub platforms: BTreeMap<String, PlatformEntry>,
    #[serde(
        default,
        deserialize_with = "optional_actions",
        skip_serializing_if = "Option::is_none"
    )]
    pub actions: Option<Vec<CatalogAction>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogAction {
    /// The exact, case-sensitive protocol menu item ID.
    pub id: String,
    pub label: String,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub icon: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub group: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlatformEntry {
    pub installer_url: String,
    pub latest_json_url: String,
    pub version: String,
    pub released_at: String,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub updater_public_key: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub detection: Option<WindowsDetection>,
}

/// The private profile of the v5 wire document: v5 plus a required top-level `generatedAt`,
/// with the install fields optional (see [`PrivatePlatformEntry`]).
///
/// It is published together with a signature and judged by [`parse_private_catalog_v5`] only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrivateCatalogV5 {
    pub schema_version: u64,
    /// UTC with whole seconds, `YYYY-MM-DDTHH:MM:SSZ`; see [`parse_generated_at`].
    pub generated_at: String,
    pub apps: Vec<PrivateAppV5>,
}

impl PrivateCatalogV5 {
    /// `generatedAt` as seconds since the Unix epoch. Always `Ok` for a parsed document.
    pub fn generated_at_unix(&self) -> Result<i64, CatalogError> {
        parse_generated_at(&self.generated_at)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrivateAppV5 {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub description: String,
    pub tags: Vec<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub icon_url: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub art_url: Option<String>,
    pub integration_level: IntegrationLevel,
    pub featured: bool,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub links: Option<DiscoveryLinks>,
    pub news: Vec<NewsEntry>,
    pub platforms: BTreeMap<String, PrivatePlatformEntry>,
    #[serde(
        default,
        deserialize_with = "optional_actions",
        skip_serializing_if = "Option::is_none"
    )]
    pub actions: Option<Vec<CatalogAction>>,
}

/// A platform entry of a private catalog. Nothing consumes the install fields yet, so each is
/// optional; when present they get the private rules ([`check_private_url`],
/// [`check_updater_key`]), not the egdev6 release-asset rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrivatePlatformEntry {
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub installer_url: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub latest_json_url: Option<String>,
    pub version: String,
    pub released_at: String,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub updater_public_key: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub detection: Option<WindowsDetection>,
}

/// A validated private catalog flattened for one platform. It is not the official
/// [`Catalog`]: its install fields are optional, so the install path cannot take it by accident.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivateCatalog {
    pub schema_version: u64,
    pub generated_at: String,
    pub apps: Vec<PrivateApp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivateApp {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub description: String,
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installer_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_json_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updater_public_key: Option<String>,
    pub integration_level: IntegrationLevel,
    pub released_at: String,
    pub featured: bool,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub links: Option<DiscoveryLinks>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detection: Option<Detection>,
    pub news: Vec<NewsEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<CatalogAction>>,
}

impl PrivateAppV5 {
    fn project(&self, entry: &PrivatePlatformEntry) -> PrivateApp {
        PrivateApp {
            id: self.id.clone(),
            name: self.name.clone(),
            tagline: self.tagline.clone(),
            description: self.description.clone(),
            tags: self.tags.clone(),
            icon_url: self.icon_url.clone(),
            art_url: self.art_url.clone(),
            installer_url: entry.installer_url.clone(),
            latest_json_url: entry.latest_json_url.clone(),
            updater_public_key: entry.updater_public_key.clone(),
            integration_level: self.integration_level,
            released_at: entry.released_at.clone(),
            featured: self.featured,
            version: entry.version.clone(),
            links: self.links.clone(),
            detection: entry.detection.clone().map(|windows| Detection { windows }),
            news: self.news.clone(),
            actions: self.actions.clone(),
        }
    }
}

/// What the v4 and v5 wire formats share, so their validation and projection cannot drift.
trait WireApp {
    fn id(&self) -> &str;
    fn platforms(&self) -> &BTreeMap<String, PlatformEntry>;
    /// Only v5 declares actions; v4 has no such field.
    fn actions(&self) -> Option<&[CatalogAction]>;
    fn project(&self, entry: &PlatformEntry) -> CatalogApp;
}

macro_rules! project_wire_app {
    ($app:expr, $entry:expr, $actions:expr) => {
        CatalogApp {
            id: $app.id.clone(),
            name: $app.name.clone(),
            tagline: $app.tagline.clone(),
            description: $app.description.clone(),
            tags: $app.tags.clone(),
            icon_url: $app.icon_url.clone(),
            art_url: $app.art_url.clone(),
            installer_url: $entry.installer_url.clone(),
            latest_json_url: $entry.latest_json_url.clone(),
            updater_public_key: $entry.updater_public_key.clone(),
            integration_level: $app.integration_level,
            released_at: $entry.released_at.clone(),
            featured: $app.featured,
            version: Some($entry.version.clone()),
            links: $app.links.clone(),
            detection: $entry
                .detection
                .clone()
                .map(|windows| Detection { windows }),
            news: $app.news.clone(),
            actions: $actions,
        }
    };
}

impl WireApp for CatalogAppV4 {
    fn id(&self) -> &str {
        &self.id
    }

    fn platforms(&self) -> &BTreeMap<String, PlatformEntry> {
        &self.platforms
    }

    fn actions(&self) -> Option<&[CatalogAction]> {
        None
    }

    fn project(&self, entry: &PlatformEntry) -> CatalogApp {
        project_wire_app!(self, entry, None)
    }
}

impl WireApp for CatalogAppV5 {
    fn id(&self) -> &str {
        &self.id
    }

    fn platforms(&self) -> &BTreeMap<String, PlatformEntry> {
        &self.platforms
    }

    fn actions(&self) -> Option<&[CatalogAction]> {
        self.actions.as_deref()
    }

    fn project(&self, entry: &PlatformEntry) -> CatalogApp {
        project_wire_app!(self, entry, self.actions.clone())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Detection {
    pub windows: WindowsDetection,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowsDetection {
    pub display_name: String,
    pub publisher: String,
    pub executable_relative_path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IntegrationLevel {
    Full,
    Update,
    Launch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscoveryLinks {
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub github: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub youtube: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewsEntry {
    pub id: String,
    pub title: String,
    pub text: String,
    pub published_at: String,
    pub kind: NewsKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NewsKind {
    New,
    Featured,
    Update,
}

fn optional_non_null<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

fn optional_actions<'de, D>(deserializer: D) -> Result<Option<Vec<CatalogAction>>, D::Error>
where
    D: Deserializer<'de>,
{
    // Structs can also deserialize from positional arrays; action entries must be objects.
    let actions = Vec::<serde_json::Map<String, serde_json::Value>>::deserialize(deserializer)?;
    actions
        .into_iter()
        .map(|action| serde_json::from_value(serde_json::Value::Object(action)))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
        .map_err(serde::de::Error::custom)
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CatalogError {
    #[error("malformed catalog or missing field")]
    Document,
    #[error("unsupported catalog schema version")]
    SchemaVersion,
    #[error("invalid id")]
    BadId,
    #[error("duplicate app id")]
    DuplicateId,
    #[error("invalid HTTPS URL")]
    BadUrl,
    #[error("invalid updater public key")]
    BadPublicKey,
    #[error("invalid semantic version")]
    BadVersion,
    #[error("invalid RFC 3339 timestamp")]
    BadDate,
    #[error("unknown integration level")]
    UnknownIntegration,
    #[error("unknown news kind")]
    UnknownNewsKind,
    #[error("duplicate news id")]
    DuplicateNewsId,
    #[error("too many catalog actions")]
    TooManyActions,
    #[error("duplicate action id")]
    DuplicateActionId,
    #[error("catalog action text exceeds its length limit")]
    ActionTextTooLong,
    #[error("required text is empty")]
    EmptyText,
    #[error("an icon or art URL is required")]
    MissingArtwork,
    #[error("invalid Windows executable relative path")]
    BadExecutablePath,
    #[error("generatedAt must be UTC with whole seconds, like 2026-12-01T09:30:00Z")]
    BadGeneratedAt,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn check_url(input: &str) -> Result<(), CatalogError> {
    let Some(rest) = input.strip_prefix("https://") else {
        return Err(CatalogError::BadUrl);
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let bytes = input.as_bytes();
    if authority.is_empty()
        || authority.contains(['@', '\\'])
        || input
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\u{feff}')
        || bytes.iter().enumerate().any(|(i, b)| {
            *b == b'%'
                && !(bytes.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
                    && bytes.get(i + 2).is_some_and(u8::is_ascii_hexdigit))
        })
    {
        return Err(CatalogError::BadUrl);
    }
    let url = Url::parse(input).map_err(|_| CatalogError::BadUrl)?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(CatalogError::BadUrl);
    }
    Ok(())
}

/// Validate an official GitHub release asset URL before it is used for execution or updates.
pub fn check_release_asset_url(input: &str) -> Result<(), CatalogError> {
    check_url(input)?;
    let url = Url::parse(input).map_err(|_| CatalogError::BadUrl)?;
    if url.host_str() != Some("github.com")
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(CatalogError::BadUrl);
    }
    let authority_end = input[8..].find('/').ok_or(CatalogError::BadUrl)? + 8;
    let raw_path = &input[authority_end..];
    // URL parsers normalize dot segments. Reject normalized and escaped separators rather
    // than allowing the server and client to disagree about the release-asset route.
    if raw_path != url.path() {
        return Err(CatalogError::BadUrl);
    }
    let bytes = raw_path.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'%' {
            let encoded = u8::from_str_radix(&raw_path[index + 1..index + 3], 16)
                .map_err(|_| CatalogError::BadUrl)?;
            if encoded.is_ascii_control() || matches!(encoded, b'/' | b'\\' | b'.' | b'%') {
                return Err(CatalogError::BadUrl);
            }
        }
    }
    let parts: Vec<_> = raw_path
        .strip_prefix('/')
        .ok_or(CatalogError::BadUrl)?
        .split('/')
        .collect();
    if parts.len() != 6
        || parts[0] != "egdev6"
        || parts[2] != "releases"
        || parts[3] != "download"
        || parts
            .iter()
            .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return Err(CatalogError::BadUrl);
    }
    Ok(())
}

/// Check the shape of a Tauri updater public key: the standard base64 of a minisign public key
/// file whose key record is a 42-byte `Ed` key. It says nothing about who holds the key.
pub fn check_updater_key(input: &str) -> Result<(), CatalogError> {
    let decoded = STANDARD
        .decode(input)
        .map_err(|_| CatalogError::BadPublicKey)?;
    if STANDARD.encode(&decoded) != input {
        return Err(CatalogError::BadPublicKey);
    }
    let text = std::str::from_utf8(&decoded).map_err(|_| CatalogError::BadPublicKey)?;
    let mut lines = text.lines();
    if !lines
        .next()
        .is_some_and(|line| line.starts_with("untrusted comment: "))
    {
        return Err(CatalogError::BadPublicKey);
    }
    let encoded = lines.next().ok_or(CatalogError::BadPublicKey)?;
    let key = STANDARD
        .decode(encoded)
        .map_err(|_| CatalogError::BadPublicKey)?;
    if lines.next().is_some()
        || STANDARD.encode(&key) != encoded
        || key.len() != 42
        || &key[..2] != b"Ed"
    {
        return Err(CatalogError::BadPublicKey);
    }
    Ok(())
}

fn check_date(input: &str) -> Result<(), CatalogError> {
    let b = input.as_bytes();
    // The interchange profile uses uppercase T/Z, a four-digit year and explicit seconds.
    let shape = b.len() >= 20
        && b.get(4) == Some(&b'-')
        && b.get(7) == Some(&b'-')
        && b.get(10) == Some(&b'T')
        && b.get(13) == Some(&b':')
        && b.get(16) == Some(&b':')
        && [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18]
            .iter()
            .all(|&i| b[i].is_ascii_digit());
    if !shape {
        return Err(CatalogError::BadDate);
    }
    let suffix = &b[19..];
    let timezone = if suffix.first() == Some(&b'.') {
        let digits = suffix[1..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if digits == 0 {
            return Err(CatalogError::BadDate);
        }
        &suffix[1 + digits..]
    } else {
        suffix
    };
    let zone_ok = timezone == b"Z"
        || (timezone.len() == 6
            && matches!(timezone[0], b'+' | b'-')
            && timezone[3] == b':'
            && [1, 2, 4, 5].iter().all(|&i| timezone[i].is_ascii_digit()));
    if !zone_ok || DateTime::parse_from_rfc3339(input).is_err() {
        return Err(CatalogError::BadDate);
    }
    Ok(())
}

/// Most bytes a private URL may have: a source location or an install field.
const MAX_PRIVATE_URL_BYTES: usize = 2048;
/// Most characters a private app id may have, so a local app can link to it.
const MAX_PRIVATE_ID_CHARS: usize = 128;

/// Check a URL a user or a private catalog supplies: the official URL rules (HTTPS, no
/// credentials, controls or bad escapes) plus no query, no fragment and at most 2048 bytes.
///
/// Credentials and signed query strings belong in neither a stored location nor a catalog.
pub fn check_private_url(input: &str) -> Result<(), CatalogError> {
    if input.len() > MAX_PRIVATE_URL_BYTES {
        return Err(CatalogError::BadUrl);
    }
    check_url(input)?;
    let url = Url::parse(input).map_err(|_| CatalogError::BadUrl)?;
    if url.query().is_some() || url.fragment().is_some() {
        return Err(CatalogError::BadUrl);
    }
    Ok(())
}

/// Read a private catalog's `generatedAt`: UTC with whole seconds, `YYYY-MM-DDTHH:MM:SSZ`.
///
/// This is a subset of what the official timestamps accept, with a fixed width so the text order
/// is the time order. A leap second has no Unix time of its own and is refused.
pub fn parse_generated_at(input: &str) -> Result<i64, CatalogError> {
    let b = input.as_bytes();
    let shape = b.len() == 20
        && b[4] == b'-'
        && b[7] == b'-'
        && b[10] == b'T'
        && b[13] == b':'
        && b[16] == b':'
        && b[19] == b'Z'
        && [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18]
            .iter()
            .all(|&i| b[i].is_ascii_digit());
    if !shape || (b[17] - b'0') * 10 + (b[18] - b'0') > 59 {
        return Err(CatalogError::BadGeneratedAt);
    }
    DateTime::parse_from_rfc3339(input)
        .map(|moment| moment.timestamp())
        .map_err(|_| CatalogError::BadGeneratedAt)
}

/// The `generatedAt` text for Unix seconds, or `None` outside the years 0000 to 9999.
pub fn format_generated_at(unix: i64) -> Option<String> {
    let moment = DateTime::<Utc>::from_timestamp(unix, 0)?;
    (0..=9999)
        .contains(&moment.year())
        .then(|| moment.format("%Y-%m-%dT%H:%M:%SZ").to_string())
}

fn check_text(input: &str) -> Result<(), CatalogError> {
    if input.chars().all(|c| c.is_whitespace() || c == '\u{feff}') {
        Err(CatalogError::EmptyText)
    } else {
        Ok(())
    }
}

fn check_executable_path(path: &str) -> Result<(), CatalogError> {
    if !path.to_ascii_lowercase().ends_with(".exe")
        || path
            .chars()
            .any(|c| c.is_control() || "<>:\"|?*".contains(c))
        || path.split(['/', '\\']).any(|part| {
            part.is_empty() || part == "." || part == ".." || part.ends_with([' ', '.'])
        })
    {
        return Err(CatalogError::BadExecutablePath);
    }
    Ok(())
}

/// Decode and validate the complete document before using or caching it.
pub fn parse_catalog(input: &str) -> Result<Catalog, CatalogError> {
    let mut value: serde_json::Value =
        serde_json::from_str(input).map_err(|_| CatalogError::Document)?;
    // JSON Schema and JavaScript treat 1 and 1.0 as the same number.
    if let Some(version) = value.get_mut("schemaVersion")
        && version.is_number()
    {
        *version = match version.as_f64() {
            Some(1.0) => serde_json::Value::from(1),
            Some(2.0) => serde_json::Value::from(2),
            Some(3.0) => serde_json::Value::from(3),
            _ => return Err(CatalogError::SchemaVersion),
        };
    }
    // Preserve typed errors for unknown enum values instead of conflating them with malformed JSON.
    if let Some(apps) = value.get("apps").and_then(|v| v.as_array()) {
        for app in apps {
            if let Some(level) = app.get("integrationLevel").and_then(|v| v.as_str())
                && !matches!(level, "full" | "update" | "launch")
            {
                return Err(CatalogError::UnknownIntegration);
            }
            if let Some(news) = app.get("news").and_then(|v| v.as_array()) {
                for item in news {
                    if let Some(kind) = item.get("kind").and_then(|v| v.as_str())
                        && !matches!(kind, "new" | "featured" | "update")
                    {
                        return Err(CatalogError::UnknownNewsKind);
                    }
                }
            }
        }
    }
    let catalog: Catalog = serde_json::from_value(value).map_err(|_| CatalogError::Document)?;
    if !matches!(catalog.schema_version, 1..=3) {
        return Err(CatalogError::SchemaVersion);
    }
    if catalog.apps.iter().any(|app| app.actions.is_some()) {
        return Err(CatalogError::Document);
    }
    if catalog.schema_version == 1 && catalog.apps.iter().any(|app| app.detection.is_some()) {
        return Err(CatalogError::Document);
    }
    if catalog.schema_version < 3
        && catalog
            .apps
            .iter()
            .any(|app| app.updater_public_key.is_some())
    {
        return Err(CatalogError::Document);
    }
    let mut app_ids = HashSet::new();
    for app in &catalog.apps {
        validate_app(app, catalog.schema_version, Some(&mut app_ids))?;
    }
    Ok(catalog)
}

/// The fields every profile validates through the same helpers, borrowed so the official flat
/// model and the private projection cannot drift apart.
struct AppFields<'a> {
    id: &'a str,
    name: &'a str,
    tagline: &'a str,
    description: &'a str,
    tags: &'a [String],
    icon_url: Option<&'a str>,
    art_url: Option<&'a str>,
    links: Option<&'a DiscoveryLinks>,
    version: Option<&'a str>,
    released_at: &'a str,
    detection: Option<&'a WindowsDetection>,
    news: &'a [NewsEntry],
}

impl<'a> AppFields<'a> {
    fn official(app: &'a CatalogApp) -> Self {
        Self {
            id: &app.id,
            name: &app.name,
            tagline: &app.tagline,
            description: &app.description,
            tags: &app.tags,
            icon_url: app.icon_url.as_deref(),
            art_url: app.art_url.as_deref(),
            links: app.links.as_ref(),
            version: app.version.as_deref(),
            released_at: &app.released_at,
            detection: app.detection.as_ref().map(|detection| &detection.windows),
            news: &app.news,
        }
    }

    fn private(app: &'a PrivateApp) -> Self {
        Self {
            id: &app.id,
            name: &app.name,
            tagline: &app.tagline,
            description: &app.description,
            tags: &app.tags,
            icon_url: app.icon_url.as_deref(),
            art_url: app.art_url.as_deref(),
            links: app.links.as_ref(),
            version: Some(&app.version),
            released_at: &app.released_at,
            detection: app.detection.as_ref().map(|detection| &detection.windows),
            news: &app.news,
        }
    }
}

/// Detection, identity, text and artwork rules, in the order the official validator ran them
/// before it was split, so the first error a document reports does not change.
fn check_app_head<'a>(
    app: &AppFields<'a>,
    app_ids: Option<&mut HashSet<&'a str>>,
) -> Result<(), CatalogError> {
    if let Some(detection) = app.detection {
        check_text(&detection.display_name)?;
        check_text(&detection.publisher)?;
        check_executable_path(&detection.executable_relative_path)?;
    }
    if !valid_id(app.id) {
        return Err(CatalogError::BadId);
    }
    if let Some(ids) = app_ids
        && !ids.insert(app.id)
    {
        return Err(CatalogError::DuplicateId);
    }
    for text in [app.name, app.tagline, app.description]
        .into_iter()
        .chain(app.tags.iter().map(String::as_str))
    {
        check_text(text)?;
    }
    if app.icon_url.is_none() && app.art_url.is_none() {
        return Err(CatalogError::MissingArtwork);
    }
    Ok(())
}

/// Links, version, release date and news: what follows the URL checks.
fn check_app_tail(app: &AppFields<'_>) -> Result<(), CatalogError> {
    if let Some(links) = app.links {
        for url in [links.github.as_deref(), links.youtube.as_deref()]
            .into_iter()
            .flatten()
        {
            check_url(url)?;
        }
    }
    if let Some(version) = app.version {
        Version::parse(version).map_err(|_| CatalogError::BadVersion)?;
    }
    check_date(app.released_at)?;
    let mut news_ids = HashSet::new();
    for item in app.news {
        if !valid_id(&item.id) {
            return Err(CatalogError::BadId);
        }
        if !news_ids.insert(&item.id) {
            return Err(CatalogError::DuplicateNewsId);
        }
        check_text(&item.title)?;
        check_text(&item.text)?;
        check_date(&item.published_at)?;
    }
    Ok(())
}

fn validate_app<'a>(
    app: &'a CatalogApp,
    schema_version: u64,
    app_ids: Option<&mut HashSet<&'a str>>,
) -> Result<(), CatalogError> {
    if schema_version >= 3 {
        check_release_asset_url(&app.installer_url)?;
        check_release_asset_url(&app.latest_json_url)?;
        if let Some(key) = &app.updater_public_key {
            check_updater_key(key)?;
        }
    }
    let fields = AppFields::official(app);
    check_app_head(&fields, app_ids)?;
    for url in [
        app.icon_url.as_deref(),
        app.art_url.as_deref(),
        Some(&app.installer_url),
        Some(&app.latest_json_url),
    ]
    .into_iter()
    .flatten()
    {
        check_url(url)?;
    }
    check_app_tail(&fields)
}

/// The private counterpart of [`validate_app`]: install fields are optional and checked by the
/// private rules, and everything else runs through the same helpers.
fn validate_private_app(app: &PrivateApp) -> Result<(), CatalogError> {
    for url in [app.installer_url.as_deref(), app.latest_json_url.as_deref()]
        .into_iter()
        .flatten()
    {
        check_private_url(url)?;
    }
    if let Some(key) = &app.updater_public_key {
        check_updater_key(key)?;
    }
    if app.id.chars().count() > MAX_PRIVATE_ID_CHARS {
        return Err(CatalogError::BadId);
    }
    let fields = AppFields::private(app);
    check_app_head(&fields, None)?;
    for url in [app.icon_url.as_deref(), app.art_url.as_deref()]
        .into_iter()
        .flatten()
    {
        check_url(url)?;
    }
    check_app_tail(&fields)
}

fn validate_actions(actions: &[CatalogAction]) -> Result<(), CatalogError> {
    if actions.len() > 20 {
        return Err(CatalogError::TooManyActions);
    }
    let mut ids = HashSet::new();
    for action in actions {
        if !ids.insert(&action.id) {
            return Err(CatalogError::DuplicateActionId);
        }
        if action.label.chars().count() > 60
            || action
                .group
                .as_ref()
                .is_some_and(|group| group.chars().count() > 40)
            || action
                .icon
                .as_ref()
                .is_some_and(|icon| icon.chars().count() > 32)
        {
            return Err(CatalogError::ActionTextTooLong);
        }
    }
    Ok(())
}

/// Decode a wire document whose `schemaVersion` must be exactly `version`.
fn decode_wire<T: serde::de::DeserializeOwned>(
    mut value: serde_json::Value,
    version: u64,
) -> Result<T, CatalogError> {
    // JSON Schema and JavaScript treat 4 and 4.0 as the same number.
    if let Some(found) = value.get_mut("schemaVersion")
        && found.is_number()
    {
        if found.as_f64() != Some(version as f64) {
            return Err(CatalogError::SchemaVersion);
        }
        *found = serde_json::Value::from(version);
    }
    serde_json::from_value(value).map_err(|_| CatalogError::Document)
}

/// Validate every platform entry (and the actions, in v5) of a decoded wire document.
fn validate_wire_apps<A: WireApp>(apps: &[A], schema_version: u64) -> Result<(), CatalogError> {
    let mut app_ids = HashSet::new();
    for app in apps {
        if app.platforms().is_empty() {
            return Err(CatalogError::Document);
        }
        if !app_ids.insert(app.id()) {
            return Err(CatalogError::DuplicateId);
        }
        if let Some(actions) = app.actions() {
            validate_actions(actions)?;
        }
        for (key, entry) in app.platforms() {
            check_platform(key, entry.detection.is_some())?;
            validate_app(&app.project(entry), schema_version, None)?;
        }
    }
    Ok(())
}

/// A platform key is `<os>-<arch>` from the known sets, and only Windows entries carry detection.
fn check_platform(key: &str, has_detection: bool) -> Result<(), CatalogError> {
    let Some((os, arch)) = key.split_once('-') else {
        return Err(CatalogError::Document);
    };
    if !matches!(os, "windows" | "darwin" | "linux")
        || !matches!(arch, "x86_64" | "aarch64" | "i686" | "armv7")
        || (os != "windows" && has_detection)
    {
        return Err(CatalogError::Document);
    }
    Ok(())
}

/// Validate every platform entry (and the actions) of a decoded private document.
fn validate_private_apps(apps: &[PrivateAppV5]) -> Result<(), CatalogError> {
    let mut app_ids = HashSet::new();
    for app in apps {
        if app.platforms.is_empty() {
            return Err(CatalogError::Document);
        }
        if !app_ids.insert(app.id.as_str()) {
            return Err(CatalogError::DuplicateId);
        }
        if let Some(actions) = &app.actions {
            validate_actions(actions)?;
        }
        for (key, entry) in &app.platforms {
            check_platform(key, entry.detection.is_some())?;
            validate_private_app(&app.project(entry))?;
        }
    }
    Ok(())
}

fn parse_wire_v4(value: serde_json::Value) -> Result<CatalogV4, CatalogError> {
    let catalog: CatalogV4 = decode_wire(value, 4)?;
    if catalog.schema_version != 4 {
        return Err(CatalogError::SchemaVersion);
    }
    validate_wire_apps(&catalog.apps, 4)?;
    Ok(catalog)
}

fn parse_wire_v5(value: serde_json::Value) -> Result<CatalogV5, CatalogError> {
    let catalog: CatalogV5 = decode_wire(value, 5)?;
    if catalog.schema_version != 5 {
        return Err(CatalogError::SchemaVersion);
    }
    validate_wire_apps(&catalog.apps, 5)?;
    Ok(catalog)
}

fn json_document(input: &str) -> Result<serde_json::Value, CatalogError> {
    serde_json::from_str(input).map_err(|_| CatalogError::Document)
}

/// Decode and validate every platform entry of a v4 wire document.
///
/// This is the Nexo 0.3.0 contract, frozen: v4 has no `actions`, so the field is rejected.
pub fn parse_catalog_v4(input: &str) -> Result<CatalogV4, CatalogError> {
    parse_wire_v4(json_document(input)?)
}

/// Decode and validate every platform entry and action list of a v5 wire document.
pub fn parse_catalog_v5(input: &str) -> Result<CatalogV5, CatalogError> {
    parse_wire_v5(json_document(input)?)
}

fn project_wire<A: WireApp>(schema_version: u64, apps: &[A], platform: &str) -> Catalog {
    Catalog {
        schema_version,
        apps: apps
            .iter()
            .filter_map(|app| {
                app.platforms()
                    .get(platform)
                    .map(|entry| app.project(entry))
            })
            .collect(),
    }
}

/// Project a validated v4 document into the existing flat model for one platform.
pub fn project_catalog_v4(catalog: &CatalogV4, platform: &str) -> Catalog {
    project_wire(4, &catalog.apps, platform)
}

/// Project a validated v5 document into the existing flat model for one platform.
pub fn project_catalog_v5(catalog: &CatalogV5, platform: &str) -> Catalog {
    project_wire(5, &catalog.apps, platform)
}

/// Decode and validate a private catalog: schema v5 plus a required `generatedAt`, with the
/// install fields optional and checked by the private rules.
///
/// The official parsers reject a private document and this parser rejects an official one.
/// Nothing here says the document is authentic: the caller verifies its signature first.
pub fn parse_private_catalog_v5(input: &str) -> Result<PrivateCatalogV5, CatalogError> {
    let catalog: PrivateCatalogV5 = decode_wire(json_document(input)?, 5)?;
    if catalog.schema_version != 5 {
        return Err(CatalogError::SchemaVersion);
    }
    parse_generated_at(&catalog.generated_at)?;
    validate_private_apps(&catalog.apps)?;
    Ok(catalog)
}

/// Project a validated private document into a flat model for one platform.
pub fn project_private_catalog_v5(catalog: &PrivateCatalogV5, platform: &str) -> PrivateCatalog {
    PrivateCatalog {
        schema_version: catalog.schema_version,
        generated_at: catalog.generated_at.clone(),
        apps: catalog
            .apps
            .iter()
            .filter_map(|app| app.platforms.get(platform).map(|entry| app.project(entry)))
            .collect(),
    }
}

/// A validated v4 or v5 wire document, for readers that accept whichever version the last
/// successful load produced (the app-data cache and the installed-app projection).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogDocument {
    V4(CatalogV4),
    V5(CatalogV5),
}

impl CatalogDocument {
    /// Project the document into the flat model for one platform.
    pub fn project(&self, platform: &str) -> Catalog {
        match self {
            Self::V4(catalog) => project_catalog_v4(catalog, platform),
            Self::V5(catalog) => project_catalog_v5(catalog, platform),
        }
    }
}

/// Decode and validate a v4 or v5 wire document, each under its own contract.
pub fn parse_catalog_document(input: &str) -> Result<CatalogDocument, CatalogError> {
    let value = json_document(input)?;
    // Anything that is not v5 is judged as v4, which reports the unsupported versions.
    if value
        .get("schemaVersion")
        .and_then(serde_json::Value::as_f64)
        == Some(5.0)
    {
        parse_wire_v5(value).map(CatalogDocument::V5)
    } else {
        parse_wire_v4(value).map(CatalogDocument::V4)
    }
}
