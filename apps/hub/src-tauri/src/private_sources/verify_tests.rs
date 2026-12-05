use super::*;
use crate::private_sources::test_support::{
    Doc, doc_1, doc_1_key_b, doc_2, doc_2_key_b, doc_equal, doc_invalid, doc_older, key_a, key_b,
};
use base64::{Engine, engine::general_purpose::STANDARD};

/// `generatedAt` of `doc_1`: 2026-12-01T09:30:00Z.
const GENERATED_1: i64 = 1_796_117_400;
const NOW: i64 = GENERATED_1 + 3600;

fn check(key: &PinnedKey, doc: &Doc) -> Result<Verified, Rejection> {
    verify(key, doc.catalog.clone(), Some(&doc.signature), NOW)
}

fn sig_of(doc: &Doc) -> Vec<u8> {
    doc.signature.clone()
}

/// A Tauri `.sig` with a change applied to the decoded minisign signature file.
fn resigned(doc: &Doc, change: impl FnOnce(&mut Vec<String>)) -> Vec<u8> {
    let text = String::from_utf8(STANDARD.decode(&doc.signature).unwrap()).unwrap();
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    change(&mut lines);
    STANDARD.encode(lines.join("\n") + "\n").into_bytes()
}

#[test]
fn a_catalog_signed_by_the_pinned_key_is_verified_and_kept_verbatim() {
    let doc = doc_1();
    let verified = check(&key_a(), &doc).unwrap();
    assert_eq!(verified.text.as_bytes(), doc.catalog);
    assert_eq!(verified.signature.as_bytes(), doc.signature);
    assert_eq!(verified.generated_at, GENERATED_1);
    let ids: Vec<&str> = verified
        .document
        .apps
        .iter()
        .map(|app| app.id.as_str())
        .collect();
    assert_eq!(ids, ["example-app", "second-app"]);
    for other in [doc_2(), doc_equal(), doc_older()] {
        assert!(check(&key_a(), &other).is_ok());
    }
}

#[test]
fn another_keys_signature_is_key_changed_and_a_tampered_document_is_an_invalid_signature() {
    let a = key_a();
    let b = key_b();
    // Signed by another key: the verifier alone could not tell this from tampering.
    assert_eq!(
        check(&a, &doc_1_key_b()).unwrap_err(),
        Rejection::KeyChanged { found: b.id() }
    );
    assert_eq!(
        check(&b, &doc_1()).unwrap_err(),
        Rejection::KeyChanged { found: a.id() }
    );
    // The same key over other bytes: tampered.
    let mut tampered = doc_1();
    let at = tampered
        .catalog
        .iter()
        .position(|byte| *byte == b'A')
        .unwrap();
    tampered.catalog[at] = b'B';
    assert_eq!(
        check(&a, &tampered).unwrap_err(),
        Rejection::InvalidSignature(SignatureProblem::Mismatch)
    );
    // The pinned key's signature for a different catalog is also not a signature of this one.
    let swapped = Doc {
        catalog: doc_2().catalog,
        signature: sig_of(&doc_1()),
    };
    assert_eq!(
        check(&a, &swapped).unwrap_err(),
        Rejection::InvalidSignature(SignatureProblem::Mismatch)
    );
    // Whitespace appended to the signed bytes is a change too.
    for suffix in [&b"\n"[..], b" ", b"\r\n"] {
        let mut longer = doc_1();
        longer.catalog.extend_from_slice(suffix);
        assert_eq!(
            check(&a, &longer).unwrap_err(),
            Rejection::InvalidSignature(SignatureProblem::Mismatch),
            "{suffix:?}"
        );
    }
}

