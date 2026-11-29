//! Preparation of untrusted email HTML for preview.
//!
//! This is the second of two layers. The real boundary is how the result is
//! served: a sandboxed frame without script execution and with a
//! `default-src 'none'` Content-Security-Policy. Sanitising on top of that
//! removes active content outright, so a mistake in one layer is not enough.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ammonia::{Builder, UrlRelative};

#[derive(Debug)]
pub(crate) struct SanitizedHtml {
    /// A complete HTML document.
    pub(crate) document: String,
    /// The message references images or styles on remote servers.
    pub(crate) has_remote_content: bool,
}

const EXTRA_TAGS: [&str; 3] = ["style", "font", "address"];
const GENERIC_ATTRIBUTES: [&str; 12] = [
    "style",
    "class",
    "id",
    "dir",
    "align",
    "valign",
    "bgcolor",
    "width",
    "height",
    "color",
    "role",
    "aria-label",
];
const URL_SCHEMES: [&str; 6] = ["http", "https", "mailto", "tel", "cid", "data"];

/// `inline_images` maps a Content-ID to a `data:` URL for that image.
pub(crate) fn sanitize(
    html: &str,
    inline_images: HashMap<String, String>,
    allow_remote: bool,
) -> SanitizedHtml {
    let remote = Arc::new(AtomicBool::new(references_remote_styles(html)));
    let remote_seen = Arc::clone(&remote);

    let mut builder = Builder::default();
    builder
        .rm_clean_content_tags(["style"])
        .add_tags(EXTRA_TAGS)
        .add_generic_attributes(GENERIC_ATTRIBUTES)
        .add_tag_attributes("table", ["border", "cellpadding", "cellspacing"])
        .add_tag_attributes("td", ["nowrap", "background"])
        .add_tag_attributes("img", ["border", "hspace", "vspace"])
        .add_tag_attributes("font", ["face", "size"])
        .url_schemes(HashSet::from(URL_SCHEMES))
        // A relative URL would resolve against the engine itself.
        .url_relative(UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"))
        .attribute_filter(move |element, attribute, value| {
            filter_attribute(
                element,
                attribute,
                value,
                &inline_images,
                allow_remote,
                &remote_seen,
            )
        });
    let body = builder.clean(html).to_string();

    let images = if allow_remote {
        "data: https: http:"
    } else {
        "data:"
    };
    let document = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" \
         content=\"default-src 'none'; img-src {images}; style-src 'unsafe-inline'\">\
         <meta name=\"referrer\" content=\"no-referrer\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <base target=\"_blank\">\
         <style>html{{background:#fff;color:#111}}body{{margin:16px;\
         font-family:-apple-system,BlinkMacSystemFont,\"Segoe UI\",Roboto,sans-serif;\
         font-size:14px;line-height:1.5;overflow-wrap:break-word}}img{{max-width:100%}}</style>\
         </head><body>{body}</body></html>"
    );

    SanitizedHtml {
        document,
        has_remote_content: remote.load(Ordering::Relaxed),
    }
}

fn filter_attribute<'v>(
    element: &str,
    attribute: &str,
    value: &'v str,
    inline_images: &HashMap<String, String>,
    allow_remote: bool,
    remote_seen: &AtomicBool,
) -> Option<Cow<'v, str>> {
    let lower = value.trim().to_ascii_lowercase();
    match attribute {
        // Resources the browser would fetch while rendering.
        "src" | "background" => {
            if let Some(content_id) = lower
                .starts_with("cid:")
                .then(|| value.trim().get(4..))
                .flatten()
            {
                inline_images.get(content_id).cloned().map(Cow::Owned)
            } else if lower.starts_with("data:image/") {
                Some(Cow::Borrowed(value))
            } else if lower.starts_with("http:") || lower.starts_with("https:") {
                remote_seen.store(true, Ordering::Relaxed);
                allow_remote.then_some(Cow::Borrowed(value))
            } else {
                None
            }
        }
        // Navigation the user starts deliberately.
        "href" | "cite" => (element != "base"
            && ["http:", "https:", "mailto:", "tel:"]
                .iter()
                .any(|scheme| lower.starts_with(scheme)))
        .then_some(Cow::Borrowed(value)),
        "style" => {
            if references_remote_styles(value) {
                remote_seen.store(true, Ordering::Relaxed);
            }
            Some(Cow::Borrowed(value))
        }
        _ => Some(Cow::Borrowed(value)),
    }
}

