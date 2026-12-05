use super::*;
use crate::private_sources::test_support::{Scratch, doc_1, doc_2, key_a, key_b};
use serde_json::{Value, json};
use std::collections::HashSet;

const AT: &str = "2026-12-05T10:00:00Z";

fn cache() -> (Scratch, Cache) {
    let scratch = Scratch::new();
    let cache = Cache::new(scratch.0.join("private-sources"));
    (scratch, cache)
}

fn write(cache: &Cache, id: &str, doc: &crate::private_sources::test_support::Doc) {
    let verified = verify::verify(
        &key_a(),
        doc.catalog.clone(),
        Some(&doc.signature),
        i64::MAX / 2,
    )
    .unwrap();
    cache.write(id, &verified, AT).unwrap();
}

fn cache_file(cache: &Cache, id: &str) -> PathBuf {
    cache.source_dir(id).unwrap().join("cache.json")
}

#[test]
fn a_written_copy_is_read_back_verbatim_with_its_signature_and_date() {
    let (_scratch, cache) = cache();
    assert!(cache.read("private-1", &key_a()).is_none());
    let doc = doc_1();
    write(&cache, "private-1", &doc);
    let copy = cache.read("private-1", &key_a()).unwrap();
    assert_eq!(copy.verified.text.as_bytes(), doc.catalog);
    assert_eq!(copy.verified.signature.as_bytes(), doc.signature);
    assert_eq!(copy.verified.generated_at, 1_796_117_400);
    assert_eq!(copy.verified_at, AT);
    // The file is `cache.json` in the source's own directory, holding the three documented fields.
    let stored: Value =
        serde_json::from_slice(&std::fs::read(cache_file(&cache, "private-1")).unwrap()).unwrap();
    assert_eq!(
        stored,
        json!({
            "catalog": String::from_utf8(doc.catalog).unwrap(),
            "signature": String::from_utf8(doc.signature).unwrap(),
            "verifiedAt": AT
        })
    );
}

#[test]
fn a_copy_is_verified_again_against_the_pinned_key_on_every_read() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    // Another pinned key: the copy does not verify, so it counts as never loaded.
    assert!(cache.read("private-1", &key_b()).is_none());
    assert!(cache.read("private-1", &key_a()).is_some());

    let path = cache_file(&cache, "private-1");
    let original = std::fs::read_to_string(&path).unwrap();
    let change = |from: &str, to: &str| {
        let changed = original.replacen(from, to, 1);
        assert_ne!(changed, original, "{from}");
        std::fs::write(&path, changed).unwrap();
    };
    // The catalog edited on disk.
    change("Example App", "Example Apx");
    assert!(cache.read("private-1", &key_a()).is_none());
    // The signature swapped for another document's.
    let other = doc_2();
    let mut stored: Value = serde_json::from_str(&original).unwrap();
    stored["signature"] = json!(String::from_utf8(other.signature).unwrap());
    std::fs::write(&path, stored.to_string()).unwrap();
    assert!(cache.read("private-1", &key_a()).is_none());
    // A date that is not a timestamp.
    let mut stored: Value = serde_json::from_str(&original).unwrap();
    stored["verifiedAt"] = json!("yesterday");
    std::fs::write(&path, stored.to_string()).unwrap();
    assert!(cache.read("private-1", &key_a()).is_none());
    // Restored, it is good again: nothing was deleted by failing to verify.
    std::fs::write(&path, &original).unwrap();
    assert!(cache.read("private-1", &key_a()).is_some());
}

#[test]
fn a_cache_file_that_is_missing_empty_corrupt_or_the_wrong_shape_is_never_loaded() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    let path = cache_file(&cache, "private-1");
    let good: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let without = |field: &str| {
        let mut value = good.clone();
        value.as_object_mut().unwrap().remove(field);
        value.to_string()
    };
    for (name, content) in [
        ("empty", String::new()),
        ("not JSON", "{broken".to_owned()),
        ("an array", "[]".to_owned()),
        ("null", "null".to_owned()),
        ("a missing catalog", without("catalog")),
        ("a missing signature", without("signature")),
        ("a missing date", without("verifiedAt")),
        (
            "a catalog that is not text",
            json!({"catalog": 1, "signature": "x", "verifiedAt": AT}).to_string(),
        ),
    ] {
        std::fs::write(&path, content).unwrap();
        assert!(cache.read("private-1", &key_a()).is_none(), "{name}");
    }
    // A directory where the file belongs, and no directory at all.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert!(cache.read("private-1", &key_a()).is_none());
    assert!(cache.read("private-2", &key_a()).is_none());
}

#[test]
fn a_field_a_newer_nexo_adds_does_not_hide_the_copy() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    let path = cache_file(&cache, "private-1");
    let mut stored: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    stored["futureField"] = json!({"a": 1});
    std::fs::write(&path, stored.to_string()).unwrap();
    assert!(cache.read("private-1", &key_a()).is_some());
}

#[test]
fn a_cache_file_over_the_size_cap_is_never_loaded_without_being_read_whole() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    let path = cache_file(&cache, "private-1");
    let mut stored: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    stored["padding"] = json!("x".repeat(MAX_CACHE_BYTES as usize));
    std::fs::write(&path, stored.to_string()).unwrap();
    assert!(cache.read("private-1", &key_a()).is_none());
}

