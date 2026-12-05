use super::*;
use crate::install_download::{Body, Network, NetworkError, Response, ResponseKind};
use crate::private_sources::test_support::{FakeNetwork, Reply, Scratch, doc_1, doc_2, key_a};
use crate::private_sources::verify::verify;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const PNG: &[u8] = include_bytes!("../../tests/fixtures/images/sample.png");
const JPEG: &[u8] = include_bytes!("../../tests/fixtures/images/sample-baseline.jpg");
const WEBP: &[u8] = include_bytes!("../../tests/fixtures/images/sample-lossy.webp");
const WEBP_ANIMATED: &[u8] = include_bytes!("../../tests/fixtures/images/sample-animated.webp");

const ICON: &str = "https://images.example.com/example-app/icon.png";
const ART: &str = "https://images.example.com/example-app/art.webp";
const SECOND: &str = "https://images.example.com/second-app/icon.jpg";
const THIRD: &str = "https://images.example.com/third-app/art.png";

/// A guard for a source nobody changes: every step runs.
struct Open;

impl Guard for Open {
    fn while_current<T>(&self, action: impl FnOnce() -> T) -> Option<T> {
        Some(action())
    }
}

/// The production `sync` with a guard that always says the source is current.
async fn sync<N: Network>(
    network: &N,
    cache: &Cache,
    source_id: &str,
    jobs: &[Job],
) -> Vec<(Job, Outcome)> {
    super::sync(network, cache, source_id, jobs, &Open).await
}

struct Fixture {
    _scratch: Scratch,
    cache: Cache,
    network: FakeNetwork,
}

fn fixture() -> Fixture {
    let scratch = Scratch::new();
    let cache = Cache::new(scratch.0.join("private-sources"));
    std::fs::create_dir_all(cache.source_dir("private-1").unwrap()).unwrap();
    Fixture {
        _scratch: scratch,
        cache,
        network: FakeNetwork::new(),
    }
}

fn serve_samples(network: &FakeNetwork) {
    network.serve(ICON, Reply::Ok(PNG.to_vec()));
    network.serve(ART, Reply::Ok(WEBP.to_vec()));
    network.serve(SECOND, Reply::Ok(JPEG.to_vec()));
    network.serve(THIRD, Reply::Ok(PNG.to_vec()));
}

fn catalog(
    doc: &crate::private_sources::test_support::Doc,
    platform: &str,
) -> nexo_catalog::PrivateCatalog {
    let verified = verify(
        &key_a(),
        doc.catalog.clone(),
        Some(&doc.signature),
        i64::MAX / 2,
    )
    .unwrap();
    nexo_catalog::project_private_catalog_v5(&verified.document, platform)
}

fn job(app: &str, kind: Kind, url: &str) -> Job {
    Job {
        app_id: app.into(),
        kind,
        url: url.into(),
    }
}

fn doc_1_jobs() -> Vec<Job> {
    vec![
        job("example-app", Kind::Icon, ICON),
        job("example-app", Kind::Art, ART),
        job("second-app", Kind::Icon, SECOND),
    ]
}

fn outcomes(results: &[(Job, Outcome)]) -> Vec<Outcome> {
    results.iter().map(|(_, outcome)| *outcome).collect()
}

fn files_in(cache: &Cache) -> Vec<String> {
    let mut names: Vec<String> = match std::fs::read_dir(cache.images_dir("private-1").unwrap()) {
        Ok(listing) => listing
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => vec![],
    };
    names.sort();
    names
}

/// A valid grayscale PNG of exactly `size` bytes at `width` by `height`: a 1x1 image padded with
/// an ancillary chunk, or the real image when it is not larger.
fn png_of(size: usize, width: u32, height: u32) -> Vec<u8> {
    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut result = (data.len() as u32).to_be_bytes().to_vec();
        result.extend_from_slice(kind);
        result.extend_from_slice(data);
        let mut crc = !0_u32;
        for byte in kind.iter().chain(data) {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & 0_u32.wrapping_sub(crc & 1));
            }
        }
        result.extend_from_slice(&(!crc).to_be_bytes());
        result
    }
    let mut header = width.to_be_bytes().to_vec();
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 0, 0, 0, 0]);
    // The compressed pixels are not decoded by the validator: any non-empty IDAT will do.
    let idat = chunk(
        b"IDAT",
        &[0x78, 0x01, 0x01, 0x00, 0x00, 0xff, 0xff, 0, 0, 0, 1],
    );
    let (head, tail) = (
        [b"\x89PNG\r\n\x1a\n".to_vec(), chunk(b"IHDR", &header), idat].concat(),
        chunk(b"IEND", &[]),
    );
    let padding = size.saturating_sub(head.len() + tail.len() + 12);
    let body = if size == 0 {
        vec![]
    } else {
        chunk(b"npAg", &vec![0; padding])
    };
    [head, body, tail].concat()
}

// ---- the plan ----------------------------------------------------------------------------------

#[test]
fn the_plan_lists_the_icon_then_the_art_of_every_app_served_on_this_platform() {
    assert_eq!(plan(&catalog(&doc_1(), "windows-x86_64")), doc_1_jobs());
    let second = plan(&catalog(&doc_2(), "windows-x86_64"));
    assert_eq!(second.len(), 4);
    assert_eq!(second[3], job("third-app", Kind::Art, THIRD));
    // An app with no entry for this platform is not served, so its pictures are not fetched.
    assert!(plan(&catalog(&doc_1(), "darwin-aarch64")).is_empty());
    assert!(plan(&catalog(&doc_1(), "")).is_empty());
}

