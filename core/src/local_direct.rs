//! Clean-room zero-VPN local loopback transport for iOS (`en0` Wi-Fi or `bridge100` Personal Hotspot).
//!
//! Uses a dual-stack IPv6 TCP socket (`AF_INET6`, `IPV6_V6ONLY = 0`) pinned to `lo0` via Darwin
//! `IPV6_BOUND_IF`, with IPv4-mapped IPv6 addresses (`::ffff:<iface_ip>` / `::ffff:0.0.0.0`) sourced
//! from a locally deliverable non-loopback, non-point-to-point IPv4 interface (`en0` for Wi-Fi or
//! `bridge100` when Personal Hotspot is enabled on cellular). Falls back seamlessly when unavailable.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV6};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use tokio::net::TcpStream;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalIface {
    pub name: String,
    pub ip: Ipv4Addr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectStrategy {
    MappedSelfSrcBoundLo0,
    MappedZeroSrcBoundLo0,
    MappedSelfUnboundSrcLo0,
    MappedZeroUnboundSrcLo0,
    PlainLoopback,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectRoute {
    pub iface_name: String,
    pub iface_ip: Ipv4Addr,
    pub strategy: DirectStrategy,
}

impl DirectRoute {
    pub fn describe(&self) -> String {
        let kind = if self.iface_name == "en0" {
            "Wi-Fi"
        } else if self.iface_name.starts_with("bridge") {
            "Hotspot"
        } else if self.iface_name == "lo0" {
            "Loopback"
        } else {
            &self.iface_name
        };
        format!("trực tiếp {kind} ({} · {}, 0 cần VPN)", self.iface_name, self.iface_ip)
    }
}

pub fn iface_priority(name: &str) -> u8 {
    if name == "en0" {
        0
    } else if name.starts_with("bridge") {
        1
    } else if name.starts_with("en") {
        2
    } else {
        3
    }
}

pub fn is_eligible_ipv4(name: &str, ip: Ipv4Addr, flags: u32) -> bool {
    const IFF_UP: u32 = 0x1;
    const IFF_LOOPBACK: u32 = 0x8;
    const IFF_POINTOPOINT: u32 = 0x10;
    const IFF_RUNNING: u32 = 0x40;

    if (flags & IFF_UP) == 0 || (flags & IFF_RUNNING) == 0 {
        return false;
    }
    if (flags & (IFF_LOOPBACK | IFF_POINTOPOINT)) != 0 {
        return false;
    }
    if name.starts_with("lo")
        || name.starts_with("pdp")
        || name.starts_with("utun")
        || name.starts_with("ipsec")
        || name.starts_with("awdl")
        || name.starts_with("llw")
    {
        return false;
    }
    let o = ip.octets();
    if ip.is_unspecified() || ip.is_loopback() || ip.is_link_local() || ip.is_multicast() || o[0] == 0 {
        return false;
    }
    true
}

pub fn sort_interfaces(ifaces: &mut [LocalIface]) {
    ifaces.sort_by(|a, b| {
        iface_priority(&a.name)
            .cmp(&iface_priority(&b.name))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.ip.cmp(&b.ip))
    });
}

fn route_cache() -> &'static Mutex<Option<DirectRoute>> {
    static CACHE: OnceLock<Mutex<Option<DirectRoute>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn cached_route() -> Option<DirectRoute> {
    route_cache().lock().ok().and_then(|g| g.clone())
}

