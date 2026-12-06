//! The pairing link: one string carrying where a computer is, how to prove it, and the code.
//!
//! A desktop's address, its pinned certificate and its one-time code are three things a person
//! otherwise reads off one screen and types into another. The link is that handoff in one string:
//! `sortlens://pair?host=192.168.1.20&port=52114&code=448821&fingerprint=sha256:…`. The code is
//! short-lived (the gate issues a fresh one every ten minutes), so a link is a moment, not a saved
//! setting: nothing here is stored.

use crate::tls::Pin;

/// The scheme a pairing link opens with.
pub const SCHEME: &str = "sortlens";

/// The authority that says the rest of the link is a pairing, not a path inside the app.
const AUTHORITY: &str = "pair";

/// The longest host the DNS allows, so a link cannot carry a string that is not an address.
const MAX_HOST: usize = 253;

/// A computer's address, its certificate and its one-time code, as the string that carries them.
///
/// The code expires (the gate draws a fresh one every ten minutes) and the certificate is the
/// digest the wire will pin, so the three fields are read together: a link that cannot prove the
/// wire is refused rather than filled in with the plaintext link the form would otherwise use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingLink {
    host: String,
    port: u16,
    fingerprint: String,
    code: String,
}

impl PairingLink {
    /// Validate a link's parts. An empty fingerprint is the plain link a loopback desktop serves;
    /// anything else is the pinned TLS identity, so a link to another machine must name it.
    pub fn new(host: &str, port: u16, fingerprint: &str, code: &str) -> Result<Self, String> {
        let host = host.trim();
        if !reachable_host(host) {
            return Err(format!("{host:?} is not a computer address a phone reaches"));
        }
        if port == 0 {
            return Err("a pairing link's port is between 1 and 65535".to_string());
        }
        if code.len() != 6 || !code.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("a pairing code is exactly six digits".to_string());
        }
        let fingerprint = match fingerprint.trim() {
            "" if loopback(host) => String::new(),
            "" => {
                return Err(
                    "a link to another computer needs its TLS fingerprint, or the pairing code would cross the network unproven"
                        .to_string(),
                );
            }
            text => Pin::parse(text)?.to_string(),
        };
        Ok(Self {
            host: host.to_owned(),
            port,
            fingerprint,
            code: code.to_owned(),
        })
    }

    /// Read a link back, refusing anything that is not exactly the one this module writes.
    pub fn from_uri(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let Some(rest) = text.strip_prefix(SCHEME).and_then(|rest| rest.strip_prefix("://")) else {
            return Err(format!("a pairing link starts {SCHEME}://{AUTHORITY}?"));
        };
        let Some(rest) = rest.strip_prefix(AUTHORITY).and_then(|rest| rest.strip_prefix('?')) else {
            return Err(format!("a pairing link starts {SCHEME}://{AUTHORITY}?"));
        };
        if rest.contains('#') {
            return Err("a pairing link has no fragment".to_string());
        }
        let mut host: Option<String> = None;
        let mut port: Option<String> = None;
        let mut code: Option<String> = None;
        let mut fingerprint: Option<String> = None;
        for field in rest.split('&') {
            let Some((key, value)) = field.split_once('=') else {
                return Err(format!("{field:?} is not a field of a pairing link"));
            };
            let slot = match key {
                "host" => &mut host,
                "port" => &mut port,
                "code" => &mut code,
                "fingerprint" => &mut fingerprint,
                other => return Err(format!("{other:?} is not a field of a pairing link")),
            };
            // A field that is already set is named twice, which is a link this module did not
            // write: the last copy must not quietly win.
            if slot.is_some() {
                return Err(format!("{key} is named twice"));
            }
            *slot = Some(value.to_owned());
        }
        let host = host.ok_or_else(|| "a pairing link names the computer's host".to_string())?;
        let port = port.ok_or_else(|| "a pairing link names the computer's port".to_string())?;
        let port = port.parse::<u16>().map_err(|_| format!("{port:?} is not a port"))?;
        let code = code.ok_or_else(|| "a pairing link carries the pairing code".to_string())?;
        Self::new(&host, port, fingerprint.as_deref().unwrap_or(""), &code)
    }

    /// The string a desktop prints, and a phone opens.
    pub fn to_uri(&self) -> String {
        let mut uri = format!("{SCHEME}://{AUTHORITY}?host={}&port={}&code={}", self.host, self.port, self.code);
        if !self.fingerprint.is_empty() {
            uri.push_str("&fingerprint=");
            uri.push_str(&self.fingerprint);
        }
        uri
    }

    /// The address the phone reaches the computer at.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The port the computer serves on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The certificate digest to pin, as the form's fingerprint field reads it; empty is the plain
    /// loopback link.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// The one-time code the gate issued.
    pub fn code(&self) -> &str {
        &self.code
    }
}

