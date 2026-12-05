//! Judging a fetched catalog: key id, signature, private profile and freshness
//! (docs/private-sources.md sections 2 and 3, steps 2 to 5).
//!
//! Nothing is parsed before the signature verifies, and the key id in the signature is compared
//! with the pinned key's first: `verify_reader` reports another key's signature and a tampered
//! document identically, and *Key changed* must not be reported as tampering.
use super::key::{KeyId, PinnedKey, signature_key_id};
use crate::install_signature::{VerifyError, verify_reader};
use nexo_catalog::{PrivateCatalogV5, parse_private_catalog_v5};
use std::io::Cursor;

/// How far ahead of the local clock a `generatedAt` may be: one mistaken far-future date would
/// otherwise make every later catalog look old.
pub(crate) const FUTURE_GUARD_SECONDS: i64 = 24 * 60 * 60;

/// Why a signature was refused although it did not name another key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum SignatureProblem {
    /// There is no signature file.
    Missing,
    /// The signature file is not a readable minisign signature.
    Malformed,
    /// Made in the legacy (non-prehashed) mode, which is never accepted.
    Legacy,
    /// It names the pinned key and does not verify the bytes.
    Mismatch,
}

/// Why a fetched catalog was not accepted. The document is ignored and the last verified copy
/// keeps serving.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Rejection {
    /// Both files arrived but the signature names a key other than the pinned one.
    KeyChanged {
        found: KeyId,
    },
    InvalidSignature(SignatureProblem),
    /// The signature is valid but the document breaks the private profile, or `generatedAt` is
    /// too far ahead. Carries the first error.
    InvalidCatalog(String),
    /// Valid, but its `generatedAt` is earlier than the cached copy's.
    Older {
        received: i64,
        current: i64,
    },
}

/// A catalog whose signature verified and whose document passed the private profile.
#[derive(Clone, Debug)]
pub(crate) struct Verified {
    /// The exact signed bytes, as text: cached and parsed verbatim.
    pub text: String,
    /// The signature file as fetched, without surrounding whitespace.
    pub signature: String,
    pub document: PrivateCatalogV5,
    /// `generatedAt` as Unix seconds.
    pub generated_at: i64,
}

/// Steps 2 and 3: the key id, then the signature itself.
fn verify_signature(
    key: &PinnedKey,
    catalog: &[u8],
    signature: Option<&[u8]>,
) -> Result<(), Rejection> {
    let signature = signature.ok_or(Rejection::InvalidSignature(SignatureProblem::Missing))?;
    let found = signature_key_id(signature)
        .ok_or(Rejection::InvalidSignature(SignatureProblem::Malformed))?;
    if found != key.id() {
        return Err(Rejection::KeyChanged { found });
    }
    verify_reader(Some(key.canonical()), signature, &mut Cursor::new(catalog)).map_err(|error| {
        Rejection::InvalidSignature(match error {
            VerifyError::MalformedSignature => SignatureProblem::Malformed,
            VerifyError::LegacySignature => SignatureProblem::Legacy,
            // The key was validated when it was pinned, so a key error cannot happen and a read
            // error cannot happen on memory: anything else is a signature that does not verify.
            _ => SignatureProblem::Mismatch,
        })
    })
}

/// Step 4: parse the verified bytes with the private profile. The signature is not judged here.
fn decode(catalog: Vec<u8>, signature: Vec<u8>) -> Result<Verified, Rejection> {
    let text = String::from_utf8(catalog)
        .map_err(|_| Rejection::InvalidCatalog("the catalog is not valid UTF-8".into()))?;
    let document = parse_private_catalog_v5(&text)
        .map_err(|error| Rejection::InvalidCatalog(error.to_string()))?;
    let generated_at = document
        .generated_at_unix()
        .map_err(|error| Rejection::InvalidCatalog(error.to_string()))?;
    let signature = String::from_utf8(signature)
        .map_err(|_| Rejection::InvalidSignature(SignatureProblem::Malformed))?;
    Ok(Verified {
        text,
        signature,
        document,
        generated_at,
    })
}

/// Steps 2 to 4 and the future guard of step 5: everything a catalog is judged on that does not
/// depend on what is cached. `now` is the local clock in Unix seconds.
pub(crate) fn verify(
    key: &PinnedKey,
    catalog: Vec<u8>,
    signature: Option<&[u8]>,
    now: i64,
) -> Result<Verified, Rejection> {
    verify_signature(key, &catalog, signature)?;
    let verified = decode(catalog, signature.unwrap_or_default().to_vec())?;
    if verified.generated_at > now.saturating_add(FUTURE_GUARD_SECONDS) {
        return Err(Rejection::InvalidCatalog(
            "generatedAt is more than 24 hours in the future".into(),
        ));
    }
    Ok(verified)
}

/// The freshness rule of step 5: a `generatedAt` equal to or later than the cached copy's is
/// accepted (equal, so a refresh is idempotent); an earlier one is a rollback.
pub(crate) fn check_fresh(verified: &Verified, current: Option<i64>) -> Result<(), Rejection> {
    match current {
        Some(current) if verified.generated_at < current => Err(Rejection::Older {
            received: verified.generated_at,
            current,
        }),
        _ => Ok(()),
    }
}

/// Re-verify a cached copy when it is read: the signature against the pinned key and the
/// profile, but not the clock, so a clock set back does not make a cached copy unusable.
pub(crate) fn reverify(key: &PinnedKey, catalog: &str, signature: &str) -> Option<Verified> {
    verify_signature(key, catalog.as_bytes(), Some(signature.as_bytes())).ok()?;
    decode(catalog.as_bytes().to_vec(), signature.as_bytes().to_vec()).ok()
}

#[cfg(test)]
#[path = "verify_tests.rs"]
mod tests;
