use super::*;

// Real encoder output (ffmpeg 8.0.1), 16x12; see tests/fixtures/README.md.
const PNG: &[u8] = include_bytes!("../tests/fixtures/images/sample.png");
const JPEG: &[u8] = include_bytes!("../tests/fixtures/images/sample-baseline.jpg");
const LOSSLESS_JPEG: &[u8] = include_bytes!("../tests/fixtures/images/sample-lossless.jpg");
const WEBP_LOSSY: &[u8] = include_bytes!("../tests/fixtures/images/sample-lossy.webp");
const WEBP_LOSSLESS: &[u8] = include_bytes!("../tests/fixtures/images/sample-lossless.webp");
const WEBP_ALPHA: &[u8] = include_bytes!("../tests/fixtures/images/sample-alpha.webp");
const WEBP_ANIMATED: &[u8] = include_bytes!("../tests/fixtures/images/sample-animated.webp");

const LIMIT: u32 = 2048;

fn samples() -> [(&'static str, &'static [u8], Format); 5] {
    [
        ("png", PNG, Format::Png),
        ("jpeg", JPEG, Format::Jpeg),
        ("lossy webp", WEBP_LOSSY, Format::Webp),
        ("lossless webp", WEBP_LOSSLESS, Format::Webp),
        ("webp with alpha", WEBP_ALPHA, Format::Webp),
    ]
}

#[test]
fn real_images_are_recognized_from_their_bytes_with_their_header_dimensions() {
    for (name, bytes, format) in samples() {
        assert_eq!(
            detect(bytes, LIMIT),
            Some(Image {
                format,
                width: 16,
                height: 12
            }),
            "{name}"
        );
    }
}

#[test]
fn every_truncation_of_a_real_image_is_rejected_without_panicking() {
    for (name, bytes, _) in samples() {
        for length in 0..bytes.len() {
            assert_eq!(
                detect(&bytes[..length], LIMIT),
                None,
                "{name} cut at {length}"
            );
        }
    }
}

#[test]
fn trailing_bytes_after_a_complete_image_are_rejected() {
    for (name, bytes, _) in samples() {
        let mut longer = bytes.to_vec();
        longer.push(0);
        assert_eq!(detect(&longer, LIMIT), None, "{name}");
    }
}

#[test]
fn anything_that_is_not_png_jpeg_or_webp_is_rejected_whatever_it_claims_to_be() {
    let svg =
        br#"<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)"><script>1</script></svg>"#;
    let html = b"<!doctype html><script>alert(1)</script>";
    let gif = b"GIF89a\x01\0\x01\0\0\0\0;";
    let bmp = b"BM\x1e\0\0\0\0\0\0\0\x1a\0\0\0\x0c\0\0\0\x01\0\x01\0\x01\0\x18\0\0\0\xff\0";
    let ico = b"\0\0\x01\0\x01\0\x10\x10\0\0\x01\0\x20\0\x04\0\0\0\x16\0\0\0\0\0\0\0";
    let mut riff_wave = b"RIFF\x24\0\0\0WAVEfmt ".to_vec();
    riff_wave.resize(44, 0);
    for (name, bytes) in [
        ("svg", &svg[..]),
        ("html", &html[..]),
        ("gif", &gif[..]),
        ("bmp", &bmp[..]),
        ("ico", &ico[..]),
        ("a wave file", &riff_wave[..]),
        ("empty", &b""[..]),
        ("one byte", &b"\x89"[..]),
        ("zeros", &[0_u8; 64][..]),
        ("text", &b"not an image"[..]),
    ] {
        assert_eq!(detect(bytes, LIMIT), None, "{name}");
    }
    // A text payload behind a PNG signature is not a PNG.
    assert_eq!(detect(b"\x89PNG\r\n\x1a\n<svg/>", LIMIT), None);
}

#[test]
fn lossless_jpeg_and_animated_webp_are_not_accepted() {
    // The webview shows neither as a still image icon safely: refuse what the decoders handle
    // least often rather than parse every variant.
    assert_eq!(detect(LOSSLESS_JPEG, LIMIT), None);
    assert_eq!(detect(WEBP_ANIMATED, LIMIT), None);
}