// ---- storing and serving -----------------------------------------------------------------------

#[tokio::test]
async fn valid_images_are_stored_per_source_and_served_as_data_urls_typed_by_their_bytes() {
    let f = fixture();
    serve_samples(&f.network);
    let results = sync(&f.network, &f.cache, "private-1", &doc_1_jobs()).await;
    assert_eq!(outcomes(&results), [Outcome::Stored; 3]);
    let mut requests = f.network.requests();
    requests.sort();
    assert_eq!(requests, [ART, ICON, SECOND]);
    for (job, bytes, mime) in [
        (job("example-app", Kind::Icon, ICON), PNG, "image/png"),
        (job("example-app", Kind::Art, ART), WEBP, "image/webp"),
        (job("second-app", Kind::Icon, SECOND), JPEG, "image/jpeg"),
    ] {
        let url = data_url(&f.cache, "private-1", &job).unwrap();
        assert_eq!(
            url,
            crate::image_formats::data_url(bytes, mime),
            "{}",
            job.app_id
        );
    }
    // Another source, or another app, or the same app's other picture, has none of them.
    assert_eq!(
        data_url(&f.cache, "private-2", &job("example-app", Kind::Icon, ICON)),
        None
    );
    assert_eq!(
        data_url(&f.cache, "private-1", &job("example-app", Kind::Art, ICON)),
        None
    );
    assert_eq!(
        data_url(&f.cache, "private-1", &job("second-app", Kind::Icon, ICON)),
        None
    );
    assert_eq!(
        data_url(
            &f.cache,
            "private-1",
            &job("nope", Kind::Icon, "https://x.example/a.png")
        ),
        None
    );
}

#[tokio::test]
async fn a_picture_is_downloaded_again_only_if_its_url_changed_or_its_file_is_missing() {
    let f = fixture();
    serve_samples(&f.network);
    sync(&f.network, &f.cache, "private-1", &doc_1_jobs()).await;
    f.network.clear_requests();

    // Nothing changed: nothing is requested.
    let again = sync(&f.network, &f.cache, "private-1", &doc_1_jobs()).await;
    assert_eq!(outcomes(&again), [Outcome::AlreadyCached; 3]);
    assert!(f.network.requests().is_empty());

    // The art moved: only it is requested, and the old file is not kept.
    let moved = "https://cdn.example.com/example-app/art-v2.webp";
    f.network.serve(moved, Reply::Ok(WEBP.to_vec()));
    let mut jobs = doc_1_jobs();
    jobs[1].url = moved.into();
    let results = sync(&f.network, &f.cache, "private-1", &jobs).await;
    assert_eq!(
        outcomes(&results),
        [
            Outcome::AlreadyCached,
            Outcome::Stored,
            Outcome::AlreadyCached
        ]
    );
    assert_eq!(f.network.requests(), [moved]);
    assert_eq!(files_in(&f.cache).len(), 3);
    assert!(data_url(&f.cache, "private-1", &doc_1_jobs()[1]).is_none());
    assert!(data_url(&f.cache, "private-1", &jobs[1]).is_some());

    // A file that went missing is fetched again, and so is one that no longer validates.
    f.network.clear_requests();
    let dir = f.cache.images_dir("private-1").unwrap();
    for file in files_in(&f.cache) {
        if file.contains("-icon-") && file.starts_with(&format!("{:016x}", fnv1a("second-app"))) {
            std::fs::remove_file(dir.join(file)).unwrap();
        } else if file.contains("-icon-") {
            std::fs::write(dir.join(file), b"corrupted").unwrap();
        }
    }
    let healed = sync(&f.network, &f.cache, "private-1", &jobs).await;
    assert_eq!(
        outcomes(&healed),
        [Outcome::Stored, Outcome::AlreadyCached, Outcome::Stored]
    );
    let mut requests = f.network.requests();
    requests.sort();
    assert_eq!(requests, [ICON, SECOND]);
    assert_eq!(files_in(&f.cache).len(), 3);
}

#[tokio::test]
async fn the_type_comes_from_the_bytes_never_from_the_url_or_the_server() {
    let f = fixture();
    // A PNG served at a .jpg URL is a PNG; an SVG, HTML, a GIF and an animated WebP are refused.
    f.network.serve(SECOND, Reply::Ok(PNG.to_vec()));
    let results = sync(
        &f.network,
        &f.cache,
        "private-1",
        &[job("second-app", Kind::Icon, SECOND)],
    )
    .await;
    assert_eq!(outcomes(&results), [Outcome::Stored]);
    assert_eq!(
        data_url(&f.cache, "private-1", &results[0].0).unwrap(),
        crate::image_formats::data_url(PNG, "image/png")
    );
    for (name, body) in [
        (
            "svg",
            b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>".to_vec(),
        ),
        ("html", b"<!doctype html><script>alert(1)</script>".to_vec()),
        ("gif", b"GIF89a\x01\0\x01\0\0\0\0;".to_vec()),
        ("animated webp", WEBP_ANIMATED.to_vec()),
        ("garbage", vec![7; 100]),
        ("an empty body", vec![]),
        ("a png with trailing bytes", [PNG, b"\0"].concat()),
    ] {
        let g = fixture();
        g.network.serve(ICON, Reply::Ok(body));
        let results = sync(
            &g.network,
            &g.cache,
            "private-1",
            &[job("example-app", Kind::Icon, ICON)],
        )
        .await;
        assert_eq!(outcomes(&results), [Outcome::Invalid], "{name}");
        assert!(files_in(&g.cache).is_empty(), "{name}");
        assert_eq!(
            data_url(&g.cache, "private-1", &results[0].0),
            None,
            "{name}"
        );
    }
}

