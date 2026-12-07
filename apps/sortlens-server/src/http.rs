//! The smallest HTTP/1.1 that serves the API honestly.
//!
//! Hand-written on `std::net` on purpose: the server binds loopback by default, speaks five
//! routes, and takes no dependency a maintainer would have to audit for the privilege. Only
//! `Content-Length` bodies are accepted — a `Transfer-Encoding: chunked` request is refused
//! with a clear error rather than half-parsed — and every response closes the connection, so
//! the state a resumable upload needs lives on disk, not in the socket.

use std::io::{Read, Write};

/// How big a request head may be. Headers only; the body is bounded separately.
const MAX_HEAD_BYTES: usize = 16 * 1024;

/// A parsed request.
#[derive(Debug)]
pub struct Request {
    /// `GET`, `POST`, …
    pub method: String,
    /// The path without the query string.
    pub path: String,
    /// Whether the request spoke HTTP/1.0 (where close is the default unless keep-alive is asked).
    pub http10: bool,
    /// Header name (lowercased) and value, in arrival order.
    pub headers: Vec<(String, String)>,
    /// Exactly `Content-Length` bytes.
    pub body: Vec<u8>,
}

impl Request {
    /// A header value by case-insensitive name.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Whether the client permits keeping this connection open after answering (RFC 9112 §9.3).
    #[must_use]
    pub fn keep_alive(&self) -> bool {
        let mut saw_close = false;
        let mut saw_keep_alive = false;
        for (name, value) in &self.headers {
            if name == "connection" {
                for token in value.split(',') {
                    let token = token.trim();
                    if token.eq_ignore_ascii_case("close") {
                        saw_close = true;
                    } else if token.eq_ignore_ascii_case("keep-alive") {
                        saw_keep_alive = true;
                    }
                }
            }
        }
        if saw_close {
            false
        } else if self.http10 {
            saw_keep_alive
        } else {
            true
        }
    }

    /// The bearer token of an `Authorization: Bearer <token>` header.
    #[must_use]
    pub fn bearer(&self) -> Option<&str> {
        let value = self.header("authorization")?;
        let rest = value.strip_prefix("Bearer ").or_else(|| value.strip_prefix("bearer "))?;
        Some(rest.trim())
    }
}

/// Why a request could not be read.
#[derive(Debug)]
pub enum ReadError {
    /// The socket closed before or during the request.
    Closed,
    /// The bytes were not HTTP this server can act on.
    Bad(&'static str),
    /// The head or the body was past its bound.
    TooLarge,
    /// The socket failed mid-read.
    Io(std::io::Error),
}

/// Read one request. The body limit is the caller's (`--max-upload-mb` feeds it).
pub fn read_request(stream: &mut impl Read, max_body: u64) -> Result<Request, ReadError> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        if head.len() > MAX_HEAD_BYTES {
            return Err(ReadError::TooLarge);
        }
        match stream.read(&mut byte) {
            Ok(0) => return Err(ReadError::Closed),
            Ok(_) => {
                head.push(byte[0]);
                if head.len() >= 4 && &head[head.len() - 4..] == b"\r\n\r\n" {
                    break;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock || error.kind() == std::io::ErrorKind::TimedOut => {
                return Err(ReadError::Closed);
            }
            Err(error)
                if head.is_empty()
                    && matches!(
                        error.kind(),
                        std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe
                    ) =>
            {
                return Err(ReadError::Closed);
            }
            Err(error) => return Err(ReadError::Io(error)),
        }
    }

    let head = String::from_utf8_lossy(&head).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().ok_or(ReadError::Bad("empty request"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or(ReadError::Bad("no method"))?.to_ascii_uppercase();
    let target = parts.next().ok_or(ReadError::Bad("no target"))?;
    let version = parts.next().ok_or(ReadError::Bad("no version"))?;
    if !version.starts_with("HTTP/1.") {
        return Err(ReadError::Bad("only HTTP/1.x is spoken"));
    }
    let http10 = version.eq_ignore_ascii_case("HTTP/1.0");
    let path = target.split(['?', '#']).next().unwrap_or("/").to_string();

    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(ReadError::Bad("a header line without a colon"));
        };
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }

    let header = |name: &str| headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone());
    if header("transfer-encoding").is_some() {
        return Err(ReadError::Bad("chunked bodies are not accepted; send Content-Length"));
    }
    let length = match header("content-length") {
        Some(value) => value.parse::<u64>().map_err(|_| ReadError::Bad("content-length is not a number"))?,
        None => 0,
    };
    if length > max_body {
        return Err(ReadError::TooLarge);
    }

