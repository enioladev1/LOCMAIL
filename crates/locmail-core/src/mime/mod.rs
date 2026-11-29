//! Interpretation of untrusted MIME messages.
//!
//! The raw bytes are the source of truth. This module extracts what the engine
//! indexes at delivery time and renders the rest on demand.

pub(crate) mod filename;
pub(crate) mod html;

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use mail_parser::{Message, MessageParser, MessagePart, PartKind, PartRole};
use serde::Serialize;

use crate::text;
use crate::types::Timestamp;

/// Structural limits applied to every message.
const MAX_DEPTH: usize = 32;
const MAX_PARTS: usize = 1_000;
const MAX_ENCODED_NESTING: usize = 2;
const MAX_ATTACHMENTS: usize = 200;
const MAX_HEADERS: usize = 500;
const MAX_HEADER_VALUE_BYTES: usize = 16 * 1024;
const MAX_ADDRESSES: usize = 500;
const MAX_ADDRESS_CHARS: usize = 320;
const MAX_NAME_CHARS: usize = 200;
const MAX_SUBJECT_CHARS: usize = 998;
const PREVIEW_CHARS: usize = 200;
const SEARCH_TEXT_BYTES: usize = 128 * 1024;
const MAX_DISPLAY_TEXT_BYTES: usize = 2 * 1024 * 1024;
const MAX_INLINE_IMAGE_BYTES: usize = 12 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Mailbox {
    pub name: Option<String>,
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct Header {
    pub name: String,
    pub value: String,
}

/// An attachment extracted from an incoming message.
#[derive(Debug)]
pub(crate) struct ParsedAttachment {
    pub(crate) filename: String,
    pub(crate) content_type: String,
    pub(crate) content_id: Option<String>,
    pub(crate) is_inline: bool,
    pub(crate) data: Vec<u8>,
}

/// Everything the engine records about a message when it arrives.
#[derive(Debug, Default)]
pub(crate) struct ParsedMessage {
    pub(crate) message_id: Option<String>,
    pub(crate) subject: String,
    pub(crate) from: Option<Mailbox>,
    pub(crate) sent_at: Option<Timestamp>,
    pub(crate) to: Vec<Mailbox>,
    pub(crate) cc: Vec<Mailbox>,
    pub(crate) bcc: Vec<Mailbox>,
    pub(crate) preview: String,
    pub(crate) search_text: String,
    pub(crate) has_text: bool,
    pub(crate) has_html: bool,
    pub(crate) attachments: Vec<ParsedAttachment>,
}

/// Content derived from the raw source when a message is opened.
#[derive(Debug, Default)]
pub(crate) struct MessageContent {
    pub(crate) headers: Vec<Header>,
    pub(crate) reply_to: Vec<Mailbox>,
    pub(crate) text: Option<String>,
    pub(crate) text_truncated: bool,
    pub(crate) has_remote_content: bool,
}

fn parser() -> MessageParser {
    MessageParser::new()
        .max_depth(MAX_DEPTH)
        .max_parts(MAX_PARTS)
        .max_encoded_nesting(MAX_ENCODED_NESTING)
}

/// Parses an incoming message. Input that is not recognisable as a message
/// yields an empty result; the raw source is still captured.
pub(crate) fn parse(raw: &[u8]) -> ParsedMessage {
    let Some(message) = parser().parse(raw) else {
        return ParsedMessage::default();
    };
    let root = message.root();

    let attachments: Vec<ParsedAttachment> = attachment_parts(&message)
        .take(MAX_ATTACHMENTS)
        .enumerate()
        .map(|(index, part)| extract_attachment(part, index + 1))
        .collect();

    let body = display_text(&message).map(|(text, _)| text);
    let search_text = body
        .as_deref()
        .map(|body| text::truncate_bytes(body, SEARCH_TEXT_BYTES).to_owned())
        .unwrap_or_default();

    ParsedMessage {
        message_id: root
            .root_part()
            .headers()
            .message_id()
            .map(|id| text::single_line(id, MAX_SUBJECT_CHARS))
            .filter(|id| !id.is_empty()),
        subject: root
            .root_part()
            .headers()
            .subject()
            .map(|subject| text::single_line(subject, MAX_SUBJECT_CHARS))
            .unwrap_or_default(),
        from: mailboxes(root.root_part().headers().all_from())
            .into_iter()
            .next(),
        sent_at: root
            .root_part()
            .headers()
            .date()
            .filter(mail_parser::DateTime::is_valid)
            .map(|date| Timestamp::from_millis(date.to_timestamp().saturating_mul(1_000))),
        to: mailboxes(root.root_part().headers().all_to()),
        cc: mailboxes(root.root_part().headers().all_cc()),
        bcc: mailboxes(root.root_part().headers().all_bcc()),
        preview: text::single_line(&search_text, PREVIEW_CHARS),
        has_text: has_body_of(&message, false),
        has_html: has_body_of(&message, true),
        search_text,
        attachments,
    }
}

/// Reads headers and the plain-text view of a stored message.
pub(crate) fn content(raw: &[u8]) -> MessageContent {
    let Some(message) = parser().parse(raw) else {
        return MessageContent::default();
    };
    let root = message.root().root_part();
    let headers = root
        .headers()
        .iter()
        .take(MAX_HEADERS)
        .map(|header| Header {
            name: text::single_line(header.raw_name(), MAX_NAME_CHARS),
            value: header_value(header.raw_value()),
        })
        .collect();
    let (text, text_truncated) = match display_text(&message) {
        Some((text, truncated)) => (Some(text), truncated),
        None => (None, false),
    };
    MessageContent {
        headers,
        reply_to: mailboxes(root.headers().reply_to().into_iter()),
        text,
        text_truncated,
        has_remote_content: sanitized_html(&message, false)
            .is_some_and(|html| html.has_remote_content),
    }
}

/// Renders the HTML body for the sandboxed preview, or `None` if the message
/// has no HTML part.
pub(crate) fn render_html(raw: &[u8], allow_remote: bool) -> Option<html::SanitizedHtml> {
    sanitized_html(&parser().parse(raw)?, allow_remote)
}

fn sanitized_html(message: &Message<'_>, allow_remote: bool) -> Option<html::SanitizedHtml> {
    let mut source = String::new();
    for part in message
        .root()
        .html_body()
        .filter(|part| matches!(part.kind(), PartKind::Html))
    {
        if let Some(text) = part.text_prefix_bytes(MAX_DISPLAY_TEXT_BYTES - source.len()) {
            source.push_str(&text);
        }
        if source.len() >= MAX_DISPLAY_TEXT_BYTES {
            break;
        }
    }
    if source.is_empty() {
        return None;
    }
    Some(html::sanitize(
        &source,
        inline_images(message),
        allow_remote,
    ))
}

/// Returns a copy of the message with every attachment body removed, keeping
/// headers and the text and HTML bodies intact.
pub(crate) fn strip_attachments(raw: &[u8]) -> Vec<u8> {
    let Some(message) = parser().parse(raw) else {
        return raw.to_vec();
    };
    let mut ranges: Vec<Range<usize>> = attachment_parts(&message)
        .map(|part| part.offset_body() as usize..part.offset_end() as usize)
        .filter(|range| range.start < range.end && range.end <= raw.len())
        .collect();
    ranges.sort_by_key(|range| range.start);

    let mut out = Vec::with_capacity(raw.len());
    let mut cursor = 0;
    for range in ranges {
        if range.start >= cursor {
            out.extend_from_slice(raw.get(cursor..range.start).unwrap_or_default());
            cursor = range.end;
        } else {
            cursor = cursor.max(range.end);
        }
    }
    out.extend_from_slice(raw.get(cursor..).unwrap_or_default());
    out
}

/// Leaf parts of the top-level message that are not one of its bodies. A
/// forwarded `message/rfc822` counts as a single attachment.
fn attachment_parts<'m>(message: &'m Message<'_>) -> impl Iterator<Item = MessagePart<'m>> {
    message.root().parts().filter(|part| {
        !part.is_multipart()
            && !matches!(
                part.role(),
                PartRole::Container
                    | PartRole::TextBody
                    | PartRole::HtmlBody
                    | PartRole::CopiedBody
            )
    })
}

fn extract_attachment(part: MessagePart<'_>, index: usize) -> ParsedAttachment {
    let content_type = content_type_of(part);
    let data = if part.is_message() {
        part.raw_body().to_vec()
    } else {
        part.decoded().into_owned()
    };
    let content_id = part
        .content_id()
        .map(|id| text::single_line(id.trim_matches(['<', '>']), MAX_NAME_CHARS))
        .filter(|id| !id.is_empty());
    ParsedAttachment {
        filename: filename::sanitize(part.attachment_name(), &content_type, index),
        is_inline: part.is_inline() && content_id.is_some(),
        content_id,
        content_type,
        data,
    }
}

/// The declared media type, reduced to a well-formed `type/subtype`.
fn content_type_of(part: MessagePart<'_>) -> String {
    let fallback = || "application/octet-stream".to_owned();
    let Some(declared) = part.content_type() else {
        return if part.is_message() {
            "message/rfc822".to_owned()
        } else {
            fallback()
        };
    };
    let token = |value: &str| {
        !value.is_empty()
            && value.len() <= 100
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&b))
    };
    match declared.subtype() {
        Some(subtype) if token(declared.ctype()) && token(subtype) => {
            format!("{}/{subtype}", declared.ctype()).to_ascii_lowercase()
        }
        _ => fallback(),
    }
}

