use super::*;

pub(crate) const MULTIPART: &str = concat!(
    "From: =?utf-8?q?J=C3=BCrgen?= <jurgen@example.com>\r\n",
    "To: Ann <ann@example.com>, bob@example.com\r\n",
    "Cc: Team: carol@example.com, dan@example.com;\r\n",
    "Reply-To: replies@example.com\r\n",
    "Subject: =?utf-8?b?SGVsbG8g8J+Riw==?=\r\n",
    "Message-ID: <abc123@example.com>\r\n",
    "Date: Tue, 01 Jul 2025 10:15:30 +0200\r\n",
    "MIME-Version: 1.0\r\n",
    "Content-Type: multipart/mixed; boundary=mixed\r\n",
    "\r\n",
    "--mixed\r\n",
    "Content-Type: multipart/related; boundary=related\r\n",
    "\r\n",
    "--related\r\n",
    "Content-Type: multipart/alternative; boundary=alt\r\n",
    "\r\n",
    "--alt\r\n",
    "Content-Type: text/plain; charset=utf-8\r\n",
    "\r\n",
    "Plain body here.\r\n",
    "--alt\r\n",
    "Content-Type: text/html; charset=utf-8\r\n",
    "\r\n",
    "<p>HTML body <img src=\"cid:logo@x\"></p>\r\n",
    "--alt--\r\n",
    "--related\r\n",
    "Content-Type: image/png\r\n",
    "Content-Transfer-Encoding: base64\r\n",
    "Content-ID: <logo@x>\r\n",
    "Content-Disposition: inline; filename=logo.png\r\n",
    "\r\n",
    "iVBORw0KGgo=\r\n",
    "--related--\r\n",
    "--mixed\r\n",
    "Content-Type: application/pdf; name=\"../../etc/report.pdf\"\r\n",
    "Content-Transfer-Encoding: base64\r\n",
    "Content-Disposition: attachment; filename=\"../../etc/report.pdf\"\r\n",
    "\r\n",
    "JVBERi0xLjQK\r\n",
    "--mixed\r\n",
    "Content-Type: message/rfc822\r\n",
    "Content-Disposition: attachment; filename=forwarded.eml\r\n",
    "\r\n",
    "From: inner@example.com\r\n",
    "Subject: Inner\r\n",
    "Content-Type: multipart/mixed; boundary=inner\r\n",
    "\r\n",
    "--inner\r\n",
    "Content-Type: text/plain\r\n",
    "\r\n",
    "inner text\r\n",
    "--inner\r\n",
    "Content-Type: application/zip\r\n",
    "Content-Disposition: attachment; filename=inner.zip\r\n",
    "\r\n",
    "PK\r\n",
    "--inner--\r\n",
    "--mixed--\r\n",
);

#[test]
fn extracts_metadata() {
    let parsed = parse(MULTIPART.as_bytes());
    assert_eq!(parsed.subject, "Hello 👋");
    assert_eq!(parsed.message_id.as_deref(), Some("abc123@example.com"));
    let from = parsed.from.unwrap();
    assert_eq!(from.name.as_deref(), Some("Jürgen"));
    assert_eq!(from.address, "jurgen@example.com");
    let addresses = |list: &[Mailbox]| list.iter().map(|m| m.address.clone()).collect::<Vec<_>>();
    assert_eq!(
        addresses(&parsed.to),
        ["ann@example.com", "bob@example.com"]
    );
    assert_eq!(
        addresses(&parsed.cc),
        ["carol@example.com", "dan@example.com"]
    );
    assert_eq!(parsed.sent_at.unwrap().to_rfc3339(), "2025-07-01T08:15:30Z");
    assert!(parsed.has_text);
    assert!(parsed.has_html);
    assert_eq!(parsed.preview, "Plain body here.");
}

#[test]
fn extracts_attachments_once_with_safe_names() {
    let parsed = parse(MULTIPART.as_bytes());
    let names: Vec<_> = parsed
        .attachments
        .iter()
        .map(|a| (a.filename.as_str(), a.content_type.as_str(), a.is_inline))
        .collect();
    assert_eq!(
        names,
        [
            ("logo.png", "image/png", true),
            ("report.pdf", "application/pdf", false),
            ("forwarded.eml", "message/rfc822", false),
        ]
    );
    assert_eq!(parsed.attachments[0].data, b"\x89PNG\r\n\x1a\n");
    assert_eq!(parsed.attachments[0].content_id.as_deref(), Some("logo@x"));
    assert_eq!(parsed.attachments[1].data, b"%PDF-1.4\n");
    let forwarded = String::from_utf8_lossy(&parsed.attachments[2].data).into_owned();
    assert!(forwarded.starts_with("From: inner@example.com"));
    assert!(forwarded.contains("inner.zip"));
}

