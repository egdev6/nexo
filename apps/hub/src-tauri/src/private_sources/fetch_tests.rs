use super::*;
use crate::install_feed::read_bounded;
use crate::private_sources::test_support::{
    FakeFiles, FakeNetwork, Node, Reply, SIGNATURE_URL, URL, doc_1, url_location,
};

const FILE: &str = "C:\\Catalogs\\catalog.json";

fn file_location() -> Location {
    Location::file(FILE).unwrap()
}

fn bytes(length: usize) -> Vec<u8> {
    vec![b'x'; length]
}

#[tokio::test]
async fn a_url_source_requests_the_catalog_and_its_dot_sig_and_returns_both() {
    let network = FakeNetwork::new();
    let doc = doc_1();
    network.serve_doc(URL, &doc);
    let fetched = fetch(&network, &FakeFiles::new(), &url_location()).await;
    assert_eq!(
        fetched,
        Fetched::Pair {
            catalog: doc.catalog,
            signature: Some(doc.signature)
        }
    );
    let mut requests = network.requests();
    requests.sort();
    assert_eq!(requests, [URL, SIGNATURE_URL]);
}

#[tokio::test]
async fn whitespace_around_the_signature_is_not_part_of_it() {
    let network = FakeNetwork::new();
    network.serve(URL, Reply::Ok(b"catalog".to_vec()));
    for served in [&b"c2ln\n"[..], b"\r\nc2ln\r\n", b"  c2ln  ", b"c2ln"] {
        network.serve(SIGNATURE_URL, Reply::Ok(served.to_vec()));
        assert_eq!(
            fetch(&network, &FakeFiles::new(), &url_location()).await,
            Fetched::Pair {
                catalog: b"catalog".to_vec(),
                signature: Some(b"c2ln".to_vec())
            }
        );
    }
    // The catalog itself is returned byte for byte: it is what the signature covers.
    network.serve(URL, Reply::Ok(b"\n  catalog \r\n".to_vec()));
    assert_eq!(
        fetch(&network, &FakeFiles::new(), &url_location()).await,
        Fetched::Pair {
            catalog: b"\n  catalog \r\n".to_vec(),
            signature: Some(b"c2ln".to_vec())
        }
    );
}

#[tokio::test]
async fn failing_to_read_the_catalog_is_unreadable_whatever_the_signature_does() {
    let too_long = bytes(CATALOG_LIMIT as usize + 1);
    for (name, reply) in [
        ("a status", Reply::Status),
        ("a redirect", Reply::Redirect),
        ("another final URL", Reply::WrongUrl),
        ("no connection", Reply::Network),
        ("over the limit", Reply::Ok(too_long.clone())),
        (
            "a declared length over the limit",
            Reply::Chunks {
                chunks: vec![],
                length: Some(CATALOG_LIMIT + 1),
            },
        ),
        (
            "a body that disagrees with its length",
            Reply::Chunks {
                chunks: vec![b"abc".to_vec()],
                length: Some(10),
            },
        ),
        (
            "an empty chunk",
            Reply::Chunks {
                chunks: vec![vec![]],
                length: None,
            },
        ),
    ] {
        let network = FakeNetwork::new();
        network.serve(URL, reply);
        network.serve(SIGNATURE_URL, Reply::Ok(b"c2ln".to_vec()));
        assert_eq!(
            fetch(&network, &FakeFiles::new(), &url_location()).await,
            Fetched::Unreadable,
            "{name}"
        );
    }
}

#[tokio::test]
async fn the_catalog_limit_is_two_mebibytes_inclusive() {
    let network = FakeNetwork::new();
    network.serve(SIGNATURE_URL, Reply::Ok(b"c2ln".to_vec()));
    network.serve(URL, Reply::Ok(bytes(2 * 1024 * 1024)));
    assert!(matches!(
        fetch(&network, &FakeFiles::new(), &url_location()).await,
        Fetched::Pair { catalog, .. } if catalog.len() == 2 * 1024 * 1024
    ));
    network.serve(URL, Reply::Ok(bytes(2 * 1024 * 1024 + 1)));
    assert_eq!(
        fetch(&network, &FakeFiles::new(), &url_location()).await,
        Fetched::Unreadable
    );
}

