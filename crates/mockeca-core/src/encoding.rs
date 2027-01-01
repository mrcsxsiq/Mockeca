//! Bodies that travel compressed. What goes on is always the bytes that came: decompressing is
//! only to read them.

use std::{borrow::Cow, io::Read};

use flate2::read::MultiGzDecoder;
use hudsucker::hyper::{HeaderMap, header::CONTENT_ENCODING};
use ruzstd::decoding::StreamingDecoder;

/// The most that is decompressed, so that a small body cannot fill the memory.
const LIMIT: u64 = 64 * 1024 * 1024;

/// What the body says once decompressed. `None` when it cannot be told: an encoding that is
/// not gzip, br or zstd, bytes that do not decompress, or more than the limit.
pub fn decoded<'a>(headers: &HeaderMap, body: &'a [u8]) -> Option<Cow<'a, [u8]>> {
    let mut encodings = Vec::new();
    for value in headers.get_all(CONTENT_ENCODING) {
        encodings.extend(value.to_str().ok()?.split(',').map(str::trim));
    }
    let mut body = Cow::Borrowed(body);
    // They are listed in the order they were applied.
    for encoding in encodings.into_iter().rev() {
        let decoded = match encoding.to_ascii_lowercase().as_str() {
            "" | "identity" => continue,
            "gzip" | "x-gzip" => all(MultiGzDecoder::new(&body[..]), LIMIT),
            "br" => all(
                brotli_decompressor::Decompressor::new(&body[..], 4096),
                LIMIT,
            ),
            "zstd" => zstd(&body),
            _ => None,
        }?;
        body = Cow::Owned(decoded);
    }
    Some(body)
}

/// A zstd body can be several frames, one after the other.
fn zstd(mut rest: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    while !rest.is_empty() {
        let frame = StreamingDecoder::new(&mut rest).ok()?;
        let left = LIMIT - bytes.len() as u64;
        bytes.extend(all(frame, left)?);
    }
    Some(bytes)
}

fn all(reader: impl Read, limit: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use hudsucker::hyper::header::HeaderValue;

    use super::*;

    const PLAIN: &[u8] = br#"{"method":"card","amount":8.90}"#;
    const BR: &[u8] = b"\x21\x78\x00\x04{\"method\":\"card\",\"amount\":8.90}\x03";
    const ZSTD: &[u8] = b"\x28\xb5\x2f\xfd\x24\x1f\xf9\x00\x00{\"method\":\"card\",\"amount\":8.90}\x85\x04\x47\x5f";

    fn read(encoding: &'static str, body: &[u8]) -> Option<Vec<u8>> {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_ENCODING, HeaderValue::from_static(encoding));
        decoded(&headers, body).map(Cow::into_owned)
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut compressed = Vec::new();
        flate2::read::GzEncoder::new(bytes, flate2::Compression::default())
            .read_to_end(&mut compressed)
            .unwrap();
        compressed
    }

    #[test]
    fn gzip_br_and_zstd_are_read() {
        assert_eq!(read("gzip", &gzip(PLAIN)).unwrap(), PLAIN);
        assert_eq!(read("br", BR).unwrap(), PLAIN);
        assert_eq!(read("zstd", ZSTD).unwrap(), PLAIN);
        assert_eq!(
            read("zstd", &[ZSTD, ZSTD].concat()).unwrap(),
            [PLAIN, PLAIN].concat()
        );
        assert_eq!(read("identity", PLAIN).unwrap(), PLAIN);
        assert_eq!(read("br, gzip", &gzip(BR)).unwrap(), PLAIN);
    }

    #[test]
    fn what_cannot_be_read_says_so() {
        assert_eq!(read("compress", PLAIN), None);
        for encoding in ["gzip", "br", "zstd"] {
            assert_eq!(read(encoding, b"not compressed"), None, "{encoding}");
        }
    }

    #[test]
    fn a_small_body_cannot_fill_the_memory() {
        let zeros = vec![0; usize::try_from(LIMIT).unwrap() + 1];

        assert_eq!(read("gzip", &gzip(&zeros)), None);
    }
}