#[test]
fn the_key_id_decides_before_anything_else_so_another_key_is_never_reported_as_tampering() {
    let a = key_a();
    let b = key_b();
    // Key B's signature over bytes it never signed, and over bytes that are not even JSON:
    // still "a different key", and nothing is parsed or verified.
    let mut modified = doc_1_key_b();
    modified.catalog.push(b' ');
    assert_eq!(
        check(&a, &modified).unwrap_err(),
        Rejection::KeyChanged { found: b.id() }
    );
    let garbage = verify(
        &a,
        b"this is not json".to_vec(),
        Some(&doc_1_key_b().signature),
        NOW,
    );
    assert_eq!(
        garbage.unwrap_err(),
        Rejection::KeyChanged { found: b.id() }
    );
    // A signature whose record names another id is another key, whatever its bytes are.
    let renamed = resigned(&doc_1(), |lines| {
        let mut record = STANDARD.decode(&lines[1]).unwrap();
        record[2] ^= 0x01;
        lines[1] = STANDARD.encode(record);
    });
    let found = signature_key_id(&renamed).unwrap();
    assert_ne!(found, a.id());
    assert_eq!(
        verify(&a, doc_1().catalog, Some(&renamed), NOW).unwrap_err(),
        Rejection::KeyChanged { found }
    );
    // Flipping a bit of the signature itself keeps the id and fails verification.
    let corrupted = resigned(&doc_1(), |lines| {
        let mut record = STANDARD.decode(&lines[1]).unwrap();
        record[40] ^= 0x01;
        lines[1] = STANDARD.encode(record);
    });
    assert_eq!(
        verify(&a, doc_1().catalog, Some(&corrupted), NOW).unwrap_err(),
        Rejection::InvalidSignature(SignatureProblem::Mismatch)
    );
    // The trusted comment is authenticated too.
    let retitled = resigned(&doc_1(), |lines| {
        lines[2] = "trusted comment: other".to_owned()
    });
    assert_eq!(
        verify(&a, doc_1().catalog, Some(&retitled), NOW).unwrap_err(),
        Rejection::InvalidSignature(SignatureProblem::Mismatch)
    );
}

#[test]
fn rotation_works_by_pinning_the_new_key() {
    // After the user reviews and re-pins key B, the catalog signed by B verifies and A's no longer does.
    let b = key_b();
    assert!(check(&b, &doc_2_key_b()).is_ok());
    assert!(check(&b, &doc_1_key_b()).is_ok());
    assert_eq!(
        check(&b, &doc_2()).unwrap_err(),
        Rejection::KeyChanged {
            found: key_a().id()
        }
    );
}

#[test]
fn a_missing_malformed_or_legacy_signature_is_an_invalid_signature() {
    let a = key_a();
    let catalog = doc_1().catalog;
    assert_eq!(
        verify(&a, catalog.clone(), None, NOW).unwrap_err(),
        Rejection::InvalidSignature(SignatureProblem::Missing)
    );
    let text = String::from_utf8(STANDARD.decode(doc_1().signature).unwrap()).unwrap();
    let first_line = text.lines().next().unwrap();
    for (name, signature) in [
        ("empty", b"".to_vec()),
        ("blank", b" \n".to_vec()),
        ("garbage", b"!!!not base64!!!".to_vec()),
        ("the raw signature file", text.clone().into_bytes()),
        ("one line", STANDARD.encode(first_line).into_bytes()),
        (
            "a record that is not base64",
            STANDARD.encode("x\n!!!\ny\nz\n").into_bytes(),
        ),
        (
            "a record of the wrong length",
            STANDARD
                .encode(format!("{first_line}\n{}\n", STANDARD.encode([0_u8; 20])))
                .into_bytes(),
        ),
    ] {
        assert_eq!(
            verify(&a, catalog.clone(), Some(&signature), NOW).unwrap_err(),
            Rejection::InvalidSignature(SignatureProblem::Malformed),
            "{name}"
        );
    }
    // A signature made in the legacy (non-prehashed) mode names the pinned key, so it is refused
    // as legacy, never accepted and never mistaken for another key.
    let legacy_key =
        PinnedKey::parse(include_str!("../../tests/fixtures/minisign-test.pub")).unwrap();
    let legacy = STANDARD.encode(include_str!("../../tests/fixtures/minisign-legacy.sig.txt"));
    assert_eq!(
        verify(&legacy_key, b"test".to_vec(), Some(legacy.as_bytes()), NOW).unwrap_err(),
        Rejection::InvalidSignature(SignatureProblem::Legacy)
    );
    // Pinned to another key, the same legacy signature is simply another key's.
    assert_eq!(
        verify(&a, b"test".to_vec(), Some(legacy.as_bytes()), NOW).unwrap_err(),
        Rejection::KeyChanged {
            found: legacy_key.id()
        }
    );
}

#[test]
fn a_validly_signed_document_that_breaks_the_private_profile_is_an_invalid_catalog() {
    // Signed by the pinned key, but an app id has an underscore.
    assert_eq!(
        check(&key_a(), &doc_invalid()).unwrap_err(),
        Rejection::InvalidCatalog("invalid id".into())
    );
}

