//! Strict parsing of command lines.

use crate::reply;

const MAX_ADDRESS_BYTES: usize = 320;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Helo,
    Ehlo,
    Auth {
        mechanism: String,
        initial: Option<String>,
    },
    Mail {
        from: String,
        /// The `SIZE` parameter, when declared.
        size: Option<u64>,
    },
    Rcpt {
        to: String,
    },
    Data,
    Rset,
    Noop,
    Quit,
    Help,
    Vrfy,
    /// Known but deliberately unsupported (`STARTTLS`, `EXPN`, ...).
    Unsupported,
    /// A browser or HTTP client talking to the wrong port.
    Http,
}

/// Parses a line, or returns the reply that rejects it.
pub(crate) fn parse(line: &[u8]) -> Result<Command, &'static str> {
    let text = std::str::from_utf8(line).map_err(|_| reply::BAD_LINE)?;
    // Control characters (including stray CR, LF and NUL) are never valid.
    if text.chars().any(|c| c.is_control() && c != '\t') {
        return Err(reply::BAD_LINE);
    }
    let (verb, rest) = match text.split_once(' ') {
        Some((verb, rest)) => (verb, rest.trim()),
        None => (text.trim_end(), ""),
    };
    let bare = |command: Command| {
        if rest.is_empty() {
            Ok(command)
        } else {
            Err(reply::BAD_ARGUMENTS)
        }
    };
    match verb.to_ascii_uppercase().as_str() {
        "HELO" if !rest.is_empty() => Ok(Command::Helo),
        "EHLO" if !rest.is_empty() => Ok(Command::Ehlo),
        "HELO" | "EHLO" => Err(reply::BAD_ARGUMENTS),
        "AUTH" => parse_auth(rest),
        "MAIL" => parse_mail(rest),
        "RCPT" => parse_rcpt(rest),
        "DATA" => bare(Command::Data),
        "RSET" => bare(Command::Rset),
        "QUIT" => bare(Command::Quit),
        "NOOP" => Ok(Command::Noop),
        "HELP" => Ok(Command::Help),
        "VRFY" => Ok(Command::Vrfy),
        "STARTTLS" | "EXPN" | "TURN" | "ETRN" | "ATRN" | "BDAT" => Ok(Command::Unsupported),
        "GET" | "POST" | "PUT" | "HEAD" | "DELETE" | "OPTIONS" | "PATCH" | "CONNECT" => {
            Ok(Command::Http)
        }
        _ => Err(reply::UNKNOWN_COMMAND),
    }
}

fn parse_auth(rest: &str) -> Result<Command, &'static str> {
    let mut words = rest.split_ascii_whitespace();
    let mechanism = words.next().ok_or(reply::BAD_ARGUMENTS)?;
    let initial = words.next().map(str::to_owned);
    if words.next().is_some() {
        return Err(reply::BAD_ARGUMENTS);
    }
    Ok(Command::Auth {
        mechanism: mechanism.to_ascii_uppercase(),
        initial,
    })
}

fn parse_mail(rest: &str) -> Result<Command, &'static str> {
    let argument = strip_keyword(rest, "FROM:").ok_or(reply::BAD_ARGUMENTS)?;
    let (from, parameters) = parse_path(argument).ok_or(reply::BAD_SENDER)?;
    let mut size = None;
    for parameter in parameters.split_ascii_whitespace() {
        let (name, value) = match parameter.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (parameter, None),
        };
        match (name.to_ascii_uppercase().as_str(), value) {
            ("SIZE", Some(value)) if value.bytes().all(|b| b.is_ascii_digit()) => {
                // An absurdly large number is simply "too big".
                size = Some(value.parse().unwrap_or(u64::MAX));
            }
            ("BODY", Some(value))
                if value.eq_ignore_ascii_case("7BIT") || value.eq_ignore_ascii_case("8BITMIME") => {
            }
            ("SMTPUTF8", None) | ("AUTH", Some(_)) => {}
            _ => return Err(reply::UNSUPPORTED_PARAMETER),
        }
    }
    Ok(Command::Mail { from, size })
}

