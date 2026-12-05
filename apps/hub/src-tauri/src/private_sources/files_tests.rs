use super::*;
use crate::private_sources::test_support::{FakeFiles, Node};

const PATH: &str = "C:\\Catalogs\\catalog.json";

fn location(path: &str) -> Location {
    Location::file(path).unwrap()
}

fn files() -> FakeFiles {
    let files = FakeFiles::new();
    files.add_file(PATH, b"catalog");
    files
}

#[test]
fn a_plain_file_on_a_fixed_drive_is_read_after_every_component_is_inspected() {
    let fs = files();
    assert_eq!(
        read_file(&fs, &location(PATH), 100),
        Ok(b"catalog".to_vec())
    );
    assert_eq!(
        fs.inspected(),
        ["C:\\", "C:\\Catalogs", "C:\\Catalogs\\catalog.json"]
    );
    assert_eq!(fs.reads(), [PATH]);
}

#[test]
fn the_size_limit_is_inclusive_and_beyond_it_is_too_large() {
    let fs = files();
    assert_eq!(read_file(&fs, &location(PATH), 7), Ok(b"catalog".to_vec()));
    assert_eq!(read_file(&fs, &location(PATH), 6), Err(ReadError::TooLarge));
    assert_eq!(read_file(&fs, &location(PATH), 0), Err(ReadError::TooLarge));
}

#[test]
fn a_drive_that_is_not_fixed_is_refused_without_looking_inside() {
    let fs = FakeFiles::new();
    fs.add_file("D:\\Catalogs\\catalog.json", b"catalog");
    assert_eq!(
        read_file(&fs, &location("D:\\Catalogs\\catalog.json"), 100),
        Err(ReadError::Refused)
    );
    assert!(fs.inspected().is_empty());
    assert!(fs.reads().is_empty());
}

#[test]
fn a_link_anywhere_on_the_path_is_refused() {
    for link in ["C:\\Catalogs", "C:\\Catalogs\\catalog.json"] {
        let fs = files();
        fs.set(link, Node::Reparse);
        assert_eq!(
            read_file(&fs, &location(PATH), 100),
            Err(ReadError::Refused),
            "{link}"
        );
        assert!(fs.reads().is_empty(), "{link}");
    }
    let fs = files();
    fs.set("C:\\", Node::Reparse);
    assert_eq!(
        read_file(&fs, &location(PATH), 100),
        Err(ReadError::Refused)
    );
    assert!(fs.reads().is_empty());
}

#[test]
fn something_missing_on_the_path_is_missing_and_nothing_is_read() {
    let fs = FakeFiles::new();
    fs.add_file("C:\\Other\\file.json", b"x");
    for path in [
        PATH,
        "C:\\Other\\catalog.json",
        "C:\\Catalogs\\deeper\\catalog.json",
    ] {
        assert_eq!(
            read_file(&fs, &location(path), 100),
            Err(ReadError::Missing),
            "{path}"
        );
    }
    assert!(fs.reads().is_empty());
    let no_root = FakeFiles::new();
    no_root.nodes_remove("C:\\");
    assert_eq!(
        read_file(&no_root, &location(PATH), 100),
        Err(ReadError::Missing)
    );
}

#[test]
fn the_catalog_must_be_a_file_and_every_ancestor_a_directory() {
    let fs = files();
    fs.set(PATH, Node::Dir);
    assert_eq!(
        read_file(&fs, &location(PATH), 100),
        Err(ReadError::Refused)
    );
    let fs = files();
    fs.set("C:\\Catalogs", Node::File(b"not a directory".to_vec()));
    assert_eq!(
        read_file(&fs, &location(PATH), 100),
        Err(ReadError::Refused)
    );
    assert!(fs.reads().is_empty());
}

#[test]
fn a_path_the_system_cannot_inspect_is_refused() {
    let fs = files();
    fs.set("C:\\Catalogs", Node::Unreadable);
    assert_eq!(
        read_file(&fs, &location(PATH), 100),
        Err(ReadError::Refused)
    );
    let fs = files();
    fs.set("C:\\", Node::Unreadable);
    assert_eq!(
        read_file(&fs, &location(PATH), 100),
        Err(ReadError::Refused)
    );
}

#[test]
fn a_read_failure_is_reported_as_one_and_a_url_is_never_read_as_a_file() {
    let fs = files();
    fs.set(PATH, Node::IoError);
    assert_eq!(read_file(&fs, &location(PATH), 100), Err(ReadError::Io));
    let url = Location::url("https://example.com/catalog.json").unwrap();
    assert_eq!(read_file(&files(), &url, 100), Err(ReadError::Refused));
}

#[test]
fn paths_compare_case_insensitively_as_windows_does() {
    let fs = files();
    assert_eq!(
        read_file(&fs, &location("c:\\CATALOGS\\Catalog.JSON"), 100),
        Ok(b"catalog".to_vec())
    );
}
