//! The authenticated wire (M8): TLS 1.3, with the server's certificate pinned by its SHA-256.
//!
//! A self-hosted desktop cannot present a certificate a public authority issued for a name the
//! phone could resolve, and accepting any certificate would let a host on the same network read
//! the bearer token. The identity this module trusts is therefore the *digest* of the server's
//! certificate: the server prints it once, the phone keeps it, and every later connection must
//! present the same certificate or the handshake ends before an HTTP byte is trusted.
//!
//! [`Pin`] is that digest. [`Identity`] is the server's half — a certificate and its private key,
//! loaded from DER — and [`TlsTransport`] is the device's: a [`Transport`](crate::client::Transport)
//! that speaks the same HTTP request as [`TcpTransport`](crate::client::TcpTransport) over a
//! connection it has authenticated, so the protocol and the transport cannot drift.
//!
//! What this does not yet do is authenticate the *pairing*: the phone still learns the digest out
//! of band, and the short code is the only check that the host it reached is the one the person
//! meant. M8's next step is to carry that check across the handshake; until then this is
//! encrypted, pinned transport, not a claim of secure access from an untrusted network.

use std::fmt;
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, Error as RustlsError, ServerConfig, ServerConnection, SignatureScheme,
    StreamOwned,
};

use crate::client::{self, ClientError, Response, StreamConsumer, StreamHead, Transport};

/// The name handed to rustls for SNI. The certificate is pinned by digest, not by this name, so
/// it never has to resolve or match; it only has to be a syntactically valid DNS name.
const HANDSHAKE_NAME: &str = "sortlens.invalid";

/// The SHA-256 digest of the server certificate a device will accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pin {
    digest: [u8; 32],
}

impl Pin {
    /// The pin a certificate's DER bytes stand for.
    #[must_use]
    pub fn of_der(cert_der: &[u8]) -> Self {
        Self {
            digest: sortlens_ai::sha256::digest(cert_der),
        }
    }

    /// Parse the printed form — 64 hexadecimal digits, optionally prefixed `sha256:` — so a
    /// digest copied from the server's line or a settings field is the value the wire checks.
    pub fn parse(text: &str) -> Result<Self, String> {
        let trimmed = text.trim();
        let hex = trimmed.strip_prefix("sha256:").unwrap_or(trimmed);
        if hex.len() != 64 {
            return Err(format!("a TLS pin is 64 hexadecimal digits, not {} characters", hex.len()));
        }
        let digest = sortlens_ai::sha256::from_hex(hex).ok_or_else(|| "a TLS pin is hexadecimal".to_string())?;
        Ok(Self { digest })
    }

    /// The raw digest.
    #[must_use]
    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }

    /// The digest as lowercase hexadecimal, without the `sha256:` prefix.
    #[must_use]
    pub fn hex(&self) -> String {
        sortlens_ai::sha256::to_hex(&self.digest)
    }
}

impl fmt::Display for Pin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "sha256:{}", self.hex())
    }
}

/// One side of a TLS connection, held by the same HTTP exchange a plain socket uses.
pub type TlsStream = StreamOwned<ServerConnection, TcpStream>;

/// The server's certificate and key, loaded once and reused for every connection.
pub struct Identity {
    config: Arc<ServerConfig>,
    pin: Pin,
}

