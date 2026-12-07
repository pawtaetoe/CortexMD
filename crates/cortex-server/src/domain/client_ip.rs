// The client's IP behind the configured proxy, and the key rate limits count it under
// (docs/02 §1, Client IP).

use std::net::{IpAddr, Ipv6Addr, SocketAddr};

use axum::http::HeaderMap;

// The proxy in front of a listener, whose header names the client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustedProxy {
    // Reached directly (as over Tailscale): the socket address is the client.
    None,
    // Cloudflare Tunnel: `CF-Connecting-IP`.
    Cloudflare,
    // Caddy: the rightmost `X-Forwarded-For` entry, the one Caddy added.
    Caddy,
}

impl TrustedProxy {
    // A `CORTEX_TRUSTED_PROXY` value; unset or empty is `None`.
    pub fn parse(value: Option<&str>) -> Option<Self> {
        match value.map(str::trim) {
            None | Some("") => Some(Self::None),
            Some("cloudflare") => Some(Self::Cloudflare),
            Some("caddy") => Some(Self::Caddy),
            Some(_) => None,
        }
    }

    // The client's IP. A missing or malformed header falls back to the socket address,
    // the proxy's own, so such requests share one key rather than escaping the limit.
    pub fn client_ip(self, headers: &HeaderMap, socket: SocketAddr) -> IpAddr {
        let from_header = match self {
            Self::None => None,
            Self::Cloudflare => {
                header(headers, "cf-connecting-ip").and_then(|value| value.trim().parse().ok())
            }
            Self::Caddy => header(headers, "x-forwarded-for")
                .and_then(|value| value.rsplit(',').next())
                .and_then(|value| value.trim().parse().ok()),
        };
        from_header.unwrap_or_else(|| socket.ip())
    }
}

// Only the last header of a name counts, as a proxy appends its own.
fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(name)
        .iter()
        .next_back()
        .and_then(|value| value.to_str().ok())
}

// What a rate limit counts: an IPv4 address in full, an IPv6 address by its /64, as one
// host usually holds a whole /64. An IPv4-mapped IPv6 address counts as its IPv4 address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IpKey(IpAddr);

impl IpKey {
    pub fn of(ip: IpAddr) -> Self {
        match ip {
            IpAddr::V4(v4) => Self(IpAddr::V4(v4)),
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) => Self(IpAddr::V4(v4)),
                None => {
                    let prefix = u128::from(v6) & !((1_u128 << 64) - 1);
                    Self(IpAddr::V6(Ipv6Addr::from(prefix)))
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use axum::http::HeaderValue;

    use super::*;

    fn socket() -> SocketAddr {
        "172.18.0.5:41000".parse().unwrap()
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(*name, HeaderValue::from_str(value).unwrap());
        }
        map
    }

    #[test]
    fn proxy_setting_parses_known_values_only() {
        assert_eq!(TrustedProxy::parse(None), Some(TrustedProxy::None));
        assert_eq!(TrustedProxy::parse(Some("")), Some(TrustedProxy::None));
        assert_eq!(
            TrustedProxy::parse(Some("cloudflare")),
            Some(TrustedProxy::Cloudflare),
        );
        assert_eq!(
            TrustedProxy::parse(Some("caddy")),
            Some(TrustedProxy::Caddy)
        );
        assert_eq!(TrustedProxy::parse(Some("nginx")), None);
        assert_eq!(TrustedProxy::parse(Some("Cloudflare")), None);
    }

    #[test]
    fn without_a_proxy_headers_are_ignored() {
        let sent = headers(&[
            ("cf-connecting-ip", "203.0.113.9"),
            ("x-forwarded-for", "203.0.113.9"),
        ]);
        assert_eq!(TrustedProxy::None.client_ip(&sent, socket()), socket().ip());
    }

    #[test]
    fn cloudflare_reads_cf_connecting_ip_not_forwarded_for() {
        let sent = headers(&[
            ("cf-connecting-ip", "203.0.113.9"),
            ("x-forwarded-for", "198.51.100.1"),
        ]);
        assert_eq!(
            TrustedProxy::Cloudflare.client_ip(&sent, socket()),
            IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9)),
        );
    }

    #[test]
    fn caddy_reads_the_rightmost_forwarded_for_entry() {
        // The client forged the first entry; Caddy appended the real one.
        let sent = headers(&[("x-forwarded-for", "10.0.0.1, 198.51.100.7")]);
        assert_eq!(
            TrustedProxy::Caddy.client_ip(&sent, socket()),
            IpAddr::V4(Ipv4Addr::new(198, 51, 100, 7)),
        );
        let repeated = headers(&[
            ("x-forwarded-for", "10.0.0.1"),
            ("x-forwarded-for", "2001:db8::1"),
        ]);
        assert_eq!(
            TrustedProxy::Caddy.client_ip(&repeated, socket()),
            "2001:db8::1".parse::<IpAddr>().unwrap(),
        );
    }

    #[test]
    fn a_missing_or_malformed_header_falls_back_to_the_socket() {
        assert_eq!(
            TrustedProxy::Cloudflare.client_ip(&HeaderMap::new(), socket()),
            socket().ip(),
        );
        let garbage = headers(&[("cf-connecting-ip", "not-an-ip")]);
        assert_eq!(
            TrustedProxy::Cloudflare.client_ip(&garbage, socket()),
            socket().ip(),
        );
        let empty_entry = headers(&[("x-forwarded-for", "198.51.100.7, ")]);
        assert_eq!(
            TrustedProxy::Caddy.client_ip(&empty_entry, socket()),
            socket().ip(),
        );
    }

    #[test]
    fn ipv4_keys_are_the_full_address() {
        let a = IpKey::of("198.51.100.7".parse().unwrap());
        let b = IpKey::of("198.51.100.8".parse().unwrap());
        assert_ne!(a, b);
        assert_eq!(a, IpKey::of("::ffff:198.51.100.7".parse().unwrap()));
    }

    #[test]
    fn ipv6_keys_are_the_64_bit_prefix() {
        let first = IpKey::of("2001:db8:1:2:aaaa::1".parse().unwrap());
        let same_64 = IpKey::of("2001:db8:1:2:ffff:ffff:ffff:ffff".parse().unwrap());
        let next_64 = IpKey::of("2001:db8:1:3::1".parse().unwrap());
        assert_eq!(first, same_64);
        assert_ne!(first, next_64);
    }
}