fn parse_rcpt(rest: &str) -> Result<Command, &'static str> {
    let argument = strip_keyword(rest, "TO:").ok_or(reply::BAD_ARGUMENTS)?;
    let (to, parameters) = parse_path(argument).ok_or(reply::BAD_RECIPIENT)?;
    if to.is_empty() {
        return Err(reply::BAD_RECIPIENT);
    }
    if !parameters.is_empty() {
        return Err(reply::UNSUPPORTED_PARAMETER);
    }
    Ok(Command::Rcpt { to })
}

fn strip_keyword<'a>(text: &'a str, keyword: &str) -> Option<&'a str> {
    let head = text.get(..keyword.len())?;
    head.eq_ignore_ascii_case(keyword)
        .then(|| text.get(keyword.len()..).unwrap_or_default().trim_start())
}

/// Splits `<address> parameters`. Angle brackets are required; an obsolete
/// source route (`@a,@b:`) is discarded.
fn parse_path(argument: &str) -> Option<(String, &str)> {
    let inner = argument.strip_prefix('<')?;
    let mut quoted = false;
    let mut escaped = false;
    let mut end = None;
    for (index, c) in inner.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '>' if !quoted => {
                end = Some(index);
                break;
            }
            '<' if !quoted => return None,
            ' ' | '\t' if !quoted => return None,
            _ => {}
        }
    }
    let end = end?;
    let mut address = inner.get(..end)?;
    let after = inner.get(end + 1..)?;
    if !(after.is_empty() || after.starts_with([' ', '\t'])) {
        return None;
    }
    if address.starts_with('@') {
        address = address.split_once(':')?.1;
    }
    (address.len() <= MAX_ADDRESS_BYTES).then(|| (address.to_owned(), after.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(line: &str) -> Command {
        parse(line.as_bytes()).unwrap_or_else(|error| panic!("{line}: {error}"))
    }

    #[test]
    fn parses_envelope_commands() {
        assert_eq!(
            ok("MAIL FROM:<a@b.test> SIZE=100 BODY=8BITMIME"),
            Command::Mail {
                from: "a@b.test".into(),
                size: Some(100)
            }
        );
        assert_eq!(
            ok("mail from: <>"),
            Command::Mail {
                from: String::new(),
                size: None
            }
        );
        assert_eq!(
            ok("RCPT TO:<@relay.test,@other.test:user@final.test>"),
            Command::Rcpt {
                to: "user@final.test".into()
            }
        );
        assert_eq!(
            ok("RCPT TO:<\"quoted > name\"@b.test>"),
            Command::Rcpt {
                to: "\"quoted > name\"@b.test".into()
            }
        );
        assert_eq!(
            ok("AUTH plain AGEAYg=="),
            Command::Auth {
                mechanism: "PLAIN".into(),
                initial: Some("AGEAYg==".into())
            }
        );
    }

    #[test]
    fn rejects_malformed_input() {
        let long = format!("RCPT TO:<{}@b.test>", "a".repeat(400));
        for line in [
            "",
            "   ",
            "FOO",
            "EHLO",
            "MAIL",
            "MAIL FROM:a@b.test",
            "MAIL FROM:<a@b.test",
            "MAIL FROM:<a@b.test>x",
            "MAIL FROM:<a b@c.test>",
            "MAIL FROM:<<a@b.test>>",
            "MAIL FROM:<a@b.test> SIZE=abc",
            "MAIL FROM:<a@b.test> RET=FULL",
            "RCPT TO:<>",
            "RCPT TO:<a@b.test> NOTIFY=NEVER",
            "DATA now",
            "AUTH",
            "AUTH PLAIN a b",
            "NOOP\nRSET",
            "NOOP\r",
            "NOOP\0",
            "M\u{c9}L",
            long.as_str(),
        ] {
            assert!(parse(line.as_bytes()).is_err(), "{line:?} was accepted");
        }
        assert!(parse(b"NOOP \xff").is_err());
    }

    #[test]
    fn recognises_http_requests() {
        assert_eq!(ok("POST / HTTP/1.1"), Command::Http);
        assert_eq!(ok("GET /"), Command::Http);
    }
}
