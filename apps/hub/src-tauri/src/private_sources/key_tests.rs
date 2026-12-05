use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

// Raw minisign files, as the test vectors of the installer verifier keep them.
const TAURI_RAW: &str = include_str!("../../tests/fixtures/tauri-test.pub");
const TAURI_RAW_SIGNATURE: &str = include_str!("../../tests/fixtures/tauri-test.sig.txt");
const MINISIGN_RAW: &str = include_str!("../../tests/fixtures/minisign-test.pub");
const LEGACY_RAW_SIGNATURE: &str = include_str!("../../tests/fixtures/minisign-legacy.sig.txt");
// Throwaway test pairs in the Tauri format (a one-line base64 of the key file).
const KEY_A: &str = include_str!("../../tests/fixtures/private-source/key-a.pub");
const KEY_B: &str = include_str!("../../tests/fixtures/private-source/key-b.pub");
const SIGNATURE_A: &str = include_str!("../../tests/fixtures/private-source/catalog-1.json.sig");
const SIGNATURE_B: &str = include_str!("../../tests/fixtures/private-source/catalog-1.keyb.sig");

/// The id minisign printed in the key file's untrusted comment: an oracle for the tests only,
/// since production never reads the comment.
fn id_in_comment(key_file_text: &str) -> String {
    key_file_text
        .lines()
        .next()
        .unwrap()
        .rsplit(' ')
        .next()
        .unwrap()
        .to_owned()
}

fn decoded(tauri_key: &str) -> String {
    String::from_utf8(STANDARD.decode(tauri_key.trim()).unwrap()).unwrap()
}

#[test]
fn key_ids_are_the_eight_bytes_of_the_key_record_in_the_order_minisign_prints_them() {
    // The two upstream vectors: the id is what their comments say, never read from them.
    let tauri = PinnedKey::parse(TAURI_RAW).unwrap();
    assert_eq!(tauri.id().to_string(), "A49EF4746FA6E6D7");
    let minisign = PinnedKey::parse(MINISIGN_RAW).unwrap();
    assert_eq!(minisign.id().to_string(), "E7620F1842B4E81F");
    // The throwaway pairs agree with the comment their key files carry.
    for (name, key) in [("a", KEY_A), ("b", KEY_B)] {
        let parsed = PinnedKey::parse(key).unwrap();
        assert_eq!(
            parsed.id().to_string(),
            id_in_comment(&decoded(key)),
            "{name}"
        );
        assert_eq!(parsed.id().to_string().len(), 16);
        assert_eq!(
            parsed.id().to_string(),
            parsed.id().to_string().to_uppercase()
        );
    }
    assert_ne!(
        PinnedKey::parse(KEY_A).unwrap().id(),
        PinnedKey::parse(KEY_B).unwrap().id()
    );
}

#[test]
fn key_ids_keep_their_leading_zeros() {
    assert_eq!(
        KeyId([1, 0, 0, 0, 0, 0, 0, 0]).to_string(),
        "0000000000000001"
    );
    assert_eq!(
        KeyId([0, 0, 0, 0, 0, 0, 0, 0xa4]).to_string(),
        "A400000000000000"
    );
    assert_eq!(
        KeyId([0xd7, 0xe6, 0xa6, 0x6f, 0x74, 0xf4, 0x9e, 0xa4]).to_string(),
        "A49EF4746FA6E6D7"
    );
}

#[test]
fn a_tauri_key_is_stored_as_it_is_and_a_raw_key_file_becomes_the_same_canonical_text() {
    let from_tauri = PinnedKey::parse(KEY_A).unwrap();
    assert_eq!(from_tauri.canonical(), KEY_A.trim());
    // Surrounding whitespace, as from a pasted line or a file read, is not part of the key.
    for padded in [
        format!("  {}  ", KEY_A.trim()),
        format!("\r\n{}\r\n\r\n", KEY_A.trim()),
    ] {
        assert_eq!(PinnedKey::parse(&padded).unwrap(), from_tauri);
    }
    // The same key as a two-line minisign file, with any line ending and with or without the
    // final one, is the same pinned key.
    let raw = decoded(KEY_A);
    for variant in [
        raw.clone(),
        raw.trim_end().to_owned(),
        raw.replace('\n', "\r\n"),
        format!("\n\n{raw}\n\n"),
    ] {
        let parsed = PinnedKey::parse(&variant).unwrap();
        assert_eq!(parsed, from_tauri, "{variant:?}");
        assert_eq!(parsed.canonical(), KEY_A.trim());
    }
    // And what is stored always passes the official shape check.
    assert_eq!(
        nexo_catalog::check_updater_key(from_tauri.canonical()),
        Ok(())
    );
    let from_raw_file = PinnedKey::parse(TAURI_RAW).unwrap();
    assert_eq!(
        nexo_catalog::check_updater_key(from_raw_file.canonical()),
        Ok(())
    );
}

