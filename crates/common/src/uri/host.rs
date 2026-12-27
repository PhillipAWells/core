//! Host classification: which hosts are loopback, private, link-local or otherwise non-public.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::Host;

/// The category of a non-public host.
///
/// Public addresses and DNS names other than the `localhost` names have no class (classification
/// returns `None`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HostClass {
    /// IPv4 `127.0.0.0/8`, IPv6 `::1`, or the special-use name `localhost`, a name under it
    /// (`api.localhost`) or either with one trailing dot (RFC 6761 section 6.3).
    Loopback,
    /// IPv4 `10.0.0.0/8`, `172.16.0.0/12` or `192.168.0.0/16`.
    Private,
    /// IPv4 `169.254.0.0/16` (includes the cloud metadata address `169.254.169.254`) or IPv6
    /// `fe80::/10`.
    LinkLocal,
    /// IPv6 `fc00::/7`.
    UniqueLocal,
    /// IPv4 `0.0.0.0/8` or IPv6 `::`; routes to the local host on most platforms.
    Unspecified,
    /// Any other address that is not on the public internet. IPv4: `192.0.0.0/24` (IETF protocol
    /// assignments, except the public anycast addresses `192.0.0.9` and `192.0.0.10`),
    /// `192.0.2.0/24`, `198.51.100.0/24` and `203.0.113.0/24` (documentation), `192.88.99.0/24`
    /// (former 6to4 relays), `198.18.0.0/15` (benchmarking) and `240.0.0.0/4` (bar the broadcast
    /// address). IPv6: every address outside `2000::/3` that has no other class, `2001:db8::/32`
    /// and `3fff::/20` (documentation), and `2001::/23` (IETF protocol assignments, including
    /// `2001:2::/48` benchmarking and Teredo, `2001::/32`) except its globally reachable sub-allocations.
    Reserved,
    /// IPv4 `224.0.0.0/4` or IPv6 `ff00::/8`: group addresses, never a single public server.
    Multicast,
    /// Input that does not parse as a host: a malformed bracketed IPv6 literal, text that is not a
    /// valid host, an opaque host the URL host parser rejects, or a name that cannot be a host name
    /// (a character other than letters, digits, `-`, `_` and `.` after percent-decoding and IDNA
    /// processing, or an empty label other than one trailing dot). It is reported rather than
    /// ignored so callers fail closed instead of letting an address they cannot classify through.
    Unclassifiable,
    /// IPv4 `100.64.0.0/10`: shared address space (carrier-grade NAT), which includes some cloud
    /// metadata addresses.
    Shared,
    /// IPv4 `255.255.255.255`, the limited broadcast address.
    Broadcast,
}

impl fmt::Display for HostClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Loopback => "loopback",
            Self::Private => "private",
            Self::LinkLocal => "link-local",
            Self::UniqueLocal => "unique-local",
            Self::Unspecified => "unspecified",
            Self::Reserved => "reserved",
            Self::Multicast => "multicast",
            Self::Unclassifiable => "unclassifiable",
            Self::Shared => "shared",
            Self::Broadcast => "broadcast",
        })
    }
}

/// A host that [`classify_private_host`] or the private-host block found to be non-public.
///
/// Values are produced by this module only; the type is `#[non_exhaustive]`, so it cannot be built
/// with a struct literal outside it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct PrivateHost {
    /// The hostname as passed to [`classify_private_host`] (with the zone identifier of a bracketed
    /// IPv6 literal removed), or the normalised form from `Url::host_str` when produced by
    /// [`secure_uri`](crate::uri::secure_uri); IPv6 literals keep their brackets. Empty when the
    /// class is [`HostClass::Unclassifiable`]: such input is never echoed, because it may carry
    /// userinfo or other secrets.
    pub hostname: String,
    /// Which non-public category the host falls into.
    pub class: HostClass,
    /// For an IPv6 address that embeds an IPv4 address only: the embedded IPv4 address that was
    /// classified. The embedding forms are IPv4-mapped (`::ffff:0:0/96`), IPv4-translated (SIIT,
    /// `::ffff:0:0:0/96`), IPv4-compatible (`::/96`), well-known NAT64 (`64:ff9b::/96`) and 6to4
    /// (`2002::/16`).
    pub embedded_ipv4: Option<Ipv4Addr>,
}

impl fmt::Display for PrivateHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.hostname.is_empty() {
            write!(f, "URI host is blocked (class: {}", self.class)?;
        } else {
            write!(
                f,
                "URI host {} is blocked (class: {}",
                self.hostname, self.class
            )?;
        }
        if let Some(embedded) = self.embedded_ipv4 {
            write!(f, ", embedded IPv4 {embedded}")?;
        }
        f.write_str(") to prevent server-side request forgery")
    }
}

/// A class plus the embedded IPv4 address, when the class came from an IPv6 address that embeds one.
pub(crate) type Classified = (HostClass, Option<Ipv4Addr>);

/// Whether the address is in the shared address space `100.64.0.0/10`. `Ipv4Addr::is_shared` is
/// unstable, so the range is explicit.
fn is_shared_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && b & 0xc0 == 64
}

/// Whether the address is in a reserved range. The std helpers for these ranges
/// (`is_benchmarking`, `is_reserved`) are unstable, so the ranges are explicit.
fn is_reserved_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, d] = ip.octets();
    // `192.0.0.9` and `192.0.0.10` are globally reachable anycast addresses inside `192.0.0.0/24`.
    (a == 192 && b == 0 && c == 0 && d != 9 && d != 10)
        || (a == 192 && b == 0 && c == 2)
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || (a == 198 && b & 0xfe == 18)
        || a >= 240
}

