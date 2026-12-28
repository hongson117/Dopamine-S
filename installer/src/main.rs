//! Unified Cross-Platform USB Installer for Dopamine-S (Windows, macOS, Linux).
//!
//! Features:
//! - Signs & installs Dopamine-S.ipa via Apple ID (free 7-day 1-slot or paid) OR local `.p12` + `.mobileprovision`.
//! - Supports iPhone & iPad across iOS/iPadOS 15.0 – 26.x (including iPhone 8 Plus iOS 16.7.12).
//! - Automatically sets up Classic Lockdown pairing (iOS 15–16) or RemotePairing (iOS 17–26),
//!   enables `EnableWifiDebugging`, and transfers owner key + pairing into Dopamine-S for daily auto-renewal.

mod pairing_setup;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use apple_codesign_quick::{
    sign_bundle, BundleSigningSettings, ProvisioningProfile, RustCryptoCmsSigner,
};
use idevice::{
    amfi::AmfiClient,
    installation_proxy::InstallationProxyClient,
    lockdown::LockdownClient,
    pairing_file::PairingFile,
    provider::{IdeviceProvider, UsbmuxdProvider},
    usbmuxd::{Connection, UsbmuxdAddr},
    IdeviceService,
};
use isideload::{
    anisette::remote_v3::RemoteV3AnisetteProvider,
    auth::apple_account::{AppleAccount, TwoFactorCallbackParams, TwoFactorCallbackResponse},
    dev::{
        certificates::DevelopmentCertificate, developer_session::DeveloperSession,
        device_type::DeveloperDeviceType, devices::DevicesApi,
    },
    sideload::builder::{MaxCertsBehavior, SideloaderBuilder},
    util::{callbacks::MaxCertsCallbackFuture, fs_storage::FsStorage},
};
use p12_keystore::{KeyStore, Pkcs12ImportPolicy};
use pairing_setup::{
    app_id_matches, is_english, parse_ios_major, selection, set_english, sha256_hex, tr,
    transfer_setup_files,
};
use rootcause::Report;
use rsa::pkcs8::DecodePrivateKey;
use x509_cert::der::Decode;

const MACHINE_NAME: &str = "Dopamine-S";
const ANISETTE: &[&str] = &[
    "https://ani.iloader.app",
    "https://mac-ani.jkcoxson.com",
    "https://new.ani.sidestore.io",
    "https://ani3.stikstore.app",
    "https://ani.sidestore.io",
    "https://ani.jkcoxson.com",
    "https://ani.npeg.us",
];

fn prompt(msg: &str) -> String {
    print!("{msg}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    line.trim().to_string()
}

fn fail(code: i32, msg: impl std::fmt::Display) -> ! {
    eprintln!("\n[{}] {msg}", tr("LỖI", "ERROR"));
    std::process::exit(code);
}

fn storage_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Dopamine-S-Installer")
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Library/Application Support/Dopamine-S-Installer")
    }
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .unwrap_or_else(std::env::temp_dir)
            .join("dopamine-s-installer")
    }
}

fn platform_usbmux_hint(err: &dyn std::fmt::Display) -> String {
    #[cfg(target_os = "windows")]
    {
        if is_english() {
            format!("Cannot connect to Apple Mobile Device Service ({err}). Install Apple Devices or iTunes, open it, and confirm your iPhone/iPad is recognized.")
        } else {
            format!("Không kết nối được Apple Mobile Device Service ({err}). Hãy cài Apple Devices hoặc iTunes, mở lên và kiểm tra iPhone/iPad đã hiện kết nối.")
        }
    }
    #[cfg(target_os = "macos")]
    {
        if is_english() {
            format!("Cannot connect to usbmuxd ({err}). Unlock your iPhone/iPad, tap Trust This Computer, and check your USB cable.")
        } else {
            format!("Không kết nối được usbmuxd trên macOS ({err}). Hãy mở khóa iPhone/iPad, bấm Tin cậy và kiểm tra cáp USB.")
        }
    }
    #[cfg(target_os = "linux")]
    {
        if is_english() {
            format!("Cannot connect to /var/run/usbmuxd ({err}). Install and start usbmuxd (e.g. `sudo apt install usbmuxd && sudo systemctl start usbmuxd`), replug USB, and tap Trust.")
        } else {
            format!("Không kết nối được /var/run/usbmuxd ({err}). Hãy cài & bật dịch vụ usbmuxd (`sudo apt install usbmuxd && sudo systemctl start usbmuxd`), cắm lại cáp và bấm Tin cậy.")
        }
    }
}

async fn usb_devices(addr: &UsbmuxdAddr) -> Result<Vec<idevice::usbmuxd::UsbmuxdDevice>, String> {
    let mut mux = addr
        .connect(0)
        .await
        .map_err(|e| platform_usbmux_hint(&e))?;
    Ok(mux
        .get_devices()
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|d| matches!(d.connection_type, Connection::Usb))
        .collect())
}

