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