#[tokio::test]
async fn icons_and_art_have_their_own_size_and_dimension_limits() {
    for (kind, bytes_limit, dimension) in [
        (Kind::Icon, 512 * 1024, 512),
        (Kind::Art, 1024 * 1024, 2048),
    ] {
        let url = "https://images.example.com/x.png";
        let job = job("x", kind, url);
        for (name, body, expected) in [
            (
                "exactly the byte limit",
                png_of(bytes_limit, 1, 1),
                Outcome::Stored,
            ),
            (
                "one byte over",
                png_of(bytes_limit + 1, 1, 1),
                Outcome::Invalid,
            ),
            (
                "exactly the dimension limit",
                png_of(100, dimension, dimension),
                Outcome::Stored,
            ),
            (
                "one pixel too wide",
                png_of(100, dimension + 1, 1),
                Outcome::Invalid,
            ),
            (
                "one pixel too tall",
                png_of(100, 1, dimension + 1),
                Outcome::Invalid,
            ),
        ] {
            let f = fixture();
            f.network.serve(url, Reply::Ok(body));
            let results = sync(
                &f.network,
                &f.cache,
                "private-1",
                std::slice::from_ref(&job),
            )
            .await;
            assert_eq!(outcomes(&results), [expected], "{kind:?}: {name}");
        }
    }
    // The same 600 by 600 picture is fine as art and too big as an icon.
    let big = |kind| job("x", kind, "https://images.example.com/big.png");
    let f = fixture();
    f.network.serve(
        "https://images.example.com/big.png",
        Reply::Ok(png_of(100, 600, 600)),
    );
    assert_eq!(
        outcomes(&sync(&f.network, &f.cache, "private-1", &[big(Kind::Art)]).await),
        [Outcome::Stored]
    );
    let g = fixture();
    g.network.serve(
        "https://images.example.com/big.png",
        Reply::Ok(png_of(100, 600, 600)),
    );
    assert_eq!(
        outcomes(&sync(&g.network, &g.cache, "private-1", &[big(Kind::Icon)]).await),
        [Outcome::Invalid]
    );
}

#[tokio::test]
async fn a_source_may_hold_at_most_sixteen_mebibytes_of_pictures() {
    let f = fixture();
    let image = png_of(1024 * 1024, 1, 1);
    assert_eq!(image.len(), 1024 * 1024);
    let jobs: Vec<Job> = (0..18)
        .map(|n| {
            let url = format!("https://images.example.com/art-{n}.png");
            f.network.serve(&url, Reply::Ok(image.clone()));
            job(&format!("app-{n}"), Kind::Art, &url)
        })
        .collect();
    let results = sync(&f.network, &f.cache, "private-1", &jobs).await;
    let stored = outcomes(&results)
        .iter()
        .filter(|o| **o == Outcome::Stored)
        .count();
    assert_eq!(stored, 16);
    // Plan order decides: the first sixteen fit, the rest do not.
    assert!(
        outcomes(&results)[..16]
            .iter()
            .all(|o| *o == Outcome::Stored)
    );
    assert!(
        outcomes(&results)[16..]
            .iter()
            .all(|o| *o == Outcome::OverBudget)
    );
    assert_eq!(files_in(&f.cache).len(), 16);
    // Already cached files count toward the total on the next pass.
    let again = sync(&f.network, &f.cache, "private-1", &jobs).await;
    assert_eq!(outcomes(&again)[..16], [Outcome::AlreadyCached; 16]);
    assert!(
        outcomes(&again)[16..]
            .iter()
            .all(|o| *o == Outcome::OverBudget)
    );
}

// ---- what is requested -------------------------------------------------------------------------

#[tokio::test]
async fn only_https_urls_that_name_a_dns_host_are_requested() {
    let long = format!("https://example.com/{}", "a".repeat(2029));
    let refused = [
        "http://images.example.com/a.png",
        "https://user:pass@images.example.com/a.png",
        "https://127.0.0.1/a.png",
        "https://10.0.0.5/a.png",
        "https://192.168.1.1:8443/a.png",
        "https://[::1]/a.png",
        "https://[2001:db8::1]/a.png",
        "https://2130706433/a.png",
        "https://0x7f.1/a.png",
        "https://127.1/a.png",
        "https://localhost/a.png",
        "https://LOCALHOST/a.png",
        "https://localhost./a.png",
        "https://app.localhost/a.png",
        "ftp://images.example.com/a.png",
        "data:image/png;base64,AAAA",
        "file:///C:/a.png",
        "not a url",
        "",
        &long,
    ];
    let f = fixture();
    for url in refused {
        f.network.serve(url, Reply::Ok(PNG.to_vec()));
    }
    let jobs: Vec<Job> = refused
        .iter()
        .map(|url| job("x", Kind::Icon, url))
        .collect();
    let results = sync(&f.network, &f.cache, "private-1", &jobs).await;
    for (job, outcome) in &results {
        assert_eq!(*outcome, Outcome::Refused, "{}", job.url);
    }
    assert!(f.network.requests().is_empty());
    assert!(files_in(&f.cache).is_empty());
    // An ordinary DNS name, with a port or a query, is requested.
    for url in [
        "https://images.example.com/a.png",
        "https://images.example.com:8443/a.png?v=2",
        "https://intranet/a.png",
    ] {
        let g = fixture();
        g.network.serve(url, Reply::Ok(PNG.to_vec()));
        let results = sync(
            &g.network,
            &g.cache,
            "private-1",
            &[job("x", Kind::Icon, url)],
        )
        .await;
        assert_eq!(outcomes(&results), [Outcome::Stored], "{url}");
    }
}

