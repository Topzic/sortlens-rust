//! Finding a desktop on the local network (M8).
//!
//! The plan's remaining transport item: a phone still types an address because nothing
//! announces one. This is the smallest discovery that fits the existing trust model — a
//! desktop started with `--announce` sends one small UDP datagram, and a phone listening on
//! [`PORT`] lists what it heard. The datagram carries the same facts the server already
//! prints: its name, the port it serves, and the SHA-256 of its TLS identity.
//!
//! The beacon is unauthenticated by design: anyone on the network can send one, so it is a
//! convenience, never a credential. A phone that adopts an announced fingerprint still pins
//! that certificate during the pairing handshake, and a forged beacon can at worst offer a
//! host the phone then refuses. Discovery is opt-in on the server (`--announce`), because
//! broadcasting a library's presence is the owner's choice.

use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::tls::Pin;

/// The UDP port a desktop announces on and a phone listens to.
pub const PORT: u16 = 51_827;

/// The first field of every beacon, carrying the wire version.
pub const MAGIC: &str = "SORTLENS/1";

/// The name a server announces when the owner does not choose one.
pub const DEFAULT_NAME: &str = "Sortlens desktop";

/// The longest name a beacon carries.
const MAX_NAME: usize = 64;

/// The largest datagram this module reads; a bigger one is not one of ours.
const MAX_WIRE: usize = 256;

/// What a desktop says about itself on the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Beacon {
    name: String,
    port: u16,
    pin: Option<Pin>,
}

/// Why a datagram is not a beacon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeaconError {
    /// The first field does not start with the protocol's name at all.
    NotADesktop,
    /// The protocol's name is there, but this is another version of it.
    Version,
    /// A field is missing or a name carries a separator.
    FieldCount,
    /// The served port is not a port.
    Port,
    /// The name is empty, too long, or carries a control character.
    Name,
    /// The fingerprint is not 64 hexadecimal digits after an optional `sha256:`.
    Pin,
}

impl fmt::Display for BeaconError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotADesktop => write!(f, "not a Sortlens announcement"),
            Self::Version => write!(f, "another version of the Sortlens announcement"),
            Self::FieldCount => write!(f, "an announcement with missing or extra fields"),
            Self::Port => write!(f, "an announcement without a served port"),
            Self::Name => write!(f, "an announcement whose name is not one a beacon can carry"),
            Self::Pin => write!(f, "an announcement whose fingerprint is not a SHA-256"),
        }
    }
}

impl std::error::Error for BeaconError {}

impl Beacon {
    /// A desktop's announcement. The name is the owner's label for the machine, never a
    /// path or a library name: the beacon crosses an untrusted network.
    pub fn new(name: &str, port: u16, pin: Option<Pin>) -> Result<Self, BeaconError> {
        let name = name.trim();
        if port == 0 {
            return Err(BeaconError::Port);
        }
        if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
            return Err(BeaconError::Name);
        }
        Ok(Self {
            name: name.to_owned(),
            port,
            pin,
        })
    }

    /// The one line a datagram carries: a magic field, the served port, the pinned digest
    /// (empty for a plaintext server), and the name.
    pub fn wire(&self) -> String {
        let pin = self.pin.map(|pin| pin.to_string()).unwrap_or_default();
        format!("{MAGIC}\t{}\t{pin}\t{}", self.port, self.name)
    }

    /// Read a datagram, refusing anything that is not exactly one of ours. A stray packet
    /// from another program on the same port is not an error the phone should report.
    pub fn parse(text: &str) -> Result<Self, BeaconError> {
        let text = text.trim_end_matches(['\r', '\n']);
        let mut fields = text.split('\t');
        let magic = fields.next().ok_or(BeaconError::FieldCount)?;
        if magic != MAGIC {
            return Err(if magic.starts_with("SORTLENS/") {
                BeaconError::Version
            } else {
                BeaconError::NotADesktop
            });
        }
        let port: u16 = fields
            .next()
            .ok_or(BeaconError::FieldCount)?
            .parse()
            .map_err(|_| BeaconError::Port)?;
        let pin = match fields.next().ok_or(BeaconError::FieldCount)? {
            "" => None,
            printed => Some(Pin::parse(printed).map_err(|_| BeaconError::Pin)?),
        };
        let name = fields.next().ok_or(BeaconError::FieldCount)?;
        if fields.next().is_some() {
            return Err(BeaconError::FieldCount);
        }
        Self::new(name, port, pin)
    }

    /// The announced name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The port the desktop serves its API on.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The certificate the desktop serves, when it serves TLS.
    #[must_use]
    pub fn pin(&self) -> Option<Pin> {
        self.pin
    }
}