/// Whether an address that has no other class is not public: everything outside global unicast
/// (`2000::/3`), and within it documentation (`2001:db8::/32`, `3fff::/20`) and the IETF protocol
/// assignments (`2001::/23`, see [`is_reserved_ietf_v6`]). `Ipv6Addr::is_documentation` is
/// unstable, so the ranges are explicit.
fn is_reserved_v6(ip: Ipv6Addr) -> bool {
    let [a, b, ..] = ip.segments();
    a & 0xe000 != 0x2000
        || (a == 0x2001 && b == 0x0db8)
        || (a == 0x3fff && b & 0xf000 == 0)
        || is_reserved_ietf_v6(ip)
}

/// Whether the address is in `2001::/23` (which holds Teredo, `2001::/32`) and not in one of the
/// sub-allocations the IANA special-purpose address registry lists as
/// globally reachable (`2001:1::1`, `2001:1::2`, `2001:1::3`, `2001:3::/32`, `2001:4:112::/48`,
/// `2001:20::/28` and `2001:30::/28`).
fn is_reserved_ietf_v6(ip: Ipv6Addr) -> bool {
    let [a, b, c, d, e, f, g, h] = ip.segments();
    if a != 0x2001 || b >= 0x0200 {
        return false;
    }
    let public = (b == 1 && [c, d, e, f, g] == [0; 5] && (1..=3).contains(&h))
        || b == 3
        || (b == 4 && c == 0x0112)
        || (0x0020..=0x003f).contains(&b);
    !public
}

fn classify_v4(ip: Ipv4Addr) -> Option<HostClass> {
    if ip.is_loopback() {
        Some(HostClass::Loopback)
    } else if ip.is_private() {
        Some(HostClass::Private)
    } else if ip.is_link_local() {
        Some(HostClass::LinkLocal)
    } else if matches!(ip.octets(), [0, ..]) {
        // The whole of 0.0.0.0/8, not only 0.0.0.0 (`Ipv4Addr::is_unspecified`).
        Some(HostClass::Unspecified)
    } else if ip.is_multicast() {
        Some(HostClass::Multicast)
    } else if is_shared_v4(ip) {
        Some(HostClass::Shared)
    } else if ip.is_broadcast() {
        Some(HostClass::Broadcast)
    } else if is_reserved_v4(ip) {
        Some(HostClass::Reserved)
    } else {
        None
    }
}

fn ipv4_from_segments(high: u16, low: u16) -> Ipv4Addr {
    Ipv4Addr::from((u32::from(high) << 16) | u32::from(low))
}

/// The IPv4 address that a translator or relay turns the IPv6 address back into, for the forms
/// besides IPv4-mapped: well-known NAT64 (`64:ff9b::/96`), SIIT IPv4-translated
/// (`::ffff:0:0:0/96`) and 6to4 (`2002::/16`). Teredo is not decoded (it is reserved as a
/// whole), and neither is the NAT64 local-use prefix `64:ff9b:1::/48`, which is reserved as a
/// whole.
fn embedded_ipv4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let [a, b, c, d, e, f, g, h] = ip.segments();
    let low = ipv4_from_segments(g, h);
    if a == 0x64 && b == 0xff9b && [c, d, e, f] == [0; 4] {
        Some(low)
    } else if [a, b, c, d] == [0; 4] && e == 0xffff && f == 0 {
        // SIIT IPv4-translated address (RFC 2765, RFC 6145).
        Some(low)
    } else if a == 0x2002 {
        Some(ipv4_from_segments(b, c))
    } else {
        None
    }
}

/// The IPv4 address of an IPv4-compatible (`::/96`) address. The form is deprecated, so such an
/// address is never public, whatever it carries.
fn ipv4_compatible(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let [a, b, c, d, e, f, g, h] = ip.segments();
    ([a, b, c, d, e, f] == [0; 6]).then(|| ipv4_from_segments(g, h))
}

/// The first 16-bit segment of `ip`.
fn first_segment(ip: Ipv6Addr) -> u16 {
    let [first, ..] = ip.segments();
    first
}

fn classify_v6(ip: Ipv6Addr) -> Option<Classified> {
    if ip.is_loopback() {
        Some((HostClass::Loopback, None))
    } else if ip.is_unspecified() {
        Some((HostClass::Unspecified, None))
    } else if let Some(embedded) = ip.to_ipv4_mapped().or_else(|| embedded_ipv4(ip)) {
        classify_v4(embedded).map(|class| (class, Some(embedded)))
    } else if let Some(embedded) = ipv4_compatible(ip) {
        let class = classify_v4(embedded).unwrap_or(HostClass::Reserved);
        Some((class, Some(embedded)))
    } else if ip.is_unique_local() {
        Some((HostClass::UniqueLocal, None))
    } else if ip.is_unicast_link_local() {
        Some((HostClass::LinkLocal, None))
    } else if first_segment(ip) & 0xffc0 == 0xfec0 {
        // Deprecated site-local `fec0::/10`.
        Some((HostClass::Private, None))
    } else if ip.is_multicast() {
        Some((HostClass::Multicast, None))
    } else if is_reserved_v6(ip) {
        Some((HostClass::Reserved, None))
    } else {
        None
    }
}

fn classify_ip(ip: IpAddr) -> Option<Classified> {
    match ip {
        IpAddr::V4(ip) => classify_v4(ip).map(|class| (class, None)),
        IpAddr::V6(ip) => classify_v6(ip),
    }
}

