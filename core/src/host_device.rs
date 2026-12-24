//! Loopback VPN (`10.7.0.1` via LocalDevVPN / StosVPN) host transport for Dopamine-S.
//! Supports BOTH:
//! - iOS 15.0 – 16.7.x (including iPhone 8 Plus iOS 16.7.12): Classic Lockdown (`10.7.0.1:62078` + `pairing.plist`)
//!   with explicit Darwin `IP_BOUND_IF` binding to the active `utun*` interface (`10.7.x.x`) so iOS 16 `configd`
//!   never misroutes loopback VPN packets onto Wi-Fi (`en0`).
//! - iOS 17.0 – 26.x: RemotePairing (`RPPairing` TLS-PSK tunnel + `RsdHandshake`)

use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::pin::Pin;
use std::time::Duration;

use idevice::afc::{opcode::AfcFopenMode, AfcClient};
use idevice::heartbeat::HeartbeatClient;
use idevice::house_arrest::HouseArrestClient;
use idevice::installation_proxy::InstallationProxyClient;
use idevice::lockdown::LockdownClient;
use idevice::misagent::MisagentClient;
use idevice::pairing_file::PairingFile;
use idevice::provider::IdeviceProvider;
use idevice::remote_pairing::{
    connect_tls_psk_tunnel_native, RemotePairingClient, RpPairingFile, RpPairingSocket,
};
use idevice::rsd::RsdHandshake;
use idevice::tcp::handle::AdapterHandle;
use idevice::{Idevice, IdeviceError, IdeviceService, RsdService};

pub const DEFAULT_TUNNEL_HOST: &str = "10.7.0.1";
pub const PAIRABLE_DISPLAY_NAME: &str = "Dopamine-S";
pub const LOCKDOWN_PORT: u16 = 62078;
pub const RP_PORT: u16 = 49152;

pub fn normalize_vpn_target(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_cidr = trimmed
        .split_once('/')
        .map(|(ip, _)| ip.trim())
        .unwrap_or(trimmed);
    match without_cidr {
        "" | "10.7.1.1" | "127.0.0.1" | "::1" | "localhost" => DEFAULT_TUNNEL_HOST.to_string(),
        other => other.to_string(),
    }
}

/// Discovers the active Darwin `utun*` interface carrying `10.7.x.x` (LocalDevVPN / StosVPN)
/// and returns `(ifname, ifindex, local_ipv4)`.
#[cfg(any(target_os = "ios", target_os = "macos"))]
pub fn find_loopback_utun(target_prefix: &str) -> Option<(String, u32, String)> {
    use std::ffi::CStr;
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut head) } != 0 || head.is_null() {
        return None;
    }
    let mut found = None;
    let mut cur = head;
    while !cur.is_null() {
        let ifa = unsafe { &*cur };
        cur = ifa.ifa_next;
        if ifa.ifa_name.is_null() || ifa.ifa_addr.is_null() {
            continue;
        }
        if (ifa.ifa_flags as i32 & libc::IFF_UP) == 0 {
            continue;
        }
        let name = unsafe { CStr::from_ptr(ifa.ifa_name) }
            .to_string_lossy()
            .into_owned();
        if !name.starts_with("utun") {
            continue;
        }
        let sa = unsafe { &*ifa.ifa_addr };
        if sa.sa_family as i32 != libc::AF_INET {
            continue;
        }
        let sin = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in) };
        let ip = std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)).to_string();
        if ip.starts_with(target_prefix) {
            let idx = unsafe { libc::if_nametoindex(ifa.ifa_name) };
            if idx > 0 {
                found = Some((name, idx, ip));
                break;
            }
        }
    }
    unsafe { libc::freeifaddrs(head) };
    found
}

#[cfg(not(any(target_os = "ios", target_os = "macos")))]
pub fn find_loopback_utun(_target_prefix: &str) -> Option<(String, u32, String)> {
    None
}

