use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Manager};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
/// The cache keeps the name Nexo 0.3.0 gave it. It holds the last valid document, which is
/// v5 when that feed is published and the v4 fallback otherwise. Nexo 0.3.0 ignores a v5
/// document here, exactly as it ignores any other cache content it cannot validate.
const CACHE_NAME: &str = "catalog-v4.json";

pub(crate) fn read_cache(directory: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(directory.join(CACHE_NAME)) {
        Ok(text) if nexo_catalog::parse_catalog_document(&text).is_ok() => Ok(Some(text)),
        Ok(_) => Ok(None),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::InvalidData) => {
            Ok(None)
        }
        Err(error) => Err(error.to_string()),
    }
}

fn write_cache(directory: &Path, input: &str) -> Result<(), String> {
    nexo_catalog::parse_catalog_document(input).map_err(|error| error.to_string())?;
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let name = format!(
        ".catalog-{}-{}.tmp",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    );
    let temporary = directory.join(name);
    let mut created = false;
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        created = true;
        file.write_all(input.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, directory.join(CACHE_NAME))
    })();
    if result.is_err() && created {
        let _ = std::fs::remove_file(&temporary);
    }
    result.map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) fn read_catalog_v4_cache(app: AppHandle) -> Result<Option<String>, String> {
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    read_cache(&directory)
}

#[tauri::command]
pub(crate) fn write_catalog_cache(app: AppHandle, input: String) -> Result<(), String> {
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    write_cache(&directory, &input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);
    const VALID: &str = include_str!("../../../../crates/nexo-catalog/fixtures/v4.json");
    const VALID_V5: &str = include_str!("../../../../crates/nexo-catalog/fixtures/v5.json");
    const EMPTY: &str = "{\"schemaVersion\":4,\"apps\":[]}";
    const EMPTY_V5: &str = "{\"schemaVersion\":5,\"apps\":[]}";

    struct Scratch(std::path::PathBuf);
    impl Scratch {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "nexo-catalog-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn round_trips_valid_catalog_and_replaces_it_only_with_another_valid_catalog() {
        let dir = Scratch::new();
        assert_eq!(read_cache(&dir.0).unwrap(), None);
        write_cache(&dir.0, VALID).unwrap();
        assert_eq!(read_cache(&dir.0).unwrap().as_deref(), Some(VALID));
        write_cache(&dir.0, EMPTY).unwrap();
        assert_eq!(read_cache(&dir.0).unwrap().as_deref(), Some(EMPTY));
    }

    #[test]
    fn v4_cache_rejects_v3_and_invalid_documents_without_replacing_valid_data() {
        let dir = Scratch::new();
        write_cache(&dir.0, VALID).unwrap();
        assert_eq!(read_cache(&dir.0).unwrap().as_deref(), Some(VALID));
        for invalid in [
            "{",
            "{\"schemaVersion\":1,\"apps\":[]}",
            "{\"schemaVersion\":2,\"apps\":[]}",
            "{\"schemaVersion\":3,\"apps\":[]}",
            "{\"schemaVersion\":4,\"apps\":[{}]}",
        ] {
            assert!(write_cache(&dir.0, invalid).is_err());
            assert_eq!(read_cache(&dir.0).unwrap().as_deref(), Some(VALID));
            assert_eq!(
                std::fs::read_to_string(dir.0.join(CACHE_NAME)).unwrap(),
                VALID
            );
        }
    }

    #[test]
    fn the_cache_holds_whichever_valid_version_was_loaded_last() {
        // The v4 fallback may replace a v5 document and v5 replaces it again when it returns.
        let dir = Scratch::new();
        for document in [VALID_V5, VALID, EMPTY_V5, EMPTY, VALID_V5] {
            write_cache(&dir.0, document).unwrap();
            assert_eq!(read_cache(&dir.0).unwrap().as_deref(), Some(document));
            assert_eq!(
                std::fs::read_to_string(dir.0.join(CACHE_NAME)).unwrap(),
                document
            );
        }
    }

    #[test]
    fn invalid_v5_documents_never_replace_a_valid_cache_of_either_version() {
        let mut duplicate_actions: serde_json::Value = serde_json::from_str(VALID_V5).unwrap();
        duplicate_actions["apps"][0]["actions"] =
            serde_json::json!([{"id": "a", "label": "A"}, {"id": "a", "label": "B"}]);
        let mut v4_with_actions: serde_json::Value = serde_json::from_str(VALID).unwrap();
        v4_with_actions["apps"][0]["actions"] = serde_json::json!([]);
        let mut unknown_field: serde_json::Value = serde_json::from_str(VALID_V5).unwrap();
        unknown_field["apps"][0]["unexpected"] = serde_json::json!(true);
        let invalid = [
            duplicate_actions.to_string(),
            v4_with_actions.to_string(),
            unknown_field.to_string(),
            "{\"schemaVersion\":6,\"apps\":[]}".to_owned(),
            "{\"schemaVersion\":5,\"apps\":[{}]}".to_owned(),
            "{\"schemaVersion\":5}".to_owned(),
        ];
        for valid in [VALID, VALID_V5] {
            let dir = Scratch::new();
            write_cache(&dir.0, valid).unwrap();
            for input in &invalid {
                assert!(write_cache(&dir.0, input).is_err(), "{input}");
                assert_eq!(read_cache(&dir.0).unwrap().as_deref(), Some(valid));
                assert_eq!(
                    std::fs::read_to_string(dir.0.join(CACHE_NAME)).unwrap(),
                    valid
                );
            }
        }
    }

    #[test]
    fn an_invalid_cached_v5_file_is_ignored_like_any_corrupt_cache() {
        let dir = Scratch::new();
        let mut bad: serde_json::Value = serde_json::from_str(VALID_V5).unwrap();
        bad["apps"][0]["actions"] = serde_json::json!([{"id": "a"}]);
        std::fs::write(dir.0.join(CACHE_NAME), bad.to_string()).unwrap();
        assert_eq!(read_cache(&dir.0).unwrap(), None);
        write_cache(&dir.0, EMPTY_V5).unwrap();
        assert_eq!(read_cache(&dir.0).unwrap().as_deref(), Some(EMPTY_V5));
    }

    #[test]
    fn old_cache_files_are_ignored_and_corrupt_v4_recovers() {
        let dir = Scratch::new();
        for name in ["catalog.json", "catalog-v2.json", "catalog-v3.json"] {
            std::fs::write(dir.0.join(name), "{\"schemaVersion\":3,\"apps\":[]}").unwrap();
        }
        assert_eq!(read_cache(&dir.0).unwrap(), None);
        std::fs::write(dir.0.join(CACHE_NAME), "{broken").unwrap();
        assert_eq!(read_cache(&dir.0).unwrap(), None);
        write_cache(&dir.0, EMPTY).unwrap();
        assert_eq!(read_cache(&dir.0).unwrap().as_deref(), Some(EMPTY));
    }
}
