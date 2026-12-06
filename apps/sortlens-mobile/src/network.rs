// The phone's link, for the send section's Wi-Fi-only choice (SL-J11.6).
//
// A large send should not spend a mobile data allowance by itself, so the shell can be told to
// start one only while the phone is on Wi-Fi. That is a claim about the device's own link, which
// only the platform can make: iOS observes it with Network.framework (`ios/main.m`) and hands
// this module one integer. A host that cannot answer — this Mac's shell, and Android until its
// host reports the link — says so, and the send section offers no rule there rather than a switch
// that would quietly allow what it names. Wi-Fi only blocks a *started* run, not an in-flight one:
// the queue owns a running upload and a later slice can pause it mid-file.
#![allow(unsafe_code)]

/// Which kind of link the phone is using, as the platform reports it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Kind {
    /// The platform has not answered.
    #[default]
    Unknown,
    /// Wi-Fi.
    Wifi,
    /// A mobile data link.
    Cellular,
    /// A satisfied link that is neither Wi-Fi nor cellular (a wired path, a hotspot the platform
    /// names differently).
    Other,
}

impl Kind {
    /// The kind one host integer names: the encoding `ios/main.m` writes. A value this build does
    /// not know is no answer, never a guess at Wi-Fi.
    #[must_use]
    pub const fn from_code(code: i32) -> Self {
        match code {
            1 => Self::Wifi,
            2 => Self::Cellular,
            3 => Self::Other,
            _ => Self::Unknown,
        }
    }

    /// Whether this is the metered link the Wi-Fi-only choice refuses.
    #[must_use]
    pub const fn metered(self) -> bool {
        matches!(self, Self::Cellular)
    }

    /// The same answer as the shell's own kind, so the host hands the section one value and the
    /// condition it paints is the condition the host enforces.
    #[must_use]
    pub const fn surface(self) -> sortlens_ui::SendNetwork {
        match self {
            Self::Unknown => sortlens_ui::SendNetwork::Unknown,
            Self::Wifi => sortlens_ui::SendNetwork::Wifi,
            Self::Cellular => sortlens_ui::SendNetwork::Cellular,
            Self::Other => sortlens_ui::SendNetwork::Other,
        }
    }
}

/// Whether a send may start on `kind` under the Wi-Fi-only choice.
///
/// Only a known cellular link is refused: a platform that cannot answer must not invent a block,
/// and a wired or hotspot link is not the allowance the choice protects.
#[must_use]
pub const fn allows(wifi_only: bool, kind: Kind) -> bool {
    !(wifi_only && kind.metered())
}

/// The link this phone is on now.
#[cfg(target_os = "ios")]
#[must_use]
pub fn kind() -> Kind {
    unsafe extern "C" {
        fn sortlens_mobile_network_kind() -> i32;
    }
    // SAFETY: the iOS host defines this symbol in ios/main.m. It reads one atomic int and takes
    // no pointer, so no Rust value crosses the boundary but the answer.
    Kind::from_code(unsafe { sortlens_mobile_network_kind() })
}

/// The link this phone is on now; a host with no observer has no answer.
#[cfg(not(target_os = "ios"))]
#[must_use]
pub fn kind() -> Kind {
    Kind::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a known cellular link holds a Wi-Fi-only send (SL-J11.6). A wired or unknown link is
    /// not the allowance the choice protects, and the choice itself is what makes cellular a
    /// refusal — off, every link is allowed.
    #[test]
    fn only_a_mobile_link_holds_a_wifi_only_send() {
        assert!(!allows(true, Kind::Cellular), "a metered link is what the choice refuses");
        assert!(allows(true, Kind::Wifi));
        assert!(allows(true, Kind::Other), "a wired path is not a mobile allowance");
        assert!(
            allows(true, Kind::Unknown),
            "a link the platform cannot name does not invent a block"
        );
        assert!(allows(false, Kind::Cellular), "with the choice off, a run starts on any link");
        assert_eq!(Kind::from_code(1), Kind::Wifi);
        assert_eq!(Kind::from_code(2), Kind::Cellular);
        assert_eq!(Kind::from_code(3), Kind::Other);
        assert_eq!(Kind::from_code(0), Kind::Unknown);
        assert_eq!(Kind::from_code(99), Kind::Unknown, "a code this build does not know is no answer");
        assert_eq!(Kind::Cellular.surface(), sortlens_ui::SendNetwork::Cellular);
        assert_eq!(Kind::Wifi.surface(), sortlens_ui::SendNetwork::Wifi);
        assert_eq!(Kind::Other.surface(), sortlens_ui::SendNetwork::Other);
        assert_eq!(Kind::Unknown.surface(), sortlens_ui::SendNetwork::Unknown);
    }
}