// ---- PNG ---------------------------------------------------------------------------------------

fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut result = Vec::new();
    result.extend_from_slice(&(data.len() as u32).to_be_bytes());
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

/// A valid uncompressed grayscale PNG with independent CRCs and zlib checksums.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 0, 0, 0, 0]);
    let raw = vec![0_u8; (width as usize + 1) * height as usize];
    let mut zlib = vec![0x78, 0x01];
    let blocks = raw.chunks(65535);
    let count = blocks.len();
    if count == 0 {
        zlib.extend_from_slice(&[1, 0, 0, 255, 255]);
    }
    for (index, block) in blocks.enumerate() {
        zlib.push(u8::from(index + 1 == count));
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1_u32, 0_u32);
    for byte in raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    [
        b"\x89PNG\r\n\x1a\n".to_vec(),
        chunk(b"IHDR", &header),
        chunk(b"IDAT", &zlib),
        chunk(b"IEND", &[]),
    ]
    .concat()
}

#[test]
fn png_dimensions_are_bounded_by_the_caller_and_never_zero() {
    for (limit, edge) in [(512, 512), (2048, 2048)] {
        assert_eq!(
            png_info(&png(edge, edge), limit).map(|image| (image.width, image.height)),
            Some((edge, edge)),
            "{edge} at limit {limit}"
        );
        assert_eq!(png_info(&png(edge + 1, 1), limit), None, "wide at {limit}");
        assert_eq!(png_info(&png(1, edge + 1), limit), None, "tall at {limit}");
    }
    assert_eq!(
        png_info(&png(1, 1), 512).map(|image| image.format),
        Some(Format::Png)
    );
    assert_eq!(png_info(&png(0, 1), 512), None);
    assert_eq!(png_info(&png(1, 0), 512), None);
    // The same bytes are an icon-sized or art-sized image depending on the limit alone.
    assert_eq!(png_info(&png(600, 600), 512), None);
    assert!(png_info(&png(600, 600), 2048).is_some());
}