fn store_route(route: Option<DirectRoute>) {
    if let Ok(mut g) = route_cache().lock() {
        *g = route;
    }
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
mod darwin {
    use super::*;
    use std::ffi::{c_char, c_void, CStr};
    use std::os::fd::AsRawFd;

    const AF_INET: u8 = 2;
    const SOL_SOCKET: i32 = 0xffff;
    const SO_NOSIGPIPE: i32 = 0x1022;
    const IPPROTO_IPV6: i32 = 41;
    const IPV6_V6ONLY: i32 = 27;
    const IPV6_BOUND_IF: i32 = 125;

    #[repr(C)]
    struct SockAddr {
        sa_len: u8,
        sa_family: u8,
        sa_data: [u8; 14],
    }

    #[repr(C)]
    struct SockAddrIn {
        sin_len: u8,
        sin_family: u8,
        sin_port: u16,
        sin_addr: u32,
        sin_zero: [u8; 8],
    }

    #[repr(C)]
    struct IfAddrs {
        ifa_next: *mut IfAddrs,
        ifa_name: *const c_char,
        ifa_flags: u32,
        ifa_addr: *mut SockAddr,
        ifa_netmask: *mut SockAddr,
        ifa_dstaddr: *mut SockAddr,
        ifa_data: *mut c_void,
    }

    extern "C" {
        fn getifaddrs(ifap: *mut *mut IfAddrs) -> i32;
        fn freeifaddrs(ifa: *mut IfAddrs);
        fn if_nametoindex(ifname: *const c_char) -> u32;
        fn setsockopt(
            socket: i32,
            level: i32,
            option_name: i32,
            option_value: *const c_void,
            option_len: u32,
        ) -> i32;
    }

    pub fn eligible_interfaces() -> Vec<LocalIface> {
        let mut head: *mut IfAddrs = std::ptr::null_mut();
        if unsafe { getifaddrs(&mut head) } != 0 || head.is_null() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut cur = head;
        while !cur.is_null() {
            let ifa = unsafe { &*cur };
            cur = ifa.ifa_next;
            if ifa.ifa_name.is_null() || ifa.ifa_addr.is_null() {
                continue;
            }
            let sa = unsafe { &*ifa.ifa_addr };
            if sa.sa_family != AF_INET {
                continue;
            }
            let name = unsafe { CStr::from_ptr(ifa.ifa_name) }
                .to_string_lossy()
                .into_owned();
            let sin = unsafe { &*(ifa.ifa_addr as *const SockAddrIn) };
            let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr));
            if is_eligible_ipv4(&name, ip, ifa.ifa_flags)
                && !out.iter().any(|x: &LocalIface| x.name == name && x.ip == ip)
            {
                out.push(LocalIface { name, ip });
            }
        }
        unsafe { freeifaddrs(head) };
        sort_interfaces(&mut out);
        out
    }

    fn lo0_index() -> Option<u32> {
        let idx = unsafe { if_nametoindex(b"lo0\0".as_ptr().cast::<c_char>()) };
        if idx > 0 { Some(idx) } else { None }
    }

    pub async fn connect_strategy(
        port: u16,
        iface_ip: Ipv4Addr,
        strategy: DirectStrategy,
        timeout: Duration,
    ) -> std::io::Result<TcpStream> {
        if strategy == DirectStrategy::PlainLoopback {
            return tokio::time::timeout(
                timeout,
                TcpStream::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, port))),
            )
            .await
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "direct loopback timeout"))?;
        }

        let lo0 = lo0_index().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "lo0 interface index unavailable")
        })?;
        let sock = tokio::net::TcpSocket::new_v6()?;
        let fd = sock.as_raw_fd();
        unsafe {
            let one: i32 = 1;
            let _ = setsockopt(
                fd,
                SOL_SOCKET,
                SO_NOSIGPIPE,
                (&one as *const i32).cast::<c_void>(),
                std::mem::size_of::<i32>() as u32,
            );
            let zero: i32 = 0;
            if setsockopt(
                fd,
                IPPROTO_IPV6,
                IPV6_V6ONLY,
                (&zero as *const i32).cast::<c_void>(),
                std::mem::size_of::<i32>() as u32,
            ) != 0
            {
                return Err(std::io::Error::last_os_error());
            }
            if setsockopt(
                fd,
                IPPROTO_IPV6,
                IPV6_BOUND_IF,
                (&lo0 as *const u32).cast::<c_void>(),
                std::mem::size_of::<u32>() as u32,
            ) != 0
            {
                return Err(std::io::Error::last_os_error());
            }
        }

        let (dst_v4, bind_src) = match strategy {
            DirectStrategy::MappedSelfSrcBoundLo0 => (iface_ip, Some(iface_ip)),
            DirectStrategy::MappedZeroSrcBoundLo0 => (Ipv4Addr::UNSPECIFIED, Some(iface_ip)),
            DirectStrategy::MappedSelfUnboundSrcLo0 => (iface_ip, None),
            DirectStrategy::MappedZeroUnboundSrcLo0 => (Ipv4Addr::UNSPECIFIED, None),
            DirectStrategy::PlainLoopback => unreachable!(),
        };

        if let Some(src_v4) = bind_src {
            let src_addr = SocketAddr::V6(SocketAddrV6::new(src_v4.to_ipv6_mapped(), 0, 0, 0));
            sock.bind(src_addr)?;
        }

        let dst_addr = SocketAddr::V6(SocketAddrV6::new(dst_v4.to_ipv6_mapped(), port, 0, 0));
        tokio::time::timeout(timeout, sock.connect(dst_addr))
            .await
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "direct lo0 connect timeout"))?
    }
}

