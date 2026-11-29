//! Reply lines. All text is static or numeric, so nothing a client sends can
//! be reflected into the protocol stream.

pub(crate) const OK: &str = "250 2.0.0 OK\r\n";
pub(crate) const SENDER_OK: &str = "250 2.1.0 Sender OK\r\n";
pub(crate) const RECIPIENT_OK: &str = "250 2.1.5 Recipient OK\r\n";
pub(crate) const START_DATA: &str = "354 End data with <CR><LF>.<CR><LF>\r\n";
pub(crate) const AUTH_OK: &str = "235 2.7.0 Authentication successful\r\n";
pub(crate) const AUTH_USERNAME: &str = "334 VXNlcm5hbWU6\r\n";
pub(crate) const AUTH_PASSWORD: &str = "334 UGFzc3dvcmQ6\r\n";
pub(crate) const AUTH_CONTINUE: &str = "334 \r\n";
pub(crate) const BYE: &str = "221 2.0.0 Bye\r\n";
pub(crate) const HELP: &str =
    "214 2.0.0 Commands: EHLO HELO AUTH MAIL RCPT DATA RSET NOOP QUIT\r\n";
pub(crate) const CANNOT_VERIFY: &str = "252 2.5.2 Cannot verify the user\r\n";

pub(crate) const SHUTTING_DOWN: &str = "421 4.3.2 Service shutting down\r\n";
pub(crate) const IDLE_TIMEOUT: &str = "421 4.4.2 Idle timeout, closing connection\r\n";
pub(crate) const TOO_MANY_ERRORS: &str = "421 4.7.0 Too many errors, closing connection\r\n";
pub(crate) const TOO_MANY_AUTH_FAILURES: &str = "421 4.7.0 Too many authentication failures\r\n";
pub(crate) const WRONG_PROTOCOL: &str = "421 4.7.0 This is an SMTP server\r\n";
pub(crate) const STORAGE_ERROR: &str =
    "451 4.3.0 The message could not be stored, try again later\r\n";
pub(crate) const BUFFERS_FULL: &str =
    "452 4.3.1 Insufficient system resources, try again later\r\n";
pub(crate) const TOO_MANY_RECIPIENTS: &str = "452 4.5.3 Too many recipients\r\n";
pub(crate) const AUTH_UNAVAILABLE: &str =
    "454 4.7.0 Temporary authentication failure, try again later\r\n";

pub(crate) const UNKNOWN_COMMAND: &str = "500 5.5.2 Unrecognized command\r\n";
pub(crate) const LINE_TOO_LONG: &str = "500 5.5.6 Line too long\r\n";
pub(crate) const BAD_LINE: &str = "501 5.5.2 Syntax error in command line\r\n";
pub(crate) const BAD_ARGUMENTS: &str = "501 5.5.4 Syntax error in parameters\r\n";
pub(crate) const BAD_SENDER: &str = "501 5.1.7 Syntax error in sender address\r\n";
pub(crate) const BAD_RECIPIENT: &str = "501 5.1.3 Syntax error in recipient address\r\n";
pub(crate) const BAD_BASE64: &str = "501 5.5.2 Invalid authentication data\r\n";
pub(crate) const AUTH_CANCELLED: &str = "501 5.7.0 Authentication cancelled\r\n";
pub(crate) const NOT_IMPLEMENTED: &str = "502 5.5.1 Command not implemented\r\n";
pub(crate) const HELLO_FIRST: &str = "503 5.5.1 Send EHLO or HELO first\r\n";
pub(crate) const ALREADY_AUTHENTICATED: &str = "503 5.5.1 Already authenticated\r\n";
pub(crate) const BAD_SEQUENCE: &str = "503 5.5.1 Bad sequence of commands\r\n";
pub(crate) const NEED_MAIL: &str = "503 5.5.1 Send MAIL FROM first\r\n";
pub(crate) const NEED_RECIPIENT: &str = "503 5.5.1 Send RCPT TO first\r\n";
pub(crate) const UNKNOWN_MECHANISM: &str = "504 5.5.4 Unrecognized authentication mechanism\r\n";
pub(crate) const AUTH_REQUIRED: &str = "530 5.7.0 Authentication required\r\n";
pub(crate) const AUTH_FAILED: &str = "535 5.7.8 Authentication credentials invalid\r\n";
pub(crate) const AUTH_DISABLED: &str = "535 5.7.1 SMTP access is disabled for this project\r\n";
pub(crate) const MESSAGE_TOO_BIG: &str = "552 5.3.4 Message exceeds the maximum permitted size\r\n";
pub(crate) const DELIVERY_DISABLED: &str = "554 5.7.1 SMTP access is disabled for this project\r\n";
pub(crate) const UNSUPPORTED_PARAMETER: &str = "555 5.5.4 Unsupported parameter\r\n";
