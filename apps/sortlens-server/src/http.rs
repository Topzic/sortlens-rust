//! The smallest HTTP/1.1 that serves the API honestly.
//!
//! Hand-written on `std::net` on purpose: the server binds loopback by default, speaks five
//! routes, and takes no dependency a maintainer would have to audit for the privilege. Only
//! `Content-Length` bodies are accepted — a `Transfer-Encoding: chunked` request is refused
//! with a clear error rather than half-parsed — and every response closes the connection, so
//! the state a resumable upload needs lives on disk, not in the socket.

use std::fmt;
use std::io::{Read, Write};

/// How big a request head may be. Headers only; the body is bounded separately.
const MAX_HEAD_BYTES: usize = 16 * 1024;
/// Chunk size used when streaming file or rendition bodies onto a socket (SL-J12 S7a).
pub const STREAM_CHUNK_BYTES: usize = 64 * 1024;

/// A parsed request.
#[derive(Debug)]
pub struct Request {
    /// `GET`, `POST`, …
    pub method: String,
    /// The path without the query string.
    pub path: String,
    /// Raw query string without the leading `?`, if any.
    pub query: Option<String>,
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

    /// Look up one `key=value` query parameter by exact name.
    #[must_use]
    pub fn query_param(&self, key: &str) -> Option<&str> {
        let query = self.query.as_deref()?;
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=')
                && k == key
            {
                return Some(v);
            }
        }
        None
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
    let without_fragment = target.split('#').next().unwrap_or("/");
    let (path, query) = match without_fragment.split_once('?') {
        Some((p, q)) => (p.to_string(), (!q.is_empty()).then(|| q.to_string())),
        None => (without_fragment.to_string(), None),
    };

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
        query,
        http10,
        headers,
        body,
    })
}

enum ResponseBody {
    Bytes(Vec<u8>),
    Stream { len: u64, reader: Box<dyn Read + Send> },
}

impl ResponseBody {
    fn len(&self) -> u64 {
        match self {
            Self::Bytes(bytes) => bytes.len() as u64,
            Self::Stream { len, .. } => *len,
        }
    }
}

/// One response, as JSON unless a route says otherwise.
pub struct Response {
    status: u16,
    body: ResponseBody,
    content_type: Option<&'static str>,
    headers: Vec<(&'static str, String)>,
}

impl fmt::Debug for Response {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Response")
            .field("status", &self.status)
            .field("len", &self.body.len())
            .field("content_type", &self.content_type)
            .field("headers", &self.headers)
            .finish()
    }
}

impl Response {
    /// `200` (or another status) with a JSON object body.
    #[must_use]
    pub fn json(status: u16, body: serde_json::Value) -> Self {
        Self::json_with(status, body, Vec::new())
    }

    /// A JSON object body with additional HTTP headers.
    #[must_use]
    pub fn json_with(status: u16, body: serde_json::Value, headers: Vec<(&'static str, String)>) -> Self {
        Self {
            status,
            body: ResponseBody::Bytes(body.to_string().into_bytes()),
            content_type: Some("application/json"),
            headers,
        }
    }

    /// Raw bytes under an explicit type.
    #[must_use]
    #[allow(dead_code)]
    pub fn bytes(status: u16, content_type: &'static str, body: Vec<u8>) -> Self {
        Self::bytes_with(status, content_type, body, Vec::new())
    }

    /// Raw bytes under an explicit type with additional HTTP headers.
    #[must_use]
    pub fn bytes_with(status: u16, content_type: &'static str, body: Vec<u8>, headers: Vec<(&'static str, String)>) -> Self {
        Self {
            status,
            body: ResponseBody::Bytes(body),
            content_type: Some(content_type),
            headers,
        }
    }

    /// Stream `len` bytes from `reader` in 64 KiB chunks without loading the body into RAM
    /// (SL-J12 S7a). Preserves `Content-Length` HTTP/1.1 keep-alive framing.
    #[must_use]
    #[allow(dead_code)]
    pub fn stream(status: u16, content_type: &'static str, len: u64, reader: impl Read + Send + 'static) -> Self {
        Self::stream_with(status, content_type, len, reader, Vec::new())
    }

    /// Stream `len` bytes from `reader` in 64 KiB chunks with additional HTTP headers.
    #[must_use]
    pub fn stream_with(
        status: u16,
        content_type: &'static str,
        len: u64,
        reader: impl Read + Send + 'static,
        headers: Vec<(&'static str, String)>,
    ) -> Self {
        Self {
            status,
            body: ResponseBody::Stream {
                len,
                reader: Box::new(reader),
            },
            content_type: Some(content_type),
            headers,
        }
    }

    /// `304 Not Modified` with cache headers and no body.
    #[must_use]
    pub fn not_modified(headers: Vec<(&'static str, String)>) -> Self {
        Self {
            status: 304,
            body: ResponseBody::Bytes(Vec::new()),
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

    /// Response body bytes for non-streaming responses (for unit tests).
    #[cfg(test)]
    #[must_use]
    pub fn body(&self) -> &[u8] {
        match &self.body {
            ResponseBody::Bytes(bytes) => bytes,
            ResponseBody::Stream { .. } => &[],
        }
    }

    /// Write status line, headers, and body with `Connection: keep-alive` or `Connection: close`.
    pub fn write_to_keep_alive(&mut self, stream: &mut impl Write, keep_alive: bool) -> std::io::Result<()> {
        let reason = match self.status {
            200 => "OK",
            206 => "Partial Content",
            304 => "Not Modified",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            409 => "Conflict",
            413 => "Payload Too Large",
            415 => "Unsupported Media Type",
            416 => "Range Not Satisfiable",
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
        if self.status != 304 {
            match &mut self.body {
                ResponseBody::Bytes(bytes) => {
                    if !bytes.is_empty() {
                        stream.write_all(bytes)?;
                    }
                }
                ResponseBody::Stream { len, reader } => {
                    let mut remaining = *len;
                    let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
                    while remaining > 0 {
                        let to_read = (remaining as usize).min(buf.len());
                        let n = reader.read(&mut buf[..to_read])?;
                        if n == 0 {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::UnexpectedEof,
                                "streamed body ended before Content-Length",
                            ));
                        }
                        stream.write_all(&buf[..n])?;
                        remaining -= n as u64;
                    }
                }
            }
        }
        stream.flush()
    }
}
