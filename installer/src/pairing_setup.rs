//! Verified USB pairing setup (Classic Lockdown for iOS 15-16 AND RemotePairing for iOS 17-26)
//! and atomic HouseArrest/AFC transfer into Dopamine-S's Documents/Storage staging folder.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use idevice::{
    afc::{opcode::AfcFopenMode, AfcClient},
    house_arrest::HouseArrestClient,
    lockdown::LockdownClient,
    provider::IdeviceProvider,
    remote_pairing::{RemotePairingLockdownService, RpPairingFile},
    IdeviceError, IdeviceService,
};

pub const BASE_BUNDLE_ID: &str = "com.hongson117.dopamines";
pub const BASE_ROOTHIDE_BUNDLE_ID: &str = "com.hongson117.dopamines-roothide";
pub const DIRECTORY: &str = "/Documents/Storage";
pub const TARGET: &str = "/Documents/Storage/pairing.plist";
pub const OWNER_IDENTITY_TARGET: &str = "/Documents/Storage/installation-identity.json";
const MAX_RECORD: usize = 64 * 1024;

const PLATFORM: &str = if cfg!(target_os = "macos") {
    "macOS"
} else if cfg!(target_os = "linux") {
    "Linux"
} else {
    "Windows"
};

static IS_ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_english(en: bool) {
    IS_ENGLISH.store(en, Ordering::Relaxed);
}

pub fn is_english() -> bool {
    IS_ENGLISH.load(Ordering::Relaxed)
}

pub fn tr<'a>(vi: &'a str, en: &'a str) -> &'a str {
    if is_english() {
        en
    } else {
        vi
    }
}

pub fn app_id_matches(id: &str) -> bool {
    matches_prefix(id, BASE_BUNDLE_ID)
        || matches_prefix(id, BASE_ROOTHIDE_BUNDLE_ID)
        || matches_prefix(id, "com.opa334.Dopamine")
        || matches_prefix(id, "com.opa334.Dopamine-roothide")
}

fn matches_prefix(id: &str, base: &str) -> bool {
    if id == base {
        return true;
    }
    let Some(suffix) = id.strip_prefix(base).and_then(|s| s.strip_prefix('.')) else {
        return false;
    };
    suffix.len() == 10 && suffix.bytes().all(|c| c.is_ascii_alphanumeric())
}

pub fn selection(raw: &str, count: usize) -> Option<usize> {
    let n: usize = raw.trim().parse().ok()?;
    if n >= 1 && n <= count {
        Some(n - 1)
    } else {
        None
    }
}

pub fn parse_ios_major(version: &str) -> u32 {
    version
        .trim()
        .split('.')
        .next()
        .and_then(|p| p.parse::<u32>().ok())
        .unwrap_or(0)
}