#[test]
fn png_structure_and_checksums_are_enforced() {
    let complete = png(2, 2);
    let mut bad_header_crc = complete.clone();
    bad_header_crc[29] ^= 1;
    let mut bad_data_crc = complete.clone();
    bad_data_crc[complete.len() - 13] ^= 1;
    let mut bad_length = complete.clone();
    bad_length[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
    let no_data = [complete[..33].to_vec(), chunk(b"IEND", &[])].concat();
    for (name, bytes) in [
        ("bad IHDR CRC", bad_header_crc),
        ("bad IDAT CRC", bad_data_crc),
        ("bad chunk length", bad_length),
        ("signature only", b"\x89PNG\r\n\x1a\n".to_vec()),
        ("missing IEND", complete[..complete.len() - 12].to_vec()),
        ("missing IDAT", no_data),
    ] {
        assert_eq!(png_info(&bytes, 512), None, "{name}");
    }
}

// ---- JPEG --------------------------------------------------------------------------------------

/// The offset of the first segment with this marker in a JPEG made of plain segments.
fn marker_offset(bytes: &[u8], marker: u8) -> usize {
    let mut offset = 2;
    loop {
        assert_eq!(bytes[offset], 0xff, "walking the sample");
        if bytes[offset + 1] == marker {
            return offset;
        }
        let length = usize::from(u16::from_be_bytes([bytes[offset + 2], bytes[offset + 3]]));
        offset += 2 + length;
    }
}

fn jpeg_with_size(width: u16, height: u16) -> Vec<u8> {
    let mut bytes = JPEG.to_vec();
    let sof = marker_offset(&bytes, 0xc0);
    bytes[sof + 5..sof + 7].copy_from_slice(&height.to_be_bytes());
    bytes[sof + 7..sof + 9].copy_from_slice(&width.to_be_bytes());
    bytes
}

#[test]
fn jpeg_dimensions_come_from_the_frame_header_within_the_caller_limit() {
    for (limit, edge) in [(512_u32, 512_u16), (2048, 2048)] {
        let image = detect(&jpeg_with_size(edge, edge), limit).unwrap();
        assert_eq!(
            (image.width, image.height),
            (u32::from(edge), u32::from(edge))
        );
        assert_eq!(
            detect(&jpeg_with_size(edge + 1, 1), limit),
            None,
            "wide at {limit}"
        );
        assert_eq!(
            detect(&jpeg_with_size(1, edge + 1), limit),
            None,
            "tall at {limit}"
        );
    }
    // A height of zero would be defined later by a DNL marker, which is not supported.
    assert_eq!(detect(&jpeg_with_size(16, 0), LIMIT), None);
    assert_eq!(detect(&jpeg_with_size(0, 16), LIMIT), None);
    assert_eq!(detect(&jpeg_with_size(u16::MAX, u16::MAX), LIMIT), None);
}

#[test]
fn progressive_and_extended_frames_are_accepted_and_other_frame_types_are_not() {
    for (marker, accepted) in [
        (0xc0, true),
        (0xc1, true),
        (0xc2, true),
        (0xc3, false),
        (0xc5, false),
        (0xc9, false),
        (0xca, false),
        (0xcf, false),
    ] {
        let mut bytes = JPEG.to_vec();
        let sof = marker_offset(&bytes, 0xc0);
        bytes[sof + 1] = marker;
        assert_eq!(detect(&bytes, LIMIT).is_some(), accepted, "SOF {marker:#x}");
    }
}

#[test]
fn malformed_jpeg_structure_is_rejected() {
    let sof = marker_offset(JPEG, 0xc0);
    let sos = marker_offset(JPEG, 0xda);
    let mutate = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = JPEG.to_vec();
        change(&mut bytes);
        bytes
    };
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("12-bit precision", mutate(&|b| b[sof + 4] = 12)),
        ("two components", mutate(&|b| b[sof + 9] = 2)),
        ("five components", mutate(&|b| b[sof + 9] = 5)),
        ("zero components", mutate(&|b| b[sof + 9] = 0)),
        (
            "frame length that does not fit its components",
            mutate(&|b| b[sof + 3] += 3),
        ),
        ("segment length below two", mutate(&|b| b[sof + 3] = 1)),
        (
            "segment longer than the file",
            mutate(&|b| b[sof + 2] = 0xff),
        ),
        (
            "scan before the frame",
            mutate(&|b| {
                // The scan header (14 bytes) moves in front of the frame header.
                let tail = b.split_off(sos + 14);
                let scan_header = b.split_off(sos);
                let frame = b.split_off(sof);
                b.extend_from_slice(&scan_header);
                b.extend_from_slice(&frame);
                b.extend_from_slice(&tail);
            }),
        ),
        (
            "a second frame",
            mutate(&|b| {
                let frame = b[sof..sof + 19].to_vec();
                b.splice(sof..sof, frame);
            }),
        ),
        (
            "no scan",
            mutate(&|b| {
                b.truncate(sos);
                b.extend_from_slice(&[0xff, 0xd9]);
            }),
        ),
        (
            "no end of image",
            mutate(&|b| {
                let len = b.len();
                b[len - 1] = 0xd8;
            }),
        ),
        ("data where a marker belongs", mutate(&|b| b[sof] = 0)),
        (
            "a reserved restart marker between segments",
            mutate(&|b| b[sof + 1] = 0xd3),
        ),
        ("no signature", mutate(&|b| b[0] = 0)),
        (
            "a scan header with no components",
            mutate(&|b| b[sos + 4] = 0),
        ),
        (
            "a scan header of the wrong length",
            mutate(&|b| b[sos + 3] += 2),
        ),
    ];
    for (name, bytes) in cases {
        assert_eq!(detect(&bytes, LIMIT), None, "{name}");
    }
}

#[test]
fn jpeg_entropy_data_may_hold_stuffed_bytes_restarts_and_fill() {
    // FF00 is a data byte, FFD0 to FFD7 are restart markers and FFFF is fill: none ends the scan.
    let mut bytes = JPEG.to_vec();
    let end = bytes.len() - 2;
    bytes.splice(
        end..end,
        [0xff, 0x00, 0x12, 0xff, 0xd0, 0x34, 0xff, 0xff, 0xff, 0xd7],
    );
    assert_eq!(
        detect(&bytes, LIMIT).map(|image| image.format),
        Some(Format::Jpeg)
    );
    // A real marker inside the scan that is not valid there ends it and fails the walk.
    let mut broken = JPEG.to_vec();
    let end = broken.len() - 2;
    broken.splice(end..end, [0xff, 0x01]);
    assert_eq!(detect(&broken, LIMIT), None);
}