async fn connect_tcp_bound(
    addr: IpAddr,
    port: u16,
    ifindex: Option<u32>,
) -> std::io::Result<tokio::net::TcpStream> {
    let sock_addr = SocketAddr::new(addr, port);
    match addr {
        IpAddr::V4(_) => {
            let sock = tokio::net::TcpSocket::new_v4()?;
            #[cfg(any(target_os = "ios", target_os = "macos"))]
            if let Some(idx) = ifindex {
                use std::os::fd::AsRawFd;
                let rc = unsafe {
                    libc::setsockopt(
                        sock.as_raw_fd(),
                        libc::IPPROTO_IP,
                        libc::IP_BOUND_IF,
                        (&idx as *const u32).cast::<libc::c_void>(),
                        std::mem::size_of::<u32>() as libc::socklen_t,
                    )
                };
                if rc != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            #[cfg(not(any(target_os = "ios", target_os = "macos")))]
            let _ = ifindex;
            sock.connect(sock_addr).await
        }
        IpAddr::V6(_) => tokio::net::TcpStream::connect(sock_addr).await,
    }
}

/// Classic Lockdown `IdeviceProvider` that pins every TCP connection (port 62078 AND dynamic
/// service ports for `misagent`, `AFC`, `installation_proxy`) to the active LocalDevVPN `utun*`
/// interface via Darwin `IP_BOUND_IF`.
#[derive(Debug)]
pub struct BoundLoopbackProvider {
    pub addr: IpAddr,
    pub pairing_bytes: Vec<u8>,
    pub label: String,
    pub utun_name: Option<String>,
    pub utun_index: Option<u32>,
    pub utun_local_ip: Option<String>,
}

impl BoundLoopbackProvider {
    pub fn route_summary(&self) -> String {
        match (&self.utun_name, self.utun_index, &self.utun_local_ip) {
            (Some(name), Some(idx), Some(lip)) => {
                format!("{}:{} via {name}(if={idx}, local={lip})", self.addr, LOCKDOWN_PORT)
            }
            _ => format!("{}:{} (unbound)", self.addr, LOCKDOWN_PORT),
        }
    }
}

impl IdeviceProvider for BoundLoopbackProvider {
    fn connect(
        &self,
        port: u16,
    ) -> Pin<Box<dyn Future<Output = Result<Idevice, IdeviceError>> + Send>> {
        let addr = self.addr;
        let label = self.label.clone();
        let ifindex = self.utun_index;
        let is_wg_loopback = self
            .utun_local_ip
            .as_deref()
            .is_some_and(|ip| ip.starts_with("10.7."));
        let allow_direct = addr.to_string() == DEFAULT_TUNNEL_HOST;
        Box::pin(async move {
            // Priority 1: zero-VPN direct local loopback (`en0` Wi-Fi or `bridge100` Personal Hotspot).
            if allow_direct {
                if let Ok((stream, _route)) =
                    crate::local_direct::connect_direct_port(port, Duration::from_millis(650)).await
                {
                    return Ok(Idevice::new(Box::new(stream), label));
                }
            }
            let max_attempts: usize = if is_wg_loopback { 4 } else { 2 };
            let mut last_err: Option<std::io::Error> = None;
            for attempt in 0..max_attempts {
                if attempt > 0 {
                    if attempt == 1 && is_wg_loopback {
                        // Rebind local UDP 127.0.0.1:51820 if iOS revoked it across background suspension,
                        // giving WireGuard Network Extension time to finish Noise handshake re-keying.
                        let _ = tokio::task::spawn_blocking(crate::wg_loopback::ensure_bound_fresh).await;
                    }
                    tokio::time::sleep(Duration::from_millis(350 * (attempt as u64))).await;
                }
                match tokio::time::timeout(
                    Duration::from_secs(4),
                    connect_tcp_bound(addr, port, ifindex),
                )
                .await
                {
                    Ok(Ok(stream)) => return Ok(Idevice::new(Box::new(stream), label)),
                    Ok(Err(io_err)) => {
                        last_err = Some(io_err);
                    }
                    Err(_) => {
                        last_err = Some(std::io::Error::new(
                            std::io::ErrorKind::TimedOut,
                            format!("TCP connect timed out ({addr}:{port}, ifindex={ifindex:?})"),
                        ));
                    }
                }
            }
            Err(IdeviceError::Socket(last_err.unwrap_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("TCP connect failed ({addr}:{port}, ifindex={ifindex:?})"),
                )
            })))
        })
    }

    fn label(&self) -> &str {
        &self.label
    }

    fn get_pairing_file(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<PairingFile, IdeviceError>> + Send>> {
        let bytes = self.pairing_bytes.clone();
        Box::pin(async move { PairingFile::from_bytes(&bytes) })
    }
}