/// The plain-text view (converted from HTML when there is no text part) and
/// whether it had to be truncated.
fn display_text(message: &Message<'_>) -> Option<(String, bool)> {
    let mut out = String::new();
    for text in message.root().text_bodies() {
        if !out.is_empty() {
            out.push('\n');
        }
        let remaining = MAX_DISPLAY_TEXT_BYTES.saturating_sub(out.len());
        let part = text::truncate_bytes(&text, remaining);
        out.push_str(part);
        if part.len() < text.len() {
            return Some((out, true));
        }
    }
    (!out.is_empty()).then_some((out, false))
}

fn has_body_of(message: &Message<'_>, html: bool) -> bool {
    let root = message.root();
    if html {
        root.html_body()
            .any(|part| matches!(part.kind(), PartKind::Html))
    } else {
        root.text_body()
            .any(|part| matches!(part.kind(), PartKind::Text))
    }
}

fn inline_images(message: &Message<'_>) -> HashMap<String, String> {
    let mut budget = MAX_INLINE_IMAGE_BYTES;
    let mut images = HashMap::new();
    for part in message.root().parts() {
        let Some(content_id) = part.content_id() else {
            continue;
        };
        let content_type = content_type_of(part);
        // SVG can carry script and external references.
        if !content_type.starts_with("image/") || content_type == "image/svg+xml" {
            continue;
        }
        if part.decoded_len() > budget {
            continue;
        }
        let data = part.decoded();
        budget = budget.saturating_sub(data.len());
        images.insert(
            content_id.trim_matches(['<', '>']).to_owned(),
            format!("data:{content_type};base64,{}", STANDARD.encode(&data)),
        );
    }
    images
}

fn mailboxes<'m>(lists: impl Iterator<Item = mail_parser::AddressList<'m>>) -> Vec<Mailbox> {
    let mut seen = HashSet::new();
    lists
        .flat_map(|list| list.mailboxes())
        .filter_map(|mailbox| {
            let address =
                text::single_line(mailbox.address().unwrap_or_default(), MAX_ADDRESS_CHARS);
            let name = mailbox
                .name()
                .map(|name| text::single_line(name, MAX_NAME_CHARS))
                .filter(|name| !name.is_empty());
            (!address.is_empty() || name.is_some()).then_some(Mailbox { name, address })
        })
        .filter(|mailbox| seen.insert((mailbox.address.to_lowercase(), mailbox.name.clone())))
        .take(MAX_ADDRESSES)
        .collect()
}

/// A header value as written, unfolded onto one line.
fn header_value(raw: &[u8]) -> String {
    let bounded = raw.get(..MAX_HEADER_VALUE_BYTES).unwrap_or(raw);
    text::single_line(&String::from_utf8_lossy(bounded), MAX_HEADER_VALUE_BYTES)
}

#[cfg(test)]
mod tests;