// ---- WebP --------------------------------------------------------------------------------------

fn webp(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut body = b"WEBP".to_vec();
    for (kind, data) in chunks {
        body.extend_from_slice(*kind);
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(data);
        if data.len() % 2 == 1 {
            body.push(0);
        }
    }
    let mut file = b"RIFF".to_vec();
    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
}

fn vp8(width: u16, height: u16) -> Vec<u8> {
    let mut data = vec![0xf0, 0x02, 0x00, 0x9d, 0x01, 0x2a];
    data.extend_from_slice(&width.to_le_bytes());
    data.extend_from_slice(&height.to_le_bytes());
    data.extend_from_slice(&[0; 8]);
    data
}

fn vp8l(width: u32, height: u32, version: u32) -> Vec<u8> {
    let bits = (width - 1) | ((height - 1) << 14) | (version << 29);
    let mut data = vec![0x2f];
    data.extend_from_slice(&bits.to_le_bytes());
    data.extend_from_slice(&[0; 3]);
    data
}

fn vp8x(flags: u8, width: u32, height: u32) -> Vec<u8> {
    let mut data = vec![flags, 0, 0, 0];
    data.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    data.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    data
}

#[test]
fn webp_dimensions_come_from_whichever_chunk_holds_the_image() {
    let lossy = detect(&webp(&[(b"VP8 ", vp8(640, 480))]), LIMIT).unwrap();
    assert_eq!(
        (lossy.format, lossy.width, lossy.height),
        (Format::Webp, 640, 480)
    );
    let lossless = detect(&webp(&[(b"VP8L", vp8l(300, 200, 0))]), LIMIT).unwrap();
    assert_eq!((lossless.width, lossless.height), (300, 200));
    let extended = detect(
        &webp(&[
            (b"VP8X", vp8x(0x10, 64, 32)),
            (b"ALPH", vec![0; 5]),
            (b"VP8 ", vp8(64, 32)),
        ]),
        LIMIT,
    )
    .unwrap();
    assert_eq!((extended.width, extended.height), (64, 32));
    // The scale bits of a lossy header do not change what is validated.
    let mut scaled = vp8(64, 32);
    scaled[7] |= 0xc0;
    assert!(detect(&webp(&[(b"VP8 ", scaled)]), LIMIT).is_some());
}

#[test]
fn webp_dimensions_are_bounded_by_the_caller_and_never_zero() {
    for (limit, edge) in [(512_u32, 512_u32), (2048, 2048)] {
        assert!(detect(&webp(&[(b"VP8 ", vp8(edge as u16, edge as u16))]), limit).is_some());
        assert!(detect(&webp(&[(b"VP8L", vp8l(edge, edge, 0))]), limit).is_some());
        assert!(detect(&webp(&[(b"VP8L", vp8l(edge + 1, 1, 0))]), limit).is_none());
        assert!(detect(&webp(&[(b"VP8L", vp8l(1, edge + 1, 0))]), limit).is_none());
        assert!(detect(&webp(&[(b"VP8 ", vp8(edge as u16 + 1, 1))]), limit).is_none());
        assert!(detect(&webp(&[(b"VP8 ", vp8(1, edge as u16 + 1))]), limit).is_none());
    }
    assert!(detect(&webp(&[(b"VP8 ", vp8(0, 1))]), LIMIT).is_none());
    assert!(detect(&webp(&[(b"VP8 ", vp8(1, 0))]), LIMIT).is_none());
    // The extended canvas can be far larger than a lossy header can express.
    assert!(
        detect(
            &webp(&[
                (b"VP8X", vp8x(0, 1 << 24, 1 << 24)),
                (b"VP8L", vp8l(16, 16, 0))
            ]),
            LIMIT
        )
        .is_none()
    );
}