pub fn provider(host: &str, pairing_path: &str) -> Result<BoundLoopbackProvider, String> {
    let target = normalize_vpn_target(host);
    let addr: IpAddr = target
        .parse()
        .map_err(|_| format!("Địa chỉ VPN loopback không hợp lệ: {target}"))?;
    let pairing_bytes = std::fs::read(pairing_path).map_err(|e| {
        format!(
            "Không đọc được file ghép nối iPhone/iPad ({e}). Hãy chạy lại bộ cài USB 1 lần trên máy tính."
        )
    })?;
    PairingFile::from_bytes(&pairing_bytes).map_err(|e| {
        format!(
            "File ghép nối bị hỏng ({e}). Hãy chạy lại bộ cài USB (--pair-only) trên máy tính."
        )
    })?;

    let prefix = target
        .split('.')
        .take(2)
        .collect::<Vec<_>>()
        .join(".")
        + ".";
    let utun = find_loopback_utun(&prefix);
    let (utun_name, utun_index, utun_local_ip) = match utun {
        Some((n, i, lip)) => (Some(n), Some(i), Some(lip)),
        None => (None, None, None),
    };

    Ok(BoundLoopbackProvider {
        addr,
        pairing_bytes,
        label: PAIRABLE_DISPLAY_NAME.into(),
        utun_name,
        utun_index,
        utun_local_ip,
    })
}

/// True when `pairing_path` is an iOS 17+ `RPPairing` file rather than a classic Lockdown plist.
pub fn is_rp_pairing(path: &str) -> bool {
    match plist::Value::from_file(path) {
        Ok(plist::Value::Dictionary(d)) => {
            !d.contains_key("HostCertificate") && !d.contains_key("DeviceCertificate")
        }
        _ => false,
    }
}

pub async fn get_device_info_lockdown(
    p: &BoundLoopbackProvider,
) -> Result<(String, String, String), String> {
    let route = p.route_summary();

    // Stage 1: TCP connect to lockdownd:62078 bound to utun (with WireGuard handshake warmup retries)
    let mut ld = tokio::time::timeout(Duration::from_secs(18), LockdownClient::connect(p))
        .await
        .map_err(|_| {
            format!(
                "[TCP timeout] Không tới được {route}. Kiểm tra WireGuard (Loopback) hoặc LocalDevVPN đã bật."
            )
        })?
        .map_err(|e| {
            format!(
                "[TCP connect lỗi] Không kết nối được {route} ({e}). Kiểm tra WireGuard (Loopback) hoặc LocalDevVPN đã bật chưa."
            )
        })?;

    // Stage 2: Lockdown StartSession + TLS handshake
    let pf = p.get_pairing_file().await.map_err(|e| e.to_string())?;
    tokio::time::timeout(Duration::from_secs(8), ld.start_session(&pf))
        .await
        .map_err(|_| {
            format!(
                "[TLS timeout] Kết nối được {route} nhưng hết thời gian bắt tay TLS StartSession."
            )
        })?
        .map_err(|e| {
            format!(
                "[Pairing/TLS lỗi] Thiết bị từ chối file ghép nối trên {route} ({e}). Hãy chạy lại bộ cài USB chọn mục 2 (--pair-only)."
            )
        })?;

    // Stage 3: Paired GetValue
    let (name, udid, ver) = tokio::time::timeout(Duration::from_secs(6), async {
        let get = |v: Result<plist::Value, idevice::IdeviceError>| {
            v.ok()
                .and_then(|v| v.as_string().map(str::to_string))
                .unwrap_or_default()
        };
        let name = get(ld.get_value(Some("DeviceName"), None).await);
        let udid = get(ld.get_value(Some("UniqueDeviceID"), None).await);
        let ver = get(ld.get_value(Some("ProductVersion"), None).await);
        (name, udid, ver)
    })
    .await
    .map_err(|_| format!("[GetValue timeout] TLS OK nhưng không đọc kịp thông tin máy trên {route}."))?;

    if udid.is_empty() {
        return Err(format!("Thiết bị không trả về UDID qua {route}."));
    }
    Ok((if name.is_empty() { "iPhone".into() } else { name }, udid, ver))
}

