//! Loopback VPN (`10.7.0.1` via LocalDevVPN / StosVPN) host transport for Dopamine-S.
//! Supports BOTH:
//! - iOS 15.0 – 16.7.x (including iPhone 8 Plus iOS 16.7.12): Classic Lockdown (`10.7.0.1:62078` + `pairing.plist`)
//! - iOS 17.0 – 26.x: RemotePairing (`RPPairing` TLS-PSK tunnel + `RsdHandshake`)

use std::net::IpAddr;
use std::path::Path;
use std::time::Duration;

use idevice::installation_proxy::InstallationProxyClient;
use idevice::lockdown::LockdownClient;
use idevice::misagent::MisagentClient;
use idevice::pairing_file::PairingFile;
use idevice::provider::{IdeviceProvider, TcpProvider};
use idevice::remote_pairing::{
    connect_tls_psk_tunnel_native, RemotePairingClient, RpPairingFile, RpPairingSocket,
};
use idevice::rsd::RsdHandshake;
use idevice::tcp::handle::AdapterHandle;
use idevice::{IdeviceService, RsdService};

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

pub fn provider(host: &str, pairing_path: &str) -> Result<TcpProvider, String> {
    let target = normalize_vpn_target(host);
    let addr: IpAddr = target
        .parse()
        .map_err(|_| format!("Địa chỉ VPN loopback không hợp lệ: {target}"))?;
    let pairing_file = PairingFile::read_from_file(pairing_path).map_err(|e| {
        format!(
            "Không đọc được file ghép nối iPhone/iPad ({e}). Hãy chạy lại bộ cài USB 1 lần trên máy tính."
        )
    })?;
    Ok(TcpProvider {
        addr,
        scope_id: None,
        pairing_file,
        label: PAIRABLE_DISPLAY_NAME.into(),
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

pub async fn get_device_info_lockdown(p: &TcpProvider) -> Result<(String, String, String), String> {
    let fut = async {
        let mut ld = LockdownClient::connect(p).await.map_err(|e| {
            format!(
                "Không kết nối được tới 10.7.0.1:62078 ({e}). Hãy bật LocalDevVPN trước khi gia hạn."
            )
        })?;
        let pf = p.get_pairing_file().await.map_err(|e| e.to_string())?;
        ld.start_session(&pf).await.map_err(|e| {
            format!(
                "Thiết bị từ chối file ghép nối ({e}). Hãy chạy lại bộ cài USB (--pair-only) trên máy tính."
            )
        })?;
        let get = |v: Result<plist::Value, idevice::IdeviceError>| {
            v.ok()
                .and_then(|v| v.as_string().map(str::to_string))
                .unwrap_or_default()
        };
        let name = get(ld.get_value(Some("DeviceName"), None).await);
        let udid = get(ld.get_value(Some("UniqueDeviceID"), None).await);
        let ver = get(ld.get_value(Some("ProductVersion"), None).await);
        if udid.is_empty() {
            return Err("Thiết bị không trả về UDID.".to_string());
        }
        Ok((if name.is_empty() { "iPhone".into() } else { name }, udid, ver))
    };
    tokio::time::timeout(Duration::from_secs(15), fut)
        .await
        .map_err(|_| "Hết thời gian chờ kết nối tới 10.7.0.1. Hãy kiểm tra LocalDevVPN đã bật chưa.".to_string())?
}

async fn rp_connect(ip: IpAddr, cache: &str) -> Result<tokio::net::TcpStream, String> {
    use tokio::net::TcpStream;
    let try_port = |p: u16| async move {
        tokio::time::timeout(
            Duration::from_millis(800),
            TcpStream::connect(std::net::SocketAddr::new(ip, p)),
        )
        .await
        .ok()?
        .ok()
    };
    let mut first: Vec<u16> = std::fs::read_to_string(cache)
        .ok()
        .and_then(|x| x.trim().parse().ok())
        .into_iter()
        .collect();
    if !first.contains(&RP_PORT) {
        first.push(RP_PORT);
    }
    for p in first {
        if let Some(s) = try_port(p).await {
            return Ok(s);
        }
    }
    let lockdown = tokio::time::timeout(
        Duration::from_millis(1500),
        TcpStream::connect(std::net::SocketAddr::new(ip, LOCKDOWN_PORT)),
    )
    .await;
    if lockdown.is_err() {
        return Err(format!(
            "Không tới được {ip} (LocalDevVPN chưa chạy). Hãy bật LocalDevVPN rồi thử lại."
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
                    TcpStream::connect(std::net::SocketAddr::new(ip, p)),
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
        format!("LocalDevVPN đang chạy nhưng không thấy cổng RemotePairing trên {ip}.")
    })?;
    let _ = std::fs::write(cache, p.to_string());
    Ok(s)
}

pub async fn connect_rsd(
    host: &str,
    pairing_path: &str,
) -> Result<(AdapterHandle, RsdHandshake), String> {
    let target = normalize_vpn_target(host);
    let ip: IpAddr = target
        .parse()
        .map_err(|_| format!("Địa chỉ VPN không hợp lệ: {target}"))?;
    let mut rpf = RpPairingFile::read_from_file(pairing_path)
        .await
        .map_err(|e| format!("Không đọc được file RPPairing: {e}"))?;
    let cache = format!("{pairing_path}.rpport");
    let had_cache = Path::new(&cache).exists();
    let fut = async {
        let stream = rp_connect(ip, &cache).await?;
        let mut rpc = RemotePairingClient::new(RpPairingSocket::new(stream), PAIRABLE_DISPLAY_NAME);
        if let Err(first_err) = rpc.attempt_pair_verify().await {
            let _ = std::fs::remove_file(&cache);
            if had_cache {
                let retry_stream = rp_connect(ip, &cache).await?;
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
        let ts = tokio::net::TcpStream::connect(std::net::SocketAddr::new(ip, port))
            .await
            .map_err(|e| format!("Không kết nối được tunnel: {e}"))?;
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

pub async fn get_device_info(host: &str, pairing_path: &str) -> Result<serde_json::Value, String> {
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
    let (name, udid, ios) = get_device_info_lockdown(&p).await?;
    Ok(serde_json::json!({
        "name": name,
        "udid": udid,
        "ios": ios,
        "mode": "lockdown",
    }))
}

pub async fn connect_misagent(
    host: &str,
    pairing_path: &str,
) -> Result<(MisagentClient, Option<AdapterHandle>), String> {
    if is_rp_pairing(pairing_path) {
        let (mut adapter, mut hs) = connect_rsd(host, pairing_path).await?;
        let client = MisagentClient::connect_rsd(&mut adapter, &mut hs)
            .await
            .map_err(|e| format!("Không mở được misagent (RemotePairing): {e}"))?;
        return Ok((client, Some(adapter)));
    }
    let p = provider(host, pairing_path)?;
    let client = MisagentClient::connect(&p)
        .await
        .map_err(|e| format!("Không mở được misagent (Lockdown): {e}"))?;
    Ok((client, None))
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