#[tokio::test]
async fn a_url_is_requested_in_the_form_the_client_reports_back() {
    // The fetch requires the final URL to equal the requested one, so a URL that is not already
    // normalized would never succeed if it were requested as written.
    let f = fixture();
    f.network
        .serve("https://images.example.com/b.png", Reply::Ok(PNG.to_vec()));
    f.network
        .serve("https://images.example.com/a.png", Reply::Ok(PNG.to_vec()));
    let jobs = [
        job("x", Kind::Icon, "https://IMAGES.example.com/a/../b.png"),
        job("y", Kind::Icon, "https://images.example.com:443/a.png"),
    ];
    let results = sync(&f.network, &f.cache, "private-1", &jobs).await;
    assert_eq!(outcomes(&results), [Outcome::Stored; 2]);
    let mut requests = f.network.requests();
    requests.sort();
    assert_eq!(
        requests,
        [
            "https://images.example.com/a.png",
            "https://images.example.com/b.png"
        ]
    );
    // The cache is keyed by the URL as the catalog wrote it, so the same text is a hit.
    f.network.clear_requests();
    let again = sync(&f.network, &f.cache, "private-1", &jobs).await;
    assert_eq!(outcomes(&again), [Outcome::AlreadyCached; 2]);
    assert!(f.network.requests().is_empty());
}

#[tokio::test]
async fn one_bad_picture_never_stops_the_others() {
    let f = fixture();
    serve_samples(&f.network);
    f.network.serve(ART, Reply::Status);
    f.network.serve(SECOND, Reply::Ok(b"not an image".to_vec()));
    f.network.serve(THIRD, Reply::Network);
    let mut jobs = doc_1_jobs();
    jobs.push(job("third-app", Kind::Art, THIRD));
    jobs.push(job("bad", Kind::Icon, "https://127.0.0.1/a.png"));
    let results = sync(&f.network, &f.cache, "private-1", &jobs).await;
    assert_eq!(
        outcomes(&results),
        [
            Outcome::Stored,
            Outcome::Unavailable,
            Outcome::Invalid,
            Outcome::Unavailable,
            Outcome::Refused
        ]
    );
    assert_eq!(files_in(&f.cache).len(), 1);
    assert!(data_url(&f.cache, "private-1", &jobs[0]).is_some());
}

