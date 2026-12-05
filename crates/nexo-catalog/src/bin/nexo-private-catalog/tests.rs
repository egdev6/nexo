use super::run;
use base64::{Engine, engine::general_purpose::STANDARD};
use nexo_catalog::parse_generated_at;
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

macro_rules! fixture {
    ($file:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../apps/hub/src-tauri/tests/fixtures/private-source/",
            $file
        ))
    };
}

const CATALOG: &str = fixture!("catalog-1.json");
const SIGNATURE: &str = fixture!("catalog-1.json.sig");
const BAD_CATALOG: &str = fixture!("catalog-invalid.json");
const BAD_CATALOG_SIGNATURE: &str = fixture!("catalog-invalid.json.sig");
const KEY_A: &str = fixture!("key-a.pub");
const KEY_B: &str = fixture!("key-b.pub");
const STAMP: &str = "2026-12-01T09:30:00Z";
const NOW: i64 = 1_796_117_400;

struct Files {
    dir: TempDir,
    catalog: PathBuf,
    signature: PathBuf,
    previous: PathBuf,
}

impl Files {
    fn new(catalog: &str, signature: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let catalog_path = dir.path().join("catalog.json");
        let signature_path = dir.path().join("catalog.json.sig");
        let previous_path = dir.path().join("catalog.json.previous");
        fs::write(&catalog_path, catalog).unwrap();
        if let Some(signature) = signature {
            fs::write(&signature_path, signature).unwrap();
        }
        Self {
            dir,
            catalog: catalog_path,
            signature: signature_path,
            previous: previous_path,
        }
    }

    fn assert_pair(&self, catalog: &str, signature: Option<&str>) {
        assert_eq!(fs::read(&self.catalog).unwrap(), catalog.as_bytes());
        match signature {
            Some(expected) => {
                assert_eq!(fs::read(&self.signature).unwrap(), expected.as_bytes());
            }
            None => {
                let error = fs::symlink_metadata(&self.signature).unwrap_err();
                assert_eq!(error.kind(), ErrorKind::NotFound);
            }
        }
    }

    fn command(
        &self,
        command: &str,
        tail: &[&OsStr],
        now: i64,
        signer: impl FnOnce(&Path) -> Result<(), String>,
    ) -> (u8, String, String) {
        let mut args = vec![OsString::from(command), self.catalog.as_os_str().into()];
        args.extend(tail.iter().map(|arg| arg.to_os_string()));
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let code = run(&args, || Ok(now), signer, &mut stdout, &mut stderr).unwrap();
        (
            code,
            String::from_utf8(stdout).unwrap(),
            String::from_utf8(stderr).unwrap(),
        )
    }

    fn verify(&self, key: &OsStr, now: i64) -> (u8, String, String) {
        self.command("verify", &[key], now, must_not_sign)
    }
}

fn must_not_sign(_: &Path) -> Result<(), String> {
    panic!("this invocation must not call the signer");
}

fn success(stdout: &str) -> (u8, String, String) {
    (0, stdout.into(), String::new())
}

fn failure(stderr: &str) -> (u8, String, String) {
    (1, String::new(), format!("error: {stderr}\n"))
}

fn raw_key(key: &str) -> String {
    String::from_utf8(STANDARD.decode(key.trim()).unwrap()).unwrap()
}

// The untrusted comment is an oracle for these generated fixtures only, not for the CLI.
fn fixture_key_id(key: &str) -> String {
    raw_key(key)
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .last()
        .unwrap()
        .into()
}

fn verified() -> (u8, String, String) {
    success(&format!(
        "Verified private catalog: key={}, generatedAt={STAMP}\n",
        fixture_key_id(KEY_A)
    ))
}

#[test]
fn check_reports_app_and_action_ids_from_the_private_fixture_without_writing() {
    let files = Files::new(CATALOG, None);
    assert_eq!(
        files.command("check", &[], NOW, must_not_sign),
        success(concat!(
            "Valid private catalog: apps=2, actions=2\n",
            "  example-app: new-capture, pause\n",
            "  second-app: (no actions)\n",
        ))
    );
    files.assert_pair(CATALOG, None);
}