async fn rp_connect(
    ip: IpAddr,
    cache: &str,
    allow_direct: bool,
) -> Result<(tokio::net::TcpStream, Option<crate::local_direct::DirectRoute>), String> {
    let mut first: Vec<u16> = std::fs::read_to_string(cache)
        .ok()
        .and_then(|x| x.trim().parse().ok())
        .into_iter()
        .collect();
    if !first.contains(&RP_PORT) {
        first.push(RP_PORT);
    }

    // 1. Try zero-VPN direct local loopback first (Wi-Fi `en0` or Personal Hotspot `bridge100`).
    if allow_direct {
        for &p in &first {
            if let Ok((s, route)) =
                crate::local_direct::connect_direct_port(p, Duration::from_millis(450)).await
            {
                return Ok((s, Some(route)));
            }
        }
        if let Ok((_ld, route)) =
            crate::local_direct::connect_direct_port(LOCKDOWN_PORT, Duration::from_millis(500)).await
        {
            let mut found = None;
            let mut port: u32 = 49153;
            while port <= 65535 && found.is_none() {
                let mut set = tokio::task::JoinSet::new();
                for p in port..(port + 64).min(65536) {
                    let p = p as u16;
                    if p == LOCKDOWN_PORT {
                        continue;
                    }
                    let r = route.clone();
                    set.spawn(async move {
                        crate::local_direct::connect_with_route(
                            &r,
                            p,
                            Duration::from_millis(220),
                        )
                        .await
                        .ok()
                        .map(|s| (p, s))
                    });
                }
                while let Some(res) = set.join_next().await {
                    if let Ok(Some((p, s))) = res {
                        if found.is_none() {
                            found = Some((p, s));
                        }
                    }
                }
                port += 64;
            }
            if let Some((p, s)) = found {
                let _ = std::fs::write(cache, p.to_string());
                return Ok((s, Some(route)));
            }
        }
    }

    // 2. Fallback: WireGuard / LocalDevVPN over utun*.
    let _ = tokio::task::spawn_blocking(crate::wg_loopback::ensure_bound_fresh).await;
    let utun_idx = find_loopback_utun("10.7.").map(|(_, idx, _)| idx);
    let try_port = |p: u16| async move {
        tokio::time::timeout(
            Duration::from_millis(800),
            connect_tcp_bound(ip, p, utun_idx),
        )
        .await
        .ok()?
        .ok()
    };
    for &p in &first {
        if let Some(s) = try_port(p).await {
            return Ok((s, None));
        }
    }
    let lockdown = tokio::time::timeout(
        Duration::from_millis(1500),
        connect_tcp_bound(ip, LOCKDOWN_PORT, utun_idx),
    )
    .await;
    if lockdown.is_err() {
        return Err(format!(
            "Không kết nối được thiết bị. Bật Wi-Fi hoặc Điểm truy cập cá nhân (0 cần VPN), hoặc bật WireGuard (Loopback · {ip}) rồi thử lại."
        ));
    }
    let mut found = None;
    let mut port: u32 = 49153;
    while port <= 65535 && found.is_none() {
        let mut set = tokio::task::JoinSet::new();
        for p in port..(port + 1024).min(65536) {
            let p = p as u16;
            if p == LOCKDOWN_PORT {
                continue;
            }
            set.spawn(async move {
                tokio::time::timeout(
                    Duration::from_millis(400),
                    connect_tcp_bound(ip, p, utun_idx),
                )
                .await
                .ok()
                .and_then(|r| r.ok())
                .map(|s| (p, s))
            });
        }
        while let Some(r) = set.join_next().await {
            if let Ok(Some((p, s))) = r {
                if found.is_none() {
                    found = Some((p, s));
                }
            }
        }
        port += 1024;
    }
    let (p, s) = found.ok_or_else(|| {
        format!("Đã tới được máy nhưng không thấy cổng RemotePairing trên {ip}.")
    })?;
    let _ = std::fs::write(cache, p.to_string());
    Ok((s, None))
}