impl Identity {
    /// Build the server's identity from DER: a certificate and its PKCS#8 private key.
    ///
    /// The key format is the one `rcgen` and every modern tool writes; a certificate the
    /// module cannot use fails here, at startup, rather than on a person's first connection.
    pub fn from_der(cert_der: &[u8], key_der: &[u8]) -> Result<Self, String> {
        if cert_der.is_empty() {
            return Err("the server identity has no certificate".to_string());
        }
        if key_der.is_empty() {
            return Err("the server identity has no private key".to_string());
        }
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|error| format!("TLS 1.3 is unusable in this build: {error}"))?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(cert_der.to_vec())],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der.to_vec())),
            )
            .map_err(|error| format!("the server identity is not a usable certificate and key: {error}"))?;
        Ok(Self {
            config: Arc::new(config),
            pin: Pin::of_der(cert_der),
        })
    }

    /// The digest a device must keep to trust this server again.
    #[must_use]
    pub fn pin(&self) -> Pin {
        self.pin
    }

    /// Start the TLS half of one accepted connection. The handshake runs on the first read or
    /// write, so a client that never speaks costs one socket and no HTTP parsing.
    pub fn accept(&self, stream: TcpStream) -> Result<TlsStream, String> {
        let connection =
            ServerConnection::new(self.config.clone()).map_err(|error| format!("the TLS server could not start a connection: {error}"))?;
        Ok(StreamOwned::new(connection, stream))
    }
}

struct PooledTls {
    stream: Box<StreamOwned<ClientConnection, TcpStream>>,
    last_used: Instant,
}

/// The device's transport: a persistent keep-alive TLS 1.3 connection whose server must present
/// the pinned certificate, with an idle timeout and a single reconnect on a clean server EOF
/// (SL-J12 S4).
pub struct TlsTransport {
    addr: String,
    pin: Pin,
    timeout: Duration,
    idle_timeout: Duration,
    abort: Option<client::Abort>,
    pooled: Option<PooledTls>,
    connects: u64,
}

impl TlsTransport {
    /// Speak to the server at `host:port`, trusting only the certificate `pin` names.
    pub fn new(addr: impl Into<String>, pin: Pin) -> Self {
        Self {
            addr: addr.into(),
            pin,
            timeout: Duration::from_secs(15),
            idle_timeout: client::IDLE_TIMEOUT,
            abort: None,
            pooled: None,
            connects: 0,
        }
    }

    /// How long one connect, read or write may take before the call gives up.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Override how long an idle pooled TLS session stays open before reconnecting fresh.
    #[must_use]
    pub fn with_idle_timeout(mut self, idle_timeout: Duration) -> Self {
        self.idle_timeout = idle_timeout;
        self
    }

    /// Attach a cooperative abort handle so a cancelled request closes its socket immediately.
    #[must_use]
    pub fn with_abort(mut self, abort: client::Abort) -> Self {
        self.abort = Some(abort);
        self
    }

    /// Update or clear the cooperative abort handle on a persistent TLS transport without dropping
    /// its pooled session.
    pub fn set_abort(&mut self, abort: Option<client::Abort>) {
        self.abort = abort;
    }

    /// How many TLS handshakes this transport has initiated (for reuse diagnostics and tests).
    #[must_use]
    pub fn connect_count(&self) -> u64 {
        self.connects
    }

    /// The pin this transport will accept, for a settings field that shows it back.
    #[must_use]
    pub fn pin(&self) -> Pin {
        self.pin
    }

    fn take_live_pooled(&mut self) -> Option<Box<StreamOwned<ClientConnection, TcpStream>>> {
        let pooled = self.pooled.take()?;
        if pooled.last_used.elapsed() >= self.idle_timeout {
            return None;
        }
        if !client::socket_still_open(&pooled.stream.sock) {
            return None;
        }
        Some(pooled.stream)
    }

