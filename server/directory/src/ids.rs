// SPDX-License-Identifier: AGPL-3.0-only

//! Matrix identifiers as the directory accepts them.

use std::net::{IpAddr, Ipv6Addr};

/// Whether a text has only the characters of base64url, without padding.
pub fn is_b64url(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// 32 bytes as unpadded base64url: how the contracts write secrets and hashes.
pub fn is_b64url_32(s: &str) -> bool {
    s.len() == 43 && is_b64url(s)
}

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

fn host_text(host: &Host) -> String {
    match host {
        Host::Dns(name) => name.clone(),
        Host::Ip(IpAddr::V4(ip)) => ip.to_string(),
        Host::Ip(IpAddr::V6(ip)) => format!("[{ip}]"),
    }
}

/// An entry of the list of refused servers as the directory keeps it
/// (`BlockedServerEntry` in contracts/http/admin-governance.yaml): a host without a
/// port, which refuses that server on every port, or `*.` and a domain, which refuses
/// every server name below the domain but not the domain itself. None for anything
/// else, also for what no server name could match. An IPv6 address gets its usual
/// spelling, whichever was typed.
pub fn server_entry(text: &str) -> Option<String> {
    if text.bytes().any(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let (prefix, host) = match text.strip_prefix("*.") {
        Some(domain) => ("*.", domain),
        None => ("", text),
    };
    match ServerName::parse(host)? {
        ServerName { port: Some(_), .. } => None,
        ServerName {
            host: Host::Ip(_), ..
        } if !prefix.is_empty() => None,
        ServerName { host, .. } => Some(format!("{prefix}{}", host_text(&host))),
    }
}

/// Every entry that refuses this server: its host, and `*.` with each domain above it.
pub fn matching_entries(server_name: &str) -> Vec<String> {
    let Some(name) = ServerName::parse(server_name) else {
        return Vec::new();
    };
    let mut entries = vec![host_text(&name.host)];
    if let Host::Dns(host) = &name.host {
        let mut rest = host.as_str();
        while let Some((_, domain)) = rest.split_once('.') {
            entries.push(format!("*.{domain}"));
            rest = domain;
        }
    }
    entries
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
        let highest = ServerName::parse("host:65535").expect("the highest port");
        assert_eq!(highest.port, Some(65535));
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
            "host:000080",
            "host:+80",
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
        assert!(ServerName::parse(&"a".repeat(MAX_SERVER_NAME_LEN)).is_some());
        assert!(ServerName::parse(&"a".repeat(MAX_SERVER_NAME_LEN + 1)).is_none());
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
    fn entries_of_refused_servers() {
        for (typed, kept) in [
            ("spam.example", "spam.example"),
            ("*.spam.example", "*.spam.example"),
            ("*.example", "*.example"),
            ("203.0.113.7", "203.0.113.7"),
            ("[2001:db8:0:0::1]", "[2001:db8::1]"),
        ] {
            assert_eq!(server_entry(typed).as_deref(), Some(kept), "{typed}");
        }
        for bad in [
            "",
            "*",
            "*.",
            "*.*.example",
            "a.*.example",
            ".example",
            "*..example",
            "Spam.example",
            "spam.example:8448",
            "*.spam.example:8448",
            "[2001:db8::1]:8448",
            "*.203.0.113.7",
            "*.[2001:db8::1]",
            "2001:db8::1",
            "spam example",
        ] {
            assert_eq!(server_entry(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_entry_refuses_every_port_and_a_domain_all_names_below_it() {
        let refused = |entry: &str, name: &str| matching_entries(name).iter().any(|e| e == entry);
        for name in ["spam.example", "spam.example:8448", "spam.example:1"] {
            assert!(refused("spam.example", name), "{name}");
            assert!(!refused("*.spam.example", name), "{name}");
            assert!(refused("*.example", name), "{name}");
        }
        for name in ["a.spam.example", "b.a.spam.example:443"] {
            assert!(refused("*.spam.example", name), "{name}");
            assert!(!refused("spam.example", name), "{name}");
        }
        for name in ["notspam.example", "spam.example.org", "example"] {
            assert!(!refused("spam.example", name), "{name}");
            assert!(!refused("*.spam.example", name), "{name}");
        }
        assert!(refused("203.0.113.7", "203.0.113.7:8448"));
        assert!(!refused("*.113.7", "203.0.113.7"));
        assert!(refused("[2001:db8::1]", "[2001:db8:0::1]:8448"));
        assert_eq!(matching_entries("not a name"), Vec::<String>::new());
        assert_eq!(
            matching_entries("a.b.example:8448"),
            ["a.b.example", "*.b.example", "*.example"]
        );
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
