//! Image validation for pictures that are shown but never decoded here.
//!
//! The type comes from the first bytes, never from a file name or a `Content-Type`; the
//! dimensions come from the header and the structure is walked, but nothing is decompressed, so
//! the webview's decoder stays the only code that interprets pixel data. SVG and anything else is
//! rejected because it can carry script and external references.
//!
//! Each parser is strict on purpose: the whole file must be consumed (no trailing bytes), so a
//! picture that is also something else does not pass.
use base64::{Engine, engine::general_purpose::STANDARD};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Png,
    Jpeg,
    Webp,
}

impl Format {
    pub(crate) fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
        }
    }

    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Image {
    pub format: Format,
    pub width: u32,
    pub height: u32,
}

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Recognize a PNG, JPEG or WebP from its bytes and check it, or `None`. Width and height must be
/// from 1 to `max_dimension`.
pub(crate) fn detect(bytes: &[u8], max_dimension: u32) -> Option<Image> {
    if bytes.starts_with(PNG_SIGNATURE) {
        png_info(bytes, max_dimension)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        jpeg_info(bytes, max_dimension)
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        webp_info(bytes, max_dimension)
    } else {
        None
    }
}

/// Standard padded base64 behind a `data:` prefix, the form the webview shows without a request.
pub(crate) fn data_url(bytes: &[u8], mime: &str) -> String {
    format!("data:{mime};base64,{}", STANDARD.encode(bytes))
}

// This checks PNG structure and CRCs, not the compressed pixel stream. The
// decoder remains outside this boundary; no untrusted data is decompressed here.
pub(crate) fn png_info(bytes: &[u8], max_dimension: u32) -> Option<Image> {
    if !bytes.starts_with(PNG_SIGNATURE) {
        return None;
    }
    let mut offset = 8_usize;
    let mut header = false;
    let mut palette = false;
    let mut image_data = false;
    let mut data_ended = false;
    let mut data_len = 0_usize;
    let mut color = 0_u8;
    let mut size = (0_u32, 0_u32);
    loop {
        let len = u32::from_be_bytes(bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?)
            as usize;
        let kind_start = offset.checked_add(4)?;
        let data_start = kind_start.checked_add(4)?;
        let data_end = data_start.checked_add(len)?;
        let end = data_end.checked_add(4)?;
        let kind = bytes.get(kind_start..data_start)?;
        let data = bytes.get(data_start..data_end)?;
        let checksum = u32::from_be_bytes(bytes.get(data_end..end)?.try_into().ok()?);
        if !kind.iter().all(u8::is_ascii_alphabetic) || !kind[2].is_ascii_uppercase() {
            return None;
        }
        let mut crc = !0_u32;
        for byte in kind.iter().chain(data) {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & 0_u32.wrapping_sub(crc & 1));
            }
        }
        if !crc != checksum || (!header && kind != b"IHDR") {
            return None;
        }
        if image_data && kind != b"IDAT" {
            data_ended = true;
        }
        match kind {
            b"IHDR" if !header && len == 13 => {
                let width = u32::from_be_bytes(data[0..4].try_into().ok()?);
                let height = u32::from_be_bytes(data[4..8].try_into().ok()?);
                color = data[9];
                let valid_depth = match color {
                    0 => matches!(data[8], 1 | 2 | 4 | 8 | 16),
                    2 | 4 | 6 => matches!(data[8], 8 | 16),
                    3 => matches!(data[8], 1 | 2 | 4 | 8),
                    _ => false,
                };
                if !(1..=max_dimension).contains(&width)
                    || !(1..=max_dimension).contains(&height)
                    || !valid_depth
                    || data[10] != 0
                    || data[11] != 0
                    || data[12] > 1
                {
                    return None;
                }
                size = (width, height);
                header = true;
            }
            b"PLTE" if !palette && !image_data && !matches!(color, 0 | 4) => {
                if len == 0 || len > 768 || !len.is_multiple_of(3) {
                    return None;
                }
                palette = true;
            }
            b"IDAT" if !data_ended && (color != 3 || palette) => {
                image_data = true;
                data_len = data_len.checked_add(len)?;
            }
            b"IEND" if len == 0 && image_data && data_len > 0 && end == bytes.len() => {
                return Some(Image {
                    format: Format::Png,
                    width: size.0,
                    height: size.1,
                });
            }
            b"IHDR" | b"PLTE" | b"IDAT" | b"IEND" => return None,
            _ if kind[0].is_ascii_uppercase() => return None,
            _ => {}
        }
        offset = end;
    }
}

fn be16(bytes: &[u8]) -> u32 {
    u32::from(u16::from_be_bytes([bytes[0], bytes[1]]))
}