#[test]
fn decoding_reports_the_first_error_of_the_private_profile() {
    for (bytes, message) in [
        (&b"\xff\xfe"[..], "the catalog is not valid UTF-8"),
        (b"{", "malformed catalog or missing field"),
        (
            b"{\"schemaVersion\":4,\"generatedAt\":\"2026-12-01T09:30:00Z\",\"apps\":[]}",
            "unsupported catalog schema version",
        ),
        (
            b"{\"schemaVersion\":5,\"generatedAt\":\"2026-12-01T09:30:00.5Z\",\"apps\":[]}",
            "generatedAt must be UTC with whole seconds, like 2026-12-01T09:30:00Z",
        ),
        (
            b"{\"schemaVersion\":5,\"apps\":[]}",
            "malformed catalog or missing field",
        ),
    ] {
        assert_eq!(
            decode(bytes.to_vec(), b"sig".to_vec()).unwrap_err(),
            Rejection::InvalidCatalog(message.into()),
            "{message}"
        );
    }
    assert!(
        decode(
            b"{\"schemaVersion\":5,\"generatedAt\":\"2026-12-01T09:30:00Z\",\"apps\":[]}".to_vec(),
            b"sig".to_vec()
        )
        .is_ok()
    );
}

#[test]
fn a_generated_at_more_than_a_day_ahead_of_the_clock_is_an_invalid_catalog() {
    let a = key_a();
    let doc = doc_1();
    let message = "generatedAt is more than 24 hours in the future";
    // Exactly 24 hours ahead is allowed; one second more is not.
    assert!(
        verify(
            &a,
            doc.catalog.clone(),
            Some(&doc.signature),
            GENERATED_1 - 86_400
        )
        .is_ok()
    );
    assert_eq!(
        verify(
            &a,
            doc.catalog.clone(),
            Some(&doc.signature),
            GENERATED_1 - 86_401
        )
        .unwrap_err(),
        Rejection::InvalidCatalog(message.into())
    );
    assert_eq!(
        verify(&a, doc.catalog.clone(), Some(&doc.signature), 0).unwrap_err(),
        Rejection::InvalidCatalog(message.into())
    );
    // Nothing is said about the past, however far.
    assert!(
        verify(
            &a,
            doc.catalog.clone(),
            Some(&doc.signature),
            GENERATED_1 + 50 * 365 * 86_400
        )
        .is_ok()
    );
    // The signature is judged first: an unsigned future catalog is an invalid signature.
    assert_eq!(
        verify(&a, doc.catalog, Some(b"garbage"), 0).unwrap_err(),
        Rejection::InvalidSignature(SignatureProblem::Malformed)
    );
}

#[test]
fn freshness_accepts_equal_or_newer_and_rejects_earlier_than_the_cached_copy() {
    let verified = check(&key_a(), &doc_1()).unwrap();
    assert_eq!(check_fresh(&verified, None), Ok(()));
    assert_eq!(check_fresh(&verified, Some(GENERATED_1)), Ok(()));
    assert_eq!(check_fresh(&verified, Some(GENERATED_1 - 1)), Ok(()));
    assert_eq!(check_fresh(&verified, Some(0)), Ok(()));
    assert_eq!(
        check_fresh(&verified, Some(GENERATED_1 + 1)),
        Err(Rejection::Older {
            received: GENERATED_1,
            current: GENERATED_1 + 1
        })
    );
    // The shipped documents order as their dates say.
    let older = check(&key_a(), &doc_older()).unwrap();
    let newer = check(&key_a(), &doc_2()).unwrap();
    let equal = check(&key_a(), &doc_equal()).unwrap();
    assert!(older.generated_at < verified.generated_at);
    assert!(verified.generated_at < newer.generated_at);
    assert_eq!(equal.generated_at, verified.generated_at);
    assert!(check_fresh(&older, Some(verified.generated_at)).is_err());
    assert!(check_fresh(&equal, Some(verified.generated_at)).is_ok());
    assert!(check_fresh(&newer, Some(verified.generated_at)).is_ok());
}

#[test]
fn re_verifying_a_cached_copy_judges_the_signature_and_profile_but_not_the_clock() {
    let a = key_a();
    let doc = doc_1();
    let text = String::from_utf8(doc.catalog.clone()).unwrap();
    let signature = String::from_utf8(doc.signature.clone()).unwrap();
    // A clock set back after the copy was cached does not make it unusable.
    let copy = reverify(&a, &text, &signature).unwrap();
    assert_eq!(copy.generated_at, GENERATED_1);
    assert_eq!(copy.text, text);
    // Another key, tampering, an unsigned copy and a document that no longer parses are all "none".
    assert!(reverify(&key_b(), &text, &signature).is_none());
    assert!(reverify(&a, &format!("{text} "), &signature).is_none());
    assert!(reverify(&a, &text, "").is_none());
    let invalid = doc_invalid();
    assert!(
        reverify(
            &a,
            std::str::from_utf8(&invalid.catalog).unwrap(),
            std::str::from_utf8(&invalid.signature).unwrap()
        )
        .is_none()
    );
}