/// Whether `host` is an address a phone could reach: a hostname or an IPv4 literal, and never the
/// wildcard bind, which names every interface and therefore no interface a phone can dial.
fn reachable_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= MAX_HOST
        && !host.starts_with('-')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !host.ends_with('-')
        && !host.contains("..")
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
        && host != "0.0.0.0"
}

/// Whether the link stays on this machine, the one case where an unproven wire sends nothing
/// across a network. One rule with the client's (`crate::client::is_local_host`), so a link and
/// the wire it fills cannot disagree about what "this machine" means.
fn loopback(host: &str) -> bool {
    crate::client::is_local_host(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 64-digit digest, the shape `tls::Pin::parse` accepts.
    fn pin() -> String {
        format!("sha256:{}", "ab".repeat(32))
    }

    /// The whole point: the string the desktop prints is the string the phone reads back, with
    /// every part the form needs intact.
    #[test]
    fn a_pairing_link_round_trips_the_address_the_pin_and_the_code() {
        let made = PairingLink::new("192.168.1.20", 52_114, &pin(), "448821");
        assert!(made.is_ok(), "{made:?}");
        let Ok(link) = made else { return };
        let uri = link.to_uri();
        assert_eq!(
            uri,
            format!("sortlens://pair?host=192.168.1.20&port=52114&code=448821&fingerprint={}", pin()),
            "the link is the four fields in one order"
        );
        assert_eq!(PairingLink::from_uri(&uri), Ok(link));
        // Whitespace around a pasted line is not part of the link.
        assert_eq!(PairingLink::from_uri(&format!("  {uri}\n")), PairingLink::from_uri(&uri));
    }

    /// A link is unauthenticated until its fingerprint is pinned: one that names another machine
    /// and carries no digest would send the code over a wire nothing proved.
    #[test]
    fn a_link_without_a_fingerprint_is_only_for_this_machine() {
        for local in ["127.0.0.1", "127.0.0.2", "localhost"] {
            let made = PairingLink::new(local, 52_114, "", "448821");
            assert!(made.is_ok(), "{local} is a loopback link: {made:?}");
            let Ok(link) = made else { return };
            assert_eq!(link.fingerprint(), "");
            assert_eq!(PairingLink::from_uri(&link.to_uri()), Ok(link));
        }
        let refused = PairingLink::new("192.168.1.20", 52_114, "", "448821");
        assert!(
            refused.is_err(),
            "a link to another computer needs the certificate it promises: {refused:?}"
        );
    }

    /// Anything that is not exactly the link this module writes is refused rather than half read:
    /// a stranger's URL must not fill a form that spends a pairing code.
    #[test]
    fn what_is_not_exactly_a_pairing_link_is_refused() {
        let good = format!("host=127.0.0.1&port=52114&code=448821&fingerprint={}", pin());
        for bad in [
            String::new(),
            good.clone(),
            format!("SORTLENS://pair?{good}"),
            format!("sortlens://Pair?{good}"),
            format!("sortlens://other?{good}"),
            format!("sortlens://pair/{good}"),
            format!("sortlens://pair?{good}#done"),
            "sortlens://pair?host=192.168.1.20&port=52114&code=448821".to_owned(),
            format!("sortlens://pair?{good}&host=10.0.0.2"),
            format!("sortlens://pair?{good}&note=hi"),
            format!("sortlens://pair?{good}&host"),
        ] {
            let parsed = PairingLink::from_uri(&bad);
            assert!(parsed.is_err(), "{bad} is not a pairing link: {parsed:?}");
        }
    }

    /// The values the wire cannot bind or the gate would never issue are refused where they are
    /// read, so the form never holds a port of zero or a code of the wrong length.
    #[test]
    fn a_port_or_a_code_the_wire_could_not_use_is_refused() {
        for port in [0_u16, 0] {
            assert!(PairingLink::new("127.0.0.1", port, "", "448821").is_err());
        }
        for code in ["", "44882", "4488211", "44882a", " 44882"] {
            assert!(
                PairingLink::new("127.0.0.1", 1, "", code).is_err(),
                "{code:?} is not a six-digit code"
            );
        }
        for host in ["", "0.0.0.0", "[::1]", "a b", "host/path", "host?x", "."] {
            assert!(
                PairingLink::new(host, 1, "", "448821").is_err(),
                "{host:?} is not an address a phone reaches"
            );
        }
        // The pin's own parser is the wire's authority: a shortened digest is refused here.
        assert!(PairingLink::new("127.0.0.1", 1, "sha256:abcd", "448821").is_err());
    }
}