/// Walk the marker segments of a JPEG: one frame header (baseline, extended or progressive
/// Huffman, 8-bit, 1, 3 or 4 components), at least one scan, and an end marker that is the last
/// byte. The entropy-coded data inside scans is skipped, not decoded.
fn jpeg_info(bytes: &[u8], max_dimension: u32) -> Option<Image> {
    if bytes.get(..2)? != [0xff, 0xd8] {
        return None;
    }
    let mut offset = 2_usize;
    let mut frame: Option<(u32, u32)> = None;
    let mut scans = 0_usize;
    loop {
        // Any number of 0xFF fill bytes may precede a marker.
        if *bytes.get(offset)? != 0xff {
            return None;
        }
        while *bytes.get(offset)? == 0xff {
            offset += 1;
        }
        let marker = *bytes.get(offset)?;
        offset += 1;
        match marker {
            // Stuffed zero, TEM, restarts and a second start of image have no place between segments.
            0x00 | 0x01 | 0xd0..=0xd8 => return None,
            0xd9 => {
                let (width, height) = frame?;
                return (scans > 0 && offset == bytes.len()).then_some(Image {
                    format: Format::Jpeg,
                    width,
                    height,
                });
            }
            _ => {}
        }
        let length = usize::from(u16::from_be_bytes(
            bytes.get(offset..offset.checked_add(2)?)?.try_into().ok()?,
        ));
        if length < 2 {
            return None;
        }
        let segment = bytes.get(offset + 2..offset.checked_add(length)?)?;
        match marker {
            // Baseline, extended sequential and progressive, all Huffman coded.
            0xc0..=0xc2 => {
                if frame.is_some() || segment.len() < 6 {
                    return None;
                }
                let (height, width) = (be16(&segment[1..3]), be16(&segment[3..5]));
                let components = usize::from(segment[5]);
                if segment[0] != 8
                    || !matches!(components, 1 | 3 | 4)
                    || segment.len() != 6 + 3 * components
                    || !(1..=max_dimension).contains(&width)
                    || !(1..=max_dimension).contains(&height)
                {
                    return None;
                }
                frame = Some((width, height));
            }
            // Lossless, hierarchical and arithmetic-coded frames, the reserved JPG marker and the
            // arithmetic conditioning table. DHT (0xC4) is an ordinary table and is skipped.
            0xc3 | 0xc5..=0xcf => return None,
            0xda => {
                let components = usize::from(*segment.first()?);
                if frame.is_none()
                    || !(1..=4).contains(&components)
                    || segment.len() != 4 + 2 * components
                {
                    return None;
                }
                scans += 1;
                offset += length;
                // Entropy-coded data runs to the next real marker: FF00 is a data byte, FFD0 to
                // FFD7 are restarts and FFFF is fill.
                loop {
                    if *bytes.get(offset)? != 0xff {
                        offset += 1;
                        continue;
                    }
                    match *bytes.get(offset + 1)? {
                        0x00 | 0xd0..=0xd7 => offset += 2,
                        0xff => offset += 1,
                        _ => break,
                    }
                }
                continue;
            }
            _ => {}
        }
        offset += length;
    }
}

fn webp_info(bytes: &[u8], max_dimension: u32) -> Option<Image> {
    // The RIFF size covers everything after its own 8-byte header, and the file ends there.
    let riff_size = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
    if riff_size.checked_add(8)? != bytes.len() {
        return None;
    }
    let mut offset = 12_usize;
    let mut first = true;
    let mut canvas: Option<(u32, u32)> = None;
    let mut image: Option<(u32, u32)> = None;
    while offset < bytes.len() {
        let kind = bytes.get(offset..offset.checked_add(4)?)?;
        let size = u32::from_le_bytes(
            bytes
                .get(offset + 4..offset.checked_add(8)?)?
                .try_into()
                .ok()?,
        ) as usize;
        let start = offset.checked_add(8)?;
        let end = start.checked_add(size)?;
        let data = bytes.get(start..end)?;
        // Chunks of odd size are followed by one padding byte.
        let next = end.checked_add(size & 1)?;
        if next > bytes.len() {
            return None;
        }
        match kind {
            b"VP8X" => {
                // The extended header is first and 10 bytes; animation is not supported.
                if !first || size != 10 || data[0] & 0x02 != 0 {
                    return None;
                }
                let width = 1 + u32::from_le_bytes([data[4], data[5], data[6], 0]);
                let height = 1 + u32::from_le_bytes([data[7], data[8], data[9], 0]);
                canvas = Some((width, height));
            }
            b"VP8 " => {
                if image.is_some() || data.len() < 10 {
                    return None;
                }
                // Frame tag bit 0 clear is a key frame; then the 3-byte start code, then two
                // 16-bit values whose low 14 bits are the size and whose top 2 bits are a scale.
                if data[0] & 1 != 0 || data[3..6] != [0x9d, 0x01, 0x2a] {
                    return None;
                }
                let width = u32::from(u16::from_le_bytes([data[6], data[7]]) & 0x3fff);
                let height = u32::from(u16::from_le_bytes([data[8], data[9]]) & 0x3fff);
                image = Some((width, height));
            }
            b"VP8L" => {
                if image.is_some() || data.len() < 5 || data[0] != 0x2f {
                    return None;
                }
                // 14 bits of width - 1, 14 bits of height - 1, an alpha hint and a 3-bit
                // version that must be zero.
                let bits = u32::from_le_bytes([data[1], data[2], data[3], data[4]]);
                if bits >> 29 != 0 {
                    return None;
                }
                image = Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1));
            }
            b"ANIM" | b"ANMF" => return None,
            // ALPH, ICCP, EXIF, XMP and unknown chunks are skipped by their size.
            _ => {}
        }
        first = false;
        offset = next;
    }
    let (width, height) = image?;
    if canvas.is_some_and(|canvas| canvas != (width, height))
        || !(1..=max_dimension).contains(&width)
        || !(1..=max_dimension).contains(&height)
    {
        return None;
    }
    Some(Image {
        format: Format::Webp,
        width,
        height,
    })
}

#[cfg(test)]
#[path = "image_formats_tests.rs"]
mod tests;