#[test]
fn a_copy_replaces_the_previous_one_atomically_and_leaves_nothing_behind() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    write(&cache, "private-1", &doc_2());
    let copy = cache.read("private-1", &key_a()).unwrap();
    assert_eq!(copy.verified.text.as_bytes(), doc_2().catalog);
    let names: Vec<String> = std::fs::read_dir(cache.source_dir("private-1").unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["cache.json"]);
}

#[test]
fn a_write_that_fails_reports_it_and_keeps_the_previous_copy() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    let dir = cache.source_dir("private-1").unwrap();
    let before = std::fs::read(dir.join("cache.json")).unwrap();
    let doc = doc_2();
    let verified = verify::verify(
        &key_a(),
        doc.catalog.clone(),
        Some(&doc.signature),
        i64::MAX / 2,
    )
    .unwrap();

    // Another source's directory is blocked by a file where the directory belongs.
    std::fs::write(cache.root.join("private-2"), b"in the way").unwrap();
    assert!(cache.write("private-2", &verified, AT).is_err());
    assert!(cache.read("private-2", &key_a()).is_none());

    // The rename cannot replace a directory named like the file: the temporary file is removed
    // and the failure is reported.
    let blocked = Scratch::new();
    let blocked_cache = Cache::new(blocked.0.join("private-sources"));
    std::fs::create_dir_all(
        blocked_cache
            .source_dir("private-3")
            .unwrap()
            .join("cache.json"),
    )
    .unwrap();
    assert!(blocked_cache.write("private-3", &verified, AT).is_err());
    let leftovers: Vec<_> = std::fs::read_dir(blocked_cache.source_dir("private-3").unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, ["cache.json"]);

    // The first source never changed.
    assert_eq!(std::fs::read(dir.join("cache.json")).unwrap(), before);
}

#[test]
fn sources_do_not_see_each_others_caches() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    write(&cache, "private-2", &doc_2());
    let first = cache.read("private-1", &key_a()).unwrap();
    let second = cache.read("private-2", &key_a()).unwrap();
    assert_eq!(first.verified.text.as_bytes(), doc_1().catalog);
    assert_eq!(second.verified.text.as_bytes(), doc_2().catalog);
    assert_ne!(cache.source_dir("private-1"), cache.source_dir("private-2"));
    cache.remove("private-1").unwrap();
    assert!(cache.read("private-1", &key_a()).is_none());
    assert_eq!(
        cache.read("private-2", &key_a()).unwrap().verified.text,
        second.verified.text
    );
}

#[test]
fn removing_a_source_deletes_its_whole_directory_images_included() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    let images = cache.images_dir("private-1").unwrap();
    std::fs::create_dir_all(&images).unwrap();
    std::fs::write(images.join("a.png"), b"image").unwrap();
    write(&cache, "private-2", &doc_2());
    cache.remove("private-1").unwrap();
    assert!(!cache.source_dir("private-1").unwrap().exists());
    assert!(cache.source_dir("private-2").unwrap().exists());
    // Removing what is not there is not an error.
    cache.remove("private-1").unwrap();
    cache.remove("private-7").unwrap();
}

#[test]
fn only_ids_nexo_generates_name_a_directory() {
    let (scratch, cache) = cache();
    std::fs::create_dir_all(&cache.root).unwrap();
    std::fs::write(scratch.0.join("outside.txt"), b"keep").unwrap();
    for bad in [
        "",
        "..",
        ".",
        "../private-1",
        "private-1/..",
        "private-0",
        "private-01",
        "x",
        "private-1\\..",
        "C:\\x",
        "/etc",
        "private-",
        "Private-1",
    ] {
        assert_eq!(cache.source_dir(bad), None, "{bad:?}");
        assert_eq!(cache.images_dir(bad), None, "{bad:?}");
        assert!(cache.remove(bad).is_err(), "{bad:?}");
        assert!(cache.read(bad, &key_a()).is_none(), "{bad:?}");
    }
    assert_eq!(
        std::fs::read(scratch.0.join("outside.txt")).unwrap(),
        b"keep"
    );
    assert_eq!(
        cache.source_dir("private-12"),
        Some(cache.root.join("private-12"))
    );
    assert_eq!(
        cache.images_dir("private-12"),
        Some(cache.root.join("private-12").join("images"))
    );
}

#[test]
fn directories_without_an_entry_are_deleted_and_nothing_else_is() {
    let (_scratch, cache) = cache();
    for id in ["private-1", "private-2", "private-3"] {
        write(&cache, id, &doc_1());
    }
    for foreign in ["notes", "private-x", "Private-1", "private-0"] {
        std::fs::create_dir_all(cache.root.join(foreign)).unwrap();
    }
    std::fs::write(cache.root.join("private-9"), b"a file named like a source").unwrap();
    std::fs::write(cache.root.join("readme.txt"), b"keep").unwrap();
    let keep: HashSet<String> = ["private-1".to_owned(), "private-3".to_owned()].into();
    assert_eq!(cache.remove_orphans(&keep), Ok(1));
    assert!(cache.root.join("private-1").exists());
    assert!(!cache.root.join("private-2").exists());
    assert!(cache.root.join("private-3").exists());
    for kept in [
        "notes",
        "private-x",
        "Private-1",
        "private-0",
        "private-9",
        "readme.txt",
    ] {
        assert!(cache.root.join(kept).exists(), "{kept}");
    }
    // Nothing left to delete, and no directory at all, are fine.
    assert_eq!(cache.remove_orphans(&keep), Ok(0));
    let (_other, missing) = self::cache();
    assert_eq!(missing.remove_orphans(&keep), Ok(0));
}
