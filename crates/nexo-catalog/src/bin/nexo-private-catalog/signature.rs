//! The tool uses the hub's Tauri/minisign wire rules without linking the hub or Tauri.
use crate::SIGNATURE_LIMIT;
use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::{Error as MinisignError, PublicKey, Signature};
use nexo_catalog::check_updater_key;

fn unarmor(base64: &[u8]) -> Option<String> {
    String::from_utf8(STANDARD.decode(base64).ok()?).ok()
}

fn record(text: &str) -> Option<Vec<u8>> {
    STANDARD.decode(text.lines().nth(1)?.trim()).ok()
}

// minisign-verify does not expose a key id. The record's first two bytes name the algorithm;
// the next eight are the id (little-endian), never the untrusted comment.
fn record_id(record: &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(record.get(2..10)?.try_into().ok()?))
}

fn public_key(input: &str) -> Option<(PublicKey, u64)> {
    let input = input.trim();
    if input.len() as u64 > SIGNATURE_LIMIT {
        return None;
    }
    let canonical = if input.starts_with("untrusted comment:") {
        let mut lines = input.lines().map(|line| line.trim_end_matches('\r'));
        let (Some(comment), Some(record), None) = (lines.next(), lines.next(), lines.next()) else {
            return None;
        };
        STANDARD.encode(format!("{comment}\n{record}\n"))
    } else {
        input.to_owned()
    };
    if canonical.len() as u64 > SIGNATURE_LIMIT {
        return None;
    }
    check_updater_key(&canonical).ok()?;
    let text = unarmor(canonical.as_bytes())?;
    let key = PublicKey::decode(&text).ok()?;
    Some((key, record_id(&record(&text)?)?))
}

fn signature_id(text: &str) -> Option<u64> {
    let record = record(text)?;
    if record.len() != 74 || !matches!(&record[..2], b"ED" | b"Ed") {
        return None;
    }
    record_id(&record)
}

pub(super) fn verify(input: &str, bytes: &[u8], signature: &[u8]) -> Result<u64, String> {
    const MALFORMED: &str = "invalid signature: malformed Tauri .sig";
    const MISMATCH: &str = "signature does not verify for this catalog";
    let (key, expected) = public_key(input).ok_or("invalid public key")?;
    let text = unarmor(signature.trim_ascii()).ok_or(MALFORMED)?;
    let found = signature_id(&text).ok_or(MALFORMED)?;
    if found != expected {
        return Err(format!(
            "signature key id {found:016X} does not match public key id {expected:016X}"
        ));
    }
    let signature = Signature::decode(&text).map_err(|_| MALFORMED)?;
    let mut verifier = key.verify_stream(&signature).map_err(|error| match error {
        MinisignError::UnsupportedLegacyMode => "legacy minisign signatures are not accepted",
        _ => MISMATCH,
    })?;
    verifier.update(bytes);
    verifier.finalize().map_err(|_| MISMATCH)?;
    Ok(expected)
}
