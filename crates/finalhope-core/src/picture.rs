//! Recognises pictures and recordings that the app may open itself. Only the first bytes
//! decide, never the name. The system's own decoder draws them, so anything
//! that would need a lot of memory is refused here.

/// Larger files are only saved, not shown.
pub(crate) const MAX_SHOWN_BYTES: u64 = 20 * 1024 * 1024;
const MAX_PIXELS: u64 = 50_000_000;

fn big(bytes: &[u8], at: usize) -> Option<u64> {
    let part = bytes.get(at..at + 2)?;
    Some(u64::from(u16::from_be_bytes([part[0], part[1]])))
}

fn little(bytes: &[u8], at: usize) -> Option<u64> {
    let part = bytes.get(at..at + 2)?;
    Some(u64::from(u16::from_le_bytes([part[0], part[1]])))
}

fn png(bytes: &[u8]) -> Option<(u64, u64)> {
    let side = |at| Some((big(bytes, at)? << 16) | big(bytes, at + 2)?);
    (bytes.get(12..16)? == b"IHDR").then_some((side(16)?, side(20)?))
}

/// Its size is in the first "start of frame" part.
fn jpeg(bytes: &[u8]) -> Option<(u64, u64)> {
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        match *bytes.get(at + 1)? {
            0xff => at += 1,
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                return Some((big(bytes, at + 7)?, big(bytes, at + 5)?));
            }
            0x01 | 0xd0..=0xd7 => at += 2,
            0xd8..=0xda => return None,
            _ => at += 2 + usize::try_from(big(bytes, at + 2)?.max(2)).ok()?,
        }
    }
}

fn webp(bytes: &[u8]) -> Option<(u64, u64)> {
    match bytes.get(12..16)? {
        b"VP8 " => Some((little(bytes, 26)? & 0x3fff, little(bytes, 28)? & 0x3fff)),
        b"VP8L" => {
            let bits = little(bytes, 21)? | (little(bytes, 23)? << 16);
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        b"VP8X" => {
            let side =
                |at: usize| Some((little(bytes, at)? | (u64::from(*bytes.get(at + 2)?) << 16)) + 1);
            Some((side(24)?, side(27)?))
        }
        _ => None,
    }
}

/// The media type, if this is a recording, or a picture of a reasonable size.
pub(crate) fn kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"OggS") {
        return Some("audio/ogg");
    }
    let start = &bytes[..bytes.len().min(64)];
    if start.starts_with(b"\x1a\x45\xdf\xa3") && start.windows(4).any(|part| part == b"webm") {
        return Some("audio/webm");
    }
    let (kind, (width, height)) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("image/png", png(bytes)?)
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        ("image/jpeg", jpeg(bytes)?)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        ("image/gif", (little(bytes, 6)?, little(bytes, 8)?))
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12)? == b"WEBP" {
        ("image/webp", webp(bytes)?)
    } else {
        return None;
    };
    (width > 0 && height > 0 && width * height <= MAX_PIXELS).then_some(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_of(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes
    }

    #[test]
    fn pictures_are_recognised_by_content_and_size() {
        assert_eq!(kind(&png_of(100, 50)), Some("image/png"));
        assert_eq!(kind(&png_of(0, 50)), None);
        assert_eq!(kind(&png_of(u32::MAX, u32::MAX)), None, "a trap");
        assert_eq!(kind(b"GIF89a\x10\0\x10\0"), Some("image/gif"));
        assert_eq!(kind(b"GIF89a\xff\xff\xff\xff"), None);

        let mut jpeg = b"\xff\xd8\xff\xe0\0\x04ab\xff\xff\xc2\0\x11\x08".to_vec();
        jpeg.extend([0x01, 0x00, 0x02, 0x00]);
        assert_eq!(super::jpeg(&jpeg), Some((512, 256)));
        assert_eq!(kind(&jpeg), Some("image/jpeg"));
        assert_eq!(
            kind(b"\xff\xd8\xff\xda\0\x04ab"),
            None,
            "no size before the data"
        );
        assert_eq!(kind(b"\xff\xd8\xff\xe0\xff\xff"), None, "cut off");

        let webp = |head: &[u8]| [b"RIFF\0\0\0\0WEBP".as_slice(), head].concat();
        let simple = webp(b"VP8 \0\0\0\0\0\0\0\x9d\x01\x2a\x40\x01\xf0\x00");
        assert_eq!(super::webp(&simple), Some((320, 240)));
        let lossless = webp(b"VP8L\0\0\0\0\x2f\x3f\xc1\x3b\x00");
        assert_eq!(super::webp(&lossless), Some((320, 240)));
        let extended = webp(b"VP8X\0\0\0\0\0\0\0\0\x3f\x01\0\xef\0\0");
        assert_eq!(super::webp(&extended), Some((320, 240)));

        let recording = b"\x1a\x45\xdf\xa3\x9fB\x82\x84webmB";
        assert_eq!(kind(recording), Some("audio/webm"));
        for other in [
            b"".as_slice(),
            b"<svg>",
            b"MZ",
            b"RIFF\0\0\0\0WAVE",
            b"%PDF-",
        ] {
            assert_eq!(kind(other), None);
        }
    }

    #[test]
    fn no_start_of_a_file_makes_it_fail() {
        for sign in [
            b"\x89PNG\r\n\x1a\n".as_slice(),
            b"\xff\xd8\xff",
            b"GIF89a",
            b"RIFF\0\0\0\0WEBPVP8X",
        ] {
            let mut bytes = sign.to_vec();
            for n in 0..200_u8 {
                let _ = kind(&bytes);
                bytes.push(n.wrapping_mul(97));
            }
        }
    }
}
