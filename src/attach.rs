//! Multimodal file attachment encoder for `lattach` (text, images, and PDFs).
//!
//! Opens each file once, verifies it is a regular file, and enforces `max_bytes`
//! via [`std::io::Read::take`] to prevent TOCTOU races and unbounded memory growth.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::config::ExitError;

/// Default per-file attachment size cap (20 MiB).
pub const DEFAULT_MAX_BYTES: u64 = 20 * 1024 * 1024;
const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Read `path` (up to `max_bytes`) and encode it as an Open Responses content part
/// (`input_image` for PNG/JPEG/WebP/GIF, `input_file` for PDF, or `<document>` text).
pub fn file_to_content_part(path: &Path, max_bytes: u64) -> Result<Value, ExitError> {
    let bytes = read_capped_file(path, max_bytes)?;
    let name = path.display().to_string();
    if let Some(mime) = detect_image_mime(&bytes) {
        let url = format!("data:{mime};base64,{}", encode_base64(&bytes));
        return Ok(json!({ "type": "input_image", "image_url": url }));
    }
    if bytes.starts_with(b"%PDF-") {
        let filename = path.file_name().and_then(|s| s.to_str()).unwrap_or("document.pdf");
        let data = format!("data:application/pdf;base64,{}", encode_base64(&bytes));
        return Ok(json!({ "type": "input_file", "filename": filename, "file_data": data }));
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| {
        ExitError::runtime(format!("unsupported binary file '{}' (expected text, PNG/JPEG/WebP/GIF, or PDF)", path.display()))
    })?;
    Ok(json!({
        "type": "input_text",
        "text": format!("<document name=\"{name}\">\n{text}\n</document>"),
    }))
}

fn read_capped_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>, ExitError> {
    let pre = fs::metadata(path).map_err(|e| ExitError::runtime(format!("failed opening '{}': {e}", path.display())))?;
    if !pre.is_file() {
        return Err(ExitError::runtime(format!("'{}' is not a regular file", path.display())));
    }
    let file = File::open(path).map_err(|e| ExitError::runtime(format!("failed opening '{}': {e}", path.display())))?;
    let meta = file.metadata().map_err(|e| ExitError::runtime(format!("failed reading metadata '{}': {e}", path.display())))?;
    if !meta.is_file() {
        return Err(ExitError::runtime(format!("'{}' is not a regular file", path.display())));
    }
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| ExitError::runtime(format!("failed reading '{}': {e}", path.display())))?;
    if bytes.len() as u64 > max_bytes {
        return Err(ExitError::runtime(format!("'{}' exceeds {max_bytes} byte limit", path.display())));
    }
    Ok(bytes)
}

/// Append attachment content `parts` as a user message in an Open Responses request object.
pub fn append_attachment_parts(req: &mut Map<String, Value>, parts: Vec<Value>) -> Result<(), ExitError> {
    if let Some(Value::String(prev)) = req.get("input").cloned() {
        req.insert(
            "input".into(),
            json!([{"type": "message", "role": "user", "content": [{"type": "input_text", "text": prev}]}]),
        );
    }
    let entry = req.entry("input").or_insert_with(|| Value::Array(Vec::new()));
    let items = entry.as_array_mut().ok_or_else(|| ExitError::usage("existing 'input' is not a string or array"))?;
    items.push(json!({ "type": "message", "role": "user", "content": parts }));
    Ok(())
}

fn detect_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { return Some("image/png"); }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) { return Some("image/jpeg"); }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") { return Some("image/gif"); }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" { return Some("image/webp"); }
    None
}

/// Encode arbitrary bytes using standard RFC 4648 base64 (`+`, `/`, `=`).
pub fn encode_base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((n >> 18) & 63) as usize] as char);
        out.push(B64_TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { B64_TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64_TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_rfc4648_base64() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn detects_common_image_magic_bytes() {
        assert_eq!(detect_image_mime(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(detect_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(detect_image_mime(b"RIFF\x00\x00\x00\x00WEBP"), Some("image/webp"));
        assert_eq!(detect_image_mime(b"plain text"), None);
    }

    #[test]
    fn rejects_directory_fifo_and_enforces_exact_max_bytes() {
        let dir = std::env::temp_dir().join(format!("llmutils_attach_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let dir_err = file_to_content_part(&dir, 64).unwrap_err();
        assert!(dir_err.message.contains("not a regular file"), "got: {dir_err}");

        #[cfg(unix)]
        {
            let fifo = dir.join("pipe.fifo");
            let status = std::process::Command::new("mkfifo").arg(&fifo).status().unwrap();
            assert!(status.success(), "mkfifo failed");
            let fifo_err = file_to_content_part(&fifo, 64).unwrap_err();
            assert!(fifo_err.message.contains("not a regular file"), "got: {fifo_err}");
        }

        let exact = dir.join("exact.txt");
        fs::write(&exact, "a".repeat(64)).unwrap();
        assert!(file_to_content_part(&exact, 64).is_ok());

        let over = dir.join("over.txt");
        fs::write(&over, "a".repeat(65)).unwrap();
        let over_err = file_to_content_part(&over, 64).unwrap_err();
        assert!(over_err.message.contains("exceeds 64 byte limit"), "got: {over_err}");

        let _ = fs::remove_dir_all(&dir);
    }
}