#[test]
fn text_that_is_not_one_minisign_public_key_is_refused() {
    let raw = decoded(KEY_A);
    let (comment, record) = raw.trim_end().split_once('\n').unwrap();
    let mut wrong_length = vec![0_u8; 41];
    wrong_length[..2].copy_from_slice(b"Ed");
    let mut wrong_algorithm = STANDARD.decode(record).unwrap();
    wrong_algorithm[..2].copy_from_slice(b"ED");
    let cases = vec![
        ("empty", String::new()),
        ("blank", " \r\n\t ".to_owned()),
        ("garbage", "not a key".to_owned()),
        ("the base64 of garbage", STANDARD.encode("test")),
        ("only the comment line", comment.to_owned()),
        ("only the key line", record.to_owned()),
        ("three lines", format!("{raw}\nextra\n")),
        (
            "a blank line in the middle",
            format!("{comment}\n\n{record}\n"),
        ),
        (
            "a comment that is not one",
            format!("untrusted: x\n{record}\n"),
        ),
        (
            "a key record of the wrong length",
            format!("{comment}\n{}\n", STANDARD.encode(&wrong_length)),
        ),
        (
            "a prehashed algorithm where a key has none",
            format!("{comment}\n{}\n", STANDARD.encode(&wrong_algorithm)),
        ),
        (
            "a key record that is not base64",
            format!("{comment}\n!!!\n"),
        ),
        ("base64 with a line break inside", {
            let (a, b) = KEY_A.trim().split_at(40);
            format!("{a}\n{b}")
        }),
        (
            "base64 cut short",
            KEY_A.trim()[..KEY_A.trim().len() - 1].to_owned(),
        ),
        ("base64 with extra padding", format!("{}=", KEY_A.trim())),
        (
            "a signature instead of a key",
            SIGNATURE_A.trim().to_owned(),
        ),
        ("far too long", "A".repeat(20_000)),
    ];
    for (name, input) in cases {
        assert_eq!(PinnedKey::parse(&input), Err(KeyError), "{name}");
    }
}

fn encode(raw_signature_file: &str) -> Vec<u8> {
    STANDARD.encode(raw_signature_file).into_bytes()
}

#[test]
fn a_signatures_key_id_is_read_from_its_record() {
    assert_eq!(
        signature_key_id(&encode(TAURI_RAW_SIGNATURE))
            .unwrap()
            .to_string(),
        "A49EF4746FA6E6D7"
    );
    // A legacy (non-prehashed) record still names its key.
    assert_eq!(
        signature_key_id(&encode(LEGACY_RAW_SIGNATURE))
            .unwrap()
            .to_string(),
        "E7620F1842B4E81F"
    );
    let a = PinnedKey::parse(KEY_A).unwrap();
    let b = PinnedKey::parse(KEY_B).unwrap();
    assert_eq!(
        signature_key_id(SIGNATURE_A.trim().as_bytes()),
        Some(a.id())
    );
    assert_eq!(
        signature_key_id(SIGNATURE_B.trim().as_bytes()),
        Some(b.id())
    );
    assert_ne!(a.id(), b.id());
    // The file may end in a line break, or be written with one.
    for padded in [
        format!("{}\n", SIGNATURE_A.trim()),
        format!("\r\n{}\r\n", SIGNATURE_A.trim()),
    ] {
        assert_eq!(signature_key_id(padded.as_bytes()), Some(a.id()));
    }
}

#[test]
fn a_signature_without_a_readable_record_has_no_key_id() {
    let text = decoded(SIGNATURE_A);
    let lines: Vec<&str> = text.lines().collect();
    let mut short_record = STANDARD.decode(lines[1]).unwrap();
    short_record.truncate(40);
    let mut long_record = STANDARD.decode(lines[1]).unwrap();
    long_record.push(0);
    let mut unknown_algorithm = STANDARD.decode(lines[1]).unwrap();
    unknown_algorithm[..2].copy_from_slice(b"XX");
    let rebuilt = |record: &str| {
        STANDARD.encode(format!(
            "{}\n{record}\n{}\n{}\n",
            lines[0], lines[2], lines[3]
        ))
    };
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty", vec![]),
        ("blank", b"  \n ".to_vec()),
        ("garbage", b"garbage!".to_vec()),
        (
            "base64 of a single line",
            STANDARD.encode(lines[0]).into_bytes(),
        ),
        ("a record that is not base64", rebuilt("!!!").into_bytes()),
        (
            "a short record",
            rebuilt(&STANDARD.encode(&short_record)).into_bytes(),
        ),
        (
            "a long record",
            rebuilt(&STANDARD.encode(&long_record)).into_bytes(),
        ),
        (
            "an unknown algorithm",
            rebuilt(&STANDARD.encode(&unknown_algorithm)).into_bytes(),
        ),
        (
            "not UTF-8 once decoded",
            STANDARD.encode([0xff, 0xfe, 0xfd]).into_bytes(),
        ),
        (
            "the raw signature file, not its base64",
            TAURI_RAW_SIGNATURE.as_bytes().to_vec(),
        ),
    ];
    for (name, input) in cases {
        assert_eq!(signature_key_id(&input), None, "{name}");
    }
}
