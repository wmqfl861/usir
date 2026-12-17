// SPDX-License-Identifier: AGPL-3.0-only

//! The network interfaces of this phone: which of their addresses go into
//! an invite, and which addresses of an invite are on one of their subnets.

use std::io;
use std::net::{IpAddr, SocketAddr};

use rtc_shared::ifaces::{self, NextHop};
use usir_types::transport::local_address_allowed;

/// One address of one network interface, as the system reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct InterfaceAddress {
    /// The address.
    pub(crate) ip: IpAddr,
    /// The length of the network prefix, from the netmask.
    pub(crate) prefix: u8,
    /// Whether the interface is a point-to-point link, like mobile data on
    /// some phones or a VPN: not a local network.
    pub(crate) point_to_point: bool,
}

/// The addresses of this phone's network interfaces. Addresses without a
/// netmask, or with one that is not a prefix, are left out: their subnet
/// is unknown.
pub(crate) fn system() -> io::Result<Vec<InterfaceAddress>> {
    let mut addresses = Vec::new();
    for entry in ifaces::ifaces()? {
        let (Some(address), Some(mask)) = (entry.addr, entry.mask) else {
            continue;
        };
        let Some(prefix) = prefix_len(address.ip(), mask.ip()) else {
            continue;
        };
        addresses.push(InterfaceAddress {
            ip: address.ip(),
            prefix,
            point_to_point: matches!(entry.hop, Some(NextHop::Destination(_))),
        });
    }
    Ok(addresses)
}

/// The length of the prefix that `mask` stands for, if it is one, of the
/// same family as `ip`.
pub(crate) fn prefix_len(ip: IpAddr, mask: IpAddr) -> Option<u8> {
    let (bits, width) = match (ip, mask) {
        (IpAddr::V4(_), IpAddr::V4(mask)) => (u128::from(u32::from(mask)) << 96, 32),
        (IpAddr::V6(_), IpAddr::V6(mask)) => (u128::from(mask), 128),
        _ => return None,
    };
    let ones = bits.leading_ones();
    // Contiguous: nothing set after the leading ones.
    if bits.checked_shl(ones).unwrap_or(0) != 0 || ones > width {
        return None;
    }
    u8::try_from(ones).ok()
}

/// The address as a 128-bit number, IPv4 in the top 32 bits, and the width
/// of its family.
fn bits(ip: IpAddr) -> (u128, u32) {
    match ip {
        IpAddr::V4(v4) => (u128::from(u32::from(v4)) << 96, 32),
        IpAddr::V6(v6) => (u128::from(v6), 128),
    }
}

/// The mask of a prefix of `prefix` bits, in the layout of [`bits`].
fn mask(prefix: u8) -> u128 {
    match prefix {
        0 => 0,
        p => u128::MAX << (128 - u32::from(p.min(128))),
    }
}

fn same_family(a: IpAddr, b: IpAddr) -> bool {
    a.is_ipv4() == b.is_ipv4()
}

/// The subnet of `ip` with `prefix`: its network bits and the prefix.
fn subnet(ip: IpAddr, prefix: u8) -> (bool, u128, u8) {
    (ip.is_ipv4(), bits(ip).0 & mask(prefix), prefix)
}

/// Whether `ip` may be used: what an invite allows, and loopback in tests.
fn usable(ip: IpAddr, loopback: bool) -> bool {
    local_address_allowed(&SocketAddr::new(ip, 1)) || (loopback && ip.is_loopback())
}

/// The order addresses go into an invite: private IPv4 first, the usual
/// address on a home or office network; then IPv6 unique local and global
/// addresses; then any other IPv4 address (link-local, shared or public);
/// then the rest.
fn rank(ip: IpAddr) -> u8 {
    match ip {
        IpAddr::V4(v4) if v4.is_private() || v4.is_loopback() => 0,
        IpAddr::V6(v6) if v6.is_unique_local() => 1,
        IpAddr::V6(v6) if v6.segments()[0] & 0xe000 == 0x2000 => 2,
        IpAddr::V4(_) => 3,
        IpAddr::V6(_) => 4,
    }
}

/// The addresses to listen on and put into an invite, best first: one per
/// subnet, from interfaces that are not point-to-point links. The caller
/// keeps the first [`usir_types::transport::MAX_LOCAL_ADDRESSES`] it can
/// listen on.
pub(crate) fn invite_addresses(interfaces: &[InterfaceAddress], loopback: bool) -> Vec<IpAddr> {
    let mut candidates: Vec<&InterfaceAddress> = interfaces
        .iter()
        .filter(|a| !a.point_to_point && usable(a.ip, loopback))
        .collect();
    candidates.sort_by_key(|a| rank(a.ip));
    let mut subnets = Vec::new();
    let mut chosen = Vec::new();
    for address in candidates {
        let net = subnet(address.ip, address.prefix);
        if !subnets.contains(&net) {
            subnets.push(net);
            chosen.push(address.ip);
        }
    }
    chosen
}

/// Whether `ip` is a host on the subnet of one of `interfaces`, other than
/// point-to-point links (and loopback, outside tests): the network and
/// broadcast addresses of an IPv4 subnet and the all-zero host of an IPv6
/// one are not hosts.
pub(crate) fn on_local_subnet(ip: IpAddr, interfaces: &[InterfaceAddress], loopback: bool) -> bool {
    interfaces.iter().any(|a| {
        if a.point_to_point || !same_family(a.ip, ip) || (a.ip.is_loopback() && !loopback) {
            return false;
        }
        let mask = mask(a.prefix);
        let (target, width) = bits(ip);
        if bits(a.ip).0 & mask != target & mask {
            return false;
        }
        let host = target & !mask;
        // For IPv4 the host bits are the top 32 bits of the low part.
        let host_mask = !mask & (u128::MAX << (128 - width));
        match ip {
            // /31 and /32 have no network or broadcast address.
            IpAddr::V4(_) if a.prefix < 31 => host != 0 && host != host_mask,
            IpAddr::V4(_) => true,
            IpAddr::V6(_) => a.prefix == 128 || host != 0,
        }
    })
}