#[tokio::test]
async fn a_failed_request_is_unavailable_and_an_oversized_body_is_invalid() {
    for (name, reply, expected) in [
        ("a status", Reply::Status, Outcome::Unavailable),
        ("a redirect", Reply::Redirect, Outcome::Unavailable),
        ("another final URL", Reply::WrongUrl, Outcome::Unavailable),
        ("no connection", Reply::Network, Outcome::Unavailable),
        (
            "a body that disagrees with its length",
            Reply::Chunks {
                chunks: vec![PNG.to_vec()],
                length: Some(1),
            },
            Outcome::Unavailable,
        ),
        (
            "a body over the icon limit",
            Reply::Ok(vec![0; 512 * 1024 + 1]),
            Outcome::Invalid,
        ),
        (
            "a declared length over the limit",
            Reply::Chunks {
                chunks: vec![],
                length: Some(512 * 1024 + 1),
            },
            Outcome::Invalid,
        ),
    ] {
        let f = fixture();
        f.network.serve(ICON, reply);
        let results = sync(
            &f.network,
            &f.cache,
            "private-1",
            &[job("example-app", Kind::Icon, ICON)],
        )
        .await;
        assert_eq!(outcomes(&results), [expected], "{name}");
        assert!(files_in(&f.cache).is_empty(), "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_picture_that_does_not_arrive_in_eight_seconds_is_unavailable() {
    for reply in [Reply::PendingConnection, Reply::PendingBody] {
        let f = fixture();
        f.network.serve(ICON, reply);
        let started = tokio::time::Instant::now();
        let results = sync(
            &f.network,
            &f.cache,
            "private-1",
            &[job("example-app", Kind::Icon, ICON)],
        )
        .await;
        assert_eq!(outcomes(&results), [Outcome::Unavailable]);
        assert_eq!(started.elapsed(), Duration::from_secs(8));
    }
    assert_eq!(IMAGE_TIMEOUT, Duration::from_secs(8));
}

// ---- at most four at once ----------------------------------------------------------------------

struct Counting {
    active: AtomicUsize,
    peak: AtomicUsize,
}

struct CountingBody(Option<Vec<u8>>);
impl Body for CountingBody {
    async fn next(&mut self) -> Result<Option<Vec<u8>>, NetworkError> {
        Ok(self.0.take())
    }
}

impl Network for Counting {
    type Body = CountingBody;
    async fn get(&self, url: &str) -> Result<Response<Self::Body>, NetworkError> {
        let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        for _ in 0..5 {
            tokio::task::yield_now().await;
        }
        self.active.fetch_sub(1, Ordering::SeqCst);
        Ok(Response {
            effective_url: url.to_owned(),
            kind: ResponseKind::Ok {
                length: Some(PNG.len() as u64),
                body: CountingBody(Some(PNG.to_vec())),
            },
        })
    }
}

#[tokio::test]
async fn at_most_four_pictures_are_in_flight_at_once() {
    let f = fixture();
    let counting = Counting {
        active: AtomicUsize::new(0),
        peak: AtomicUsize::new(0),
    };
    let jobs: Vec<Job> = (0..10)
        .map(|n| {
            job(
                &format!("app-{n}"),
                Kind::Icon,
                &format!("https://images.example.com/{n}.png"),
            )
        })
        .collect();
    let results = sync(&counting, &f.cache, "private-1", &jobs).await;
    assert_eq!(outcomes(&results), vec![Outcome::Stored; 10]);
    assert_eq!(counting.peak.load(Ordering::SeqCst), PARALLEL);
    assert_eq!(PARALLEL, 4);
}

// ---- storage -----------------------------------------------------------------------------------

#[tokio::test]
async fn file_names_hold_neither_the_app_id_nor_the_url() {
    let f = fixture();
    // Ids that are reserved device names on Windows must not become file names.
    let jobs: Vec<Job> = [
        "con",
        "nul",
        "aux",
        "com1",
        "a-very-long-id-".repeat(8).as_str(),
    ]
    .iter()
    .map(|id| {
        let url = format!("https://images.example.com/{id}.png");
        f.network.serve(&url, Reply::Ok(PNG.to_vec()));
        job(id, Kind::Icon, &url)
    })
    .collect();
    sync(&f.network, &f.cache, "private-1", &jobs).await;
    let names = files_in(&f.cache);
    assert_eq!(names.len(), 5);
    for name in names {
        let (stem, extension) = name.rsplit_once('.').unwrap();
        assert_eq!(extension, "png", "{name}");
        let parts: Vec<&str> = stem.split('-').collect();
        assert_eq!(parts.len(), 3, "{name}");
        assert!(
            parts[0].len() == 16 && parts[0].bytes().all(|b| b.is_ascii_hexdigit()),
            "{name}"
        );
        assert_eq!(parts[1], "icon", "{name}");
        assert!(
            parts[2].len() == 16 && parts[2].bytes().all(|b| b.is_ascii_hexdigit()),
            "{name}"
        );
    }
}

#[tokio::test]
async fn pictures_that_no_job_refers_to_any_more_are_removed_and_stray_files_with_them() {
    let f = fixture();
    serve_samples(&f.network);
    sync(&f.network, &f.cache, "private-1", &doc_1_jobs()).await;
    let dir = f.cache.images_dir("private-1").unwrap();
    std::fs::write(dir.join(".leftover.tmp"), b"x").unwrap();
    std::fs::write(dir.join("stray.png"), b"x").unwrap();
    // The catalog dropped the second app.
    let jobs = vec![doc_1_jobs().remove(0), doc_1_jobs().remove(1)];
    let results = sync(&f.network, &f.cache, "private-1", &jobs).await;
    assert_eq!(outcomes(&results), [Outcome::AlreadyCached; 2]);
    assert_eq!(files_in(&f.cache).len(), 2);
    assert!(data_url(&f.cache, "private-1", &doc_1_jobs()[2]).is_none());
    // No jobs at all empties the directory.
    sync(&f.network, &f.cache, "private-1", &[]).await;
    assert!(files_in(&f.cache).is_empty());
}

#[tokio::test]
async fn a_source_that_was_removed_gets_no_directory_back() {
    let f = fixture();
    serve_samples(&f.network);
    f.cache.remove("private-1").unwrap();
    let results = sync(&f.network, &f.cache, "private-1", &doc_1_jobs()).await;
    assert_eq!(outcomes(&results), [Outcome::StorageFailed; 3]);
    assert!(!f.cache.source_dir("private-1").unwrap().exists());
    assert!(f.network.requests().is_empty());
    // An id that is not one of ours is refused the same way.
    let results = sync(&f.network, &f.cache, "../escape", &doc_1_jobs()).await;
    assert_eq!(outcomes(&results), [Outcome::StorageFailed; 3]);
}

#[tokio::test]
async fn a_stored_picture_is_validated_again_when_it_is_served() {
    let f = fixture();
    serve_samples(&f.network);
    let results = sync(&f.network, &f.cache, "private-1", &doc_1_jobs()).await;
    let dir = f.cache.images_dir("private-1").unwrap();
    let job = &results[0].0;
    assert!(data_url(&f.cache, "private-1", job).is_some());
    let stored = files_in(&f.cache)
        .into_iter()
        .find(|name| {
            name.contains("-icon-")
                && name.ends_with(".png")
                && std::fs::read(dir.join(name)).unwrap() == PNG
        })
        .unwrap();
    // Replaced on disk by something that is not a picture, or by one that is too large for an icon.
    std::fs::write(dir.join(&stored), b"<svg onload=alert(1)/>").unwrap();
    assert_eq!(data_url(&f.cache, "private-1", job), None);
    std::fs::write(dir.join(&stored), png_of(0, 513, 513)).unwrap();
    assert_eq!(data_url(&f.cache, "private-1", job), None);
    std::fs::write(dir.join(&stored), vec![0_u8; 600 * 1024]).unwrap();
    assert_eq!(data_url(&f.cache, "private-1", job), None);
    std::fs::write(dir.join(&stored), PNG).unwrap();
    assert!(data_url(&f.cache, "private-1", job).is_some());
}

#[test]
fn the_documented_limits_are_the_ones_in_force() {
    assert_eq!((ICON_BYTES, ICON_DIMENSION), (512 * 1024, 512));
    assert_eq!((ART_BYTES, ART_DIMENSION), (1024 * 1024, 2048));
    assert_eq!(SOURCE_BYTES, 16 * 1024 * 1024);
}

// ---- limits: a source that is full, and how many pictures a source may ask for ------------------

/// A catalog of `apps` apps that each have an icon and art for the Windows platform.
fn catalog_of(apps: usize) -> nexo_catalog::PrivateCatalog {
    let apps: Vec<serde_json::Value> = (0..apps)
        .map(|n| {
            serde_json::json!({
                "id": format!("app-{n}"), "name": "App", "tagline": "Tagline", "description": "Text",
                "tags": [],
                "iconUrl": format!("https://images.example.com/{n}/icon.png"),
                "artUrl": format!("https://images.example.com/{n}/art.png"),
                "integrationLevel": "full", "featured": false, "news": [],
                "platforms": {"windows-x86_64": {"version": "1.0.0", "releasedAt": "2026-11-20T08:00:00Z"}}
            })
        })
        .collect();
    let text = serde_json::json!({
        "schemaVersion": 5, "generatedAt": "2026-12-01T09:30:00Z", "apps": apps
    })
    .to_string();
    let document = nexo_catalog::parse_private_catalog_v5(&text).unwrap();
    nexo_catalog::project_private_catalog_v5(&document, "windows-x86_64")
}

#[tokio::test]
async fn a_source_that_is_full_requests_nothing_more_on_this_pass_or_any_later_one() {
    let f = fixture();
    let image = png_of(1024 * 1024, 1, 1);
    let jobs: Vec<Job> = (0..18)
        .map(|n| {
            let url = format!("https://images.example.com/art-{n}.png");
            f.network.serve(&url, Reply::Ok(image.clone()));
            job(&format!("app-{n}"), Kind::Art, &url)
        })
        .collect();
    let results = sync(&f.network, &f.cache, "private-1", &jobs).await;
    // Sixteen fill the source: the two that cannot fit are not even asked for.
    assert_eq!(f.network.requests().len(), 16);
    assert_eq!(
        outcomes(&results)
            .iter()
            .filter(|outcome| **outcome == Outcome::Stored)
            .count(),
        16
    );
    // Nor are they on any later pass: nothing is downloaded only to be thrown away.
    f.network.clear_requests();
    let again = sync(&f.network, &f.cache, "private-1", &jobs).await;
    assert!(f.network.requests().is_empty());
    assert_eq!(outcomes(&again)[..16], [Outcome::AlreadyCached; 16]);
    assert!(
        outcomes(&again)[16..]
            .iter()
            .all(|outcome| *outcome == Outcome::OverBudget)
    );
}

#[tokio::test]
async fn a_source_asks_for_at_most_128_pictures() {
    let f = fixture();
    let jobs: Vec<Job> = (0..130)
        .map(|n| {
            let url = format!("https://images.example.com/{n}.png");
            f.network.serve(&url, Reply::Ok(PNG.to_vec()));
            job(&format!("app-{n}"), Kind::Icon, &url)
        })
        .collect();
    let results = sync(&f.network, &f.cache, "private-1", &jobs).await;
    assert_eq!(f.network.requests().len(), 128);
    assert_eq!(files_in(&f.cache).len(), 128);
    assert_eq!(results.len(), 130);
    assert!(
        outcomes(&results)[..128]
            .iter()
            .all(|outcome| *outcome == Outcome::Stored)
    );
}

#[test]
fn the_plan_stops_at_128_pictures_and_keeps_each_apps_icon_before_its_art() {
    let jobs = plan(&catalog_of(70));
    assert_eq!(jobs.len(), 128);
    assert_eq!(
        jobs[0],
        job("app-0", Kind::Icon, "https://images.example.com/0/icon.png")
    );
    assert_eq!(
        jobs[1],
        job("app-0", Kind::Art, "https://images.example.com/0/art.png")
    );
    // The first 64 apps get both pictures; the rest get none.
    assert_eq!(
        jobs[127],
        job("app-63", Kind::Art, "https://images.example.com/63/art.png")
    );
    assert_eq!(plan(&catalog_of(64)).len(), 128);
    assert_eq!(plan(&catalog_of(3)).len(), 6);
}

// ---- probe F: which URLs are requested ----------------------------------------------------------

#[test]
fn request_urls_policy() {
    let long = format!("https://example.com/{}", "a".repeat(2029));
    let refused = [
        // Not HTTPS, or not a URL.
        "http://images.example.com/i.png",
        "ftp://images.example.com/i.png",
        "data:image/png;base64,AAAA",
        "file:///C:/i.png",
        "javascript:alert(1)",
        "",
        "  ",
        "not a url",
        "//images.example.com/i.png",
        "/i.png",
        // Credentials.
        "https://user:pass@images.example.com/i.png",
        "https://user@images.example.com/i.png",
        "https://:pass@images.example.com/i.png",
        // Loopback, private and every notation a parser turns into an address.
        "https://127.0.0.1/i.png",
        "https://127.0.0.1./i.png",
        "https://127.1/i.png",
        "https://0x7f.1/i.png",
        "https://0x7f000001/i.png",
        "https://0177.0.0.1/i.png",
        "https://2130706433/i.png",
        "https://10.1.2.3/i.png",
        "https://169.254.169.254/latest/meta-data",
        "https://[::1]/i.png",
        "https://[0:0:0:0:0:0:0:1]/i.png",
        "https://[::ffff:127.0.0.1]/i.png",
        "https://[2001:db8::1]/i.png",
        "https://\u{ff11}\u{ff12}\u{ff17}.\u{ff10}.\u{ff10}.\u{ff11}/i.png",
        // localhost in every spelling.
        "https://localhost/i.png",
        "https://LOCALHOST./i.png",
        "https://localhost:8443/i.png",
        "https://x.localhost/i.png",
        "https://a.b.LocalHost./i.png",
        "https://\u{ff4c}\u{ff4f}\u{ff43}\u{ff41}\u{ff4c}\u{ff48}\u{ff4f}\u{ff53}\u{ff54}/i.png",
        // Too long.
        long.as_str(),
    ];
    for url in refused {
        assert_eq!(request_url(url), None, "{url:?}");
    }
    // What is requested is the normalized form, which is the one the client reports back.
    assert_eq!(
        request_url("https://A.example/i.png").as_deref(),
        Some("https://a.example/i.png")
    );
    for (input, requested) in [
        (
            "HTTPS://Images.Example.com/I.png",
            "https://images.example.com/I.png",
        ),
        ("https://images.example.com", "https://images.example.com/"),
        (
            "https://images.example.com:443/i.png",
            "https://images.example.com/i.png",
        ),
        (
            "https://images.example.com:8443/i.png?v=2",
            "https://images.example.com:8443/i.png?v=2",
        ),
        (
            "https://images.example.com/a/../i.png",
            "https://images.example.com/i.png",
        ),
        ("https://intranet/i.png", "https://intranet/i.png"),
        // A name that merely contains an address or "localhost" is a DNS name: it is requested,
        // and a name that resolves to a private address is not stopped (D4).
        (
            "https://127.0.0.1.nip.io/i.png",
            "https://127.0.0.1.nip.io/i.png",
        ),
        (
            "https://localhost.example.com/i.png",
            "https://localhost.example.com/i.png",
        ),
        ("https://mylocalhost/i.png", "https://mylocalhost/i.png"),
    ] {
        assert_eq!(request_url(input).as_deref(), Some(requested), "{input}");
    }
    // Exactly 2048 bytes still passes.
    let longest = format!("https://example.com/{}", "a".repeat(2028));
    assert_eq!(request_url(&longest).as_deref(), Some(longest.as_str()));
}

// ---- the guard: a sync never touches a source that is no longer the one it was planned for ------

/// A guard for a source that is already stale.
struct Closed;

impl Guard for Closed {
    fn while_current<T>(&self, _action: impl FnOnce() -> T) -> Option<T> {
        None
    }
}

/// A guard that lets the first `steps` guarded steps run and then says the source is stale.
struct Limited {
    steps: std::sync::Mutex<usize>,
}

impl Guard for Limited {
    fn while_current<T>(&self, action: impl FnOnce() -> T) -> Option<T> {
        {
            let mut left = self.steps.lock().unwrap();
            if *left == 0 {
                return None;
            }
            *left -= 1;
        }
        Some(action())
    }
}

#[tokio::test]
async fn work_that_is_stale_from_the_start_makes_no_folder_and_asks_for_nothing() {
    let f = fixture();
    serve_samples(&f.network);
    let results = super::sync(&f.network, &f.cache, "private-1", &doc_1_jobs(), &Closed).await;
    assert_eq!(outcomes(&results), [Outcome::Superseded; 3]);
    assert!(f.network.requests().is_empty());
    assert!(!f.cache.images_dir("private-1").unwrap().exists());
    // The source's own folder is not made or removed by a stale sync either.
    assert!(f.cache.source_dir("private-1").unwrap().exists());
}

#[tokio::test]
async fn once_the_work_goes_stale_nothing_more_is_stored_or_pruned_and_nothing_more_is_asked_for() {
    let f = fixture();
    let jobs: Vec<Job> = (0..10)
        .map(|n| {
            let url = format!("https://images.example.com/{n}.png");
            f.network.serve(&url, Reply::Ok(PNG.to_vec()));
            job(&format!("app-{n}"), Kind::Icon, &url)
        })
        .collect();
    let directory = f.cache.images_dir("private-1").unwrap();
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("stray.png"), b"x").unwrap();
    // The folder step and the first window are current; the second window is not.
    let guard = Limited {
        steps: std::sync::Mutex::new(2),
    };
    let results = super::sync(&f.network, &f.cache, "private-1", &jobs, &guard).await;
    let seen = outcomes(&results);
    assert_eq!(seen[..4], [Outcome::Stored; 4]);
    assert_eq!(seen[4..], [Outcome::Superseded; 6]);
    // The second window was downloaded before the guard said no; the third never was.
    assert_eq!(f.network.requests().len(), 8);
    // What was stored while the work was current stays, and the stale work does not prune.
    let files = files_in(&f.cache);
    assert_eq!(files.len(), 5);
    assert!(files.contains(&"stray.png".to_owned()));
}

type Snapshot = Option<Vec<(String, u64)>>;

fn snapshot(directory: &std::path::Path) -> Snapshot {
    let listing = std::fs::read_dir(directory).ok()?;
    let mut files: Vec<(String, u64)> = listing
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().to_string_lossy().into_owned(),
                entry.metadata().unwrap().len(),
            )
        })
        .collect();
    files.sort();
    Some(files)
}