#[test]
fn malformed_webp_is_rejected() {
    let good = webp(&[(b"VP8 ", vp8(16, 16))]);
    assert!(detect(&good, LIMIT).is_some());
    let mut riff_too_small = good.clone();
    riff_too_small[4] -= 2;
    let mut riff_too_large = good.clone();
    riff_too_large[4] += 2;
    let mut chunk_overruns = good.clone();
    chunk_overruns[16] = 0xff;
    let mut no_key_frame = vp8(16, 16);
    no_key_frame[0] |= 1;
    let mut bad_start_code = vp8(16, 16);
    bad_start_code[3] = 0;
    let mut future_lossless = vp8l(16, 16, 1);
    future_lossless[0] = 0x2f;
    let mut bad_lossless_signature = vp8l(16, 16, 0);
    bad_lossless_signature[0] = 0x2e;
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("riff size too small", riff_too_small),
        ("riff size too large", riff_too_large),
        ("chunk larger than the file", chunk_overruns),
        ("no image chunk", webp(&[(b"EXIF", vec![0; 4])])),
        ("no chunks", webp(&[])),
        (
            "truncated lossy header",
            webp(&[(b"VP8 ", vec![0xf0, 0x02, 0x00, 0x9d])]),
        ),
        ("delta frame", webp(&[(b"VP8 ", no_key_frame)])),
        ("bad start code", webp(&[(b"VP8 ", bad_start_code)])),
        (
            "future lossless version",
            webp(&[(b"VP8L", future_lossless)]),
        ),
        (
            "bad lossless signature",
            webp(&[(b"VP8L", bad_lossless_signature)]),
        ),
        (
            "two image chunks",
            webp(&[(b"VP8 ", vp8(16, 16)), (b"VP8L", vp8l(16, 16, 0))]),
        ),
        (
            "extended header that is not first",
            webp(&[(b"VP8 ", vp8(16, 16)), (b"VP8X", vp8x(0, 16, 16))]),
        ),
        (
            "extended header of the wrong size",
            webp(&[(b"VP8X", vec![0; 9]), (b"VP8 ", vp8(16, 16))]),
        ),
        (
            "canvas that differs from the image",
            webp(&[(b"VP8X", vp8x(0, 32, 32)), (b"VP8 ", vp8(16, 16))]),
        ),
        (
            "animation flag",
            webp(&[(b"VP8X", vp8x(0x02, 16, 16)), (b"VP8 ", vp8(16, 16))]),
        ),
        (
            "animation chunk",
            webp(&[(b"ANIM", vec![0; 6]), (b"VP8 ", vp8(16, 16))]),
        ),
        ("not webp", {
            let mut other = good.clone();
            other[8..12].copy_from_slice(b"WEBX");
            other
        }),
    ];
    for (name, bytes) in cases {
        assert_eq!(detect(&bytes, LIMIT), None, "{name}");
    }
}

// ---- data URLs ---------------------------------------------------------------------------------

#[test]
fn data_urls_use_the_given_type_and_standard_padded_base64() {
    assert_eq!(data_url(b"", "image/png"), "data:image/png;base64,");
    assert_eq!(data_url(b"M", "image/png"), "data:image/png;base64,TQ==");
    assert_eq!(data_url(b"Ma", "image/jpeg"), "data:image/jpeg;base64,TWE=");
    assert_eq!(
        data_url(b"Man", "image/webp"),
        "data:image/webp;base64,TWFu"
    );
    assert_eq!(
        data_url(&[0xfb, 0xff, 0xfe], "image/png"),
        "data:image/png;base64,+//+"
    );
    for (name, bytes, format) in samples() {
        let url = data_url(bytes, format.mime());
        let encoded = url
            .strip_prefix(&format!("data:{};base64,", format.mime()))
            .unwrap();
        use base64::{Engine, engine::general_purpose::STANDARD};
        assert_eq!(STANDARD.decode(encoded).unwrap(), bytes, "{name}");
    }
}