pub async fn connect_rsd(
    host: &str,
    pairing_path: &str,
) -> Result<(AdapterHandle, RsdHandshake), String> {
    let target = normalize_vpn_target(host);
    let ip: IpAddr = target
        .parse()
        .map_err(|_| format!("Địa chỉ VPN không hợp lệ: {target}"))?;
    let allow_direct = target == DEFAULT_TUNNEL_HOST;
    let mut rpf = RpPairingFile::read_from_file(pairing_path)
        .await
        .map_err(|e| format!("Không đọc được file RPPairing: {e}"))?;
    let cache = format!("{pairing_path}.rpport");
    let had_cache = Path::new(&cache).exists();
    let utun_idx = find_loopback_utun("10.7.").map(|(_, idx, _)| idx);
    let fut = async {
        let (stream, mut direct_route) = rp_connect(ip, &cache, allow_direct).await?;
        let mut rpc = RemotePairingClient::new(RpPairingSocket::new(stream), PAIRABLE_DISPLAY_NAME);
        if let Err(first_err) = rpc.attempt_pair_verify().await {
            let _ = std::fs::remove_file(&cache);
            if had_cache {
                let (retry_stream, retry_route) = rp_connect(ip, &cache, allow_direct).await?;
                direct_route = retry_route;
                rpc = RemotePairingClient::new(
                    RpPairingSocket::new(retry_stream),
                    PAIRABLE_DISPLAY_NAME,
                );
                rpc.attempt_pair_verify()
                    .await
                    .map_err(|e| format!("pair-verify lỗi: {e}"))?;
            } else {
                return Err(format!("pair-verify lỗi: {first_err}"));
            }
        }
        rpc.validate_pairing(&mut rpf).await.map_err(|_| {
            "Thiết bị không còn chấp nhận file ghép nối này — hãy chạy lại bộ cài USB (--pair-only)."
                .to_string()
        })?;
        let port = rpc
            .create_tcp_listener()
            .await
            .map_err(|e| format!("Không mở được cổng tunnel: {e}"))?;
        let ts = if let Some(ref route) = direct_route {
            match crate::local_direct::connect_with_route(route, port, Duration::from_secs(4)).await {
                Ok(s) => s,
                Err(_) => crate::local_direct::connect_direct_port(port, Duration::from_secs(2))
                    .await
                    .map(|(s, _)| s)
                    .map_err(|e| format!("Không kết nối được tunnel trực tiếp ({}): {e}", route.describe()))?,
            }
        } else {
            connect_tcp_bound(ip, port, utun_idx)
                .await
                .map_err(|e| format!("Không kết nối được tunnel: {e}"))?
        };
        let tunnel = connect_tls_psk_tunnel_native(ts, rpc.encryption_key())
            .await
            .map_err(|e| format!("Tunnel TLS-PSK lỗi: {e}"))?;
        let client: IpAddr = tunnel.info.client_address.parse().map_err(|e| format!("{e}"))?;
        let server: IpAddr = tunnel.info.server_address.parse().map_err(|e| format!("{e}"))?;
        let mtu = tunnel.info.mtu as usize;
        let rsd_port = tunnel.info.server_rsd_port;
        let mut adapter =
            idevice::tcp::adapter::Adapter::new(Box::new(tunnel.into_inner()), client, server);
        adapter.set_mss(mtu.saturating_sub(60));
        let mut adapter = adapter.to_async_handle();
        let rsd = adapter
            .connect(rsd_port)
            .await
            .map_err(|e| format!("RSD connect: {e}"))?;
        let hs = RsdHandshake::new(rsd)
            .await
            .map_err(|e| format!("RSD handshake: {e}"))?;
        Ok::<_, String>((adapter, hs))
    };
    tokio::time::timeout(Duration::from_secs(60), fut)
        .await
        .map_err(|_| "Hết thời gian chờ tunnel RemotePairing. Hãy thử lại.".to_string())?
}

pub fn rsd_prop(hs: &RsdHandshake, key: &str) -> String {
    hs.properties
        .get(key)
        .and_then(|v| v.as_string())
        .unwrap_or("")
        .to_string()
}

/// RAII guard for an active Classic Lockdown `com.apple.mobile.heartbeat` (Marco/Polo) session.
/// On iOS 15–16 over TCP/Wi-Fi/LocalDevVPN, `lockdownd` immediately drops any spawned service
/// (`misagent`, `afc`, `installation_proxy`) unless a heartbeat session is actively answering
/// `Marco` with `Polo`. Keep ONE guard alive for the entire operation and drop it LAST.
pub struct ClassicHeartbeatGuard {
    handle: tokio::task::JoinHandle<()>,
    pub summary: String,
}