/// A heuristic used only to offer the "load remote content" action; the
/// Content-Security-Policy is what actually blocks the requests.
fn references_remote_styles(source: &str) -> bool {
    let compact: String = source
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '"' && *c != '\'')
        .collect::<String>()
        .to_ascii_lowercase();
    [
        "url(http:",
        "url(https:",
        "url(//",
        "@importhttp",
        "@importurl(http",
    ]
    .iter()
    .any(|needle| compact.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(html: &str) -> String {
        let result = sanitize(html, HashMap::new(), false).document;
        result
            .split_once("<body>")
            .and_then(|(_, rest)| rest.split_once("</body>"))
            .map(|(body, _)| body.to_owned())
            .unwrap()
    }

    #[test]
    fn removes_scripts_handlers_and_dangerous_elements() {
        let hostile = concat!(
            "<p onclick=\"steal()\">ok</p>",
            "<script>alert(1)</script>",
            "<img src=x onerror=alert(1)>",
            "<iframe src=\"https://evil.example\"></iframe>",
            "<object data=\"x\"></object><embed src=\"x\">",
            "<form action=\"https://evil.example\"><input name=p></form>",
            "<meta http-equiv=\"refresh\" content=\"0;url=https://evil.example\">",
            "<base href=\"https://evil.example\">",
            "<link rel=\"stylesheet\" href=\"https://evil.example/x.css\">",
            "<svg><script>alert(1)</script></svg>",
            "<math><mtext><style><img src=x onerror=alert(1)></style></mtext></math>",
            "<a href=\"javascript:alert(1)\">a</a>",
            "<a href=\"JaVaScRiPt:alert(1)\">b</a>",
            "<a href=\"data:text/html,<script>alert(1)</script>\">c</a>",
            "<a href=\"vbscript:x\">d</a>",
        );
        let output = clean(hostile).to_ascii_lowercase();
        for forbidden in [
            "<script",
            "onclick",
            "onerror",
            "<iframe",
            "<object",
            "<embed",
            "<form",
            "<input",
            "<meta",
            "<base",
            "<link",
            "<svg",
            "<math",
            "javascript:",
            "vbscript:",
            "data:text",
            "alert(1)",
        ] {
            assert!(
                !output.contains(forbidden),
                "{forbidden} survived: {output}"
            );
        }
        assert!(output.contains("<p>ok</p>"));
    }

    #[test]
    fn blocks_remote_images_until_allowed() {
        let html = "<img src=\"https://tracker.example/pixel.gif\" alt=\"x\">";
        let blocked = sanitize(html, HashMap::new(), false);
        assert!(blocked.has_remote_content);
        assert!(!blocked.document.contains("tracker.example"));
        assert!(blocked.document.contains("img-src data:;"));

        let allowed = sanitize(html, HashMap::new(), true);
        assert!(allowed.document.contains("tracker.example"));
    }

    #[test]
    fn detects_remote_style_references() {
        for html in [
            "<div style=\"background-image: url( 'https://x.example/a.png' )\">x</div>",
            "<style>@import 'https://x.example/a.css';</style>",
        ] {
            assert!(
                sanitize(html, HashMap::new(), false).has_remote_content,
                "{html}"
            );
        }
    }

    #[test]
    fn keeps_email_styling_and_inlines_content_ids() {
        let images =
            HashMap::from([("logo@x".to_owned(), "data:image/png;base64,AAAA".to_owned())]);
        let html = "<style>.a{color:red}</style><table bgcolor=\"#eee\" cellpadding=\"4\">\
                    <tr><td style=\"padding:2px\"><img src=\"cid:logo@x\"></td></tr></table>";
        let result = sanitize(html, images, false);
        assert!(result.document.contains(".a{color:red}"));
        assert!(result.document.contains("bgcolor=\"#eee\""));
        assert!(result.document.contains("style=\"padding:2px\""));
        assert!(result.document.contains("data:image/png;base64,AAAA"));
        assert!(!result.has_remote_content);
    }

    #[test]
    fn links_open_without_an_opener_and_relative_urls_are_removed() {
        let output = clean("<a href=\"https://ok.example\">a</a><img src=\"/api/v1/projects\">");
        assert!(output.contains("rel=\"noopener noreferrer\""));
        assert!(!output.contains("/api/v1"));
    }
}