    fn exchange_on(
        &mut self,
        mut stream: Box<StreamOwned<ClientConnection, TcpStream>>,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, client::ExchangeError> {
        if let Some(abort) = &self.abort
            && !abort.attach(&stream.sock)
        {
            return Err(client::ExchangeError::Connection("cancelled".to_string()));
        }
        let outcome = client::exchange_keep_alive(stream.as_mut(), method, path, headers, body);
        if let Some(abort) = &self.abort {
            abort.clear();
        }
        match outcome {
            Ok(reply) => {
                if reply.keep_alive && !self.abort.as_ref().is_some_and(client::Abort::is_tripped) {
                    self.pooled = Some(PooledTls {
                        stream,
                        last_used: Instant::now(),
                    });
                }
                Ok(reply.response)
            }
            Err(error) => Err(error),
        }
    }
    fn exchange_stream_on(
        &mut self,
        mut stream: Box<StreamOwned<ClientConnection, TcpStream>>,
        call: &client::StreamCall<'_>,
        consumer: &mut dyn StreamConsumer,
    ) -> Result<StreamHead, client::StreamExchangeError> {
        if let Some(abort) = &self.abort
            && !abort.attach(&stream.sock)
        {
            return Err(client::StreamExchangeError::Client(ClientError::Cancelled));
        }
        let outcome = client::exchange_stream_keep_alive(stream.as_mut(), call, self.abort.as_ref(), consumer);
        if let Some(abort) = &self.abort {
            abort.clear();
        }
        match outcome {
            Ok(reply) => {
                if reply.keep_alive && !self.abort.as_ref().is_some_and(client::Abort::is_tripped) {
                    self.pooled = Some(PooledTls {
                        stream,
                        last_used: Instant::now(),
                    });
                }
                Ok(reply.head)
            }
            Err(error) => Err(error),
        }
    }

    fn connect_tls(&mut self, seen: Arc<Mutex<Option<Pin>>>) -> Result<Box<StreamOwned<ClientConnection, TcpStream>>, ClientError> {
        let config = pinned_client_config(self.pin, seen).map_err(ClientError::Connection)?;
        let name = ServerName::try_from(HANDSHAKE_NAME)
            .map_err(|error| ClientError::Connection(format!("the handshake name is not a DNS name: {error}")))?;
        let connection = ClientConnection::new(config, name)
            .map_err(|error| ClientError::Connection(format!("the TLS client could not start: {error}")))?;
        let stream = client::connect(&self.addr, self.timeout)?;
        self.connects += 1;
        stream
            .set_read_timeout(Some(self.timeout))
            .and_then(|()| stream.set_write_timeout(Some(self.timeout)))
            .map_err(|error| ClientError::Connection(error.to_string()))?;
        Ok(Box::new(StreamOwned::new(connection, stream)))
    }
}

impl Transport for TlsTransport {
    fn request(&mut self, method: &str, path: &str, headers: &[(String, String)], body: &[u8]) -> Result<Response, ClientError> {
        if self.abort.as_ref().is_some_and(client::Abort::is_tripped) {
            return Err(ClientError::Connection("cancelled".to_string()));
        }
        if let Some(stream) = self.take_live_pooled() {
            match self.exchange_on(stream, method, path, headers, body) {
                Ok(response) => return Ok(response),
                Err(client::ExchangeError::IdleClosed(_)) if !self.abort.as_ref().is_some_and(client::Abort::is_tripped) => {
                    // Clean EOF/close_notify on a reused idle session: reconnect once below.
                }
                Err(error) => return Err(ClientError::Connection(error.into_message())),
            }
        }
        if self.abort.as_ref().is_some_and(client::Abort::is_tripped) {
            return Err(ClientError::Connection("cancelled".to_string()));
        }
        let seen: Arc<Mutex<Option<Pin>>> = Arc::new(Mutex::new(None));
        let stream = self.connect_tls(seen.clone())?;
        match self.exchange_on(stream, method, path, headers, body) {
            Ok(response) => Ok(response),
            Err(error) => {
                let reason = error.into_message();
                match seen.lock().ok().and_then(|slot| *slot) {
                    Some(seen) => Err(ClientError::Identity {
                        pinned: self.pin.to_string(),
                        seen: seen.to_string(),
                        reason,
                    }),
                    None => Err(ClientError::Connection(reason)),
                }
            }
        }
    }

