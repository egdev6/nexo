//! A private source as `config.json` stores it (docs/private-sources.md section 5).
//!
//! Entries are validated when read and an entry that fails is ignored, never repaired: it stays
//! in the file exactly as stored, so a newer Nexo that wrote a field or a kind this version does
//! not know loses nothing. The array order is the order added and is the precedence.
use super::key::PinnedKey;
use serde_json::{Value, json};
use std::collections::HashSet;

/// Most sources a user can have (a proposal, D5).
pub(crate) const MAX_SOURCES: usize = 8;
const MAX_LABEL_CHARS: usize = 60;
/// The longest stored file path, in bytes: the bound a URL location has.
const MAX_FILE_PATH_BYTES: usize = 2048;
/// Most digits of the number in an id, so it fits a `u32` with room to spare.
const MAX_ID_DIGITS: usize = 9;

/// A location that is not allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LocationError;

/// Where a source's `catalog.json` is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Location {
    /// HTTPS, in the normalized form the HTTP client reports back.
    Url(String),
    /// An absolute path on a fixed drive; the disk is checked at every read.
    File(String),
}

impl Location {
    /// An HTTPS address with no credentials, query or fragment and at most 2048 bytes.
    ///
    /// It is stored normalized (`https://example.com` is `https://example.com/`) because the
    /// bounded fetch requires the URL the client reports to equal the one requested.
    pub(crate) fn url(input: &str) -> Result<Self, LocationError> {
        let text = input.trim();
        nexo_catalog::check_private_url(text).map_err(|_| LocationError)?;
        let normalized = url::Url::parse(text)
            .map_err(|_| LocationError)?
            .to_string();
        nexo_catalog::check_private_url(&normalized).map_err(|_| LocationError)?;
        Ok(Self::Url(normalized))
    }

    /// The syntax of an absolute fixed-drive path, as for local icons: a drive letter, no UNC
    /// path, no `.` or `..`, no component that ends in a dot or a space, no reserved character
    /// and no reserved device name. Links and the drive type are checked against the disk at
    /// every read.
    pub(crate) fn file(input: &str) -> Result<Self, LocationError> {
        let path = input.replace('/', "\\");
        let bytes = path.as_bytes();
        if bytes.len() < 4
            || bytes.len() > MAX_FILE_PATH_BYTES
            || !bytes[0].is_ascii_alphabetic()
            || bytes[1] != b':'
            || bytes[2] != b'\\'
        {
            return Err(LocationError);
        }
        if path[3..].split('\\').any(|part| {
            part.is_empty()
                || part == "."
                || part == ".."
                || part.ends_with([' ', '.'])
                || part
                    .chars()
                    .any(|c| c.is_control() || "<>:\"|?*".contains(c))
                || is_device_name(part)
        }) {
            return Err(LocationError);
        }
        Ok(Self::File(path))
    }

    pub(crate) fn value(&self) -> &str {
        match self {
            Self::Url(value) | Self::File(value) => value,
        }
    }

    /// The signature next to the catalog: its address plus `.sig`.
    pub(crate) fn signature(&self) -> Self {
        match self {
            Self::Url(value) => Self::Url(format!("{value}.sig")),
            Self::File(value) => Self::File(format!("{value}.sig")),
        }
    }

    /// Whether two locations are the same place, as the system compares them.
    pub(crate) fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Url(a), Self::Url(b)) => a == b,
            (Self::File(a), Self::File(b)) => a.to_lowercase() == b.to_lowercase(),
            _ => false,
        }
    }

    pub(crate) fn to_value(&self) -> Value {
        let kind = match self {
            Self::Url(_) => "url",
            Self::File(_) => "file",
        };
        json!({"type": kind, "value": self.value()})
    }

    pub(crate) fn from_value(value: &Value) -> Option<Self> {
        let value = value.as_object()?;
        let text = value.get("value")?.as_str()?;
        match value.get("type")?.as_str()? {
            "url" => Self::url(text).ok(),
            "file" => Self::file(text).ok(),
            _ => None,
        }
    }
}

/// Whether a path component is a name Windows reserves for a device: `CON`, `PRN`, `AUX`, `NUL`,
/// `COM0` to `COM9`, `LPT0` to `LPT9` (also with the superscript digits 1 to 3), `CONIN$` and
/// `CONOUT$`. Windows reads one as the device whatever follows its first dot, and whatever spaces
/// come before that dot, so `con.json` and `NUL.tar.gz` are devices, not files: opening one would
/// read the console or hang. Only the component's own name counts: `console.json` is a file.
fn is_device_name(component: &str) -> bool {
    let name = component
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    const PLAIN: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
    if PLAIN.iter().any(|device| name.eq_ignore_ascii_case(device)) {
        return true;
    }
    let mut characters = name.chars();
    let prefix: String = characters.by_ref().take(3).collect();
    let rest: Vec<char> = characters.collect();
    (prefix.eq_ignore_ascii_case("com") || prefix.eq_ignore_ascii_case("lpt"))
        && matches!(rest.as_slice(), [digit] if matches!(digit, '0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'))
}