#[test]
fn check_refuses_an_invalid_private_document_and_an_official_one() {
    for (catalog, reason) in [
        (BAD_CATALOG, "invalid id"),
        (
            include_str!("../../../fixtures/v5.json"),
            "malformed catalog or missing field",
        ),
    ] {
        let files = Files::new(catalog, None);
        assert_eq!(
            files.command("check", &[], NOW, must_not_sign),
            failure(&format!("invalid catalog: {reason}"))
        );
        files.assert_pair(catalog, None);
    }
}

#[test]
fn sign_stamps_whole_utc_seconds_and_only_changes_the_generated_at_value() {
    let draft = CATALOG.replace(STAMP, "placeholder");
    for previous in [None, Some(fixture!("catalog-older.json"))] {
        let files = Files::new(&draft, None);
        if let Some(previous) = previous {
            fs::write(&files.previous, previous).unwrap();
        }
        let sign = |staged: &Path| {
            assert_ne!(staged, files.catalog);
            // The chosen clock and an exact byte-for-byte stamp yield the existing signed vector.
            assert_eq!(fs::read(staged).unwrap(), CATALOG.as_bytes());
            fs::write(staged.with_file_name("catalog.json.sig"), SIGNATURE).unwrap();
            Ok(())
        };
        assert_eq!(
            files.command("sign", &[], NOW, sign),
            success(&format!(
                "Signed generatedAt={STAMP}. Run verify before publishing.\n"
            ))
        );
        files.assert_pair(CATALOG, Some(SIGNATURE));
        assert_eq!(files.verify(OsStr::new(KEY_A), NOW), verified());
        if let Some(previous) = previous {
            assert_eq!(fs::read_to_string(&files.previous).unwrap(), previous);
        }
    }
}

#[test]
fn sign_refuses_equal_or_older_timestamps_from_explicit_and_sibling_references() {
    let files = Files::new(CATALOG, Some(SIGNATURE));
    let later = fixture!("catalog-2.json");
    let last_path = files.dir.path().join("published.json");
    fs::write(&last_path, later).unwrap();
    fs::write(&files.previous, CATALOG).unwrap();

    for (tail, last) in [
        (vec![OsStr::new("--last"), OsStr::new(STAMP)], STAMP),
        (
            vec![OsStr::new("--last"), last_path.as_os_str()],
            "2026-12-02T10:00:00Z",
        ),
        (vec![], STAMP),
    ] {
        assert_eq!(
            files.command("sign", &tail, NOW, must_not_sign),
            failure(&format!(
                "generatedAt {STAMP} must be later than last published generatedAt {last}"
            ))
        );
        files.assert_pair(CATALOG, Some(SIGNATURE));
        assert_eq!(fs::read_to_string(&files.previous).unwrap(), CATALOG);
        assert_eq!(fs::read_to_string(&last_path).unwrap(), later);
    }
}