/// A beacon and the address it arrived from. The address is the datagram's source, not a
/// field: a desktop bound to `0.0.0.0` cannot name the interface that reached this phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The datagram's source address.
    pub host: IpAddr,
    /// What the desktop said about itself.
    pub beacon: Beacon,
}

impl Found {
    /// The desktop's HTTP(S) address, as the phone would type it.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        SocketAddr::new(self.host, self.beacon.port)
    }
}

/// The listening half: a phone's socket, polled for announcements over a short window.
pub struct Finder {
    socket: UdpSocket,
}

impl Finder {
    /// Listen on `port` (`0` lets the operating system choose, which the tests use).
    pub fn bind(port: u16) -> io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
        socket.set_read_timeout(Some(Duration::from_millis(50)))?;
        Ok(Self { socket })
    }

    /// A socket already listening, handed over from a host that bound it itself.
    pub fn from_socket(socket: UdpSocket) -> io::Result<Self> {
        socket.set_read_timeout(Some(Duration::from_millis(50)))?;
        Ok(Self { socket })
    }

    /// The socket, so a worker thread can listen while the frame that started it carries on.
    #[must_use]
    pub fn into_socket(self) -> UdpSocket {
        self.socket
    }

    /// The port actually bound, for a test or a sentence.
    pub fn port(&self) -> io::Result<u16> {
        self.socket.local_addr().map(|address| address.port())
    }

    /// Collect the beacons heard within `window`, repeats collapsed. A malformed or foreign
    /// datagram is skipped, not reported.
    ///
    /// One desktop is one row: the same announcement arrives once for every local interface that
    /// carries the broadcast, so a row is collapsed by what was said rather than by which address
    /// heard it. When the copies disagree only about their source, the loopback address wins,
    /// because that is the one a simulator or a test on the same machine can reach, and a phone
    /// only receives the interface that actually reaches it.
    #[must_use]
    pub fn read(socket: &UdpSocket, window: Duration) -> Vec<Found> {
        let mut found: Vec<Found> = Vec::new();
        let until = Instant::now() + window;
        let mut buffer = [0u8; MAX_WIRE];
        while Instant::now() < until {
            match socket.recv_from(&mut buffer) {
                Ok((read, from)) => {
                    let Ok(text) = std::str::from_utf8(&buffer[..read]) else {
                        continue;
                    };
                    let Ok(beacon) = Beacon::parse(text) else {
                        continue;
                    };
                    let candidate = Found { host: from.ip(), beacon };
                    match found.iter_mut().find(|row| row.beacon == candidate.beacon) {
                        Some(row) if candidate.host.is_loopback() => row.host = candidate.host,
                        Some(_) => {}
                        None => found.push(candidate),
                    }
                }
                Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => continue,
                Err(_) => break,
            }
        }
        found
    }

    /// Collect the beacons heard within `window` on this finder's own socket.
    #[must_use]
    pub fn collect(&self, window: Duration) -> Vec<Found> {
        Self::read(&self.socket, window)
    }
}