#[test]
fn formats_name_their_media_type_and_file_extension() {
    assert_eq!(
        (Format::Png.mime(), Format::Png.extension()),
        ("image/png", "png")
    );
    assert_eq!(
        (Format::Jpeg.mime(), Format::Jpeg.extension()),
        ("image/jpeg", "jpg")
    );
    assert_eq!(
        (Format::Webp.mime(), Format::Webp.extension()),
        ("image/webp", "webp")
    );
}

// ---- probe C: no input makes the parsers panic or exceed a limit --------------------------------

/// A fixed-seed generator, so every run sees the same inputs.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    fn bytes(&mut self, count: usize) -> Vec<u8> {
        (0..count).map(|_| self.next() as u8).collect()
    }

    /// Between zero and `bound - 1` random bytes.
    fn some_bytes(&mut self, bound: usize) -> Vec<u8> {
        let count = self.below(bound);
        self.bytes(count)
    }
}

fn every_fixture() -> [(&'static str, &'static [u8]); 7] {
    [
        ("png", PNG),
        ("jpeg", JPEG),
        ("lossless jpeg", LOSSLESS_JPEG),
        ("lossy webp", WEBP_LOSSY),
        ("lossless webp", WEBP_LOSSLESS),
        ("webp with alpha", WEBP_ALPHA),
        ("animated webp", WEBP_ANIMATED),
    ]
}

/// Whatever the bytes are, a picture `detect` accepts is within the limit and of the type its
/// signature names. A panic fails the test by itself.
fn check_detected(bytes: &[u8], limit: u32, context: &str) {
    let Some(image) = detect(bytes, limit) else {
        return;
    };
    assert!(
        (1..=limit).contains(&image.width) && (1..=limit).contains(&image.height),
        "{context}: {image:?} is over {limit}"
    );
    let named = if bytes.starts_with(PNG_SIGNATURE) {
        Format::Png
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Format::Jpeg
    } else {
        Format::Webp
    };
    assert_eq!(image.format, named, "{context}");
}

/// A PNG made of random but well-formed chunks, so the walk gets past the first checks.
fn noisy_png(rng: &mut Rng) -> Vec<u8> {
    let mut bytes = PNG_SIGNATURE.to_vec();
    for _ in 0..=rng.below(5) {
        let kind: &[u8; 4] = [b"IHDR", b"IDAT", b"IEND", b"PLTE", b"tEXt", b"IDAT"][rng.below(6)];
        let length = if kind == b"IHDR" { 13 } else { rng.below(40) };
        let data = rng.bytes(length);
        bytes.extend(chunk(kind, &data));
    }
    bytes
}

/// A JPEG made of random segments with plausible markers and lengths.
fn noisy_jpeg(rng: &mut Rng) -> Vec<u8> {
    let mut bytes = vec![0xff, 0xd8];
    for _ in 0..=rng.below(6) {
        let marker = [
            0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xda, 0xdb, 0xe0, 0xfe, 0xd9, 0xdd,
        ][rng.below(11)];
        let data = rng.some_bytes(24);
        bytes.extend([0xff, marker]);
        bytes.extend(((data.len() + 2) as u16).to_be_bytes());
        bytes.extend(data);
        if rng.below(3) == 0 {
            bytes.extend(rng.some_bytes(12));
        }
    }
    if rng.below(2) == 0 {
        bytes.extend([0xff, 0xd9]);
    }
    bytes
}

/// A WebP made of random chunks whose declared sizes mostly match, under a matching RIFF size.
fn noisy_webp(rng: &mut Rng) -> Vec<u8> {
    let mut body = b"WEBP".to_vec();
    for _ in 0..=rng.below(4) {
        let kind: &[u8; 4] = [b"VP8 ", b"VP8L", b"VP8X", b"ALPH", b"EXIF", b"ANIM"][rng.below(6)];
        let data = if kind == b"VP8X" {
            rng.bytes(10)
        } else {
            rng.some_bytes(30)
        };
        let declared = if rng.below(4) == 0 {
            rng.below(60)
        } else {
            data.len()
        };
        body.extend(kind);
        body.extend((declared as u32).to_le_bytes());
        body.extend(&data);
        if data.len() % 2 == 1 && rng.below(4) != 0 {
            body.push(0);
        }
    }
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((body.len() as u32).to_le_bytes());
    bytes.extend(body);
    bytes
}