/// Classifies a name that the URL parser kept as a domain. Hosts of special schemes (`http`,
/// `https`, `ws`, `wss`, ...) never reach here as IP text, but the opaque host of another scheme
/// (`nats://0x7f.1`) keeps the spelling it was written with, and a system resolver reads it as an
/// address. The name is therefore parsed the way a special-scheme host is, which normalises every
/// IPv4 spelling (`0x7f.1`, `2130706433`, `127.1`), and classified when that yields an address.
/// A name that does not parse that way (`127.0.0.1%00`), or that parses to something that cannot
/// be a host name (see [`is_host_name`]), is unclassifiable, so it fails closed.
/// The `localhost` names are loopback (see [`is_localhost_name`]). An empty name is a URI without a
/// host and has no class.
fn classify_domain(name: &str) -> Option<Classified> {
    if name.is_empty() {
        return None;
    }
    classify_name(name)
}

/// Classifies `name` as `Host::parse` would read it. A [plain DNS name](is_plain_dns_name) is
/// classified directly, since parsing it again yields the same name; anything else is parsed.
fn classify_name(name: &str) -> Option<Classified> {
    if name.contains(is_padding) {
        return Some((HostClass::Unclassifiable, None));
    }
    if is_plain_dns_name(name) {
        return is_localhost_name(name).then_some((HostClass::Loopback, None));
    }
    classify_parsed(Host::parse(name))
}

/// Whether `c` is whitespace, a control character or U+FEFF. No host has one, but IDNA processing
/// drops U+FEFF and would read the padded text as the host without it.
fn is_padding(c: char) -> bool {
    c.is_whitespace() || c.is_control() || c == '\u{feff}'
}

/// Whether `Host::parse` is known to return `name` as a domain without changing more than its
/// ASCII case, so re-parsing can be skipped: one or more non-empty labels (with at most one
/// trailing dot) of ASCII letters, digits and hyphens, each starting and ending with a letter or
/// digit and none containing `--` (so no `xn--` label needs IDNA validation), and a last label
/// that is not a number (all decimal digits, or `0x` followed by hex digits), which the URL host
/// parser would read as an IPv4 address. Every other name takes the full parse.
fn is_plain_dns_name(name: &str) -> bool {
    let trimmed = name.strip_suffix('.').unwrap_or(name);
    let mut last = "";
    for label in trimmed.split('.') {
        let bytes = label.as_bytes();
        let (Some(first), Some(end)) = (bytes.first(), bytes.last()) else {
            return false;
        };
        if !first.is_ascii_alphanumeric()
            || !end.is_ascii_alphanumeric()
            || !bytes
                .iter()
                .all(|&b| b.is_ascii_alphanumeric() || b == b'-')
            || label.contains("--")
        {
            return false;
        }
        last = label;
    }
    !is_number_label(last)
}

/// Whether `label` is a number in the URL host parser's sense: all decimal digits, or `0x`/`0X`
/// followed by zero or more hex digits.
fn is_number_label(label: &str) -> bool {
    if let Some(hex) = label
        .strip_prefix("0x")
        .or_else(|| label.strip_prefix("0X"))
    {
        return hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    !label.is_empty() && label.bytes().all(|b| b.is_ascii_digit())
}

/// Classifies the result of `Host::parse`: an address by its class, a `localhost` name as
/// loopback, any other host name as nothing, and a parse failure or a name that cannot be a host
/// name as unclassifiable.
fn classify_parsed(parsed: Result<Host<String>, url::ParseError>) -> Option<Classified> {
    match parsed {
        Ok(Host::Ipv4(ip)) => classify_ip(IpAddr::V4(ip)),
        Ok(Host::Ipv6(ip)) => classify_ip(IpAddr::V6(ip)),
        Ok(Host::Domain(name)) if !is_host_name(&name) => Some((HostClass::Unclassifiable, None)),
        Ok(Host::Domain(name)) if is_localhost_name(&name) => Some((HostClass::Loopback, None)),
        Ok(Host::Domain(_)) => None,
        Err(_) => Some((HostClass::Unclassifiable, None)),
    }
}

/// Whether a parsed domain can be a host name: non-empty labels, with at most one trailing dot, of
/// ASCII letters, digits, hyphens and underscores. The URL host parser also lets through
/// punctuation such as `,` and `;`, which a client may read as a list of several hosts.
fn is_host_name(name: &str) -> bool {
    name.strip_suffix('.')
        .unwrap_or(name)
        .split('.')
        .all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

/// Whether a DNS name is `localhost` or a name under it, with at most one trailing dot, compared
/// case-insensitively. RFC 6761 section 6.3 reserves these names for loopback, so they are
/// classified without resolving anything.
fn is_localhost_name(name: &str) -> bool {
    let name = name.strip_suffix('.').unwrap_or(name);
    let bytes = name.as_bytes();
    let Some((head, tail)) = bytes
        .len()
        .checked_sub(9)
        .and_then(|start| bytes.split_at_checked(start))
    else {
        return false;
    };
    tail.eq_ignore_ascii_case(b"localhost") && head.last().is_none_or(|&b| b == b'.')
}

pub(crate) fn classify(host: &Host<&str>) -> Option<Classified> {
    match host {
        Host::Domain(name) => classify_domain(name),
        Host::Ipv4(ip) => classify_ip(IpAddr::V4(*ip)),
        Host::Ipv6(ip) => classify_ip(IpAddr::V6(*ip)),
    }
}

/// Classifies a parsed URL host.
///
/// Returns `None` for public addresses and for DNS names other than `localhost`, a name under it
/// (`api.localhost`) and either with a trailing dot, which are [`HostClass::Loopback`] (RFC 6761).
/// Names are never resolved, so any other name passes even when it resolves to a private address
/// (including by DNS rebinding). An IPv6 address that embeds an IPv4 address (IPv4-mapped,
/// IPv4-translated, well-known NAT64, 6to4) is classified by that IPv4 address; an IPv4-compatible
/// one too, except that it is [`HostClass::Reserved`] when that address is public. An opaque `Domain` that does not parse as a host is
/// [`HostClass::Unclassifiable`].
///
/// ```
/// use pawells_common::uri::{HostClass, classify_host};
/// use url::Host;
///
/// assert_eq!(classify_host(&Host::Domain("localhost")), Some(HostClass::Loopback));
/// assert_eq!(classify_host(&Host::Domain("example.com")), None);
/// assert_eq!(
///     classify_host(&Host::Ipv4("10.1.2.3".parse().unwrap())),
///     Some(HostClass::Private),
/// );
/// ```
#[must_use]
pub fn classify_host(host: &Host<&str>) -> Option<HostClass> {
    classify(host).map(|(class, _)| class)
}

/// Whether `zone` is a zone identifier: at least one ASCII letter, digit, `.`, `_`, `~` or `-`, and
/// nothing else, so that no other host can hide behind the `%`.
fn is_zone_identifier(zone: &str) -> bool {
    !zone.is_empty()
        && zone
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'-'))
}

