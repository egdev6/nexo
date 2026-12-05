//! Fakes and fixtures shared by the private-sources tests.
use super::entry::Location;
use super::files::{ReadError, SourceFiles};
use super::key::PinnedKey;
use crate::install_download::{Body, Network, NetworkError, Response, ResponseKind};
use crate::local_apps::{ExecutableFs, FileKind, FsError};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

macro_rules! fixture {
    ($name:literal) => {
        include_bytes!(concat!("../../tests/fixtures/private-source/", $name))
    };
}

/// A signed test catalog: the bytes served as `catalog.json` and as `catalog.json.sig`.
///
/// The documents are signed bytes. A checkout that converts line endings must not change them
/// and a `.sig` may end in a line break, so both are normalized the way a host would serve them.
#[derive(Clone)]
pub(super) struct Doc {
    pub catalog: Vec<u8>,
    pub signature: Vec<u8>,
}

fn lf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn doc(catalog: &[u8], signature: &[u8]) -> Doc {
    Doc {
        catalog: lf(catalog),
        signature: signature.trim_ascii().to_vec(),
    }
}

/// `generatedAt` 2026-12-01T09:30:00Z: example-app 1.0.0 and second-app. Signed by key A.
pub(super) fn doc_1() -> Doc {
    doc(fixture!("catalog-1.json"), fixture!("catalog-1.json.sig"))
}

/// `generatedAt` 2026-12-02T10:00:00Z: example-app 1.1.0, second-app and third-app. Key A.
pub(super) fn doc_2() -> Doc {
    doc(fixture!("catalog-2.json"), fixture!("catalog-2.json.sig"))
}

/// The same `generatedAt` as `doc_1` with different content. Key A.
pub(super) fn doc_equal() -> Doc {
    doc(
        fixture!("catalog-equal.json"),
        fixture!("catalog-equal.json.sig"),
    )
}

/// `generatedAt` 2026-11-30T08:00:00Z, before `doc_1`. Key A.
pub(super) fn doc_older() -> Doc {
    doc(
        fixture!("catalog-older.json"),
        fixture!("catalog-older.json.sig"),
    )
}

/// Validly signed by key A but it breaks the private profile (an app id with an underscore).
pub(super) fn doc_invalid() -> Doc {
    doc(
        fixture!("catalog-invalid.json"),
        fixture!("catalog-invalid.json.sig"),
    )
}

/// `doc_1` and `doc_2` signed by the rotated key B.
pub(super) fn doc_1_key_b() -> Doc {
    doc(fixture!("catalog-1.json"), fixture!("catalog-1.keyb.sig"))
}

pub(super) fn doc_2_key_b() -> Doc {
    doc(fixture!("catalog-2.json"), fixture!("catalog-2.keyb.sig"))
}

pub(super) fn key_a() -> PinnedKey {
    PinnedKey::parse(std::str::from_utf8(fixture!("key-a.pub")).unwrap()).unwrap()
}

pub(super) fn key_b() -> PinnedKey {
    PinnedKey::parse(std::str::from_utf8(fixture!("key-b.pub")).unwrap()).unwrap()
}

pub(super) const URL: &str = "https://private.example.com/nexo/catalog.json";
pub(super) const SIGNATURE_URL: &str = "https://private.example.com/nexo/catalog.json.sig";

pub(super) fn url_location() -> Location {
    Location::url(URL).unwrap()
}

// ---- network -----------------------------------------------------------------------------------

#[derive(Clone)]
pub(super) enum Reply {
    /// A 200 whose declared length is the body's.
    Ok(Vec<u8>),
    /// A 200 with chosen chunks and declared length.
    Chunks {
        chunks: Vec<Vec<u8>>,
        length: Option<u64>,
    },
    /// Any other status (a 404, a 500).
    Status,
    Redirect,
    /// A 200 from some other final URL than the one requested.
    WrongUrl,
    /// The request fails (no connection, TLS, reset).
    Network,
    PendingConnection,
    PendingBody,
}

pub(super) struct FakeBody {
    chunks: VecDeque<Vec<u8>>,
    pending: bool,
}

impl Body for FakeBody {
    async fn next(&mut self) -> Result<Option<Vec<u8>>, NetworkError> {
        if self.pending {
            return std::future::pending().await;
        }
        Ok(self.chunks.pop_front())
    }
}

/// Serves a reply per URL (a 404 for any other) and records every request, in order.
#[derive(Default)]
pub(super) struct FakeNetwork {
    replies: Mutex<HashMap<String, Reply>>,
    requests: Mutex<Vec<String>>,
}

impl FakeNetwork {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn serve(&self, url: &str, reply: Reply) {
        self.replies.lock().unwrap().insert(url.to_owned(), reply);
    }

    pub(super) fn serve_doc(&self, location: &str, doc: &Doc) {
        self.serve(location, Reply::Ok(doc.catalog.clone()));
        self.serve(&format!("{location}.sig"), Reply::Ok(doc.signature.clone()));
    }

    pub(super) fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    pub(super) fn clear_requests(&self) {
        self.requests.lock().unwrap().clear();
    }
}

impl Network for FakeNetwork {
    type Body = FakeBody;