#[cfg(not(any(target_os = "ios", target_os = "macos")))]
mod darwin {
    use super::*;

    pub fn eligible_interfaces() -> Vec<LocalIface> {
        Vec::new()
    }

    pub async fn connect_strategy(
        _port: u16,
        _iface_ip: Ipv4Addr,
        _strategy: DirectStrategy,
        _timeout: Duration,
    ) -> std::io::Result<TcpStream> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "direct local loopback is only available on iOS/macOS",
        ))
    }
}

pub fn eligible_interfaces() -> Vec<LocalIface> {
    darwin::eligible_interfaces()
}

pub async fn connect_with_route(
    route: &DirectRoute,
    port: u16,
    timeout: Duration,
) -> std::io::Result<TcpStream> {
    darwin::connect_strategy(port, route.iface_ip, route.strategy, timeout).await
}

pub async fn connect_direct_port(
    port: u16,
    per_try_timeout: Duration,
) -> Result<(TcpStream, DirectRoute), String> {
    let ifaces = eligible_interfaces();

    if let Some(prev) = cached_route() {
        let still_up = prev.strategy == DirectStrategy::PlainLoopback
            || ifaces
                .iter()
                .any(|x| x.name == prev.iface_name && x.ip == prev.iface_ip);
        if still_up {
            if let Ok(stream) = connect_with_route(&prev, port, per_try_timeout).await {
                return Ok((stream, prev));
            }
        }
        store_route(None);
    }

    let mut last_err = String::from("không có giao diện Wi-Fi (en0) hoặc Hotspot (bridge100)");
    let strategies = [
        DirectStrategy::MappedSelfSrcBoundLo0,
        DirectStrategy::MappedZeroSrcBoundLo0,
        DirectStrategy::MappedSelfUnboundSrcLo0,
    ];

    for iface in ifaces.iter().take(4) {
        for &strategy in &strategies {
            match darwin::connect_strategy(port, iface.ip, strategy, per_try_timeout).await {
                Ok(stream) => {
                    let route = DirectRoute {
                        iface_name: iface.name.clone(),
                        iface_ip: iface.ip,
                        strategy,
                    };
                    store_route(Some(route.clone()));
                    return Ok((stream, route));
                }
                Err(e) => {
                    last_err = format!("{} ({}): {e}", iface.name, iface.ip);
                }
            }
        }
    }

    for (strategy, name, ip) in [
        (DirectStrategy::MappedZeroUnboundSrcLo0, "lo0", Ipv4Addr::UNSPECIFIED),
        (DirectStrategy::PlainLoopback, "lo0", Ipv4Addr::LOCALHOST),
    ] {
        if let Ok(stream) = darwin::connect_strategy(port, ip, strategy, per_try_timeout).await {
            let route = DirectRoute {
                iface_name: name.to_string(),
                iface_ip: ip,
                strategy,
            };
            store_route(Some(route.clone()));
            return Ok((stream, route));
        }
    }

    Err(last_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_prioritizes_wifi_then_hotspot_bridge() {
        const UP_RUN: u32 = 0x1 | 0x40;
        const P2P: u32 = UP_RUN | 0x10;
        const LOOP: u32 = UP_RUN | 0x8;

        assert!(is_eligible_ipv4("en0", Ipv4Addr::new(192, 168, 1, 20), UP_RUN));
        assert!(is_eligible_ipv4("bridge100", Ipv4Addr::new(172, 20, 10, 1), UP_RUN));
        assert!(!is_eligible_ipv4("pdp_ip0", Ipv4Addr::new(10, 20, 30, 40), P2P));
        assert!(!is_eligible_ipv4("utun7", Ipv4Addr::new(10, 7, 0, 10), P2P));
        assert!(!is_eligible_ipv4("lo0", Ipv4Addr::new(127, 0, 0, 1), LOOP));

        let mut list = vec![
            LocalIface { name: "en2".into(), ip: Ipv4Addr::new(10, 0, 0, 2) },
            LocalIface { name: "bridge100".into(), ip: Ipv4Addr::new(172, 20, 10, 1) },
            LocalIface { name: "en0".into(), ip: Ipv4Addr::new(192, 168, 1, 5) },
        ];
        sort_interfaces(&mut list);
        assert_eq!(list[0].name, "en0");
        assert_eq!(list[1].name, "bridge100");
        assert_eq!(list[2].name, "en2");
    }
}