    let mut body = vec![0u8; length as usize];
    stream.read_exact(&mut body).map_err(|error| {
        if error.kind() == std::io::ErrorKind::UnexpectedEof {
            ReadError::Closed
        } else {
            ReadError::Io(error)
        }
    })?;

    Ok(Request {
        method,
        path,
        http10,
        headers,
        body,
    })
}

/// One response, as JSON unless a route says otherwise.
#[derive(Debug)]
pub struct Response {
    status: u16,
    body: Vec<u8>,
    content_type: Option<&'static str>,
    headers: Vec<(&'static str, String)>,
}

impl Response {
    /// `200` with a JSON object body.
    #[must_use]
    pub fn json(status: u16, body: serde_json::Value) -> Self {
        Self {
            status,
            body: body.to_string().into_bytes(),
            content_type: Some("application/json"),
            headers: Vec::new(),
        }
    }

    /// Raw bytes under an explicit type.
    #[must_use]
    pub fn bytes(status: u16, content_type: &'static str, body: Vec<u8>) -> Self {
        Self::bytes_with(status, content_type, body, Vec::new())
    }

    /// Raw bytes under an explicit type with additional HTTP headers.
    #[must_use]
    pub fn bytes_with(status: u16, content_type: &'static str, body: Vec<u8>, headers: Vec<(&'static str, String)>) -> Self {
        Self {
            status,
            body,
            content_type: Some(content_type),
            headers,
        }
    }

    /// `304 Not Modified` with cache headers and no body.
    #[must_use]
    pub fn not_modified(headers: Vec<(&'static str, String)>) -> Self {
        Self {
            status: 304,
            body: Vec::new(),
            content_type: None,
            headers,
        }
    }

    /// HTTP status code (for unit tests).
    #[cfg(test)]
    #[must_use]
    pub fn status(&self) -> u16 {
        self.status
    }

    /// Response body bytes (for unit tests).
    #[cfg(test)]
    #[must_use]
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// Write status line, headers, and body with `Connection: keep-alive` or `Connection: close`.
    pub fn write_to_keep_alive(&self, stream: &mut impl Write, keep_alive: bool) -> std::io::Result<()> {
        let reason = match self.status {
            200 => "OK",
            304 => "Not Modified",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            409 => "Conflict",
            413 => "Payload Too Large",
            415 => "Unsupported Media Type",
            422 => "Unprocessable Entity",
            501 => "Not Implemented",
            _ => "Error",
        };
        let mut head = format!("HTTP/1.1 {} {}\r\n", self.status, reason);
        if let Some(content_type) = self.content_type {
            head.push_str(&format!("Content-Type: {content_type}\r\n"));
        }
        if self.status != 304 {
            head.push_str(&format!("Content-Length: {}\r\n", self.body.len()));
        }
        for (name, value) in &self.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        if keep_alive {
            head.push_str("Connection: keep-alive\r\n\r\n");
        } else {
            head.push_str("Connection: close\r\n\r\n");
        }
        stream.write_all(head.as_bytes())?;
        if self.status != 304 && !self.body.is_empty() {
            stream.write_all(&self.body)?;
        }
        stream.flush()
    }
}