    async fn get(&self, url: &str) -> Result<Response<Self::Body>, NetworkError> {
        self.requests.lock().unwrap().push(url.to_owned());
        let reply = self
            .replies
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .unwrap_or(Reply::Status);
        let mut effective_url = url.to_owned();
        let kind = match reply {
            Reply::Ok(bytes) => ResponseKind::Ok {
                length: Some(bytes.len() as u64),
                body: FakeBody {
                    chunks: if bytes.is_empty() {
                        VecDeque::new()
                    } else {
                        VecDeque::from([bytes])
                    },
                    pending: false,
                },
            },
            Reply::Chunks { chunks, length } => ResponseKind::Ok {
                length,
                body: FakeBody {
                    chunks: chunks.into(),
                    pending: false,
                },
            },
            Reply::Status => ResponseKind::Failed,
            Reply::Redirect => ResponseKind::Redirect("https://evil.example/catalog.json".into()),
            Reply::WrongUrl => {
                effective_url = "https://evil.example/catalog.json".into();
                ResponseKind::Ok {
                    length: Some(0),
                    body: FakeBody {
                        chunks: VecDeque::new(),
                        pending: false,
                    },
                }
            }
            Reply::Network => return Err(NetworkError),
            Reply::PendingConnection => return std::future::pending().await,
            Reply::PendingBody => ResponseKind::Ok {
                length: None,
                body: FakeBody {
                    chunks: VecDeque::new(),
                    pending: true,
                },
            },
        };
        Ok(Response {
            effective_url,
            kind,
        })
    }
}

// ---- files -------------------------------------------------------------------------------------

#[derive(Clone)]
pub(super) enum Node {
    Dir,
    File(Vec<u8>),
    Reparse,
    /// `inspect` fails with something other than "missing".
    Unreadable,
    /// `inspect` sees a file but reading it fails.
    IoError,
}

/// An in-memory Windows file system. Paths compare case-insensitively.
pub(super) struct FakeFiles {
    nodes: Mutex<HashMap<String, Node>>,
    fixed: Mutex<HashSet<String>>,
    inspected: Mutex<Vec<String>>,
    reads: Mutex<Vec<String>>,
}

fn key(path: &str) -> String {
    path.to_lowercase()
}

impl FakeFiles {
    /// `C:\` is a fixed disk with an empty root directory; `D:\` is not fixed.
    pub(super) fn new() -> Self {
        let files = Self {
            nodes: Mutex::new(HashMap::new()),
            fixed: Mutex::new(HashSet::from(["c:\\".to_owned()])),
            inspected: Mutex::new(vec![]),
            reads: Mutex::new(vec![]),
        };
        files.set("C:\\", Node::Dir);
        files.set("D:\\", Node::Dir);
        files
    }

    pub(super) fn set(&self, path: &str, node: Node) {
        self.nodes.lock().unwrap().insert(key(path), node);
    }

    /// Add a file and every directory above it.
    pub(super) fn add_file(&self, path: &str, bytes: &[u8]) {
        let mut end = 3; // after the drive root, "C:\"
        while let Some(offset) = path[end..].find('\\') {
            let directory = &path[..end + offset];
            self.nodes
                .lock()
                .unwrap()
                .entry(key(directory))
                .or_insert(Node::Dir);
            end += offset + 1;
        }
        self.set(path, Node::File(bytes.to_vec()));
    }

    pub(super) fn nodes_remove(&self, path: &str) {
        self.nodes.lock().unwrap().remove(&key(path));
    }

    pub(super) fn add_pair(&self, path: &str, doc: &Doc) {
        self.add_file(path, &doc.catalog);
        self.add_file(&format!("{path}.sig"), &doc.signature);
    }

    pub(super) fn inspected(&self) -> Vec<String> {
        self.inspected.lock().unwrap().clone()
    }

    pub(super) fn reads(&self) -> Vec<String> {
        self.reads.lock().unwrap().clone()
    }
}

impl ExecutableFs for FakeFiles {
    fn fixed_disk(&self, root: &str) -> bool {
        self.fixed.lock().unwrap().contains(&key(root))
    }

    fn inspect(&self, path: &str) -> Result<FileKind, FsError> {
        self.inspected.lock().unwrap().push(path.to_owned());
        match self.nodes.lock().unwrap().get(&key(path)) {
            None => Err(FsError::Missing),
            Some(Node::Dir) => Ok(FileKind::Directory),
            Some(Node::File(_) | Node::IoError) => Ok(FileKind::File),
            Some(Node::Reparse) => Ok(FileKind::Reparse),
            Some(Node::Unreadable) => Err(FsError::Refused),
        }
    }
}

impl SourceFiles for FakeFiles {
    fn read(&self, path: &str, limit: u64) -> Result<Vec<u8>, ReadError> {
        self.reads.lock().unwrap().push(path.to_owned());
        match self.nodes.lock().unwrap().get(&key(path)) {
            Some(Node::File(bytes)) if bytes.len() as u64 <= limit => Ok(bytes.clone()),
            Some(Node::File(_)) => Err(ReadError::TooLarge),
            Some(Node::IoError) => Err(ReadError::Io),
            None => Err(ReadError::Missing),
            Some(_) => Err(ReadError::Refused),
        }
    }
}

// ---- scratch directory -------------------------------------------------------------------------

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A directory in the system temp directory, removed when dropped.
pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    pub(super) fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "nexo-private-sources-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