#[test]
fn sign_does_not_guess_the_last_published_time_from_an_existing_signature() {
    let files = Files::new(CATALOG, Some(SIGNATURE));
    assert_eq!(
        files.command("sign", &[], NOW, must_not_sign),
        failure(
            "an existing .sig needs a last published reference; save <catalog.json>.previous or use --last"
        )
    );
    files.assert_pair(CATALOG, Some(SIGNATURE));
    assert_eq!(
        fs::symlink_metadata(&files.previous).unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

#[test]
fn sign_validates_the_stamped_document_before_calling_the_signer() {
    let files = Files::new(BAD_CATALOG, None);
    assert_eq!(
        files.command("sign", &[], NOW, must_not_sign),
        failure("invalid catalog: invalid id")
    );
    files.assert_pair(BAD_CATALOG, None);
}

#[test]
fn a_signer_failure_changes_neither_the_catalog_nor_its_existing_signature() {
    let draft = CATALOG.replace(STAMP, "placeholder");
    let files = Files::new(&draft, Some(SIGNATURE));
    let later = NOW + 1;
    let sign = |staged: &Path| {
        assert!(
            fs::read_to_string(staged)
                .unwrap()
                .contains("2026-12-01T09:30:01Z")
        );
        fs::write(staged.with_file_name("catalog.json.sig"), "partial output").unwrap();
        Err("Tauri signer failed".into())
    };
    assert_eq!(
        files.command(
            "sign",
            &[OsStr::new("--last"), OsStr::new(STAMP)],
            later,
            sign
        ),
        failure("Tauri signer failed")
    );
    files.assert_pair(&draft, Some(SIGNATURE));
    assert_eq!(fs::read_dir(files.dir.path()).unwrap().count(), 2);
}

#[test]
fn verify_accepts_a_tauri_key_or_pub_file_and_rejects_another_key() {
    let files = Files::new(CATALOG, Some(SIGNATURE));
    let pub_file = files.dir.path().join("key-a.pub");
    for public_key in [KEY_A.to_owned(), raw_key(KEY_A).replace('\n', "\r\n")] {
        fs::write(&pub_file, &public_key).unwrap();
        assert_eq!(files.verify(pub_file.as_os_str(), NOW), verified());
        assert_eq!(fs::read_to_string(&pub_file).unwrap(), public_key);
        files.assert_pair(CATALOG, Some(SIGNATURE));
    }
    assert_eq!(files.verify(OsStr::new(KEY_A), NOW), verified());
    files.assert_pair(CATALOG, Some(SIGNATURE));
    assert_eq!(
        files.verify(OsStr::new(KEY_B), NOW),
        failure(&format!(
            "signature key id {} does not match public key id {}",
            fixture_key_id(KEY_A),
            fixture_key_id(KEY_B)
        ))
    );
    files.assert_pair(CATALOG, Some(SIGNATURE));
}

#[test]
fn verify_rejects_a_tamper_to_even_one_byte_of_formatting() {
    let tampered = format!("{CATALOG} ");
    let files = Files::new(&tampered, Some(SIGNATURE));
    assert_eq!(
        files.verify(OsStr::new(KEY_A), NOW),
        failure("signature does not verify for this catalog")
    );
    files.assert_pair(&tampered, Some(SIGNATURE));
}

#[test]
fn verify_rejects_legacy_minisign_even_with_its_correct_key() {
    let raw_signature = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/hub/src-tauri/tests/fixtures/minisign-legacy.sig.txt"
    ));
    let raw_public_key = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/hub/src-tauri/tests/fixtures/minisign-test.pub"
    ));
    let signature = STANDARD.encode(raw_signature);
    let files = Files::new(CATALOG, Some(&signature));
    assert_eq!(
        files.verify(OsStr::new(raw_public_key), NOW),
        failure("legacy minisign signatures are not accepted")
    );
    files.assert_pair(CATALOG, Some(&signature));
}

#[test]
fn verify_checks_the_profile_and_allows_exactly_24_hours_of_clock_skew() {
    let invalid = Files::new(BAD_CATALOG, Some(BAD_CATALOG_SIGNATURE));
    let now = parse_generated_at("2026-12-03T00:00:00Z").unwrap();
    assert_eq!(
        invalid.verify(OsStr::new(KEY_A), now),
        failure("invalid catalog: invalid id")
    );
    invalid.assert_pair(BAD_CATALOG, Some(BAD_CATALOG_SIGNATURE));

    let files = Files::new(CATALOG, Some(SIGNATURE));
    assert_eq!(files.verify(OsStr::new(KEY_A), NOW - 86_400), verified());
    files.assert_pair(CATALOG, Some(SIGNATURE));
    assert_eq!(
        files.verify(OsStr::new(KEY_A), NOW - 86_401),
        failure("invalid catalog: generatedAt is more than 24 hours in the future")
    );
    files.assert_pair(CATALOG, Some(SIGNATURE));
}