    fn request_stream(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
        consumer: &mut dyn StreamConsumer,
    ) -> Result<StreamHead, ClientError> {
        if self.abort.as_ref().is_some_and(client::Abort::is_tripped) {
            return Err(ClientError::Cancelled);
        }
        let call = client::StreamCall {
            method,
            path,
            headers,
            body,
        };
        if let Some(stream) = self.take_live_pooled() {
            match self.exchange_stream_on(stream, &call, consumer) {
                Ok(head) => return Ok(head),
                Err(client::StreamExchangeError::IdleClosed(_)) if !self.abort.as_ref().is_some_and(client::Abort::is_tripped) => {}
                Err(error) => return Err(error.into_client_error()),
            }
        }
        if self.abort.as_ref().is_some_and(client::Abort::is_tripped) {
            return Err(ClientError::Cancelled);
        }
        let seen: Arc<Mutex<Option<Pin>>> = Arc::new(Mutex::new(None));
        let stream = self.connect_tls(seen.clone())?;
        match self.exchange_stream_on(stream, &call, consumer) {
            Ok(head) => Ok(head),
            Err(client::StreamExchangeError::Client(error)) => Err(error),
            Err(error) => {
                let reason = error.into_client_error().to_string();
                match seen.lock().ok().and_then(|slot| *slot) {
                    Some(seen) => Err(ClientError::Identity {
                        pinned: self.pin.to_string(),
                        seen: seen.to_string(),
                        reason,
                    }),
                    None => Err(ClientError::Connection(reason)),
                }
            }
        }
    }

    fn set_abort(&mut self, abort: Option<client::Abort>) {
        TlsTransport::set_abort(self, abort);
    }
}

/// The client's configuration: no trust store, one digest, and the ring provider rustls and the
/// rest of the build already use.
fn pinned_client_config(pin: Pin, seen: Arc<Mutex<Option<Pin>>>) -> Result<Arc<ClientConfig>, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(PinnedServer {
        pinned: pin,
        provider: provider.clone(),
        seen,
    });
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|error| format!("TLS 1.3 is unusable in this build: {error}"))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Accept exactly one certificate, by digest, and remember any other so the refusal can name it.
#[derive(Debug)]
struct PinnedServer {
    pinned: Pin,
    provider: Arc<CryptoProvider>,
    seen: Arc<Mutex<Option<Pin>>>,
}

impl ServerCertVerifier for PinnedServer {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        let seen = Pin::of_der(end_entity.as_ref());
        if seen.digest() == self.pinned.digest() {
            return Ok(ServerCertVerified::assertion());
        }
        if let Ok(mut slot) = self.seen.lock() {
            *slot = Some(seen);
        }
        Err(RustlsError::InvalidCertificate(
            rustls::CertificateError::ApplicationVerificationFailure,
        ))
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The SHA-256 of the empty input: a published vector, so a digest that silently stops
    /// hashing the certificate's bytes fails here rather than pinning a constant.
    #[test]
    fn a_pin_is_the_sha256_of_the_certificate() {
        assert_eq!(
            Pin::of_der(b"").hex(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    /// The printed form round-trips with and without its prefix, in either case, and a value
    /// that is not a digest is refused instead of half-parsed.
    #[test]
    fn a_printed_pin_round_trips_and_a_malformed_one_is_refused() {
        let pin = Pin::of_der(b"a certificate");
        let printed = pin.to_string();
        assert_eq!(Pin::parse(&printed).ok(), Some(pin));
        assert_eq!(Pin::parse(&printed.trim_start_matches("sha256:").to_uppercase()).ok(), Some(pin));
        assert!(Pin::parse("sortlens").is_err());
        assert!(Pin::parse(&"z".repeat(64)).is_err());
    }

    /// A key that is not a certificate key is a startup error, not a server that starts and
    /// fails every handshake.
    #[test]
    fn an_unusable_identity_is_refused_at_load() {
        assert!(Identity::from_der(&[], b"key").is_err());
        assert!(Identity::from_der(b"cert", &[]).is_err());
        assert!(Identity::from_der(b"cert", b"key").is_err());
    }
}