/// Classifies a URL hostname string, such as `Url::host_str` returns (IPv6 literals bracketed).
///
/// Returns `None` only for public addresses and valid host names other than the `localhost` names
/// (`localhost`, `*.localhost`, either with one trailing dot), which are [`HostClass::Loopback`].
/// Names are never resolved. A bracketed IPv6 literal is parsed with a zone identifier
/// (`[fe80::1%eth0]`: ASCII letters, digits, `.`, `_`, `~` and `-`) ignored and left out of
/// [`PrivateHost::hostname`]; any other text after the `%` is unclassifiable. Any other input is
/// read the way a URL host is read, so `0x7f.1`,
/// `2130706433` and `10.0.0` classify as the IPv4 addresses they denote. Input that does not parse
/// as a host fails closed as [`HostClass::Unclassifiable`]: an empty string, an unbracketed IPv6
/// address (`::1`), a host with a port (`127.0.0.1:8080`, `[::1]:8080`), an unterminated bracket
/// (`[::1`), input holding whitespace, a control character or U+FEFF (`127.0.0.1 `), a name with a character a host name cannot have
/// (`a,b`) or an empty label (`a..b`), and a malformed literal. The input must be a hostname
/// alone, not a URL or an authority. An unclassifiable result has an empty
/// [`PrivateHost::hostname`], so input that may carry userinfo is never echoed.
///
/// ```
/// use pawells_common::uri::{HostClass, classify_private_host};
///
/// let host = classify_private_host("[::ffff:7f00:1]").unwrap();
/// assert_eq!(host.class, HostClass::Loopback);
/// assert_eq!(host.embedded_ipv4, Some("127.0.0.1".parse().unwrap()));
///
/// assert!(classify_private_host("example.com").is_none());
/// ```
#[must_use]
pub fn classify_private_host(hostname: &str) -> Option<PrivateHost> {
    let unclassifiable = Some((HostClass::Unclassifiable, None));
    let mut shown = hostname;
    let classified = if let Some(inner) = hostname
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        let (address, zone) = match inner.split_once('%') {
            Some((address, zone)) => (address, Some(zone)),
            None => (inner, None),
        };
        // `[` + address + `]`, without the zone identifier.
        shown = hostname.get(..address.len() + 1).unwrap_or_default();
        match address.parse::<Ipv6Addr>() {
            Ok(ip) if zone.is_none_or(is_zone_identifier) => classify_v6(ip),
            _ => unclassifiable,
        }
    } else {
        classify_name(hostname)
    };
    let (class, embedded_ipv4) = classified?;
    let hostname = match class {
        HostClass::Unclassifiable => String::new(),
        _ if shown.len() < hostname.len() => format!("{shown}]"),
        _ => hostname.to_owned(),
    };
    Some(PrivateHost {
        hostname,
        class,
        embedded_ipv4,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class_of(hostname: &str) -> Option<HostClass> {
        classify_private_host(hostname).map(|host| host.class)
    }

    #[test]
    fn classifies_ipv4_ranges() {
        for (host, class) in [
            ("127.0.0.1", HostClass::Loopback),
            ("127.255.255.254", HostClass::Loopback),
            ("10.0.0.1", HostClass::Private),
            ("172.16.0.1", HostClass::Private),
            ("172.31.255.255", HostClass::Private),
            ("192.168.1.1", HostClass::Private),
            ("169.254.169.254", HostClass::LinkLocal),
            ("0.0.0.0", HostClass::Unspecified),
            ("0.1.2.3", HostClass::Unspecified),
        ] {
            assert_eq!(class_of(host), Some(class), "{host}");
        }
    }

    #[test]
    fn leaves_public_ipv4_unclassified() {
        for host in [
            "8.8.8.8",
            "172.15.0.1",
            "172.32.0.1",
            "192.169.0.1",
            "192.0.0.9",
            "192.0.0.10",
            "169.253.0.1",
            "1.1.1.1",
            "11.0.0.1",
        ] {
            assert_eq!(class_of(host), None, "{host}");
        }
    }

    #[test]
    fn leaves_dns_names_unclassified() {
        for host in [
            "example.com",
            "my_host",
            "localhost.example.com",
            "notlocalhost",
            "xlocalhost",
            "localhostx",
            "example.com.",
            "xn--nxasmq6b.example",
        ] {
            assert_eq!(class_of(host), None, "{host}");
        }
    }

    #[test]
    fn localhost_names_are_loopback() {
        // RFC 6761 section 6.3: `localhost` and names under it are loopback.
        for host in [
            "localhost",
            "LOCALHOST",
            "localhost.",
            "api.localhost",
            "a.b.LocalHost.",
        ] {
            let found = classify_private_host(host).unwrap();
            assert_eq!(found.class, HostClass::Loopback, "{host}");
            assert_eq!(found.embedded_ipv4, None, "{host}");
            assert_eq!(found.hostname, host);
            assert_eq!(
                classify_host(&Host::Domain(host)),
                Some(HostClass::Loopback),
                "{host}"
            );
        }
    }

    #[test]
    fn malformed_input_fails_closed() {
        for host in [
            "",
            "::1",
            "127.0.0.1:8080",
            "[::1]:8080",
            "[::1",
            "::1]",
            "127.0.0.1 ",
            " 127.0.0.1",
            "10.0.0.256",
            "127.0.0.1%00",
            "exa mple.com",
            "http://127.0.0.1",
            "127.0.0.1/",
        ] {
            assert_eq!(class_of(host), Some(HostClass::Unclassifiable), "{host:?}");
        }
    }

    #[test]
    fn names_that_cannot_be_host_names_fail_closed() {
        for host in [
            "10.0.0.1,example.com",
            "a;b",
            "a*b",
            "a(b)",
            "a%2Cb",
            "127.0.0.1..",
            ".localhost",
            "localhost..",
            "a..b",
            ".a",
            ".",
        ] {
            assert_eq!(class_of(host), Some(HostClass::Unclassifiable), "{host:?}");
            assert_eq!(
                classify_host(&Host::Domain(host)),
                Some(HostClass::Unclassifiable),
                "{host:?}"
            );
        }
    }

    #[test]
    fn padded_input_fails_closed() {
        for host in [
            "\u{feff}127.0.0.1",
            "\u{feff}example.com",
            "example.com\u{feff}",
            "\u{a0}example.com",
            "\u{3000}example.com",
            "\u{feff}[::1]",
        ] {
            assert_eq!(class_of(host), Some(HostClass::Unclassifiable), "{host:?}");
        }
    }

    #[test]
    fn only_a_well_formed_zone_identifier_is_ignored() {
        for host in ["[fe80::1%eth0]", "[fe80::1%25en-1.2_~]", "[fe80::1%3]"] {
            assert_eq!(class_of(host), Some(HostClass::LinkLocal), "{host}");
        }
        for host in [
            "[fe80::1%]",
            "[2606:4700:4700::1111%]:80,[::1]",
            "[2606:4700:4700::1111%a]b]",
            "[fe80::1%a b]",
            "[fe80::1%a%b]",
            "[fe80::1%\u{e9}]",
        ] {
            assert_eq!(class_of(host), Some(HostClass::Unclassifiable), "{host}");
        }
    }

    #[test]
    fn classifies_reserved_ipv4_range_boundaries() {
        // (first address, last address, one below, one above)
        for (first, last, below, above) in [
            (
                "192.88.99.0",
                "192.88.99.255",
                "192.88.98.255",
                "192.88.100.0",
            ),
            ("192.0.0.0", "192.0.0.255", "191.255.255.255", "192.0.1.0"),
            ("192.0.2.0", "192.0.2.255", "192.0.1.255", "192.0.3.0"),
            (
                "198.51.100.0",
                "198.51.100.255",
                "198.51.99.255",
                "198.51.101.0",
            ),
            (
                "203.0.113.0",
                "203.0.113.255",
                "203.0.112.255",
                "203.0.114.0",
            ),
            (
                "198.18.0.0",
                "198.19.255.255",
                "198.17.255.255",
                "198.20.0.1",
            ),
        ] {
            assert_eq!(class_of(first), Some(HostClass::Reserved), "{first}");
            assert_eq!(class_of(last), Some(HostClass::Reserved), "{last}");
            assert_eq!(class_of(below), None, "{below}");
            assert_eq!(class_of(above), None, "{above}");
        }
        // `240.0.0.0/4` sits directly above multicast and ends below the broadcast address.
        assert_eq!(class_of("239.255.255.255"), Some(HostClass::Multicast));
        assert_eq!(class_of("240.0.0.0"), Some(HostClass::Reserved));
        assert_eq!(class_of("255.255.255.254"), Some(HostClass::Reserved));
        for host in ["192.0.0.8", "192.0.0.11"] {
            assert_eq!(class_of(host), Some(HostClass::Reserved), "{host}");
        }
    }

    #[test]
    fn classifies_shared_and_broadcast_ipv4() {
        for host in ["100.64.0.0", "100.100.100.200", "100.127.255.255"] {
            assert_eq!(class_of(host), Some(HostClass::Shared), "{host}");
        }
        assert_eq!(class_of("100.63.255.255"), None);
        assert_eq!(class_of("100.128.0.0"), None);
        assert_eq!(class_of("255.255.255.255"), Some(HostClass::Broadcast));
        assert_eq!(HostClass::Shared.to_string(), "shared");
        assert_eq!(HostClass::Broadcast.to_string(), "broadcast");
    }

    #[test]
    fn classifies_ipv6_forms_that_embed_ipv4() {
        for (host, class, embedded) in [
            (
                "[64:ff9b::a9fe:a9fe]",
                HostClass::LinkLocal,
                Ipv4Addr::new(169, 254, 169, 254),
            ),
            (
                "[64:ff9b::7f00:1]",
                HostClass::Loopback,
                Ipv4Addr::LOCALHOST,
            ),
            (
                "[64:ff9b::10.0.0.1]",
                HostClass::Private,
                Ipv4Addr::new(10, 0, 0, 1),
            ),
            (
                "[2002:a9fe:a9fe::]",
                HostClass::LinkLocal,
                Ipv4Addr::new(169, 254, 169, 254),
            ),
            ("[2002:7f00:1::]", HostClass::Loopback, Ipv4Addr::LOCALHOST),
            (
                "[2002:c0a8:101:1:2:3:4:5]",
                HostClass::Private,
                Ipv4Addr::new(192, 168, 1, 1),
            ),
            ("[::127.0.0.1]", HostClass::Loopback, Ipv4Addr::LOCALHOST),
            ("[::7f00:1]", HostClass::Loopback, Ipv4Addr::LOCALHOST),
            ("[::a00:1]", HostClass::Private, Ipv4Addr::new(10, 0, 0, 1)),
            (
                "[::6464:6464]",
                HostClass::Shared,
                Ipv4Addr::new(100, 100, 100, 100),
            ),
            (
                "[::8.8.8.8]",
                HostClass::Reserved,
                Ipv4Addr::new(8, 8, 8, 8),
            ),
        ] {
            let found = classify_private_host(host).unwrap();
            assert_eq!(found.class, class, "{host}");
            assert_eq!(found.embedded_ipv4, Some(embedded), "{host}");
        }
    }

    #[test]
    fn leaves_embedded_public_ipv4_unclassified() {
        for host in ["[64:ff9b::808:808]", "[2002:808:808::]"] {
            assert_eq!(class_of(host), None, "{host}");
        }
    }

    #[test]
    fn keeps_own_classes_for_loopback_and_unspecified() {
        let loopback = classify_private_host("[::1]").unwrap();
        assert_eq!(loopback.class, HostClass::Loopback);
        assert_eq!(loopback.embedded_ipv4, None);
        let unspecified = classify_private_host("[::]").unwrap();
        assert_eq!(unspecified.class, HostClass::Unspecified);
        assert_eq!(unspecified.embedded_ipv4, None);
    }

    #[test]
    fn classifies_site_local_ipv6_as_private() {
        for host in ["[fec0::1]", "[feff:ffff::1]", "[fec0::]"] {
            assert_eq!(class_of(host), Some(HostClass::Private), "{host}");
        }
        // `fe80::/10` ends at `febf`; `ff00::/8` is multicast, not site-local.
        assert_eq!(class_of("[ff00::1]"), Some(HostClass::Multicast));
    }

    #[test]
    fn teredo_is_reserved_without_being_decoded() {
        // Teredo embeds an obfuscated client address that is not decoded.
        for host in [
            "[2001:0:4136:e378:8000:63bf:3fff:fdd2]",
            "[2001::]",
            "[2001::1]",
            "[2001:0:ffff:ffff:ffff:ffff:ffff:ffff]",
        ] {
            let found = classify_private_host(host).unwrap();
            assert_eq!(found.class, HostClass::Reserved, "{host}");
            assert_eq!(found.embedded_ipv4, None, "{host}");
        }
    }

    #[test]
    fn opaque_domains_that_do_not_parse_fail_closed() {
        for name in ["127.0.0.1\0", "127.0.0.1%00", "a%00b", "a%25b", "a\u{7f}b"] {
            assert_eq!(
                classify_host(&Host::Domain(name)),
                Some(HostClass::Unclassifiable),
                "{name:?}"
            );
        }
    }

    #[test]
    fn ordinary_opaque_domains_are_not_classified() {
        for name in [
            "nats.internal",
            "my_host",
            "cache-1.example.com",
            "my%41host",
        ] {
            assert_eq!(classify_host(&Host::Domain(name)), None, "{name:?}");
        }
        assert_eq!(classify_host(&Host::Domain("")), None);
    }

    #[test]
    fn normalises_non_canonical_ipv4_forms() {
        // Hex, octal, decimal-integer and short forms denote the same address as the dotted quad,
        // so they cannot dodge the classification.
        assert_eq!(class_of("0x7f.1"), Some(HostClass::Loopback));
        assert_eq!(class_of("0177.0.0.1"), Some(HostClass::Loopback));
        assert_eq!(class_of("2130706433"), Some(HostClass::Loopback));
        assert_eq!(class_of("127.1"), Some(HostClass::Loopback));
        assert_eq!(class_of("10.0.0"), Some(HostClass::Private));
        assert_eq!(class_of("0xa9fea9fe"), Some(HostClass::LinkLocal));
    }

    #[test]
    fn classifies_ipv6_ranges() {
        for (host, class) in [
            ("[::1]", HostClass::Loopback),
            ("[0:0:0:0:0:0:0:1]", HostClass::Loopback),
            ("[::]", HostClass::Unspecified),
            ("[fc00::1]", HostClass::UniqueLocal),
            ("[fd12:3456::1]", HostClass::UniqueLocal),
            ("[fe80::1]", HostClass::LinkLocal),
            ("[febf::1]", HostClass::LinkLocal),
            ("[fe80::1%eth0]", HostClass::LinkLocal),
        ] {
            assert_eq!(class_of(host), Some(class), "{host}");
        }
    }

    #[test]
    fn leaves_public_ipv6_unclassified() {
        for host in [
            "[2001:db9::1]",
            "[2001:db7:ffff::1]",
            "[2000::]",
            "[2001:200::]",
            "[2001:1::1]",
            "[2001:1::2]",
            "[2001:1::3]",
            "[2001:3::]",
            "[2001:3:ffff::1]",
            "[2001:4:112::1]",
            "[2001:20::]",
            "[2001:3f:ffff::1]",
            "[3ffe:ffff::1]",
            "[3fff:1000::]",
            "[2606:4700:4700::1111]",
        ] {
            assert_eq!(class_of(host), None, "{host}");
        }
    }

    #[test]
    fn ipv6_outside_global_unicast_is_reserved() {
        for host in [
            "[::1:0:0:0]",
            "[100:0:0:1::1]",
            "[1fff:ffff::1]",
            "[4000::]",
            "[5f00::1]",
            "[200::1]",
            "[fbff::1]",
            "[fe00::1]",
            "[fe7f::1]",
            "[64:ff9b:1::]",
            "[64:ff9b:1::808:808]",
            "[64:ff9b:1::a00:1]",
            "[64:ff9b:1:abcd:1:2:7f00:1]",
            "[2001:2::]",
            "[2001:2:0:ffff:ffff:ffff:ffff:ffff]",
            "[2001:2:1::]",
            "[2001:1::]",
            "[2001:1::4]",
            "[2001:1:0:0:0:0:1:1]",
            "[2001:1:ffff::1]",
            "[2001:4:111::]",
            "[2001:4:113::]",
            "[2001:10::]",
            "[2001:1f:ffff::1]",
            "[2001:40::]",
            "[2001:1ff:ffff::1]",
            "[3fff::]",
            "[3fff:fff:ffff::1]",
        ] {
            let found = classify_private_host(host).unwrap();
            assert_eq!(found.class, HostClass::Reserved, "{host}");
            assert_eq!(found.embedded_ipv4, None, "{host}");
        }
    }

    #[test]
    fn classifies_multicast_and_special_ipv6_ranges() {
        for (host, class) in [
            ("224.0.0.1", HostClass::Multicast),
            ("239.255.255.250", HostClass::Multicast),
            ("[ff02::1]", HostClass::Multicast),
            ("[ffff:ffff::1]", HostClass::Multicast),
            ("[2001:db8::1]", HostClass::Reserved),
            (
                "[2001:db8:85a3:8d3:1319:8a2e:370:7348]",
                HostClass::Reserved,
            ),
            ("[100::]", HostClass::Reserved),
            ("[100::ffff:ffff:ffff:ffff]", HostClass::Reserved),
            ("192.0.2.1", HostClass::Reserved),
            ("198.51.100.255", HostClass::Reserved),
            ("203.0.113.7", HostClass::Reserved),
        ] {
            assert_eq!(class_of(host), Some(class), "{host}");
        }
        assert_eq!(class_of("223.255.255.255"), None);
        assert_eq!(HostClass::Multicast.to_string(), "multicast");
    }

    #[test]
    fn classifies_ipv4_mapped_ipv6_by_the_embedded_address() {
        let host = classify_private_host("[::ffff:7f00:1]").unwrap();
        assert_eq!(
            host,
            PrivateHost {
                hostname: "[::ffff:7f00:1]".into(),
                class: HostClass::Loopback,
                embedded_ipv4: Some(Ipv4Addr::LOCALHOST),
            }
        );
        assert_eq!(
            classify_private_host("[::ffff:a00:1]")
                .unwrap()
                .embedded_ipv4,
            Some(Ipv4Addr::new(10, 0, 0, 1))
        );
        assert_eq!(class_of("[::ffff:c0a8:101]"), Some(HostClass::Private));
        assert_eq!(class_of("[::ffff:a9fe:a9fe]"), Some(HostClass::LinkLocal));
        assert_eq!(class_of("[::ffff:127.0.0.1]"), Some(HostClass::Loopback));
        assert_eq!(
            class_of("[0:0:0:0:0:ffff:192.168.0.1]"),
            Some(HostClass::Private)
        );
    }

    #[test]
    fn leaves_ipv4_mapped_public_addresses_unclassified() {
        assert_eq!(class_of("[::ffff:808:808]"), None);
    }

    #[test]
    fn malformed_bracketed_literals_fail_closed() {
        for host in [
            "[1:2:3:4:5:6:7:8:9]",
            "[1:2:3:4:5:6:7]",
            "[1::2::3]",
            "[:::]",
            "[:1:2:3:4:5:6:7]",
            "[1:2:3:4:5:6:7::8]",
            "[gggg::1]",
            "[]",
            "[::1.2.3]",
            "[::1.2.3.999]",
            "[1.2.3.4::]",
            "[12345::1]",
        ] {
            assert_eq!(class_of(host), Some(HostClass::Unclassifiable), "{host}");
        }
    }

    #[test]
    fn keeps_the_hostname_as_supplied() {
        assert_eq!(
            classify_private_host("10.0.0.1").unwrap().hostname,
            "10.0.0.1"
        );
        assert_eq!(classify_private_host("0x7f.1").unwrap().hostname, "0x7f.1");
    }

    #[test]
    fn classify_host_covers_each_host_kind() {
        assert_eq!(
            classify_host(&Host::Domain("localhost")),
            Some(HostClass::Loopback)
        );
        assert_eq!(classify_host(&Host::Domain("example.com")), None);
        assert_eq!(
            classify_host(&Host::Ipv4(Ipv4Addr::new(192, 168, 0, 1))),
            Some(HostClass::Private)
        );
        assert_eq!(
            classify_host(&Host::Ipv6(Ipv6Addr::LOCALHOST)),
            Some(HostClass::Loopback)
        );
        assert_eq!(classify_host(&Host::Ipv4(Ipv4Addr::new(8, 8, 8, 8))), None);
    }

    #[test]
    fn classify_host_recognises_a_dotted_quad_opaque_domain() {
        assert_eq!(
            classify_host(&Host::Domain("10.0.0.1")),
            Some(HostClass::Private)
        );
    }

    #[test]
    fn classify_host_normalises_every_ipv4_spelling_of_an_opaque_domain() {
        for spelling in ["0x7f.1", "0177.0.0.1", "2130706433", "127.1"] {
            assert_eq!(
                classify_host(&Host::Domain(spelling)),
                Some(HostClass::Loopback),
                "{spelling}"
            );
        }
        assert_eq!(
            classify_host(&Host::Domain("0xa.0.0.1")),
            Some(HostClass::Private)
        );
        assert_eq!(classify_host(&Host::Domain("0x08080808")), None);
        assert_eq!(classify_host(&Host::Domain("example.com")), None);
    }

    #[test]
    fn classifies_siit_ipv4_translated_addresses() {
        for (host, class, embedded) in [
            (
                "[::ffff:0:7f00:1]",
                HostClass::Loopback,
                Ipv4Addr::LOCALHOST,
            ),
            (
                "[::ffff:0:a00:1]",
                HostClass::Private,
                Ipv4Addr::new(10, 0, 0, 1),
            ),
            (
                "[::ffff:0:169.254.169.254]",
                HostClass::LinkLocal,
                Ipv4Addr::new(169, 254, 169, 254),
            ),
        ] {
            let found = classify_private_host(host).unwrap();
            assert_eq!(found.class, class, "{host}");
            assert_eq!(found.embedded_ipv4, Some(embedded), "{host}");
        }
        assert_eq!(class_of("[::ffff:0:808:808]"), None);
    }

    #[test]
    fn unclassifiable_input_is_never_echoed() {
        for host in ["user:hunter2@10.0.0.1", "hunter2 x", "[::1%hunter2", ""] {
            let found = classify_private_host(host).unwrap();
            assert_eq!(found.class, HostClass::Unclassifiable, "{host:?}");
            assert!(found.hostname.is_empty(), "{host:?}");
            let text = found.to_string();
            assert!(!text.contains("hunter2"), "{text}");
            assert!(
                text.starts_with("URI host is blocked (class: unclassifiable)"),
                "{text}"
            );
        }
    }

    #[test]
    fn zone_identifier_is_left_out_of_the_hostname() {
        let found = classify_private_host("[fe80::1%hunter2]").unwrap();
        assert_eq!(found.class, HostClass::LinkLocal);
        assert_eq!(found.hostname, "[fe80::1]");
        assert!(!found.to_string().contains("hunter2"));
        assert_eq!(
            classify_private_host("[fe80::1]").unwrap().hostname,
            "[fe80::1]"
        );
    }

    #[test]
    fn display_names_the_class() {
        let host = classify_private_host("[::ffff:127.0.0.1]").unwrap();
        let text = host.to_string();
        assert!(text.contains("loopback"));
        assert!(text.contains("embedded IPv4 127.0.0.1"));
        assert!(text.contains("server-side request forgery"));
    }

    /// Every name the fast path accepts classifies exactly as the full parse does, over a fixed
    /// corpus and seeded random short names built from the bytes that matter to it.
    #[test]
    fn the_plain_name_fast_path_agrees_with_the_full_parse() {
        let corpus = [
            "example.com",
            "EXAMPLE.com",
            "localhost",
            "LOCALHOST",
            "localhost.",
            "api.localhost",
            "a.localhost.",
            "my-host",
            "a1.b2.c3",
            "x.0x",
            "x.0x1g",
            "x.1a",
            "1.2.3",
            "0x7f.1",
            "2130706433",
            "127.1",
            "10.0.0",
            "a..b",
            ".a",
            "a.",
            "-a",
            "a-",
            "ab--cd",
            "xn--abc",
            "xn--nxasmq6b",
            "a.b.c.d.e.f",
            "0x",
            "0X1",
            "09",
            "a.09",
            "f.ff",
            "my_host",
        ];
        let mut state = 0x2545_F491_4F6C_DD1D_u64;
        let alphabet = b"ax09-.LX";
        let mut random = Vec::new();
        for _ in 0..4000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let len = usize::try_from(state % 9).unwrap() + 1;
            let mut word = String::new();
            let mut bits = state;
            for _ in 0..len {
                word.push(char::from(alphabet[usize::try_from(bits % 8).unwrap()]));
                bits /= 8;
            }
            random.push(word);
        }
        for name in corpus
            .iter()
            .copied()
            .chain(random.iter().map(String::as_str))
        {
            if is_plain_dns_name(name) {
                assert!(
                    matches!(Host::parse(name), Ok(Host::Domain(ref parsed)) if parsed.eq_ignore_ascii_case(name)),
                    "{name}"
                );
            }
            assert_eq!(
                classify_name(name),
                classify_parsed(Host::parse(name)),
                "{name}"
            );
        }
        assert!(is_plain_dns_name("example.com"));
        assert!(!is_plain_dns_name("0x7f.1"));
        assert!(!is_plain_dns_name("10.0.0"));
        assert!(!is_plain_dns_name("xn--nxasmq6b"));
    }
}