/// A guard that remembers what the folder held after each step it ran.
struct Spy {
    directory: std::path::PathBuf,
    last: std::sync::Mutex<Snapshot>,
    steps: AtomicUsize,
}

impl Guard for Spy {
    fn while_current<T>(&self, action: impl FnOnce() -> T) -> Option<T> {
        let outcome = action();
        *self.last.lock().unwrap() = snapshot(&self.directory);
        self.steps.fetch_add(1, Ordering::SeqCst);
        Some(outcome)
    }
}

/// A network that checks, at every request, that the folder is as the last guarded step left it.
struct Watched<'a> {
    inner: &'a FakeNetwork,
    spy: &'a Spy,
}

impl Network for Watched<'_> {
    type Body = crate::private_sources::test_support::FakeBody;

    async fn get(&self, url: &str) -> Result<Response<Self::Body>, NetworkError> {
        assert_eq!(
            snapshot(&self.spy.directory),
            *self.spy.last.lock().unwrap(),
            "the folder changed outside a guarded step"
        );
        self.inner.get(url).await
    }
}

#[tokio::test]
async fn every_change_to_the_folder_happens_inside_a_guarded_step() {
    let f = fixture();
    serve_samples(&f.network);
    let directory = f.cache.images_dir("private-1").unwrap();
    // A stray file gives the clean-up something to do.
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("stray.png"), b"x").unwrap();
    let spy = Spy {
        last: std::sync::Mutex::new(snapshot(&directory)),
        directory: directory.clone(),
        steps: AtomicUsize::new(0),
    };
    let watched = Watched {
        inner: &f.network,
        spy: &spy,
    };
    let results = super::sync(&watched, &f.cache, "private-1", &doc_1_jobs(), &spy).await;
    assert_eq!(outcomes(&results), [Outcome::Stored; 3]);
    // Nothing happened after the last step, which was the clean-up.
    assert_eq!(snapshot(&directory), *spy.last.lock().unwrap());
    assert!(!directory.join("stray.png").exists());
    // The folder, one window of three pictures and the clean-up: three steps.
    assert_eq!(spy.steps.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn pictures_past_the_cap_are_not_fetched_and_are_reported_as_too_many() {
    let f = fixture();
    let jobs: Vec<Job> = (0..131)
        .map(|n| {
            let url = format!("https://images.example.com/{n}.png");
            f.network.serve(&url, Reply::Ok(PNG.to_vec()));
            job(&format!("app-{n}"), Kind::Icon, &url)
        })
        .collect();
    let results = sync(&f.network, &f.cache, "private-1", &jobs).await;
    let seen = outcomes(&results);
    assert_eq!(seen[..MAX_JOBS], [Outcome::Stored; MAX_JOBS]);
    assert_eq!(seen[MAX_JOBS..], [Outcome::TooMany; 3]);
    assert_eq!(f.network.requests().len(), MAX_JOBS);
    // A picture the source no longer asks for is removed with the next pass.
    let fewer = &jobs[..100];
    f.network.clear_requests();
    let again = sync(&f.network, &f.cache, "private-1", fewer).await;
    assert_eq!(outcomes(&again), [Outcome::AlreadyCached; 100]);
    assert!(f.network.requests().is_empty());
    assert_eq!(files_in(&f.cache).len(), 100);
    assert_eq!(MAX_JOBS, 128);
}

/// A guard that refuses exactly one step, the `refused`-th (counting from 1), and runs the others:
/// a source that was gone for a moment and looks as it was planned again by the end.
struct Refusing {
    calls: std::sync::Mutex<usize>,
    refused: usize,
}

impl Guard for Refusing {
    fn while_current<T>(&self, action: impl FnOnce() -> T) -> Option<T> {
        let call = {
            let mut calls = self.calls.lock().unwrap();
            *calls += 1;
            *calls
        };
        (call != self.refused).then(action)
    }
}

#[tokio::test]
async fn a_sync_that_found_itself_stale_does_not_prune_even_if_the_source_looks_current_again() {
    let f = fixture();
    let jobs: Vec<Job> = (0..10)
        .map(|n| {
            let url = format!("https://images.example.com/{n}.png");
            f.network.serve(&url, Reply::Ok(PNG.to_vec()));
            job(&format!("app-{n}"), Kind::Icon, &url)
        })
        .collect();
    let directory = f.cache.images_dir("private-1").unwrap();
    std::fs::create_dir_all(&directory).unwrap();
    // Newer work may have stored this; a sync that lost track of its source must not delete it.
    std::fs::write(directory.join("stray.png"), b"x").unwrap();
    // Steps: the folder (1), the first window (2), the second window (3, refused), then whatever
    // would follow. The clean-up would be allowed, but this sync must not even try it.
    let guard = Refusing {
        calls: std::sync::Mutex::new(0),
        refused: 3,
    };
    let results = super::sync(&f.network, &f.cache, "private-1", &jobs, &guard).await;
    let seen = outcomes(&results);
    assert_eq!(seen[..4], [Outcome::Stored; 4]);
    assert_eq!(seen[4..], [Outcome::Superseded; 6]);
    assert_eq!(*guard.calls.lock().unwrap(), 3);
    assert!(files_in(&f.cache).contains(&"stray.png".to_owned()));
}