#[derive(Debug, Clone)]
struct UsbPairingProvider {
    inner: UsbmuxdProvider,
    override_pairing_bytes: Option<Vec<u8>>,
}

impl UsbPairingProvider {
    fn new(inner: UsbmuxdProvider, override_pairing_bytes: Option<Vec<u8>>) -> Self {
        Self {
            inner,
            override_pairing_bytes,
        }
    }
}

impl IdeviceProvider for UsbPairingProvider {
    fn connect(
        &self,
        port: u16,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<idevice::Idevice, idevice::IdeviceError>> + Send>,
    > {
        self.inner.connect(port)
    }

    fn label(&self) -> &str {
        self.inner.label()
    }

    fn get_pairing_file(
        &self,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<PairingFile, idevice::IdeviceError>> + Send>,
    > {
        if let Some(bytes) = self.override_pairing_bytes.clone() {
            return Box::pin(async move { PairingFile::from_bytes(&bytes) });
        }
        self.inner.get_pairing_file()
    }
}

fn cached_pairing_path(udid: &str) -> PathBuf {
    storage_dir().join("pairings").join(format!("{udid}.plist"))
}

fn random_uuid_v4() -> String {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut b = [0u8; 16];
    let _ = SystemRandom::new().fill(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

async fn auto_pair_usb(
    addr: &UsbmuxdAddr,
    udid: &str,
    provider: &UsbPairingProvider,
) -> Result<Vec<u8>, String> {
    println!(
        "\n{}",
        tr(
            "File ghép nối USB trên máy tính chưa có hoặc đã cũ (iPhone chưa Tin cậy lại).",
            "USB pairing record is missing or stale on this computer."
        )
    );
    println!(
        "{}",
        tr(
            "Đang gửi yêu cầu 'Tin cậy máy tính này?' lên iPhone/iPad — hãy MỞ KHÓA màn hình, bấm 'Tin cậy' và nhập mật mã…",
            "Sending 'Trust This Computer?' prompt to your iPhone/iPad — UNLOCK the screen, tap 'Trust', and enter passcode…"
        )
    );

    let mut mux = addr
        .connect(0)
        .await
        .map_err(|e| platform_usbmux_hint(&e))?;
    let _ = mux.delete_pair_record(udid).await;
    let buid = mux.get_buid().await.unwrap_or_else(|_| random_uuid_v4());

    let mut ld = LockdownClient::connect(provider)
        .await
        .map_err(|e| format!("Lockdown connect (pair): {e}"))?;
    let host_id = random_uuid_v4();
    let pf = tokio::time::timeout(
        Duration::from_secs(90),
        ld.pair(&host_id, &buid, Some(MACHINE_NAME)),
    )
    .await
    .map_err(|_| {
        tr(
            "Hết thời gian 90 giây chờ bấm 'Tin cậy'. Hãy mở khóa iPhone/iPad, rút cắm lại cáp rồi chạy lại.",
            "Timed out after 90s waiting for 'Trust'. Unlock your iPhone/iPad, replug the cable, and try again.",
        )
        .to_string()
    })?
    .map_err(|e| {
        format!(
            "{} ({e})",
            tr(
                "Ghép nối USB chưa thành công. Mở khóa màn hình iPhone/iPad, bấm Tin cậy và nhập mật mã (hoặc mở Apple Devices/iTunes để bấm Tin cậy trước)",
                "USB pairing failed. Unlock your iPhone/iPad, tap Trust and enter your passcode (or trust via Apple Devices/iTunes first)"
            )
        )
    })?;

    let bytes = pf
        .serialize()
        .map_err(|e| format!("Serialize pairing record: {e}"))?;

    // Persist locally in installer storage so Windows AMDS SavePairRecord quirks never block install.
    let cache_path = cached_pairing_path(udid);
    if let Some(parent) = cache_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&cache_path, &bytes);

    // Best-effort sync to system usbmuxd (works on macOS/Linux; Windows AMDS may reject without DeviceID).
    if let Ok(mut mux_save) = addr.connect(0).await {
        let _ = mux_save.save_pair_record(udid, bytes.clone()).await;
    }

    println!(
        "{}",
        tr(
            "✓ Đã ghép nối Tin cậy USB thành công!",
            "✓ USB Trust pairing succeeded!"
        )
    );
    Ok(bytes)
}

async fn query_device_details(
    addr: &UsbmuxdAddr,
    udid_hint: &str,
    provider: &mut UsbPairingProvider,
) -> Result<(String, String, String, String), String> {
    // Load previously cached pairing record from our own installer storage if present.
    if provider.override_pairing_bytes.is_none() {
        if let Ok(cached) = std::fs::read(cached_pairing_path(udid_hint)) {
            if PairingFile::from_bytes(&cached).is_ok() {
                provider.override_pairing_bytes = Some(cached);
            }
        }
    }

    let mut tried_system_fallback = false;
    let mut tried_pair = false;
    loop {
        let mut ld = LockdownClient::connect(provider)
            .await
            .map_err(|e| format!("Lockdown connect: {e}"))?;
        let session_res = match provider.get_pairing_file().await {
            Ok(pf) => ld.start_session(&pf).await.map_err(|e| e.to_string()),
            Err(e) => Err(e.to_string()),
        };

        if let Err(err) = session_res {
            drop(ld);
            if provider.override_pairing_bytes.is_some() && !tried_system_fallback {
                // Local cached record may be stale; try system usbmuxd record once before prompting Trust.
                tried_system_fallback = true;
                provider.override_pairing_bytes = None;
                continue;
            }
            if !tried_pair {
                tried_pair = true;
                let fresh_bytes = auto_pair_usb(addr, udid_hint, provider).await?;
                provider.override_pairing_bytes = Some(fresh_bytes);
                continue;
            }
            return Err(format!("Lockdown session: {err}"));
        }

        let get = |r: Result<plist::Value, idevice::IdeviceError>| {
            r.ok()
                .and_then(|v| v.as_string().map(str::to_string))
                .unwrap_or_default()
        };
        let name = get(ld.get_value(Some("DeviceName"), None).await);
        let udid = get(ld.get_value(Some("UniqueDeviceID"), None).await);
        let ver = get(ld.get_value(Some("ProductVersion"), None).await);
        let model = get(ld.get_value(Some("ProductType"), None).await);
        return Ok((
            if name.is_empty() { "iPhone/iPad".into() } else { name },
            if udid.is_empty() { udid_hint.to_string() } else { udid },
            ver,
            model,
        ));
    }
}

async fn reconnect(
    addr: &UsbmuxdAddr,
    udid: &str,
    override_pairing_bytes: Option<Vec<u8>>,
) -> Result<UsbPairingProvider, String> {
    for _ in 0..90 {
        if let Ok(Ok(devices)) = tokio::time::timeout(Duration::from_secs(3), usb_devices(addr)).await {
            if let Some(d) = devices.into_iter().find(|d| d.udid == udid) {
                return Ok(UsbPairingProvider::new(
                    d.to_provider(addr.clone(), MACHINE_NAME),
                    override_pairing_bytes,
                ));
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Err(tr(
        "Không thấy lại thiết bị qua USB. Mở khóa màn hình, kiểm tra cáp rồi chạy lại với --pair-only.",
        "Device did not reconnect over USB. Unlock it, check the cable, and rerun with --pair-only.",
    )
    .into())
}

async fn ensure_developer_mode(
    addr: &UsbmuxdAddr,
    udid: &str,
    ios_version: &str,
    override_pairing_bytes: Option<Vec<u8>>,
) -> Result<UsbPairingProvider, String> {
    let major = parse_ios_major(ios_version);
    if major < 16 {
        // Developer Mode was introduced in iOS 16.0; iOS 15.x does not need this step.
        return reconnect(addr, udid, override_pairing_bytes).await;
    }

    for _ in 0..3 {
        let provider = reconnect(addr, udid, override_pairing_bytes.clone()).await?;
        let mut amfi = match AmfiClient::connect(&provider).await {
            Ok(c) => c,
            Err(_) => return Ok(provider),
        };
        match amfi.get_developer_mode_status().await {
            Ok(true) => return Ok(provider),
            Ok(false) => {
                let _ = amfi.reveal_developer_mode_option_in_ui().await;
                drop(amfi);
                println!(
                    "\n{}",
                    tr(
                        "Trên iPhone/iPad: Cài đặt > Quyền riêng tư & Bảo mật > Chế độ nhà phát triển > Bật.",
                        "On your iPhone/iPad: Settings > Privacy & Security > Developer Mode > Turn On."
                    )
                );
                println!(
                    "{}",
                    tr(
                        "Nếu máy khởi động lại, giữ cáp cắm, mở khóa và xác nhận Bật.",
                        "If the device restarts, keep the cable connected, unlock it, and tap Turn On."
                    )
                );
                let ans = prompt(tr(
                    "Bật xong nhấn Enter để tiếp tục (gõ HUY để dừng): ",
                    "Press Enter once enabled (or type CANCEL to stop): ",
                ));
                if ans.eq_ignore_ascii_case("HUY") || ans.eq_ignore_ascii_case("CANCEL") {
                    return Err("Đã dừng theo yêu cầu người dùng.".into());
                }
            }
            Err(_) => return Ok(provider),
        }
    }
    Err(tr(
        "Chế độ nhà phát triển vẫn chưa bật. Hãy bật xong rồi chạy lại --pair-only.",
        "Developer Mode is still disabled. Enable it and rerun with --pair-only.",
    )
    .into())
}

async fn login_apple(storage: &Path, email: &str, password: &str) -> Result<AppleAccount, String> {
    let mut urls: Vec<String> = Vec::new();
    if let Ok(custom) = std::env::var("ISL_ANISETTE_URL") {
        let t = custom.trim();
        if !t.is_empty() {
            urls.push(t.trim_end_matches('/').to_string());
        }
    }
    for &u in ANISETTE {
        if !urls.iter().any(|x| x == u) {
            urls.push(u.to_string());
        }
    }
    let mut last = String::new();
    for url in &urls {
        let dir = storage.join("anisette").join(
            url.trim_start_matches("https://")
                .trim_start_matches("http://")
                .replace(['/', ':'], "_"),
        );
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let state_file = dir.join(isideload::anisette::remote_v3::ANISETTE_STATE_KEY);
        for attempt in 0..6 {
            let had_cached_state = state_file.is_file();
            let provider = match RemoteV3AnisetteProvider::new(
                url.as_str(),
                Box::new(FsStorage::new(dir.clone())),
                "0".into(),
            ) {
                Ok(p) => p,
                Err(e) => {
                    last = format!("{e} [{url}]");
                    break;
                }
            };
            let cb = |params: TwoFactorCallbackParams| async move {
                if let Some(e) = params.last_error {
                    eprintln!("{}: {e}", tr("Mã trước bị từ chối", "Previous code rejected"));
                }
                let code = prompt(tr(
                    "Nhập mã 2FA 6 số (hoặc gõ sms để gửi SMS; Enter để hủy): ",
                    "Enter 6-digit 2FA code (or type sms for SMS; Enter to cancel): ",
                ));
                Ok::<_, Report>(match code.as_str() {
                    "" => TwoFactorCallbackResponse::Abort,
                    "sms" => TwoFactorCallbackResponse::SendSms(
                        params
                            .selected_number_id
                            .or(params.numbers.first().map(|n| n.id))
                            .unwrap_or(1),
                    ),
                    _ => TwoFactorCallbackResponse::SubmitCode(code),
                })
            };
            println!("{} {url}…", tr("Đang xác thực Apple ID qua", "Authenticating Apple ID via"));
            match AppleAccount::builder(email)
                .anisette_provider(provider)
                .login(password, cb)
                .await
            {
                Ok(acc) => return Ok(acc),
                Err(e) => {
                    last = format!("{e} [{url}]");
                    let lower = last.to_lowercase();
                    if ["-22406", "abort", "2fa", "password", "locked"]
                        .iter()
                        .any(|n| lower.contains(n))
                    {
                        return Err(last);
                    }
                    if lower.contains("-29004") || lower.contains("environment mismatch") {
                        let _ = std::fs::remove_file(&state_file);
                        if attempt + 1 < 6 {
                            continue;
                        }
                        break;
                    }
                    if attempt == 0 && had_cached_state {
                        let _ = std::fs::remove_file(&state_file);
                        continue;
                    }
                    break;
                }
            }
        }
    }
    Err(last)
}

fn revoke_prompt(certs: Vec<DevelopmentCertificate>) -> MaxCertsCallbackFuture {
    Box::pin(async move {
        let certs: Vec<_> = certs
            .into_iter()
            .filter(|c| c.serial_number.as_deref().is_some_and(|s| !s.is_empty()))
            .collect();
        if certs.is_empty() {
            return Ok(None);
        }
        println!(
            "\n{}",
            tr(
                "Apple ID đã đạt giới hạn chứng chỉ phát triển. Chọn số chứng chỉ cần thu hồi:",
                "Apple ID reached the development certificate limit. Select a certificate to revoke:"
            )
        );
        for (i, c) in certs.iter().enumerate() {
            println!(
                "  {}. {} (serial: {})",
                i + 1,
                c.machine_name.as_deref().or(c.name.as_deref()).unwrap_or("Certificate"),
                c.serial_number.as_deref().unwrap_or("?")
            );
        }
        let raw = prompt(tr("Chọn số (Enter để hủy): ", "Enter number (Enter to cancel): "));
        let Some(idx) = selection(&raw, certs.len()) else {
            return Ok(None);
        };
        let confirm = prompt(tr(
            "Gõ THU HOI để xác nhận thu hồi: ",
            "Type REVOKE (or THU HOI) to confirm: ",
        ));
        let normalized: String = confirm.chars().filter(|c| !c.is_whitespace()).collect();
        if !normalized.eq_ignore_ascii_case("THUHOI") && !normalized.eq_ignore_ascii_case("REVOKE") {
            return Ok(None);
        }
        Ok(certs[idx].serial_number.clone().map(|s| vec![s]))
    })
}

fn find_default_ipa() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    for candidate in ["Dopamine-S.ipa", "Dopamine-S-Roothide.ipa", "Dopamine.ipa"] {
        let p = exe_dir.join(candidate);
        if p.is_file() {
            return p;
        }
        let cwd = PathBuf::from(candidate);
        if cwd.is_file() {
            return cwd;
        }
    }
    exe_dir.join("Dopamine-S.ipa")
}

async fn find_installed_dopamine_s(provider: &impl IdeviceProvider) -> Result<String, String> {
    let apps = InstallationProxyClient::connect(provider)
        .await
        .map_err(|e| e.to_string())?
        .get_apps(Some("User"), None)
        .await
        .map_err(|e| e.to_string())?;
    let mut ids: Vec<String> = apps
        .iter()
        .filter(|(id, val)| {
            if app_id_matches(id) {
                return true;
            }
            val.as_dictionary()
                .and_then(|d| d.get("CFBundleExecutable"))
                .and_then(|v| v.as_string())
                .is_some_and(|exec| exec == "Dopamine")
        })
        .map(|(id, _)| id.clone())
        .collect();
    ids.sort();
    if ids.is_empty() {
        return Err(tr(
            "Chưa thấy Dopamine-S trên máy. Hãy chạy chế độ cài đặt ban đầu trước.",
            "Dopamine-S is not installed on this device yet. Run standard install first.",
        )
        .into());
    }
    if ids.len() == 1 {
        return Ok(ids.remove(0));
    }
    for (i, id) in ids.iter().enumerate() {
        println!("  {}. {id}", i + 1);
    }
    let idx = selection(
        &prompt(tr("Chọn bản Dopamine-S cần sửa ghép nối: ", "Select installed Dopamine-S: ")),
        ids.len(),
    )
    .ok_or_else(|| tr("Lựa chọn không hợp lệ.", "Invalid selection.").to_string())?;
    Ok(ids.remove(idx))
}

/// Sign `ipa` locally with a user-supplied `.p12` + `.mobileprovision`, returning `(signed_app_dir, bundle_id, team_id)`.
fn sign_with_p12(
    ipa_path: &Path,
    p12_path: &Path,
    p12_pass: &str,
    profile_path: &Path,
) -> Result<(PathBuf, String, String), String> {
    let p12_bytes = std::fs::read(p12_path).map_err(|e| format!("Không đọc được .p12: {e}"))?;
    let profile_bytes =
        std::fs::read(profile_path).map_err(|e| format!("Không đọc được .mobileprovision: {e}"))?;
    let profile = ProvisioningProfile::parse(&profile_bytes)
        .map_err(|e| format!("File .mobileprovision không hợp lệ: {e}"))?;
    let team_id = profile.team_id().to_string();

    let keystore = KeyStore::from_pkcs12(&p12_bytes, p12_pass, Pkcs12ImportPolicy::Relaxed)
        .map_err(|e| format!("Mở file .p12 thất bại (kiểm tra mật khẩu): {e}"))?;
    let mut found_key: Option<rsa::RsaPrivateKey> = None;
    let mut found_cert: Option<x509_cert::Certificate> = None;
    let mut cert_chain: Vec<x509_cert::Certificate> = Vec::new();
    for (_alias, entry) in keystore.entries() {
        if let p12_keystore::KeyStoreEntry::PrivateKeyChain(chain) = entry {
            if let Ok(key) = rsa::RsaPrivateKey::from_pkcs8_der(chain.key().as_der()) {
                let certs: Vec<x509_cert::Certificate> = chain
                    .certs()
                    .iter()
                    .filter_map(|c| x509_cert::Certificate::from_der(c.as_der()).ok())
                    .collect();
                if let Some(leaf) = certs.first().cloned() {
                    found_key = Some(key);
                    found_cert = Some(leaf);
                    cert_chain = certs.into_iter().skip(1).collect();
                    break;
                }
            }
        }
    }
    let (private_key, leaf_cert) = match (found_key, found_cert) {
        (Some(k), Some(c)) => (k, c),
        _ => return Err("Không tìm thấy khóa riêng RSA và chứng chỉ trong file .p12.".into()),
    };

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let work_dir = std::env::temp_dir().join(format!("dopamine-s-p12-{nonce}"));
    std::fs::create_dir_all(&work_dir).map_err(|e| e.to_string())?;

    let mut archive = zip::ZipArchive::new(
        std::fs::File::open(ipa_path).map_err(|e| format!("Không mở được IPA: {e}"))?,
    )
    .map_err(|e| format!("IPA không hợp lệ: {e}"))?;
    archive
        .extract(&work_dir)
        .map_err(|e| format!("Giải nén IPA lỗi: {e}"))?;

    let payload_dir = work_dir.join("Payload");
    let app_dir = std::fs::read_dir(&payload_dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.extension().and_then(|s| s.to_str()) == Some("app"))
        .ok_or("Không thấy thư mục .app bên trong Payload/.")?;

    // If profile specifies an explicit non-wildcard application-identifier, align CFBundleIdentifier.
    let app_id_ent = profile
        .entitlements()
        .get("application-identifier")
        .and_then(|v| v.as_string())
        .unwrap_or("");
    let explicit_bid = app_id_ent
        .split_once('.')
        .map(|(_, rest)| rest)
        .filter(|rest| !rest.contains('*') && !rest.is_empty());

    let info_path = app_dir.join("Info.plist");
    let mut info = plist::Value::from_file(&info_path)
        .map_err(|e| e.to_string())?
        .into_dictionary()
        .ok_or("Info.plist không phải dictionary.")?;
    let bundle_id = if let Some(bid) = explicit_bid {
        info.insert("CFBundleIdentifier".into(), plist::Value::String(bid.into()));
        plist::to_file_xml(&info_path, &info).map_err(|e| e.to_string())?;
        bid.to_string()
    } else {
        info.get("CFBundleIdentifier")
            .and_then(|v| v.as_string())
            .unwrap_or(pairing_setup::BASE_BUNDLE_ID)
            .to_string()
    };

    let signer = RustCryptoCmsSigner::new(private_key, leaf_cert, cert_chain);
    let mut settings =
        BundleSigningSettings::new(&team_id, profile.entitlements().clone(), Some(&signer));
    settings.embedded_mobileprovision = Some(&profile_bytes);
    sign_bundle(&app_dir, &settings).map_err(|e| format!("Ký .p12 thất bại: {e}"))?;

    Ok((app_dir, bundle_id, team_id))
}

fn print_help() {
    println!("Dopamine-S USB Installer (Windows / macOS / Linux)");
    println!();
    println!("Usage:");
    println!("  dopamine-s-installer [path/to/Dopamine-S.ipa] [--lang vi|en]");
    println!("  dopamine-s-installer --p12 cert.p12 --profile app.mobileprovision [--p12-pass PASS] [Dopamine-S.ipa]");
    println!("  dopamine-s-installer --pair-only         Repair pairing.plist without reinstalling");
    println!("  dopamine-s-installer --list-devices      List connected USB iPhone/iPad devices");
    println!("  dopamine-s-installer --self-test         Run built-in sanity checks");
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut ipa_arg: Option<PathBuf> = None;
    let mut pair_only = false;
    let mut list_only = false;
    let mut p12_path: Option<PathBuf> = None;
    let mut profile_path: Option<PathBuf> = None;
    let mut p12_pass: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_help();
                return;
            }
            "--self-test" => {
                assert!(app_id_matches("com.hongson117.dopamines"));
                assert!(app_id_matches("com.hongson117.dopamines.AQ6QUP3REN"));
                assert!(app_id_matches("com.hongson117.dopamines-roothide"));
                assert!(app_id_matches("com.hongson117.dopamines-roothide.AQ6QUP3REN"));
                assert!(!app_id_matches("com.hongson117.fourappletv.AQ6QUP3REN"));
                assert_eq!(parse_ios_major("16.7.12"), 16);
                assert_eq!(parse_ios_major("15.0"), 15);
                assert_eq!(parse_ios_major("26.0.1"), 26);
                println!("Dopamine-S installer self-test OK.");
                return;
            }
            "--lang" => {
                if let Some(v) = args.get(i + 1) {
                    set_english(v.eq_ignore_ascii_case("en"));
                    i += 1;
                }
            }
            "--pair-only" => pair_only = true,
            "--list-devices" => list_only = true,
            "--p12" => {
                p12_path = args.get(i + 1).map(PathBuf::from);
                i += 1;
            }
            "--profile" => {
                profile_path = args.get(i + 1).map(PathBuf::from);
                i += 1;
            }
            "--p12-pass" => {
                p12_pass = args.get(i + 1).cloned();
                i += 1;
            }
            other if !other.starts_with('-') => {
                ipa_arg = Some(PathBuf::from(other));
            }
            other => fail(2, format!("Tùy chọn không hợp lệ: {other} (dùng --help)")),
        }
        i += 1;
    }

    let _ = rustls::crypto::ring::default_provider().install_default();
    let _ = isideload::init();

    println!("==============================================================");
    println!("  Dopamine-S USB Installer · iPhone & iPad (iOS 15.0 – 26.x)");
    println!("==============================================================");

    let addr = UsbmuxdAddr::default();
    let devices = usb_devices(&addr).await.unwrap_or_else(|e| fail(3, e));
    if devices.is_empty() {
        fail(
            4,
            tr(
                "Không thấy iPhone/iPad qua USB. Cắm cáp dữ liệu, mở khóa máy và bấm Tin cậy máy tính.",
                "No iPhone/iPad detected over USB. Plug in a data cable, unlock, and tap Trust.",
            ),
        );
    }

    for (idx, d) in devices.iter().enumerate() {
        println!("  {}. USB iOS Device — UDID: {}", idx + 1, d.udid);
    }
    if list_only {
        return;
    }

    let chosen_idx = if devices.len() == 1 {
        0
    } else {
        selection(
            &prompt(tr("Chọn số thiết bị cần cài Dopamine-S: ", "Select device number: ")),
            devices.len(),
        )
        .unwrap_or_else(|| fail(4, "Lựa chọn thiết bị không hợp lệ."))
    };

    let udid_hint = devices[chosen_idx].udid.clone();
    let mut provider = UsbPairingProvider::new(
        devices[chosen_idx]
            .clone()
            .to_provider(addr.clone(), MACHINE_NAME),
        None,
    );
    let (dev_name, udid, ios_ver, model) = query_device_details(&addr, &udid_hint, &mut provider)
        .await
        .unwrap_or_else(|e| fail(5, e));
    println!(
        "{}: {} ({} · iOS {} · UDID {})",
        tr("Đã kết nối", "Connected"),
        dev_name,
        model,
        ios_ver,
        udid
    );

    let mut owner_sync: Option<(String, String, Option<Vec<u8>>)> = None;
    let bundle_id = if pair_only {
        find_installed_dopamine_s(&provider)
            .await
            .unwrap_or_else(|e| fail(6, e))
    } else {
        let ipa = ipa_arg.unwrap_or_else(find_default_ipa);
        if !ipa.is_file() {
            fail(
                2,
                format!(
                    "{}: {}",
                    tr("Không tìm thấy file Dopamine-S.ipa", "Dopamine-S.ipa not found"),
                    ipa.display()
                ),
            );
        }

        if let Some(p12) = p12_path {
            let prof = profile_path.unwrap_or_else(|| {
                fail(2, "Cần truyền thêm --profile <file.mobileprovision> khi dùng --p12.")
            });
            let pass = p12_pass.unwrap_or_else(|| {
                rpassword::prompt_password(tr(
                    "Nhập mật khẩu file .p12 (Enter nếu không có): ",
                    "Enter .p12 password (Enter if empty): ",
                ))
                .unwrap_or_default()
            });
            println!("{}", tr("Đang ký Dopamine-S.ipa bằng chứng chỉ .p12…", "Signing Dopamine-S.ipa with .p12…"));
            let (signed_app, bid, _team) =
                sign_with_p12(&ipa, &p12, &pass, &prof).unwrap_or_else(|e| fail(12, e));
            println!("{}", tr("Đang cài Dopamine-S lên thiết bị qua USB…", "Installing Dopamine-S over USB…"));
            let last_pct = std::sync::atomic::AtomicU64::new(999);
            isideload::sideload::install::install_app_mode(&provider, &signed_app, false, move |pct| {
                let prev = last_pct.load(std::sync::atomic::Ordering::Relaxed);
                if pct != prev && (pct % 10 == 0 || pct == 100) {
                    last_pct.store(pct, std::sync::atomic::Ordering::Relaxed);
                    print!("\r  {}%   ", pct);
                    let _ = std::io::stdout().flush();
                }
            })
            .await
            .unwrap_or_else(|e| fail(13, format!("Cài đặt thất bại: {e}")));
            println!();
            if let Some(parent) = signed_app.parent().and_then(|p| p.parent()) {
                let _ = std::fs::remove_dir_all(parent);
            }
            bid
        } else {
            let store_root = storage_dir();
            std::fs::create_dir_all(&store_root).unwrap_or_else(|e| fail(2, e));
            let email = prompt(tr(
                "Nhập Apple ID (email) dùng để ký & tự gia hạn Dopamine-S: ",
                "Apple ID (email) for signing & daily renewal: ",
            ));
            let password = rpassword::prompt_password(tr(
                "Nhập mật khẩu Apple ID (ẩn khi gõ): ",
                "Apple ID Password (hidden): ",
            ))
            .unwrap_or_default();
            if email.is_empty() || password.is_empty() {
                fail(1, tr("Thiếu Apple ID hoặc mật khẩu.", "Missing Apple ID or password."));
            }
            let mut account = login_apple(&store_root, &email, &password)
                .await
                .unwrap_or_else(|e| fail(10, e));
            drop(password);
            let dev = DeveloperSession::from_account(&mut account)
                .await
                .unwrap_or_else(|e| fail(11, e));

            let mut sideloader = SideloaderBuilder::new(dev, email.clone())
                .storage(Box::new(FsStorage::new(store_root.clone())))
                .machine_name(MACHINE_NAME.to_string())
                .max_certs_behavior(MaxCertsBehavior::Prompt(revoke_prompt))
                .build();
            sideloader.set_device_type(Some(DeveloperDeviceType::Ios));

            let team = sideloader
                .get_team()
                .await
                .unwrap_or_else(|e| fail(11, format!("Không lấy được Developer Team: {e}")));
            sideloader
                .get_dev_session()
                .ensure_device_registered(&team, &dev_name, &udid, Some(DeveloperDeviceType::Ios))
                .await
                .unwrap_or_else(|e| fail(12, format!("Không đăng ký được thiết bị: {e}")));

            println!("{}", tr("Đang ký Dopamine-S & 9 exploit frameworks…", "Signing Dopamine-S & 9 exploit frameworks…"));
            let (signed_app, _) = sideloader
                .sign_app(ipa, Some(team.clone()), false, None::<fn(f32) -> std::future::Ready<()>>, None, Some(&udid))
                .await
                .unwrap_or_else(|e| fail(12, format!("Ký Dopamine-S thất bại: {e}")));

            let bid = plist::Value::from_file(signed_app.join("Info.plist"))
                .ok()
                .and_then(|v| v.as_dictionary()?.get("CFBundleIdentifier")?.as_string().map(str::to_string))
                .unwrap_or_else(|| format!("{}.{}", pairing_setup::BASE_BUNDLE_ID, team.team_id));

            let already_installed = InstallationProxyClient::connect(&provider)
                .await
                .ok()
                .and_then(|mut ip| {
                    let bid_ref = bid.clone();
                    Some(async move {
                        ip.get_apps(Some("User"), None)
                            .await
                            .ok()
                            .is_some_and(|apps| apps.contains_key(&bid_ref))
                    })
                });
            let is_upgrade = match already_installed {
                Some(fut) => fut.await,
                None => false,
            };

            println!("{}", tr("Đang truyền & cài đặt Dopamine-S lên thiết bị…", "Uploading & installing Dopamine-S…"));
            let last_pct = std::sync::atomic::AtomicU64::new(999);
            isideload::sideload::install::install_app_mode(&provider, &signed_app, is_upgrade, move |pct| {
                let prev = last_pct.load(std::sync::atomic::Ordering::Relaxed);
                if pct != prev && (pct % 10 == 0 || pct == 100) {
                    last_pct.store(pct, std::sync::atomic::Ordering::Relaxed);
                    print!("\r  {}%   ", pct);
                    let _ = std::io::stdout().flush();
                }
            })
            .await
            .unwrap_or_else(|e| fail(13, format!("Cài đặt thất bại: {e}")));
            println!();
            let _ = std::fs::remove_dir_all(&signed_app);

            let key_path = store_root.join(sha256_hex(&email)).join("key");
            let key_bytes = std::fs::read(&key_path).ok();
            owner_sync = Some((team.team_id, email, key_bytes));
            bid
        }
    };

    // Prepare Developer Mode (iOS 16+ only) and transfer pairing file for standalone daily auto-renew.
    let ready_provider = ensure_developer_mode(
        &addr,
        &udid,
        &ios_ver,
        provider.override_pairing_bytes.clone(),
    )
    .await
    .unwrap_or_else(|e| fail(14, e));

    let owner_ref = owner_sync
        .as_ref()
        .map(|(t, e, k)| (t.as_str(), e.as_str(), k.as_deref()));

    println!("{}", tr("Đang thiết lập file ghép nối tự gia hạn trên thiết bị…", "Transferring self-renewal pairing record to device…"));
    let mode_label = transfer_setup_files(&ready_provider, &bundle_id, &udid, &ios_ver, owner_ref)
        .await
        .unwrap_or_else(|e| fail(15, e));

    println!("\n==============================================================");
    println!("  {} ({mode_label})", tr("HOÀN TẤT CÀI ĐẶT DOPAMINE-S!", "DOPAMINE-S INSTALL COMPLETE!"));
    println!("  Bundle ID: {bundle_id}");
    println!("==============================================================");
    println!(
        "{}",
        tr(
            "Bước tiếp theo trên iPhone/iPad:\n  1. Vào Cài đặt > Cài đặt chung > Quản lý VPN & Thiết bị → Tin cậy chứng chỉ Apple ID.\n  2. Cài WireGuard chính chủ miễn phí từ App Store (iOS 15.0+, id1441195209 — 0 cần VPS).\n  3. Mở Dopamine-S / Dopamine-RH → mục 'Tự gia hạn (7 ngày)' → bấm 'Xuất & Thiết lập Loopback.conf cho WireGuard' (hoặc nạp file Loopback.conf đi kèm) → bật công tắc Loopback trong WireGuard.\n  4. Đăng nhập đúng Apple ID vừa cài trong app để tự gia hạn hàng ngày & tự ký lại đầy đủ khi ≤ 3 ngày!",
            "Next steps on your iPhone/iPad:\n  1. Settings > General > VPN & Device Management -> Trust your developer certificate.\n  2. Install official WireGuard from the App Store (iOS 15.0+, id1441195209 — 0 VPS needed).\n  3. Open Dopamine-S / Dopamine-RH -> 'Tự gia hạn (7 ngày)' -> export Loopback.conf to WireGuard (or import the bundled Loopback.conf) and turn ON the Loopback toggle.\n  4. Sign in with the same Apple ID for daily renewal & automatic full re-sign when <= 3 days remain!"
        )
    );
}
