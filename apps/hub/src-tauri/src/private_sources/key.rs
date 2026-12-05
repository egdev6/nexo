//! The pinned public key and the key id a signature names (docs/private-sources.md section 2).
//!
//! `install_signature::verify_reader` reports a signature made by another key and a tampered
//! document identically, so the two ids are compared first: that is what tells *Key changed*
//! from *Invalid signature*. Comparing eight bytes is not cryptography, and ids are labels, not
//! fingerprints: trust rests on how the user got the key out of band.
use base64::{Engine, engine::general_purpose::STANDARD};

/// The most text a pasted or loaded key may have; the installer's key limit.
const MAX_KEY_TEXT: usize = crate::install_download::SIGNATURE_LIMIT as usize;

/// The 8-byte id of a minisign key, shown as minisign prints it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeyId(pub(super) [u8; 8]);

impl std::fmt::Display for KeyId {
    /// Sixteen upper-case hex digits of the id read as a little-endian number.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:016X}", u64::from_le_bytes(self.0))
    }
}

/// Text that is not one minisign public key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeyError;

/// A Tauri updater public key in its canonical form, with the id of its key record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PinnedKey {
    canonical: String,
    id: KeyId,
}

impl PinnedKey {
    /// Accept a Tauri key (one base64 token, `plugins.updater.pubkey`) or the two lines of a
    /// minisign `.pub` file, and keep the Tauri form. The id comes from the key record, never
    /// from the untrusted comment.
    pub(crate) fn parse(input: &str) -> Result<Self, KeyError> {
        let text = input.trim();
        if text.is_empty() || text.len() > MAX_KEY_TEXT {
            return Err(KeyError);
        }
        let canonical = if text.starts_with("untrusted comment:") {
            let mut lines = text.lines().map(|line| line.trim_end_matches('\r'));
            let (Some(comment), Some(record), None) = (lines.next(), lines.next(), lines.next())
            else {
                return Err(KeyError);
            };
            STANDARD.encode(format!("{comment}\n{record}\n"))
        } else {
            text.to_owned()
        };
        nexo_catalog::check_updater_key(&canonical).map_err(|_| KeyError)?;
        let id = record_key_id(&second_line(&canonical).ok_or(KeyError)?).ok_or(KeyError)?;
        Ok(Self { canonical, id })
    }

    /// The key as stored in `config.json` and handed to the signature verifier.
    pub(crate) fn canonical(&self) -> &str {
        &self.canonical
    }

    pub(crate) fn id(&self) -> KeyId {
        self.id
    }
}

/// The second line of a decoded Tauri-format file: the base64 of a minisign record.
fn second_line(tauri_text: &str) -> Option<String> {
    let bytes = STANDARD.decode(tauri_text.trim().as_bytes()).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    text.lines().nth(1).map(|line| line.trim().to_owned())
}

/// A minisign record is two algorithm bytes, the 8-byte key id and then the key (32 bytes) or
/// the signature (64 bytes).
fn record_key_id(record_base64: &str) -> Option<KeyId> {
    let record = STANDARD.decode(record_base64).ok()?;
    let expected = match record.get(..2)? {
        b"Ed" => 2 + 8 + 32,
        b"ED" => 2 + 8 + 64,
        _ => return None,
    };
    (record.len() == expected).then_some(())?;
    Some(KeyId(record[2..10].try_into().ok()?))
}

/// The key id named by a Tauri `.sig` file (the base64 of a minisign signature file), or `None`
/// when it has no readable signature record. Surrounding whitespace is not part of the file.
///
/// The id is not authenticated: it only classifies a failure and is compared with the pinned
/// key's id before the signature is verified.
pub(crate) fn signature_key_id(signature: &[u8]) -> Option<KeyId> {
    let text = String::from_utf8(STANDARD.decode(signature.trim_ascii()).ok()?).ok()?;
    let record = text.lines().nth(1)?.trim();
    // A signature record is the prehashed one ("ED") or the legacy one ("Ed"); both name a key.
    let decoded = STANDARD.decode(record).ok()?;
    let valid = decoded.len() == 2 + 8 + 64 && matches!(&decoded[..2], b"ED" | b"Ed");
    valid.then(|| KeyId(decoded[2..10].try_into().unwrap()))
}

#[cfg(test)]
#[path = "key_tests.rs"]
mod tests;