#[tokio::test]
async fn a_signature_that_was_answered_with_nothing_usable_is_none_and_no_answer_is_unreadable() {
    let too_long = bytes(SIGNATURE_BYTES as usize + 1);
    for (name, reply, expected) in [
        ("not found", Reply::Status, true),
        ("a redirect", Reply::Redirect, true),
        ("another final URL", Reply::WrongUrl, true),
        ("over the limit", Reply::Ok(too_long), true),
        (
            "a body that disagrees with its length",
            Reply::Chunks {
                chunks: vec![b"abc".to_vec()],
                length: Some(10),
            },
            true,
        ),
        ("no connection", Reply::Network, false),
    ] {
        let network = FakeNetwork::new();
        network.serve(URL, Reply::Ok(b"catalog".to_vec()));
        network.serve(SIGNATURE_URL, reply);
        let fetched = fetch(&network, &FakeFiles::new(), &url_location()).await;
        let answered = Fetched::Pair {
            catalog: b"catalog".to_vec(),
            signature: None,
        };
        assert_eq!(
            fetched,
            if expected {
                answered
            } else {
                Fetched::Unreadable
            },
            "{name}"
        );
    }
}

#[tokio::test]
async fn the_signature_limit_is_sixteen_kibibytes_inclusive() {
    let network = FakeNetwork::new();
    network.serve(URL, Reply::Ok(b"catalog".to_vec()));
    network.serve(SIGNATURE_URL, Reply::Ok(bytes(16 * 1024)));
    assert!(matches!(
        fetch(&network, &FakeFiles::new(), &url_location()).await,
        Fetched::Pair { signature: Some(signature), .. } if signature.len() == 16 * 1024
    ));
    network.serve(SIGNATURE_URL, Reply::Ok(bytes(16 * 1024 + 1)));
    assert!(matches!(
        fetch(&network, &FakeFiles::new(), &url_location()).await,
        Fetched::Pair {
            signature: None,
            ..
        }
    ));
}

#[tokio::test(start_paused = true)]
async fn the_whole_exchange_has_one_eight_second_budget() {
    for (catalog, signature) in [
        (Reply::PendingConnection, Reply::Ok(b"c2ln".to_vec())),
        (Reply::PendingBody, Reply::Ok(b"c2ln".to_vec())),
        (Reply::Ok(b"catalog".to_vec()), Reply::PendingConnection),
        (Reply::Ok(b"catalog".to_vec()), Reply::PendingBody),
        (Reply::PendingBody, Reply::PendingBody),
    ] {
        let network = FakeNetwork::new();
        network.serve(URL, catalog);
        network.serve(SIGNATURE_URL, signature);
        let started = tokio::time::Instant::now();
        assert_eq!(
            fetch(&network, &FakeFiles::new(), &url_location()).await,
            Fetched::Unreadable
        );
        assert_eq!(started.elapsed(), Duration::from_secs(8));
    }
    assert_eq!(FETCH_TIMEOUT, Duration::from_secs(8));
}

#[tokio::test]
async fn a_url_source_never_reads_a_file_and_a_file_source_never_uses_the_network() {
    let network = FakeNetwork::new();
    let files = FakeFiles::new();
    network.serve_doc(URL, &doc_1());
    files.add_pair(FILE, &doc_1());
    fetch(&network, &files, &url_location()).await;
    assert!(files.reads().is_empty());
    assert!(files.inspected().is_empty());
    network.clear_requests();
    fetch(&network, &files, &file_location()).await;
    assert!(network.requests().is_empty());
}

#[tokio::test]
async fn a_file_source_reads_the_file_and_its_dot_sig_through_the_path_policy() {
    let files = FakeFiles::new();
    let doc = doc_1();
    files.add_pair(FILE, &doc);
    let mut signature = doc.signature.clone();
    signature.extend_from_slice(b"\r\n");
    files.add_file(&format!("{FILE}.sig"), &signature);
    assert_eq!(
        fetch(&FakeNetwork::new(), &files, &file_location()).await,
        Fetched::Pair {
            catalog: doc.catalog,
            signature: Some(doc.signature)
        }
    );
    assert_eq!(files.reads(), [FILE.to_owned(), format!("{FILE}.sig")]);
    assert!(files.inspected().contains(&format!("{FILE}.sig")));
}