/// The sending half: a desktop's announcement loop, stopped when the value is dropped.
pub struct Announcer {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Announcer {
    /// Announce `beacon` to `port` every `every`, on the broadcast address and loopback.
    ///
    /// The loopback copy is for a simulator or a test on the same machine; the broadcast
    /// copy is for the phone. A network that refuses broadcast is not fatal — the loopback
    /// copy still makes a local test honest, and the server keeps serving without it.
    pub fn spawn(beacon: Beacon, port: u16, every: Duration) -> io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.set_broadcast(true)?;
        let wire = beacon.wire();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let thread = thread::Builder::new().name("sortlens-announce".into()).spawn(move || {
            while !worker_stop.load(Ordering::SeqCst) {
                let _ = socket.send_to(wire.as_bytes(), (Ipv4Addr::BROADCAST, port));
                let _ = socket.send_to(wire.as_bytes(), (Ipv4Addr::LOCALHOST, port));
                let until = Instant::now() + every;
                while Instant::now() < until && !worker_stop.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(10));
                }
            }
        })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Announcer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn pin() -> Pin {
        Pin::parse("sha256:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff").expect("a pin")
    }

    /// The beacon is one line a phone can read without a second protocol, and both wires
    /// (plain and pinned) round-trip.
    #[test]
    fn a_beacon_round_trips_and_names_what_a_phone_needs() {
        let plain = Beacon::new("Studio Mac", 52_114, None).expect("a name and a port");
        assert_eq!(Beacon::parse(&plain.wire()), Ok(plain.clone()));
        assert_eq!(plain.name(), "Studio Mac");
        assert_eq!(plain.port(), 52_114);
        assert_eq!(plain.pin(), None);

        let pinned = Beacon::new("Studio Mac", 52_114, Some(pin())).expect("a pinned beacon");
        let text = pinned.wire();
        assert!(text.starts_with(MAGIC), "the version is the first field: {text}");
        assert_eq!(Beacon::parse(&text), Ok(pinned.clone()));
        assert_eq!(pinned.pin(), Some(pin()));
        // A trailing newline is a transport detail, not a different announcement.
        assert_eq!(Beacon::parse(&format!("{text}\n")), Ok(pinned));
    }

    /// Strangers share the port; only a well-formed current announcement becomes a row.
    #[test]
    fn a_stray_or_broken_datagram_is_not_a_desktop() {
        assert_eq!(Beacon::parse("hello"), Err(BeaconError::NotADesktop));
        assert_eq!(Beacon::parse("SORTLENS/2\t52114\t\tOld"), Err(BeaconError::Version));
        assert_eq!(Beacon::parse("SORTLENS/1\t52114\t\t"), Err(BeaconError::Name));
        assert_eq!(Beacon::parse("SORTLENS/1\t0\t\tDesk"), Err(BeaconError::Port));
        assert_eq!(Beacon::parse("SORTLENS/1\t52114\tnot-a-pin\tDesk"), Err(BeaconError::Pin));
        assert_eq!(Beacon::parse("SORTLENS/1\t52114\t"), Err(BeaconError::FieldCount));
        assert_eq!(Beacon::parse("SORTLENS/1\t52114\t\tDesk\textra"), Err(BeaconError::FieldCount));
        assert_eq!(Beacon::parse("SORTLENS/1\t52114\t\tA\nB"), Err(BeaconError::Name));
        assert!(Beacon::new(&"x".repeat(MAX_NAME + 1), 1, None).is_err(), "a name is bounded");
    }

    /// The whole point: a desktop's loop is heard by a phone's socket, at the address the
    /// datagram came from and the port the desktop serves. A garbage datagram on the same
    /// port does not become a row.
    #[test]
    fn a_listening_phone_hears_the_desktop_that_announced_itself() {
        let finder = Finder::bind(0).expect("a listening port");
        let port = finder.port().expect("the bound port");
        let beacon = Beacon::new("Studio Mac", 52_114, Some(pin())).expect("a beacon");
        let _announcer = Announcer::spawn(beacon.clone(), port, Duration::from_millis(20)).expect("an announcer");

        // A foreign packet first: it must not turn into a row, and it must not hide the
        // announcement that follows.
        let stranger = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("a sender");
        stranger
            .send_to(b"not a sortlens beacon", (Ipv4Addr::LOCALHOST, port))
            .expect("a stray packet");

        let found = finder.collect(Duration::from_millis(900));
        // The property is one row per announcement, not one row per interface: assert the
        // collapse before indexing so this holds on a host with one interface or several.
        assert_eq!(
            found.len(),
            1,
            "one announcement is one row however many local interfaces hear it, and a stranger is skipped: {found:?}"
        );
        let heard = &found[0];
        assert_eq!(heard.beacon, beacon);
        assert_eq!(
            heard.address(),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 52_114),
            "the loopback copy is the one a local test or simulator can reach: {found:?}"
        );
    }
}