impl Drop for ClassicHeartbeatGuard {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

pub async fn start_classic_heartbeat_for_provider(
    p: &BoundLoopbackProvider,
) -> Result<ClassicHeartbeatGuard, String> {
    let route = p.route_summary();
    let (mut hb, port, ssl) = connect_classic_service::<HeartbeatClient>(p, "heartbeat").await?;
    let mut interval = 15u64;
    if let Ok(Ok(first_interval)) =
        tokio::time::timeout(Duration::from_millis(1200), hb.get_marco(5)).await
    {
        interval = first_interval.clamp(5, 60);
        let _ = hb.send_polo().await;
    }
    let summary = format!("{route} -> heartbeat port={port} ssl={ssl}");
    let handle = tokio::spawn(async move {
        loop {
            match hb.get_marco(interval.saturating_add(10)).await {
                Ok(next_interval) => {
                    interval = next_interval.clamp(5, 60);
                    if hb.send_polo().await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    tokio::time::sleep(Duration::from_millis(80)).await;
    Ok(ClassicHeartbeatGuard { handle, summary })
}

pub async fn start_classic_heartbeat(
    host: &str,
    pairing_path: &str,
) -> Result<Option<ClassicHeartbeatGuard>, String> {
    if is_rp_pairing(pairing_path) {
        return Ok(None);
    }
    let p = provider(host, pairing_path)?;
    let guard = start_classic_heartbeat_for_provider(&p).await?;
    Ok(Some(guard))
}

fn fmt_idevice_err(e: &IdeviceError) -> String {
    match e {
        IdeviceError::Socket(io) => format!("socket io ({:?}: {io})", io.kind()),
        other => other.to_string(),
    }
}

/// Stage-aware Classic Lockdown service connector that preserves exact stage, port, SSL flag,
/// bound `utun*` interface, and underlying error across Lockdown -> StartService -> Service TCP/TLS.
pub async fn connect_classic_service<S: IdeviceService>(
    p: &BoundLoopbackProvider,
    label: &str,
) -> Result<(S, u16, bool), String> {
    let route = p.route_summary();
    let svc_name = S::service_name();

    let mut ld = tokio::time::timeout(Duration::from_secs(18), LockdownClient::connect(p))
        .await
        .map_err(|_| format!("[{label}/Lockdown TCP timeout] Không tới được {route}."))?
        .map_err(|e| format!("[{label}/Lockdown TCP lỗi] {route}: {}", fmt_idevice_err(&e)))?;

    let pf = p
        .get_pairing_file()
        .await
        .map_err(|e| format!("[{label}/Pairing lỗi] {}", fmt_idevice_err(&e)))?;

    let legacy = tokio::time::timeout(Duration::from_secs(8), ld.start_session(&pf))
        .await
        .map_err(|_| format!("[{label}/Lockdown TLS timeout] {route}."))?
        .map_err(|e| format!("[{label}/Lockdown TLS lỗi] {route}: {}", fmt_idevice_err(&e)))?;

    let (port, ssl) = tokio::time::timeout(Duration::from_secs(8), ld.start_service(svc_name.clone()))
        .await
        .map_err(|_| format!("[{label}/StartService timeout] {svc_name} trên {route}."))?
        .map_err(|e| format!("[{label}/StartService lỗi] {svc_name} trên {route}: {}", fmt_idevice_err(&e)))?;

    let svc_route = match (&p.utun_name, p.utun_index, &p.utun_local_ip) {
        (Some(name), Some(idx), Some(lip)) => {
            format!("{}:{port} via {name}(if={idx}, local={lip}, ssl={ssl})", p.addr)
        }
        _ => format!("{}:{port} (unbound, ssl={ssl})", p.addr),
    };

    let mut dev = tokio::time::timeout(Duration::from_secs(18), p.connect(port))
        .await
        .map_err(|_| format!("[{label}/Service TCP timeout] Không tới được {svc_route}."))?
        .map_err(|e| format!("[{label}/Service TCP lỗi] {svc_route}: {}", fmt_idevice_err(&e)))?;

    if ssl {
        tokio::time::timeout(Duration::from_secs(8), dev.start_session(&pf, legacy))
            .await
            .map_err(|_| format!("[{label}/Service TLS timeout] {svc_route}."))?
            .map_err(|e| format!("[{label}/Service TLS lỗi] {svc_route}: {}", fmt_idevice_err(&e)))?;
    }

    let client = S::from_stream(dev)
        .await
        .map_err(|e| format!("[{label}/Init lỗi] {svc_route}: {}", fmt_idevice_err(&e)))?;
    Ok((client, port, ssl))
}

pub async fn get_device_info_basic(
    host: &str,
    pairing_path: &str,
) -> Result<serde_json::Value, String> {
    if is_rp_pairing(pairing_path) {
        let (_a, hs) = connect_rsd(host, pairing_path).await?;
        let name = rsd_prop(&hs, "DeviceName");
        return Ok(serde_json::json!({
            "name": if name.is_empty() { "iPhone/iPad".to_string() } else { name },
            "udid": rsd_prop(&hs, "UniqueDeviceID"),
            "ios": rsd_prop(&hs, "OSVersion"),
            "mode": "remote_pairing",
        }));
    }
    let p = provider(host, pairing_path)?;
    let route = p.route_summary();
    let (name, udid, ios) = get_device_info_lockdown(&p).await?;
    Ok(serde_json::json!({
        "name": name,
        "udid": udid,
        "ios": ios,
        "mode": format!("lockdown ({route})"),
    }))
}

pub async fn get_device_info(host: &str, pairing_path: &str) -> Result<serde_json::Value, String> {
    if is_rp_pairing(pairing_path) {
        return get_device_info_basic(host, pairing_path).await;
    }
    let p = provider(host, pairing_path)?;
    let route = p.route_summary();
    let (name, udid, ios) = get_device_info_lockdown(&p).await?;
    let svc_probe = match start_classic_heartbeat_for_provider(&p).await {
        Ok(_hb_guard) => match connect_classic_service::<MisagentClient>(&p, "misagent").await {
            Ok((mut client, port, ssl)) => match tokio::time::timeout(Duration::from_secs(6), client.copy_all()).await {
                Ok(Ok(list)) => format!("heartbeat+misagent OK port={port} ssl={ssl} profiles={}", list.len()),
                Ok(Err(e)) => format!("misagent port={port} copy_all ERR: {}", fmt_idevice_err(&e)),
                Err(_) => format!("misagent port={port} copy_all timeout"),
            },
            Err(e) => format!("misagent ERR: {e}"),
        },
        Err(e) => format!("heartbeat ERR: {e}"),
    };
    Ok(serde_json::json!({
        "name": name,
        "udid": udid,
        "ios": ios,
        "mode": format!("lockdown ({route}; {svc_probe})"),
        "service_probe": svc_probe,
    }))
}

pub async fn connect_misagent(
    host: &str,
    pairing_path: &str,
) -> Result<(MisagentClient, Option<AdapterHandle>, String), String> {
    if is_rp_pairing(pairing_path) {
        let (mut adapter, mut hs) = connect_rsd(host, pairing_path).await?;
        let client = MisagentClient::connect_rsd(&mut adapter, &mut hs)
            .await
            .map_err(|e| format!("Không mở được misagent (RemotePairing): {e}"))?;
        return Ok((client, Some(adapter), "RemotePairing RSD".into()));
    }
    let p = provider(host, pairing_path)?;
    let route = p.route_summary();
    let (client, port, ssl) = connect_classic_service::<MisagentClient>(&p, "misagent").await?;
    Ok((
        client,
        None,
        format!("{route} -> misagent port={port} ssl={ssl}"),
    ))
}

pub async fn connect_afc_classic(
    host: &str,
    pairing_path: &str,
) -> Result<(AfcClient, String), String> {
    let p = provider(host, pairing_path)?;
    let route = p.route_summary();
    let (client, port, ssl) = connect_classic_service::<AfcClient>(&p, "afc").await?;
    Ok((client, format!("{route} -> afc port={port} ssl={ssl}")))
}

pub async fn connect_installation_proxy_classic(
    host: &str,
    pairing_path: &str,
) -> Result<(InstallationProxyClient, String), String> {
    let p = provider(host, pairing_path)?;
    let route = p.route_summary();
    let (client, port, ssl) =
        connect_classic_service::<InstallationProxyClient>(&p, "installation_proxy").await?;
    Ok((
        client,
        format!("{route} -> installation_proxy port={port} ssl={ssl}"),
    ))
}

/// Validates either a Classic Lockdown `pairing.plist` (iOS 15–16) or RemotePairing `RPPairing`
/// (iOS 17–26) file before importing it into private storage.
pub fn validate_pairing_file_path(path: &str) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Không đọc được file ghép nối: {e}"))?;
    if bytes.is_empty() || bytes.len() > 128 * 1024 {
        return Err("Kích thước file ghép nối không hợp lệ (rỗng hoặc > 128 KB).".into());
    }
    let val = plist::from_bytes::<plist::Value>(&bytes)
        .map_err(|e| format!("File không phải định dạng plist hợp lệ: {e}"))?;
    let dict = val
        .as_dictionary()
        .ok_or_else(|| "Nội dung file ghép nối không phải plist dictionary.".to_string())?;
    if dict.contains_key("HostCertificate") && dict.contains_key("DeviceCertificate") {
        PairingFile::from_bytes(&bytes)
            .map_err(|e| format!("File Classic Lockdown pairing.plist bị lỗi: {e}"))?;
        return Ok("Classic Lockdown (iOS 15–16 · 10.7.0.1:62078)".into());
    }
    if dict.contains_key("remoteUnlockHostKey")
        || dict.contains_key("peer_id")
        || dict.contains_key("local_id")
        || dict.contains_key("udid")
        || dict.contains_key("identifier")
    {
        return Ok("RemotePairing TLS-PSK (iOS 17–26 · 10.7.0.1)".into());
    }
    Err("File plist này không chứa chứng chỉ ghép nối Lockdown hay RemotePairing.".into())
}

async fn write_afc_file(afc: &mut AfcClient, remote_path: &str, data: &[u8]) -> Result<(), String> {
    let mut handle = afc
        .open(remote_path.to_string(), AfcFopenMode::WrOnly)
        .await
        .map_err(|e| format!("HouseArrest AFC open({remote_path}): {}", fmt_idevice_err(&e)))?;
    let write_res = handle.write_entire(data).await;
    let close_res = handle.close().await;
    write_res.map_err(|e| format!("HouseArrest AFC write({remote_path}): {}", fmt_idevice_err(&e)))?;
    close_res.map_err(|e| format!("HouseArrest AFC close({remote_path}): {}", fmt_idevice_err(&e)))?;
    Ok(())
}

fn sha256_hex_str(input: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, input.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest.as_ref() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Transfers `pairing.plist`, `installation-identity.json`, and the local RSA signing key into a
/// newly installed Free-Apple-ID copy of Dopamine-S / Dopamine-RH over `LocalDevVPN` (`10.7.0.1`)
/// via `HouseArrest` (`vend_documents`) so the user never needs a PC after cross-profile migration.
#[allow(clippy::too_many_arguments)]
pub async fn transfer_migration_setup_files(
    host: &str,
    pairing_path: &str,
    storage_dir: &Path,
    target_bundle_id: &str,
    team_id: &str,
    apple_id: &str,
    udid: &str,
    ios_version: &str,
) -> Result<(), String> {
    let pairing_bytes =
        std::fs::read(pairing_path).map_err(|e| format!("Không đọc được pairing.plist gốc: {e}"))?;
    let email_hash = sha256_hex_str(apple_id);
    let key_bytes = std::fs::read(storage_dir.join(&email_hash).join("key")).ok();

    let (mut afc, _keep_adapter) = if is_rp_pairing(pairing_path) {
        let (mut adapter, mut hs) = connect_rsd(host, pairing_path).await?;
        let ha = HouseArrestClient::connect_rsd(&mut adapter, &mut hs)
            .await
            .map_err(|e| format!("HouseArrest (RSD): {}", fmt_idevice_err(&e)))?;
        let afc = ha
            .vend_documents(target_bundle_id)
            .await
            .map_err(|e| format!("HouseArrest vend_documents({target_bundle_id}): {}", fmt_idevice_err(&e)))?;
        (afc, Some(adapter))
    } else {
        let p = provider(host, pairing_path)?;
        let (ha, _port, _ssl) = connect_classic_service::<HouseArrestClient>(&p, "house_arrest").await?;
        let afc = ha
            .vend_documents(target_bundle_id)
            .await
            .map_err(|e| format!("HouseArrest vend_documents({target_bundle_id}): {}", fmt_idevice_err(&e)))?;
        (afc, None)
    };

    let _ = afc.mk_dir("/Documents/Storage").await;
    write_afc_file(&mut afc, "/Documents/Storage/pairing.plist", &pairing_bytes).await?;

    let mode_label = if is_rp_pairing(pairing_path) {
        "RemotePairing TLS-PSK (iOS 17–26)"
    } else {
        "Classic Lockdown (iOS 15–16)"
    };
    let id_json = serde_json::json!({
        "bundle_id": target_bundle_id,
        "team_id": team_id,
        "apple_id": apple_id,
        "udid": udid,
        "ios_version": ios_version,
        "pairing_mode": mode_label,
    })
    .to_string();
    write_afc_file(
        &mut afc,
        "/Documents/Storage/installation-identity.json",
        id_json.as_bytes(),
    )
    .await?;

    if let Some(kb) = key_bytes {
        let key_dir = format!("/Documents/Storage/{email_hash}");
        let _ = afc.mk_dir(&key_dir).await;
        write_afc_file(&mut afc, &format!("{key_dir}/key"), &kb).await?;
    }

    Ok(())
}

pub async fn verify_installed_bundle(
    host: &str,
    pairing_path: &str,
    bundle_id: &str,
) -> Result<serde_json::Value, String> {
    let apps = if is_rp_pairing(pairing_path) {
        let (mut adapter, mut hs) = connect_rsd(host, pairing_path).await?;
        let mut ip = InstallationProxyClient::connect_rsd(&mut adapter, &mut hs)
            .await
            .map_err(|e| format!("installation_proxy (RSD): {e}"))?;
        ip.get_apps(Some("User"), None)
            .await
            .map_err(|e| format!("get_apps: {e}"))?
    } else {
        let p = provider(host, pairing_path)?;
        let mut ip = InstallationProxyClient::connect(&p)
            .await
            .map_err(|e| format!("installation_proxy (Lockdown): {e}"))?;
        ip.get_apps(Some("User"), None)
            .await
            .map_err(|e| format!("get_apps: {e}"))?
    };

    let Some(entry) = apps.get(bundle_id).and_then(|v| v.as_dictionary()) else {
        return Err(format!("Không tìm thấy {bundle_id} sau khi cài đặt."));
    };
    let get = |k: &str| {
        entry
            .get(k)
            .and_then(|v| v.as_string())
            .unwrap_or("")
            .to_string()
    };
    Ok(serde_json::json!({
        "bundle_id": bundle_id,
        "version": get("CFBundleShortVersionString"),
        "build": get("CFBundleVersion"),
        "signer": get("SignerIdentity"),
    }))
}