#[tokio::test]
async fn a_catalog_file_that_cannot_be_read_is_unreadable() {
    let net = FakeNetwork::new();
    let build = || {
        let files = FakeFiles::new();
        files.add_pair(FILE, &doc_1());
        files
    };
    let missing = FakeFiles::new();
    assert_eq!(
        fetch(&net, &missing, &file_location()).await,
        Fetched::Unreadable
    );
    let on_removable_drive = FakeFiles::new();
    on_removable_drive.add_pair("D:\\catalog.json", &doc_1());
    assert_eq!(
        fetch(
            &net,
            &on_removable_drive,
            &Location::file("D:\\catalog.json").unwrap()
        )
        .await,
        Fetched::Unreadable
    );
    for (name, node) in [
        ("a link", Node::Reparse),
        ("a directory", Node::Dir),
        ("a read failure", Node::IoError),
        ("an inspection failure", Node::Unreadable),
        ("too large", Node::File(bytes(CATALOG_LIMIT as usize + 1))),
    ] {
        let files = build();
        files.set(FILE, node);
        assert_eq!(
            fetch(&net, &files, &file_location()).await,
            Fetched::Unreadable,
            "{name}"
        );
    }
}

#[tokio::test]
async fn a_signature_file_that_is_missing_or_unusable_is_none_and_one_that_cannot_be_read_is_unreadable()
 {
    let net = FakeNetwork::new();
    let signature_path = format!("{FILE}.sig");
    let catalog_only = |node: Option<Node>| {
        let files = FakeFiles::new();
        files.add_file(FILE, b"catalog");
        if let Some(node) = node {
            files.add_file(&signature_path, b"");
            files.set(&signature_path, node);
        }
        files
    };
    let answered = Fetched::Pair {
        catalog: b"catalog".to_vec(),
        signature: None,
    };
    for (name, node) in [
        ("missing", None),
        ("a link", Some(Node::Reparse)),
        ("a directory", Some(Node::Dir)),
        ("an inspection failure", Some(Node::Unreadable)),
        (
            "too large",
            Some(Node::File(bytes(SIGNATURE_BYTES as usize + 1))),
        ),
    ] {
        assert_eq!(
            fetch(&net, &catalog_only(node), &file_location()).await,
            answered,
            "{name}"
        );
    }
    assert_eq!(
        fetch(&net, &catalog_only(Some(Node::IoError)), &file_location()).await,
        Fetched::Unreadable
    );
}

// ---- the bounded read the official feed shares ------------------------------------------------

async fn read_with(network: &FakeNetwork, reply: Reply, limit: u64) -> Result<Vec<u8>, FeedError> {
    network.serve(URL, reply);
    read_bounded(network, URL, limit).await
}

#[tokio::test]
async fn the_shared_bounded_read_honors_the_limit_it_is_given() {
    let network = FakeNetwork::new();
    let read = |reply: Reply, limit: u64| read_with(&network, reply, limit);
    assert_eq!(
        read(Reply::Ok(b"abcd".to_vec()), 4).await,
        Ok(b"abcd".to_vec())
    );
    assert_eq!(
        read(Reply::Ok(b"abcde".to_vec()), 4).await,
        Err(FeedError::TooLarge)
    );
    assert_eq!(
        read(Reply::Ok(b"abcde".to_vec()), 5).await,
        Ok(b"abcde".to_vec())
    );
    assert_eq!(read(Reply::Ok(vec![]), 0).await, Ok(vec![]));
    assert_eq!(
        read(
            Reply::Chunks {
                chunks: vec![b"ab".to_vec(), b"cd".to_vec(), b"e".to_vec()],
                length: None
            },
            4
        )
        .await,
        Err(FeedError::TooLarge)
    );
    assert_eq!(
        read(
            Reply::Chunks {
                chunks: vec![b"abc".to_vec()],
                length: Some(2)
            },
            9
        )
        .await,
        Err(FeedError::LengthMismatch)
    );
    assert_eq!(
        read(
            Reply::Chunks {
                chunks: vec![b"abc".to_vec()],
                length: Some(5)
            },
            9
        )
        .await,
        Err(FeedError::LengthMismatch)
    );
    assert_eq!(
        read(Reply::Status, 9).await,
        Err(FeedError::InvalidResponse)
    );
    assert_eq!(
        read(Reply::Redirect, 9).await,
        Err(FeedError::InvalidResponse)
    );
    assert_eq!(
        read(Reply::WrongUrl, 9).await,
        Err(FeedError::InvalidResponse)
    );
    assert_eq!(read(Reply::Network, 9).await, Err(FeedError::Network));
}