/// Characters that are not control characters but change how text reads or hide it.
fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{061c}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}'
    )
}

/// The user's label, trimmed: 1 to 60 characters, shown as plain text, so no control or
/// direction-changing characters.
pub(crate) fn valid_label(input: &str) -> Option<String> {
    let label = input.trim();
    (!label.is_empty()
        && label.chars().count() <= MAX_LABEL_CHARS
        && !label.chars().any(|c| c.is_control() || invisible(c)))
    .then(|| label.to_owned())
}

/// The number in a source id: `private-` and a positive integer without leading zeros.
fn source_number(id: &str) -> Option<u32> {
    let digits = id.strip_prefix("private-")?;
    if digits.is_empty()
        || digits.len() > MAX_ID_DIGITS
        || digits.starts_with('0')
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    digits.parse().ok()
}

/// Whether `id` is one Nexo generates. Ids name cache directories, so nothing else is ever used
/// as a path component.
pub(crate) fn valid_source_id(id: &str) -> bool {
    source_number(id).is_some()
}

/// A private source whose entry passed validation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PrivateSource {
    /// Generated by Nexo: it names the cache directory, so it never comes from the user or the
    /// network.
    pub id: String,
    pub label: String,
    pub location: Location,
    pub key: PinnedKey,
    pub added_at: String,
}

impl PrivateSource {
    /// Whether `other` is the same source for everything a cached copy depends on: the id that
    /// names its directory, the key that verifies it and the place it comes from. Work that began
    /// for one source may only write to another that is the same in these three. The label and
    /// the date added say nothing about what a copy means, so they are not compared.
    pub(crate) fn same_origin(&self, other: &Self) -> bool {
        self.id == other.id && self.key == other.key && self.location.same(&other.location)
    }

    /// Validate one stored entry. The stored `keyId` is never read: it is derived from the key.
    pub(crate) fn from_value(value: &Value) -> Option<Self> {
        let entry = value.as_object()?;
        let id = entry.get("id")?.as_str()?;
        source_number(id)?;
        let label = entry.get("label")?.as_str()?;
        if valid_label(label).as_deref() != Some(label) {
            return None;
        }
        let location = Location::from_value(entry.get("location")?)?;
        let stored_key = entry.get("publicKey")?.as_str()?;
        let key = PinnedKey::parse(stored_key).ok()?;
        if key.canonical() != stored_key {
            return None;
        }
        let added_at = entry.get("addedAt")?.as_str()?;
        nexo_catalog::parse_generated_at(added_at).ok()?;
        Some(Self {
            id: id.to_owned(),
            label: label.to_owned(),
            location,
            key,
            added_at: added_at.to_owned(),
        })
    }

    pub(crate) fn to_value(&self) -> Value {
        json!({
            "id": self.id,
            "label": self.label,
            "location": self.location.to_value(),
            "publicKey": self.key.canonical(),
            "keyId": self.key.id().to_string(),
            "addedAt": self.added_at,
        })
    }
}

/// The valid sources of a stored array, in order. Of two entries with the same id or location
/// the first wins, and only the first eight count.
pub(crate) fn sources(raw: &[Value]) -> Vec<PrivateSource> {
    let mut found: Vec<PrivateSource> = Vec::new();
    for source in raw.iter().filter_map(PrivateSource::from_value) {
        if found.len() == MAX_SOURCES {
            break;
        }
        if found
            .iter()
            .any(|old| old.id == source.id || old.location.same(&source.location))
        {
            continue;
        }
        found.push(source);
    }
    found
}

/// `private-` and the lowest positive integer no stored entry uses. Entries this version ignores
/// still own their id, which names a cache directory.
pub(crate) fn next_id(raw: &[Value]) -> String {
    let used: HashSet<u32> = raw
        .iter()
        .filter_map(|entry| entry.get("id")?.as_str())
        .filter_map(source_number)
        .collect();
    let number = (1..)
        .find(|number| !used.contains(number))
        .expect("an unbounded range has a free number");
    format!("private-{number}")
}

#[cfg(test)]
#[path = "entry_tests.rs"]
mod tests;
