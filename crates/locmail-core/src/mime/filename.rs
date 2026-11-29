//! Safe display and download names for attachments.
//!
//! Attachment files are stored under engine-generated UUIDs, so these names are
//! never used to build a storage path. They are still sanitised because they
//! reach the browser's download dialog and the user's file system.

use crate::text;

const MAX_BYTES: usize = 180;
const WINDOWS_RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Returns a single, portable file name, falling back to
/// `attachment-<index>.<ext>` when nothing usable remains.
pub(crate) fn sanitize(name: Option<&str>, content_type: &str, index: usize) -> String {
    name.map(clean)
        .filter(|cleaned| !cleaned.is_empty())
        .unwrap_or_else(|| fallback(content_type, index))
}

fn clean(name: &str) -> String {
    // Keep only the final component, whichever separator the sender used.
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let replaced: String = last
        .chars()
        .filter(|c| !text::is_unsafe_char(*c))
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            other => other,
        })
        .collect();
    // Leading dots hide files; trailing dots and spaces are dropped by Windows.
    let trimmed = replaced
        .trim_start_matches(['.', ' '])
        .trim_end_matches(['.', ' ']);
    let mut result = shorten(trimmed);
    let stem = result.split('.').next().unwrap_or_default().trim_end();
    if WINDOWS_RESERVED
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(stem))
    {
        result.insert(0, '_');
    }
    result
}

/// Truncates while keeping a short extension intact.
fn shorten(name: &str) -> String {
    if name.len() <= MAX_BYTES {
        return name.to_owned();
    }
    match name.rsplit_once('.') {
        Some((stem, extension)) if !extension.is_empty() && extension.len() <= 16 => {
            let stem = text::truncate_bytes(stem, MAX_BYTES - extension.len() - 1);
            format!("{stem}.{extension}")
        }
        _ => text::truncate_bytes(name, MAX_BYTES).to_owned(),
    }
}

fn fallback(content_type: &str, index: usize) -> String {
    let extension = match content_type {
        "message/rfc822" => Some("eml"),
        "text/plain" => Some("txt"),
        "application/octet-stream" => None,
        other => mime_guess::get_mime_extensions_str(other)
            .and_then(|extensions| extensions.first().copied()),
    };
    format!("attachment-{index}.{}", extension.unwrap_or("bin"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(name: &str) -> String {
        sanitize(Some(name), "application/octet-stream", 1)
    }

    #[test]
    fn strips_directories_and_traversal() {
        assert_eq!(run("../../etc/passwd"), "passwd");
        assert_eq!(run("..\\..\\windows\\system32\\evil.dll"), "evil.dll");
        assert_eq!(run("/absolute/path.txt"), "path.txt");
        assert_eq!(run(".."), "attachment-1.bin");
        assert_eq!(run(".htaccess"), "htaccess");
    }

    #[test]
    fn removes_control_and_reserved_characters() {
        assert_eq!(run("a\0b\r\nc.txt"), "abc.txt");
        assert_eq!(run("invoice\u{202E}fdp.exe"), "invoicefdp.exe");
        assert_eq!(run("a<b>:c?.txt"), "a_b__c_.txt");
        assert_eq!(run("CON.txt"), "_CON.txt");
        assert_eq!(run("nul"), "_nul");
        assert_eq!(run("report. . ."), "report");
    }

    #[test]
    fn limits_length_but_keeps_the_extension() {
        let long = format!("{}.pdf", "é".repeat(500));
        let result = run(&long);
        assert!(result.len() <= MAX_BYTES);
        assert!(result.ends_with(".pdf"));
    }

    #[test]
    fn falls_back_using_the_content_type() {
        assert_eq!(sanitize(None, "message/rfc822", 3), "attachment-3.eml");
        assert!(sanitize(None, "image/png", 2).ends_with(".png"));
        assert_eq!(sanitize(None, "x-unknown/thing", 2), "attachment-2.bin");
    }
}