pub fn sha256_hex(input: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, input.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in digest.as_ref() {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

async fn bounded<T>(fut: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    tokio::time::timeout(Duration::from_secs(30), fut)
        .await
        .map_err(|_| {
            tr(
                "Hết thời gian chờ kết nối USB. Giữ iPhone/iPad mở khóa và thử lại.",
                "USB operation timed out. Keep your iPhone/iPad unlocked and try again.",
            )
            .to_string()
        })?
}

fn missing(err: &IdeviceError) -> bool {
    let s = err.to_string().to_lowercase();
    s.contains("object not found") || s.contains("not found") || s.contains("no such file")
}

trait Files {
    async fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>, String>;
    async fn write(&mut self, path: &str, data: &[u8]) -> Result<(), String>;
    async fn rename(&mut self, from: &str, to: &str) -> Result<(), String>;
    async fn remove(&mut self, path: &str) -> Result<(), String>;
    async fn ensure_dir(&mut self, path: &str) -> Result<(), String>;
}

impl Files for AfcClient {
    async fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>, String> {
        bounded(async {
            let info = match self.get_file_info(path).await {
                Ok(info) => info,
                Err(e) if missing(&e) => return Ok(None),
                Err(e) => return Err(format!("AFC stat failed ({path}): {e}")),
            };
            if info.size > MAX_RECORD {
                return Err(format!("File {path} exceeds safety size limit ({} bytes).", info.size));
            }
            let mut file = self
                .open(path, AfcFopenMode::RdOnly)
                .await
                .map_err(|e| e.to_string())?;
            let data = file.read_n(info.size).await;
            let closed = file.close().await;
            let data = data.map_err(|e| e.to_string())?;
            closed.map_err(|e| e.to_string())?;
            if data.len() != info.size {
                return Err("Incomplete AFC read.".into());
            }
            Ok(Some(data))
        })
        .await
    }

    async fn write(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
        bounded(async {
            let mut file = self
                .open(path, AfcFopenMode::WrOnly)
                .await
                .map_err(|e| e.to_string())?;
            let written = file.write_entire(data).await;
            let closed = file.close().await;
            written.map_err(|e| e.to_string())?;
            closed.map_err(|e| e.to_string())
        })
        .await
    }

    async fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        bounded(async { AfcClient::rename(self, from, to).await.map_err(|e| e.to_string()) }).await
    }

    async fn remove(&mut self, path: &str) -> Result<(), String> {
        bounded(async {
            match AfcClient::remove(self, path).await {
                Ok(()) => Ok(()),
                Err(e) if missing(&e) => Ok(()),
                Err(e) => Err(e.to_string()),
            }
        })
        .await
    }

    async fn ensure_dir(&mut self, dir: &str) -> Result<(), String> {
        bounded(async {
            match self.get_file_info(dir).await {
                Ok(info) if info.st_ifmt == "S_IFDIR" => Ok(()),
                Ok(_) => Err(format!("{dir} exists and is not a directory.")),
                Err(e) if missing(&e) => self.mk_dir(dir).await.map_err(|e| e.to_string()),
                Err(e) => Err(format!("AFC dir error ({dir}): {e}")),
            }
        })
        .await
    }
}

async fn atomic_replace(
    files: &mut impl Files,
    target: &str,
    data: &[u8],
    nonce: &str,
) -> Result<(), String> {
    let old = files.read(target).await?;
    if old.as_deref() == Some(data) {
        return Ok(());
    }
    let tmp = format!("{target}.{nonce}.tmp");
    let bak = format!("{target}.{nonce}.bak");
    files.write(&tmp, data).await?;
    if files.read(&tmp).await?.as_deref() != Some(data) {
        let _ = files.remove(&tmp).await;
        return Err(tr(
            "Xác minh ghi thử thất bại; chưa thay file cũ trên thiết bị.",
            "Staged write verification failed; existing file was untouched.",
        )
        .into());
    }
    if old.is_some() {
        files.rename(target, &bak).await?;
    }
    if let Err(err) = files.rename(&tmp, target).await {
        if old.is_some() {
            let _ = files.rename(&bak, target).await;
        }
        return Err(err);
    }
    if files.read(target).await?.as_deref() != Some(data) {
        if old.is_some() {
            let _ = files.rename(&bak, target).await;
        }
        return Err(tr(
            "Đọc kiểm tra lại file sau khi chép không khớp.",
            "Final readback verification failed after commit.",
        )
        .into());
    }
    if old.is_some() {
        let _ = files.remove(&bak).await;
    }
    Ok(())
}

/// Enables Wi-Fi Lockdown (`EnableWifiConnections` on iOS 15-16 AND `EnableWifiDebugging` on iOS 17+)
/// on the trusted USB session so `10.7.0.1` loopback VPN reaches `lockdownd` / `remotepairingd`.
/// Missing keys on a given iOS version are tolerated so pairing.plist transfer always completes.
pub async fn prepare_wireless(provider: &impl IdeviceProvider, expected_udid: &str) -> Result<(), String> {
    bounded(async {
        let mut ld = LockdownClient::connect(provider)
            .await
            .map_err(|e| format!("Lockdown connect: {e}"))?;
        let pf = provider.get_pairing_file().await.map_err(|e| e.to_string())?;
        ld.start_session(&pf)
            .await
            .map_err(|e| format!("Lockdown start_session: {e}"))?;
        let udid = ld
            .get_value(Some("UniqueDeviceID"), None)
            .await
            .map_err(|e| e.to_string())?;
        if udid.as_string() != Some(expected_udid) {
            return Err("Connected USB device changed unexpectedly.".into());
        }
        let domain = Some("com.apple.mobile.wireless_lockdown");

        // iOS 15-16 uses `EnableWifiConnections`; iOS 17+ adds `EnableWifiDebugging`.
        let mut enabled_any = false;
        for key in ["EnableWifiConnections", "EnableWifiDebugging"] {
            let cur = ld.get_value(Some(key), domain).await.ok();
            if cur.as_ref().and_then(|v| v.as_boolean()) == Some(true) {
                enabled_any = true;
                continue;
            }
            match ld
                .set_value(key, plist::Value::Boolean(true), domain)
                .await
            {
                Ok(()) => {
                    enabled_any = true;
                    println!(
                        "{} ({key})",
                        tr(
                            "✓ Đã bật kết nối Wi-Fi Lockdown cho WireGuard Loopback (10.7.0.1)",
                            "✓ Enabled Wi-Fi Lockdown for WireGuard Loopback (10.7.0.1)"
                        )
                    );
                }
                Err(_) => {
                    // Key unsupported on this iOS major version (e.g. EnableWifiDebugging on iOS 15-16).
                }
            }
        }
        if !enabled_any {
            println!(
                "{}",
                tr(
                    "[!] Lưu ý: iOS không chấp nhận bật tự động Wi-Fi Lockdown qua USB (vẫn tiếp tục chép pairing.plist).",
                    "[!] Note: iOS declined automatic Wi-Fi Lockdown toggle (continuing pairing.plist transfer)."
                )
            );
        }
        Ok(())
    })
    .await
}

/// Creates a Classic Lockdown pairing plist first (works across iOS 15–27+ for native 0-VPN &
/// 0-Wi-Fi `lo0` renewal over Wi-Fi `en0` or Personal Hotspot `bridge100`, plus WireGuard fallback).
/// Falls back to iOS 17+ RemotePairing only if Classic Lockdown is unavailable.
pub async fn build_pairing_payload(
    provider: &impl IdeviceProvider,
    ios_version: &str,
) -> Result<(Vec<u8>, &'static str), String> {
    if let Ok(pf) = bounded(async {
        provider
            .get_pairing_file()
            .await
            .map_err(|e| format!("Không đọc được Lockdown pairing record từ usbmuxd: {e}"))
    })
    .await
    {
        if let Ok(bytes) = pf.serialize() {
            return Ok((bytes, "Classic Lockdown (0-VPN Wi-Fi/Hotspot & WireGuard)"));
        }
    }

    let major = parse_ios_major(ios_version);
    if major >= 17 {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let host = format!("Dopamine-S {PLATFORM} {nonce:x}");
        let mut created = RpPairingFile::generate(&host);
        let mut rp_ok = true;
        for _ in 0..2 {
            let step = bounded(async {
                let service = RemotePairingLockdownService::connect(provider)
                    .await
                    .map_err(|e| e.to_string())?;
                let mut client = service.into_client(&host).map_err(|e| e.to_string())?;
                client
                    .connect(&mut created, || async { "000000".to_string() })
                    .await
                    .map_err(|e| e.to_string())
            })
            .await;
            if step.is_err() {
                rp_ok = false;
                break;
            }
        }
        if rp_ok {
            return Ok((created.to_bytes(), "RemotePairing (iOS 17–27 dự phòng)"));
        }
    }

    Err("Không đọc được file ghép nối từ usbmuxd. Giữ iPhone mở khóa và bấm Tin cậy máy tính rồi thử lại.".into())
}

async fn open_documents(provider: &impl IdeviceProvider, bundle_id: &str) -> Result<AfcClient, String> {
    bounded(async {
        HouseArrestClient::connect(provider)
            .await
            .map_err(|e| format!("HouseArrest connect failed: {e}"))?
            .vend_documents(bundle_id)
            .await
            .map_err(|e| {
                format!(
                    "Không mở được thư mục Documents của {bundle_id} ({e}). Hãy giữ màn hình mở khóa và thử lại."
                )
            })
    })
    .await
}

/// Transfers pairing.plist + optional owner identity/private key atomically into Dopamine-S.
pub async fn transfer_setup_files(
    provider: &impl IdeviceProvider,
    bundle_id: &str,
    udid: &str,
    ios_version: &str,
    owner: Option<(&str, &str, Option<&[u8]>)>,
) -> Result<&'static str, String> {
    prepare_wireless(provider, udid).await?;
    let (pairing_bytes, mode_label) = build_pairing_payload(provider, ios_version).await?;

    let mut afc = open_documents(provider, bundle_id).await?;
    afc.ensure_dir(DIRECTORY).await?;

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".into());

    atomic_replace(&mut afc, TARGET, &pairing_bytes, &nonce).await?;

    if let Some((team_id, apple_id, maybe_key)) = owner {
        let id_json = serde_json::json!({
            "bundle_id": bundle_id,
            "team_id": team_id,
            "apple_id": apple_id,
            "udid": udid,
            "ios_version": ios_version,
            "pairing_mode": mode_label,
        })
        .to_string();
        atomic_replace(&mut afc, OWNER_IDENTITY_TARGET, id_json.as_bytes(), &nonce).await?;

        if let Some(key_bytes) = maybe_key {
            let key_dir = format!("{DIRECTORY}/{}", sha256_hex(apple_id));
            let key_target = format!("{key_dir}/key");
            afc.ensure_dir(&key_dir).await?;
            atomic_replace(&mut afc, &key_target, key_bytes, &nonce).await?;
        }
    }

    Ok(mode_label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct FakeAfc {
        files: HashMap<String, Vec<u8>>,
        fail_rename: bool,
    }

    impl Files for FakeAfc {
        async fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>, String> {
            Ok(self.files.get(path).cloned())
        }
        async fn write(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
            self.files.insert(path.into(), data.to_vec());
            Ok(())
        }
        async fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
            if self.fail_rename && from.ends_with(".tmp") {
                return Err("simulated disconnect".into());
            }
            let v = self.files.remove(from).ok_or("missing")?;
            self.files.insert(to.into(), v);
            Ok(())
        }
        async fn remove(&mut self, path: &str) -> Result<(), String> {
            self.files.remove(path);
            Ok(())
        }
        async fn ensure_dir(&mut self, _path: &str) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn matches_dopamine_s_bundle_ids_only() {
        assert!(app_id_matches("com.hongson117.dopamines"));
        assert!(app_id_matches("com.hongson117.dopamines.AQ6QUP3REN"));
        assert!(!app_id_matches("com.hongson117.fourappletv.AQ6QUP3REN"));
        assert!(!app_id_matches("com.hongson117.dopamines.AQ6QUP3REN.ext"));
        assert_eq!(parse_ios_major("16.7.12"), 16);
        assert_eq!(parse_ios_major("15.8.3"), 15);
        assert_eq!(parse_ios_major("26.0.1"), 26);
    }

    #[tokio::test]
    async fn atomic_replace_rolls_back_on_disconnect() {
        let mut fs = FakeAfc {
            fail_rename: true,
            ..Default::default()
        };
        fs.files.insert(TARGET.into(), b"old-pairing".to_vec());
        assert!(atomic_replace(&mut fs, TARGET, b"new-pairing", "123").await.is_err());
        assert_eq!(fs.files[TARGET], b"old-pairing");
    }
}
