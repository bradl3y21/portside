//! File image input: read a dropped file, identify it, and base64 the bytes
//! llama-server expects.
//!
//! The webview handles clipboard images as browser blobs; file drops arrive as
//! native OS paths, so only the path half is needed here.

use std::path::Path;

use crate::chat::Image;

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            B64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// MIME type from a file extension. Only formats the engine can decode.
fn mime_for(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" | "jpe" | "jfif" => Some("image/jpeg"),
        "bmp" | "dib" => Some("image/bmp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

/// Identify an image by its first bytes, so a wrong or missing extension does
/// not matter.
fn sniff_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else if bytes.starts_with(b"BM") {
        Some("image/bmp")
    } else {
        None
    }
}

/// An image loaded from a file on disk, ready for an `image_url` part.
pub fn from_file(path: &Path) -> Option<Image> {
    let bytes = std::fs::read(path).ok()?;
    let mime = mime_for(path).or_else(|| sniff_mime(&bytes))?;
    Some(Image {
        mime: mime.to_string(),
        data: base64(&bytes),
    })
}