#[test]
fn no_panic_on_truncations_flips_and_noise() {
    // Every truncation and every single-byte change of the real files.
    for (name, bytes) in every_fixture() {
        for length in 0..=bytes.len() {
            check_detected(&bytes[..length], LIMIT, &format!("{name} cut at {length}"));
        }
        for offset in 0..bytes.len() {
            for xor in [0x01_u8, 0x80, 0xff] {
                let mut changed = bytes.to_vec();
                changed[offset] ^= xor;
                check_detected(&changed, LIMIT, &format!("{name} byte {offset} ^ {xor:#x}"));
            }
        }
    }

    // Bounded random changes of the real files, at three limits.
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let fixtures = every_fixture();
    for round in 0..20_000 {
        let (name, bytes) = fixtures[rng.below(fixtures.len())];
        let mut changed = bytes.to_vec();
        for _ in 0..=rng.below(4) {
            let at = rng.below(changed.len());
            changed[at] = rng.next() as u8;
        }
        match rng.below(4) {
            0 => changed.truncate(rng.below(changed.len() + 1)),
            1 => {
                let at = rng.below(changed.len() + 1);
                changed.insert(at, rng.next() as u8);
            }
            2 => {
                let extra = rng.some_bytes(8);
                changed.extend(extra);
            }
            _ => {}
        }
        for limit in [1, 16, LIMIT] {
            check_detected(&changed, limit, &format!("{name} round {round} at {limit}"));
        }
    }

    // Random bodies behind each signature, raw and as well-formed random structure.
    for signature in [
        PNG_SIGNATURE,
        &[0xff, 0xd8, 0xff][..],
        &b"RIFF\0\0\0\0WEBP"[..],
    ] {
        for round in 0..6_000 {
            let mut bytes = signature.to_vec();
            let body = rng.some_bytes(300);
            bytes.extend(body);
            if signature.starts_with(b"RIFF") {
                let size = (bytes.len() - 8) as u32;
                bytes[4..8].copy_from_slice(&size.to_le_bytes());
            }
            check_detected(
                &bytes,
                LIMIT,
                &format!("noise behind a signature, round {round}"),
            );
        }
    }
    for round in 0..15_000 {
        check_detected(
            &noisy_png(&mut rng),
            LIMIT,
            &format!("random png chunks, round {round}"),
        );
        check_detected(
            &noisy_jpeg(&mut rng),
            LIMIT,
            &format!("random jpeg segments, round {round}"),
        );
        check_detected(
            &noisy_webp(&mut rng),
            LIMIT,
            &format!("random webp chunks, round {round}"),
        );
    }
}

#[test]
fn sizes_no_file_can_have_and_files_of_nothing_but_fill_are_refused() {
    let mut riff = b"RIFF".to_vec();
    riff.extend(u32::MAX.to_le_bytes());
    riff.extend(b"WEBPVP8 ");
    riff.extend(u32::MAX.to_le_bytes());
    riff.extend([0; 32]);
    assert_eq!(detect(&riff, LIMIT), None);

    let mut png = PNG_SIGNATURE.to_vec();
    png.extend(u32::MAX.to_be_bytes());
    png.extend(b"IHDR");
    png.extend([0; 32]);
    assert_eq!(detect(&png, LIMIT), None);

    // A JPEG that is only fill bytes after its signature, and files of only 0xFF.
    for length in [3, 4, 100, 5000] {
        let mut jpeg = vec![0xff, 0xd8];
        jpeg.extend(vec![0xff; length]);
        assert_eq!(detect(&jpeg, LIMIT), None, "{length}");
        assert_eq!(detect(&vec![0xff; length], LIMIT), None, "{length}");
    }
    assert_eq!(detect(&vec![0xff; 70_000], LIMIT), None);
}

#[test]
fn every_fixture_respects_the_limit_it_is_given() {
    // The real pictures are 16 by 12: one pixel under their width, none of them passes.
    for (name, bytes, _) in samples() {
        assert!(detect(bytes, 16).is_some(), "{name}");
        for limit in [0, 1, 11, 12, 15] {
            assert_eq!(detect(bytes, limit), None, "{name} at {limit}");
        }
    }
}