#[test]
fn reads_headers_and_text_on_demand() {
    let content = content(MULTIPART.as_bytes());
    assert_eq!(content.headers[0].name, "From");
    assert!(
        content
            .headers
            .iter()
            .any(|h| h.name == "Message-ID" && h.value == "<abc123@example.com>")
    );
    assert_eq!(content.reply_to[0].address, "replies@example.com");
    assert_eq!(content.text.as_deref(), Some("Plain body here."));
    assert!(!content.text_truncated);
}

#[test]
fn renders_html_with_inline_images() {
    let rendered = render_html(MULTIPART.as_bytes(), false).unwrap();
    assert!(rendered.document.contains("HTML body"));
    assert!(
        rendered
            .document
            .contains("data:image/png;base64,iVBORw0KGgo=")
    );
}

#[test]
fn text_only_messages_have_no_html_view() {
    let raw = b"Subject: t\r\n\r\njust text\r\n";
    let parsed = parse(raw);
    assert!(parsed.has_text);
    assert!(!parsed.has_html);
    assert!(parsed.attachments.is_empty());
    assert!(render_html(raw, false).is_none());
}

#[test]
fn html_only_messages_get_a_text_preview() {
    let raw = b"Content-Type: text/html\r\n\r\n<h1>Welcome</h1><p>Hi &amp; bye</p>";
    let parsed = parse(raw);
    assert!(!parsed.has_text);
    assert!(parsed.has_html);
    assert!(parsed.preview.contains("Welcome"));
    assert!(parsed.preview.contains("Hi & bye"));
}

#[test]
fn stripping_removes_attachment_bytes_but_keeps_bodies() {
    let stripped = strip_attachments(MULTIPART.as_bytes());
    let text = String::from_utf8_lossy(&stripped);
    assert!(!text.contains("JVBERi0xLjQK"));
    assert!(!text.contains("iVBORw0KGgo="));
    assert!(!text.contains("inner text"));
    assert!(text.contains("Plain body here."));
    assert!(text.contains("HTML body"));
    assert!(stripped.len() < MULTIPART.len());

    // The result is still a well-formed message with the same bodies.
    let reparsed = parse(&stripped);
    assert_eq!(reparsed.subject, "Hello 👋");
    assert_eq!(reparsed.preview, "Plain body here.");
    assert!(reparsed.has_html);
    assert!(reparsed.attachments.iter().all(|a| a.data.is_empty()));
}

#[test]
fn stripping_a_message_that_is_itself_an_attachment() {
    let raw = b"Subject: s\r\nContent-Type: application/octet-stream\r\n\r\nBINARYDATA";
    assert_eq!(parse(raw).attachments.len(), 1);
    let stripped = strip_attachments(raw);
    assert!(!String::from_utf8_lossy(&stripped).contains("BINARYDATA"));
    assert_eq!(parse(&stripped).subject, "s");
}

#[test]
fn hostile_structures_do_not_panic() {
    // Deeply nested multiparts.
    let mut nested = String::from("MIME-Version: 1.0\r\n");
    for level in 0..5_000 {
        nested.push_str(&format!(
            "Content-Type: multipart/mixed; boundary=b{level}\r\n\r\n--b{level}\r\n"
        ));
    }
    parse(nested.as_bytes());
    content(nested.as_bytes());
    strip_attachments(nested.as_bytes());

    // Deeply nested forwarded messages.
    let forwarded = "Content-Type: message/rfc822\r\n\r\n".repeat(5_000);
    parse(forwarded.as_bytes());

    // Very many parts.
    let mut wide = String::from("Content-Type: multipart/mixed; boundary=w\r\n\r\n");
    for _ in 0..20_000 {
        wide.push_str("--w\r\nContent-Disposition: attachment\r\n\r\nx\r\n");
    }
    assert!(parse(wide.as_bytes()).attachments.len() <= MAX_ATTACHMENTS);

    // Garbage and truncated input.
    for raw in [
        &b""[..],
        b"\0\0\0\xff\xfe",
        b"Content-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\n",
        b"Subject: =?utf-8?b?!!!!?=\r\nContent-Transfer-Encoding: base64\r\n\r\n@@@@",
    ] {
        parse(raw);
        content(raw);
        render_html(raw, false);
        strip_attachments(raw);
    }
}

#[test]
fn header_injection_characters_are_neutralised() {
    let raw = b"Subject: =?utf-8?q?line1=0D=0ABcc:_evil@example.com?=\r\n\r\nbody";
    let parsed = parse(raw);
    assert!(!parsed.subject.contains('\r'));
    assert!(!parsed.subject.contains('\n'));
    assert!(parsed.bcc.is_empty());
}
