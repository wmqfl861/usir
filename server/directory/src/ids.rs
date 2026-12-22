// SPDX-License-Identifier: AGPL-3.0-only

//! Matrix identifiers as the directory accepts them.

use std::net::{IpAddr, Ipv6Addr};

/// Maximum length of a server name, as in the Matrix grammar.
pub const MAX_SERVER_NAME_LEN: usize = 255;

/// The host part of a server name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Host {
    /// A DNS name, lowercased.
    Dns(String),
    /// An IPv4 or IPv6 literal.
    Ip(IpAddr),
}

/// A parsed Matrix server name: `host[:port]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerName {
    pub host: Host,
    pub port: Option<u16>,
}

impl ServerName {
    /// Parses a server name with the grammar of the Matrix appendices:
    /// a DNS name, an IPv4 literal or a bracketed IPv6 literal, with an
    /// optional port.
    pub fn parse(s: &str) -> Option<ServerName> {
        if s.is_empty() || s.len() > MAX_SERVER_NAME_LEN {
            return None;
        }
        let (host_part, port) = if let Some(rest) = s.strip_prefix('[') {
            let end = rest.find(']')?;
            let ip: Ipv6Addr = rest[..end].parse().ok()?;
            let after = &rest[end + 1..];
            let port = match after {
                "" => None,
                p => Some(parse_port(p.strip_prefix(':')?)?),
            };
            return Some(ServerName {
                host: Host::Ip(IpAddr::V6(ip)),
                port,
            });
        } else {
            match s.rsplit_once(':') {
                Some((h, p)) => (h, Some(parse_port(p)?)),
                None => (s, None),
            }
        };
        if host_part.is_empty()
            || !host_part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        {
            return None;
        }
        // A dotted quad is an IPv4 literal; anything else is a DNS name.
        if host_part.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            let ip = host_part.parse().ok()?;
            return Some(ServerName {
                host: Host::Ip(IpAddr::V4(ip)),
                port,
            });
        }
        if host_part.starts_with('.') || host_part.ends_with('.') || host_part.contains("..") {
            return None;
        }
        Some(ServerName {
            host: Host::Dns(host_part.to_ascii_lowercase()),
            port,
        })
    }
}

fn parse_port(p: &str) -> Option<u16> {
    if p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match p.parse::<u16>() {
        Ok(0) | Err(_) => None,
        Ok(port) => Some(port),
    }
}

/// Whether `s` is the name of a server: lower case only, as the contracts
/// have it (`server_name` in `contracts/events/defs.schema.json`), so that a
/// server has one name and names compare byte by byte. The host a
/// `.well-known` file delegates to is no such name and may have capitals; it
/// goes through [`ServerName::parse`] alone.
pub fn is_server_name(s: &str) -> bool {
    !s.bytes().any(|b| b.is_ascii_uppercase()) && ServerName::parse(s).is_some()
}

/// Whether `s` is a room ID of a room version that derives room IDs from the
/// create event (room version 12): `!` and the unpadded base64url of a
/// SHA-256 hash, 43 characters.
pub fn is_hashed_room_id(s: &str) -> bool {
    match s.strip_prefix('!') {
        Some(rest) => {
            rest.len() == 43
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        }
        None => false,
    }
}

/// The server name part of a Matrix user ID (`@localpart:server_name`), if
/// the user ID is well formed.
pub fn user_server_name(user_id: &str) -> Option<&str> {
    let rest = user_id.strip_prefix('@')?;
    let (localpart, server) = rest.split_once(':')?;
    if localpart.is_empty() || !is_server_name(server) {
        return None;
    }
    Some(server)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_server_names() {
        let s = ServerName::parse("Hs1.Usir.Test:8448").expect("valid");
        assert_eq!(s.host, Host::Dns("hs1.usir.test".into()));
        assert_eq!(s.port, Some(8448));
        assert_eq!(
            ServerName::parse("1.2.3.4").expect("v4").host,
            Host::Ip("1.2.3.4".parse().expect("ip"))
        );
        let v6 = ServerName::parse("[2001:db8::1]:443").expect("v6");
        assert_eq!(v6.host, Host::Ip("2001:db8::1".parse().expect("ip")));
        assert_eq!(v6.port, Some(443));
    }

    #[test]
    fn rejects_bad_server_names() {
        for bad in [
            "",
            "a b",
            "host:",
            "host:0",
            "host:65536",
            "host:123456",
            "[::1",
            "[zz::1]",
            "1.2.3.999",
            ".example",
            "ex..ample",
            "exa_mple",
            "user@host",
        ] {
            assert!(ServerName::parse(bad).is_none(), "{bad}");
        }
        assert!(ServerName::parse(&"a".repeat(256)).is_none());
    }

    #[test]
    fn servers_are_named_in_lower_case() {
        for name in [
            "hs1.usir.test",
            "hs1.usir.test:8448",
            "1.2.3.4",
            "[2001:db8::1]:443",
        ] {
            assert!(is_server_name(name), "{name}");
        }
        for name in [
            "Hs1.usir.test",
            "HS1.USIR.TEST:8448",
            "[2001:DB8::1]",
            "a b",
        ] {
            assert!(!is_server_name(name), "{name}");
        }
    }

    #[test]
    fn hashed_room_ids() {
        assert!(is_hashed_room_id(
            "!rc6MlFfypvz1vWbKpOUN3v5-zmP2vH7ZoX0uiA-1gCk"
        ));
        assert!(!is_hashed_room_id("!abc:hs1.usir.test"));
        assert!(!is_hashed_room_id(
            "$rc6MlFfypvz1vWbKpOUN3v5-zmP2vH7ZoX0uiA-1gCk"
        ));
        assert!(!is_hashed_room_id(
            "!rc6MlFfypvz1vWbKpOUN3v5+zmP2vH7ZoX0uiA/1gCk"
        ));
    }

    #[test]
    fn user_server_names() {
        assert_eq!(
            user_server_name("@svc:hs1.usir.test"),
            Some("hs1.usir.test")
        );
        assert_eq!(
            user_server_name("@svc:hs1.usir.test:8448"),
            Some("hs1.usir.test:8448")
        );
        assert_eq!(user_server_name("@svc:[::1]:8448"), Some("[::1]:8448"));
        assert_eq!(user_server_name("@svc:Hs1.usir.test"), None);
        assert_eq!(user_server_name("svc:hs1.usir.test"), None);
        assert_eq!(user_server_name("@:hs1.usir.test"), None);
        assert_eq!(user_server_name("@svc"), None);
    }
}
