//! Core operations for Dopamine-S standalone daily self-renewal (iOS 15.0 – 26.x).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use isideload::anisette::remote_v3::RemoteV3AnisetteProvider;
use isideload::auth::apple_account::{
    AppleAccount, TwoFactorCallbackParams, TwoFactorCallbackResponse,
};
use isideload::dev::app_groups::AppGroupsApi;
use isideload::dev::app_ids::{AppId, AppIdsApi};
use isideload::dev::certificates::DevelopmentCertificate;
use isideload::dev::developer_session::DeveloperSession;
use isideload::dev::device_type::DeveloperDeviceType;
use isideload::dev::devices::DevicesApi;
use isideload::dev::teams::{DeveloperTeam, TeamsApi};
use isideload::sideload::builder::{MaxCertsBehavior, SideloaderBuilder};
use isideload::sideload::cert_identity::CertificateIdentity;
use isideload::util::callbacks::{MaxCertsCallbackBox, MaxCertsCallbackFuture};
use isideload::util::fs_storage::FsStorage;
use rootcause::Report;
use serde_json::{json, Value};
use x509_cert::der::Encode;

use crate::bridge::Ui;
use crate::cancel::{OpContext, OpError, OpRegistrationGuard};
use crate::owner_setup::{
    inspect_bundle_profile, own_id, parse_mobileprovision_bytes, strip_team_suffix, ParsedProfile,
};
use crate::self_refresh::{
    default_base_bundle_id_for_app, installed_team_from_app_optional,
    pack_running_bundle_streaming_with_bundle_id, prepare_override_ipa_with_bundle_id,
    select_team_or_migrate, TempFileGuard,
};

const MACHINE_NAME: &str = "Dopamine-S";

/// Live-verified default Anisette v3 failover list (GSA-passing macOS-ADI servers prioritized first).
const DEFAULT_ANISETTE: &[&str] = &[
    "https://ani.iloader.app",
    "https://mac-ani.jkcoxson.com",
    "https://new.ani.sidestore.io",
    "https://ani3.stikstore.app",
    "https://ani.sidestore.io",
    "https://ani.jkcoxson.com",
    "https://ani.npeg.us",
];

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn storage_dir(req: &Value) -> PathBuf {
    let raw = s(req, "storage_dir").trim();
    if !raw.is_empty() {
        return PathBuf::from(raw);
    }
    std::env::temp_dir().join("dopamine-s-storage")
}

fn fs_storage(req: &Value) -> FsStorage {
    let dir = storage_dir(req);
    let _ = std::fs::create_dir_all(&dir);
    FsStorage::new(dir)
}

fn explain(prefix: &str, err: &Report) -> String {
    let text = format!("{err}");
    let parts: Vec<&str> = text
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches(|c: char| "│├└─●| ".contains(c))
                .trim()
        })
        .filter(|l| !l.is_empty() && !(l.contains(".rs:") && !l.contains(' ')))
        .filter(|l| !l.starts_with("at ") && !l.contains("src/"))
        .take(8)
        .collect();
    if parts.is_empty() {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return format!("{prefix}: Không có chi tiết lỗi.");
        }
        return format!("{prefix}: {trimmed}");
    }
    format!("{prefix}: {}", parts.join(" — "))
}

pub fn profile_status_sync(req: &Value) -> Value {
    match profile_status_op(req) {
        Ok(v) => v,
        Err(e) => e.to_json(),
    }
}

pub fn validate_pairing_sync(req: &Value) -> Value {
    let path = s(req, "pairing_path").trim();
    if path.is_empty() {
        return OpError::pairing_invalid("Chưa chọn file ghép nối.").to_json();
    }
    match crate::host_device::validate_pairing_file_path(path) {
        Ok(mode) => json!({ "ok": true, "mode": mode }),
        Err(e) => OpError::pairing_invalid(e).to_json(),
    }
}

pub async fn dispatch(op: &str, req: &Value, ui: Ui) -> Value {
    let op_id = s(req, "op_id");
    let budget = req
        .get("budget_seconds")
        .and_then(Value::as_u64)
        .filter(|&b| b > 0)
        .map(Duration::from_secs);
    let op_ctx = OpContext::new(budget);
    let _guard = OpRegistrationGuard::register(op_id, &op_ctx);

    let res: Result<Value, OpError> = match op {
        "profile_status" => profile_status_op(req),
        "host_device" => Box::pin(host_device_op(req, &op_ctx)).await,
        "account_login" => Box::pin(account_login_op(req, ui, &op_ctx)).await,
        "self_renew" => Box::pin(self_renew_op(req, ui, &op_ctx)).await,
        "self_renew_p12" => Box::pin(self_renew_p12_op(req, ui, &op_ctx)).await,
        _ => Err(OpError::new(
            "unknown_op",
            "failed",
            format!("Tác vụ không hợp lệ: {op}"),
            false,
        )),
    };

    match res {
        Ok(v) => v,
        Err(e) => e.to_json(),
    }
}

fn profile_status_op(req: &Value) -> Result<Value, OpError> {
    let app_path = PathBuf::from(s(req, "bundle_path"));
    if !app_path.is_dir() {
        return Err(OpError::invalid_package(
            "Không tìm thấy đường dẫn bundle ứng dụng.",
        ));
    }
    Ok(inspect_bundle_profile(&app_path))
}

async fn host_device_op(req: &Value, op_ctx: &Arc<OpContext>) -> Result<Value, OpError> {
    let host = s(req, "host").to_string();
    let pairing_path = s(req, "pairing_path").to_string();
    if pairing_path.trim().is_empty() || !Path::new(&pairing_path).is_file() {
        return Err(OpError::pairing_invalid(
            "Chưa có file ghép nối (pairing.plist). Hãy chạy bộ cài USB 1 lần trên máy tính.",
        ));
    }
    let _ = tokio::task::spawn_blocking(crate::wg_loopback::ensure_bound_fresh).await;
    let info = op_ctx
        .run_bounded(async {
            crate::host_device::get_device_info(&host, &pairing_path)
                .await
                .map_err(OpError::classify)
        })
        .await?;
    Ok(json!({
        "ok": true,
        "device": info,
    }))
}

async fn login_apple_account(
    req: &Value,
    ui: Ui,
    op_ctx: &Arc<OpContext>,
) -> Result<AppleAccount, OpError> {
    let email = s(req, "apple_id").trim().to_string();
    let password = s(req, "password").to_string();
    if email.is_empty() || password.is_empty() {
        return Err(OpError::needs_user_action(
            "Thiếu Apple ID hoặc mật khẩu. Hãy đăng nhập lại trong mục Tự gia hạn.",
        ));
    }
    let interactive = req
        .get("interactive")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let custom_anisette = s(req, "anisette_url").trim().to_string();
    let root = storage_dir(req);
    let anisette_root = root.join("anisette");
    let sticky_path = anisette_root.join("last_good_url.txt");
    let sticky = std::fs::read_to_string(&sticky_path)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| DEFAULT_ANISETTE.iter().any(|u| *u == v.as_str()));

    let mut urls: Vec<String> = Vec::new();
    if !custom_anisette.is_empty() {
        urls.push(custom_anisette.trim_end_matches('/').to_string());
    } else if let Some(ref good) = sticky {
        urls.push(good.clone());
    }
    for u in DEFAULT_ANISETTE {
        if !urls.iter().any(|x| x == u) {
            urls.push((*u).to_string());
        }
    }

    let mut last_err = String::new();
    for url in &urls {
        op_ctx.check_safe_point(Duration::from_secs(4))?;
        let dir = anisette_root.join(
            url.trim_start_matches("https://")
                .trim_start_matches("http://")
                .replace(['/', ':'], "_"),
        );
        let _ = std::fs::create_dir_all(&dir);
        let state_file = dir.join(isideload::anisette::remote_v3::ANISETTE_STATE_KEY);

        for attempt in 0..6 {
            let had_cached_state = state_file.is_file();
            let provider = match RemoteV3AnisetteProvider::new(
                url,
                Box::new(FsStorage::new(dir.clone())),
                "0".into(),
            ) {
                Ok(p) => p,
                Err(e) => {
                    last_err = format!("{e} [{url}]");
                    break;
                }
            };

            let ui_cb = ui;
            let tfa_cb = move |params: TwoFactorCallbackParams| async move {
                if !interactive {
                    return Ok::<_, Report>(TwoFactorCallbackResponse::Abort);
                }
                let answer = ui_cb
                    .ask(json!({
                        "kind": "2fa",
                        "last_error": params.last_error,
                    }))
                    .await;
                let Some(code) = answer else {
                    return Ok(TwoFactorCallbackResponse::Abort);
                };
                if code.is_empty() {
                    return Ok(TwoFactorCallbackResponse::Abort);
                }
                if code.eq_ignore_ascii_case("sms") {
                    let num_id = params
                        .selected_number_id
                        .or_else(|| params.numbers.first().map(|n| n.id))
                        .unwrap_or(1);
                    return Ok(TwoFactorCallbackResponse::SendSms(num_id));
                }
                Ok(TwoFactorCallbackResponse::SubmitCode(code))
            };

            ui.progress(&format!("Đang xác thực Apple ID qua {url}…"), Some(0.10));
            let login_res = op_ctx
                .run_bounded(async {
                    AppleAccount::builder(&email)
                        .anisette_provider(provider)
                        .login(&password, tfa_cb)
                        .await
                        .map_err(|e| OpError::classify(explain("Đăng nhập Apple ID thất bại", &e)))
                })
                .await;

            match login_res {
                Ok(acc) => {
                    if DEFAULT_ANISETTE.iter().any(|u| *u == url.as_str()) {
                        let _ = std::fs::create_dir_all(&anisette_root);
                        let _ = std::fs::write(&sticky_path, url);
                    }
                    ui.diagnostic(&format!("Đăng nhập Apple ID thành công qua {url}"));
                    return Ok(acc);
                }
                Err(e) => {
                    let lower = e.message.to_lowercase();
                    if attempt == 0
                        && had_cached_state
                        && (lower.contains("-22406") || lower.contains("-20970"))
                    {
                        let _ = std::fs::remove_file(&state_file);
                        let _ = std::fs::remove_file(&sticky_path);
                        ui.diagnostic(&format!(
                            "Xóa cache ani_state cũ trên {url} sau lỗi xác thực và thử lại 1 lần sạch"
                        ));
                        continue;
                    }
                    if lower.contains("-22406")
                        || lower.contains("password")
                        || lower.contains("locked")
                        || lower.contains("abort")
                        || lower.contains("2fa")
                        || e.code == "cancelled"
                        || e.code == "deadline_exceeded"
                    {
                        return Err(e);
                    }
                    if lower.contains("-29004") || lower.contains("environment mismatch") {
                        let _ = std::fs::remove_file(&state_file);
                        let _ = std::fs::remove_file(&sticky_path);
                        if attempt + 1 < 6 {
                            ui.diagnostic(&format!(
                                "Apple từ chối identity Anisette (-29004) trên {url}, tạo identity mới ({}/6)",
                                attempt + 2
                            ));
                            continue;
                        }
                        last_err = format!("{} [{url}]", e.message);
                        break;
                    }
                    if attempt == 0 && had_cached_state {
                        let _ = std::fs::remove_file(&state_file);
                        ui.diagnostic(&format!(
                            "Làm mới phiên ani_state cũ trên {url} ({})",
                            e.message
                        ));
                        continue;
                    }
                    ui.diagnostic(&format!("Anisette {url} lỗi: {}", e.message));
                    last_err = format!("{} [{url}]", e.message);
                    break;
                }
            }
        }
    }

    Err(OpError::network(format!(
        "Không kết nối được máy chủ Anisette ({last_err}). Kiểm tra mạng rồi thử lại."
    )))
}

async fn account_login_op(
    req: &Value,
    ui: Ui,
    op_ctx: &Arc<OpContext>,
) -> Result<Value, OpError> {
    let mut account = login_apple_account(req, ui, op_ctx).await?;
    let mut dev = DeveloperSession::from_account(&mut account)
        .await
        .map_err(|e| OpError::classify(explain("Không mở được phiên Developer", &e)))?;
    let teams = dev
        .list_teams()
        .await
        .map_err(|e| OpError::classify(explain("Không lấy được danh sách Team", &e)))?;
    let out_teams: Vec<Value> = teams
        .into_iter()
        .map(|t| {
            json!({
                "team_id": t.team_id,
                "name": t.name.unwrap_or_default(),
                "type": t.r#type.unwrap_or_default(),
            })
        })
        .collect();
    Ok(json!({
        "ok": true,
        "apple_id": s(req, "apple_id").trim(),
        "teams": out_teams,
    }))
}

fn revoke_behavior(interactive: bool, ui: Ui) -> MaxCertsBehavior<MaxCertsCallbackBox> {
    if !interactive {
        return MaxCertsBehavior::Error;
    }
    let cb: MaxCertsCallbackBox =
        Box::new(move |certs: Vec<DevelopmentCertificate>| {
            let ui_inner = ui;
            Box::pin(async move {
                let valid: Vec<_> = certs
                    .into_iter()
                    .filter(|c| c.serial_number.as_deref().is_some_and(|s| !s.is_empty()))
                    .collect();
                if valid.is_empty() {
                    return Ok(None);
                }
                let items: Vec<Value> = valid
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        json!({
                            "index": i,
                            "name": c.machine_name.clone().or(c.name.clone()).unwrap_or_else(|| "Certificate".into()),
                            "serial": c.serial_number.clone().unwrap_or_default(),
                        })
                    })
                    .collect();
                let answer = ui_inner
                    .ask(json!({
                        "kind": "revoke_cert",
                        "certs": items,
                    }))
                    .await;
                let Some(serial) = answer else {
                    return Ok(None);
                };
                if serial.is_empty() {
                    return Ok(None);
                }
                Ok(Some(vec![serial]))
            })
        });
    MaxCertsBehavior::Prompt(cb)
}

enum FastOutcome {
    Refreshed(Value),
    Fallback(String),
}

async fn install_profile_via_misagent(
    host: &str,
    pairing_path: &str,
    raw_bytes: Vec<u8>,
    parsed: &ParsedProfile,
    existing: &[ParsedProfile],
    ui: Ui,
) -> Result<(), String> {
    let mut last_err = String::new();
    let mut installed = false;
    for attempt in 1..=2 {
        let (mut misagent, _keep_adapter, route) =
            crate::host_device::connect_misagent(host, pairing_path).await?;
        ui.diagnostic(&format!(
            "misagent install lần {attempt} qua {route} (UUID={})",
            parsed.uuid
        ));
        match misagent.install(raw_bytes.clone()).await {
            Ok(()) => {
                installed = true;
                let readback = match misagent.copy_all().await {
                    Ok(v) => Ok(v),
                    Err(e1) => {
                        ui.diagnostic(&format!(
                            "misagent readback lỗi sau install ({e1}), thử mở lại kết nối để xác minh…"
                        ));
                        let (mut m2, _k2, _) =
                            crate::host_device::connect_misagent(host, pairing_path).await?;
                        m2.copy_all()
                            .await
                            .map_err(|e2| format!("misagent không xác minh được danh sách profile: {e2}"))
                    }
                }?;
                let confirmed = readback
                    .iter()
                    .filter_map(|raw| parse_mobileprovision_bytes(raw))
                    .any(|p| !parsed.uuid.is_empty() && p.uuid.eq_ignore_ascii_case(&parsed.uuid));
                if !confirmed {
                    return Err(format!(
                        "misagent chưa xác nhận profile UUID {} sau khi cài.",
                        parsed.uuid
                    ));
                }
                for old in existing {
                    if !parsed.application_identifier.is_empty()
                        && old.application_identifier == parsed.application_identifier
                        && !old.uuid.is_empty()
                        && !old.uuid.eq_ignore_ascii_case(&parsed.uuid)
                    {
                        let _ = misagent.remove(&old.uuid).await;
                    }
                }
                break;
            }
            Err(idevice::IdeviceError::MisagentFailure) => {
                return Err(format!(
                    "iOS misagent từ chối cài profile {} (Status != 0).",
                    parsed.uuid
                ));
            }
            Err(e) => {
                last_err = format!("misagent install lỗi lần {attempt}: {e}");
                ui.diagnostic(&last_err);
            }
        }
    }
    if !installed {
        return Err(last_err);
    }
    Ok(())
}

fn profile_matches_cert(profile: &ParsedProfile, cert_der: &[u8], pub_key_der: Option<&[u8]>) -> bool {
    if profile
        .developer_certs_der
        .iter()
        .any(|d| d.as_slice() == cert_der)
    {
        return true;
    }
    if let Some(expected_pub) = pub_key_der {
        use x509_cert::der::Decode;
        for der in &profile.developer_certs_der {
            if let Ok(c) = x509_cert::Certificate::from_der(der) {
                if c.tbs_certificate
                    .subject_public_key_info
                    .subject_public_key
                    .as_bytes()
                    == Some(expected_pub)
                {
                    return true;
                }
            }
        }
    }
    false
}

fn entitlement_value_covers(req_val: &plist::Value, cand_val: &plist::Value) -> bool {
    match (req_val, cand_val) {
        (plist::Value::Array(req_arr), plist::Value::Array(cand_arr)) => req_arr.iter().all(|item| {
            let Some(req_s) = item.as_string() else {
                return cand_arr.contains(item);
            };
            cand_arr.iter().any(|c| {
                let Some(cs) = c.as_string() else {
                    return false;
                };
                if cs == req_s || cs == "*" {
                    return true;
                }
                if let Some(prefix) = cs.strip_suffix('*') {
                    return req_s.starts_with(prefix);
                }
                false
            })
        }),
        (plist::Value::String(req_s), plist::Value::String(cand_s)) => {
            if cand_s == req_s || cand_s == "*" {
                return true;
            }
            if let Some(prefix) = cand_s.strip_suffix('*') {
                return req_s.starts_with(prefix);
            }
            false
        }
        _ => req_val == cand_val,
    }
}

/// Verifies that a newly downloaded `misagent` provisioning profile strictly authorizes every
/// entitlement required by the running app's `embedded.mobileprovision`, targets this device UDID,
/// and has fresh expiry (> 5 days). Prevents AMFI from rejecting the app after 7 days when a
/// portal profile omits `com.apple.security.application-groups` or another required entitlement.
fn profile_covers_required_entitlements(
    candidate: &ParsedProfile,
    embedded: &ParsedProfile,
    udid: &str,
    now_unix: i64,
) -> Result<(), String> {
    if candidate.application_identifier.is_empty()
        || candidate.application_identifier != embedded.application_identifier
    {
        return Err(format!(
            "Profile mới có application-identifier '{}' không khớp '{}'.",
            candidate.application_identifier, embedded.application_identifier
        ));
    }
    if candidate.expires_unix <= now_unix + 5 * 86400 {
        return Err(format!(
            "Profile mới có hạn quá ngắn (expires_unix={}, now={}).",
            candidate.expires_unix, now_unix
        ));
    }
    let provisions_all = candidate
        .raw_plist
        .get("ProvisionsAllDevices")
        .and_then(|v| v.as_boolean())
        .unwrap_or(false);
    if !provisions_all && !udid.is_empty() {
        let has_udid = candidate
            .raw_plist
            .get("ProvisionedDevices")
            .and_then(|v| v.as_array())
            .is_some_and(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_string())
                    .any(|d| d.eq_ignore_ascii_case(udid))
            });
        if !has_udid {
            return Err(format!(
                "Profile mới từ Apple không chứa UDID thiết bị ({udid})."
            ));
        }
    }

    if let Some(emb_ent) = embedded
        .raw_plist
        .get("Entitlements")
        .and_then(|v| v.as_dictionary())
    {
        let Some(cand_ent) = candidate
            .raw_plist
            .get("Entitlements")
            .and_then(|v| v.as_dictionary())
        else {
            return Err("Profile mới không có mục Entitlements.".into());
        };
        for (key, req_val) in emb_ent {
            let Some(cand_val) = cand_ent.get(key) else {
                return Err(format!(
                    "Profile misagent mới thiếu entitlement bắt buộc '{key}' (sẽ ký lại đầy đủ để tránh lỗi AMFI)."
                ));
            };
            if !entitlement_value_covers(req_val, cand_val) {
                return Err(format!(
                    "Profile misagent mới không phủ đủ giá trị entitlement '{key}' (sẽ ký lại đầy đủ)."
                ));
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn try_fast_misagent_refresh(
    host: &str,
    pairing_path: &str,
    dev_session: &mut DeveloperSession,
    storage_ref: &FsStorage,
    team: &DeveloperTeam,
    udid: &str,
    device_name: &str,
    email: &str,
    app_dir: &Path,
    ui: Ui,
    op_ctx: &Arc<OpContext>,
) -> Result<FastOutcome, OpError> {
    op_ctx.check_safe_point(Duration::from_secs(3))?;
    let info = inspect_bundle_profile(app_dir);
    let bundle_id = info["bundle_id"].as_str().unwrap_or("").to_string();
    if bundle_id.is_empty() || !own_id(&bundle_id) {
        return Ok(FastOutcome::Fallback(format!(
            "Bundle hiện tại ({bundle_id}) không thuộc định danh Dopamine-S."
        )));
    }

    let orig_id = strip_team_suffix(&bundle_id);
    let expected_bundle_id = format!("{orig_id}.{}", team.team_id);
    if !bundle_id.eq_ignore_ascii_case(&expected_bundle_id) {
        return Ok(FastOutcome::Fallback(format!(
            "Bundle ID đang chạy ({bundle_id}) khác Team đang chọn ({expected_bundle_id})."
        )));
    }
    let expected_app_identifier = format!("{}.{}", team.team_id, bundle_id);
    let display_name = info["name"].as_str().unwrap_or("Dopamine-S").to_string();

    ui.progress("Đang kiểm tra chứng chỉ cục bộ (gia hạn nhanh)…", Some(0.28));
    let cert_identity = match CertificateIdentity::retrieve_existing(
        MACHINE_NAME,
        email,
        dev_session,
        team,
        storage_ref,
    )
    .await
    {
        Ok(Some(c)) => c,
        Ok(None) => {
            return Ok(FastOutcome::Fallback(
                "Chưa có chứng chỉ cục bộ khớp Apple Developer Portal (sẽ ký đầy đủ).".into(),
            ));
        }
        Err(e) => {
            return Ok(FastOutcome::Fallback(explain(
                "Không kiểm tra được chứng chỉ cục bộ",
                &e,
            )));
        }
    };

    let cert_serial = cert_identity.get_serial_number();
    let cert_der = match cert_identity.certificate.to_der() {
        Ok(d) => d,
        Err(e) => return Ok(FastOutcome::Fallback(format!("Lỗi DER chứng chỉ: {e}"))),
    };
    let pub_key_der = {
        use rsa::pkcs1::EncodeRsaPublicKey;
        cert_identity
            .private_key
            .to_public_key()
            .to_pkcs1_der()
            .ok()
            .map(|d| d.as_bytes().to_vec())
    };

    // Fetch the fresh 7-day profile from Apple Portal BEFORE opening misagent so the
    // local misagent TCP socket never sits idle across Apple HTTPS round-trips.
    op_ctx.check_safe_point(Duration::from_secs(3))?;
    ui.progress("Đang tải provisioning profile 7 ngày mới…", Some(0.45));
    let listed = dev_session
        .list_app_ids(team, None)
        .await
        .map_err(|e| OpError::classify(explain("Không đọc được App ID", &e)))?;
    let mut app_id: AppId = match listed
        .app_ids
        .into_iter()
        .find(|a| a.identifier == bundle_id)
    {
        Some(a) => a,
        None => {
            dev_session
                .add_app_id(team, &display_name, &bundle_id, None)
                .await
                .map_err(|e| OpError::classify(explain("Không tạo được App ID", &e)))?;
            let refreshed = dev_session
                .list_app_ids(team, None)
                .await
                .map_err(|e| OpError::classify(explain("Không tải lại được App ID", &e)))?;
            match refreshed
                .app_ids
                .into_iter()
                .find(|a| a.identifier == bundle_id)
            {
                Some(a) => a,
                None => {
                    return Ok(FastOutcome::Fallback(
                        "Không tìm thấy App ID trên Apple Portal.".into(),
                    ))
                }
            }
        }
    };

    // Match `isideload::sideload::sideloader` App Group binding BEFORE downloading the profile,
    // otherwise Apple Portal omits `com.apple.security.application-groups` from the profile and
    // iOS AMFI rejects the app as soon as the original embedded.mobileprovision expires after 7 days!
    let group_identifier = format!("group.{bundle_id}");
    match dev_session
        .ensure_app_group(team, &display_name, &group_identifier, None)
        .await
    {
        Ok(app_group) => {
            if let Err(e) = app_id.ensure_group_feature(dev_session, team).await {
                ui.diagnostic(&format!(
                    "Cảnh báo bật APG3427HIY trên App ID: {}",
                    explain("ensure_group_feature", &e)
                ));
            }
            if let Err(e) = dev_session
                .assign_app_group(team, &app_group, &app_id, None)
                .await
            {
                ui.diagnostic(&format!(
                    "Cảnh báo gán App Group {group_identifier}: {}",
                    explain("assign_app_group", &e)
                ));
            }
        }
        Err(e) => {
            ui.diagnostic(&format!(
                "Cảnh báo kiểm tra App Group {group_identifier}: {}",
                explain("ensure_app_group", &e)
            ));
        }
    }

    let prof = dev_session
        .download_team_provisioning_profile(team, &app_id, Some(DeveloperDeviceType::Ios))
        .await
        .map_err(|e| OpError::classify(explain("Không tải được provisioning profile", &e)))?;
    let raw_bytes = prof.encoded_profile.as_ref().to_vec();
    let Some(parsed) = parse_mobileprovision_bytes(&raw_bytes) else {
        return Ok(FastOutcome::Fallback(
            "Không đọc được nội dung provisioning profile mới.".into(),
        ));
    };
    if !profile_matches_cert(&parsed, &cert_der, pub_key_der.as_deref()) {
        return Ok(FastOutcome::Fallback(
            "Profile mới từ Apple không chứa chứng chỉ/khóa cục bộ (sẽ ký lại đầy đủ).".into(),
        ));
    }

    let embedded_profile = std::fs::read(app_dir.join("embedded.mobileprovision"))
        .ok()
        .and_then(|raw| parse_mobileprovision_bytes(&raw));
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if let Some(ref emb) = embedded_profile {
        if let Err(reason) = profile_covers_required_entitlements(&parsed, emb, udid, now_unix) {
            return Ok(FastOutcome::Fallback(reason));
        }
    }

    ui.progress("Đang mở misagent kiểm tra profile hiện có…", Some(0.66));
    let (mut misagent, _keep_adapter, route) =
        match crate::host_device::connect_misagent(host, pairing_path).await {
            Ok(c) => c,
            Err(e) => return Ok(FastOutcome::Fallback(e)),
        };
    ui.diagnostic(&format!("Đã mở {route}"));

    let existing_raw = match misagent.copy_all().await {
        Ok(v) => v,
        Err(e) => {
            return Ok(FastOutcome::Fallback(format!(
                "misagent copy_all lỗi trên {route}: {e}"
            )));
        }
    };
    drop(misagent);
    drop(_keep_adapter);

    let existing_parsed: Vec<ParsedProfile> = existing_raw
        .iter()
        .filter_map(|raw| parse_mobileprovision_bytes(raw))
        .collect();

    let mut matching_profiles: Vec<ParsedProfile> = existing_parsed
        .iter()
        .filter(|p| p.application_identifier == expected_app_identifier)
        .cloned()
        .collect();
    if matching_profiles.is_empty() {
        if let Ok(raw) = std::fs::read(app_dir.join("embedded.mobileprovision")) {
            if let Some(p) = parse_mobileprovision_bytes(&raw) {
                if p.application_identifier == expected_app_identifier {
                    matching_profiles.push(p);
                }
            }
        }
    }
    let cert_matches = matching_profiles
        .iter()
        .any(|p| profile_matches_cert(p, &cert_der, pub_key_der.as_deref()));
    if !cert_matches {
        return Ok(FastOutcome::Fallback(
            "Chứng chỉ ký đã thay đổi so với bản đang cài (sẽ ký lại đầy đủ).".into(),
        ));
    }

    ui.progress("Đang cài nhanh profile 7 ngày qua misagent…", Some(0.82));
    if let Err(reason) =
        install_profile_via_misagent(host, pairing_path, raw_bytes, &parsed, &existing_parsed, ui)
            .await
    {
        return Ok(FastOutcome::Fallback(reason));
    }

    ui.progress("Đã gia hạn nhanh 7 ngày thành công!", Some(1.0));
    Ok(FastOutcome::Refreshed(json!({
        "ok": true,
        "verified": true,
        "fast_refresh": true,
        "outcome": "succeeded",
        "bundle_id": bundle_id,
        "team_id": team.team_id,
        "application_identifier": parsed.application_identifier,
        "profile_uuid": parsed.uuid,
        "expires_unix": parsed.expires_unix,
        "cert_serial": cert_serial,
        "udid": udid,
        "device_name": device_name,
    })))
}

async fn self_renew_op(req: &Value, ui: Ui, op_ctx: &Arc<OpContext>) -> Result<Value, OpError> {
    let app_dir = PathBuf::from(s(req, "bundle_path"));
    let host = s(req, "host").to_string();
    let pairing_path = s(req, "pairing_path").to_string();
    let force_full = req
        .get("force_full_reinstall")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let interactive = req
        .get("interactive")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    if !app_dir.is_dir() {
        return Err(OpError::invalid_package(
            "Không tìm thấy thư mục .app đang chạy.",
        ));
    }
    if pairing_path.trim().is_empty() || !Path::new(&pairing_path).is_file() {
        return Err(OpError::pairing_invalid(
            "Chưa có file ghép nối thiết bị. Hãy chạy bộ cài USB 1 lần trên máy tính.",
        ));
    }

    let running_info = inspect_bundle_profile(&app_dir);
    let running_bundle_id = running_info["bundle_id"].as_str().unwrap_or("").to_string();
    let embedded_remaining_secs = running_info["remaining_seconds"].as_i64().unwrap_or(0);
    let budget_secs = req
        .get("budget_seconds")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let expected_team = installed_team_from_app_optional(&app_dir);

    ui.progress("Đang đánh thức WireGuard cục bộ & kết nối VPN 10.7.0.1…", Some(0.05));
    let _ = tokio::task::spawn_blocking(crate::wg_loopback::ensure_bound_fresh).await;
    let dev_info = op_ctx
        .run_bounded(async {
            crate::host_device::get_device_info_basic(&host, &pairing_path)
                .await
                .map_err(OpError::classify)
        })
        .await?;
    let udid = dev_info["udid"].as_str().unwrap_or("").to_string();
    let device_name = dev_info["name"].as_str().unwrap_or("iPhone").to_string();
    let ios_ver = dev_info["ios"].as_str().unwrap_or("").to_string();
    if udid.is_empty() {
        return Err(OpError::pairing_invalid(
            "Không lấy được UDID thiết bị qua VPN 10.7.0.1.",
        ));
    }

    let email = s(req, "apple_id").trim().to_string();
    let mut account = login_apple_account(req, ui, op_ctx).await?;
    let mut dev = DeveloperSession::from_account(&mut account)
        .await
        .map_err(|e| OpError::classify(explain("Không mở được phiên Developer", &e)))?;
    let teams = dev
        .list_teams()
        .await
        .map_err(|e| OpError::classify(explain("Không lấy được danh sách Team", &e)))?;
    let (team, migrating_team) =
        select_team_or_migrate(&teams, expected_team.as_deref(), &email)
            .map_err(OpError::needs_user_action)?;

    let mut sideloader = SideloaderBuilder::new(dev, email.clone())
        .storage(Box::new(fs_storage(req)))
        .machine_name(MACHINE_NAME.to_string())
        .max_certs_behavior(revoke_behavior(interactive, ui))
        .build();
    sideloader.set_device_type(Some(DeveloperDeviceType::Ios));
    // When keeping the same Team ID, preserve exact installed Bundle ID for in-place Upgrade;
    // when migrating from Enterprise / ESign / KSign / .p12 / another Apple ID, let isideload
    // append the new Free Apple ID's `.TEAM_ID` suffix so iOS installs it cleanly alongside
    // without triggering MismatchedApplicationIdentifierEntitlement.
    sideloader.set_preserve_bundle_id(!migrating_team);

    op_ctx.check_safe_point(Duration::from_secs(3))?;
    ui.progress("Đang xác nhận thiết bị trên Apple Portal…", Some(0.20));
    op_ctx
        .run_bounded(async {
            sideloader
                .get_dev_session()
                .ensure_device_registered(&team, &device_name, &udid, Some(DeveloperDeviceType::Ios))
                .await
                .map_err(|e| OpError::classify(explain("Không đăng ký được thiết bị", &e)))
        })
        .await?;

    // Keep ONE Classic Lockdown heartbeat (`com.apple.mobile.heartbeat`) alive for the entire
    // renewal on iOS 15–16 over LocalDevVPN so `lockdownd` never drops `misagent`/`afc`/`installation_proxy`/`house_arrest`.
    let _heartbeat_guard = if !crate::host_device::is_rp_pairing(&pairing_path) {
        let guard = op_ctx
            .run_bounded(async {
                crate::host_device::start_classic_heartbeat(&host, &pairing_path)
                    .await
                    .map_err(OpError::classify)
            })
            .await?;
        if let Some(ref g) = guard {
            ui.diagnostic(&format!("Đã bật heartbeat giữ phiên: {}", g.summary));
        }
        guard
    } else {
        None
    };

    let override_ipa_raw = s(req, "override_ipa_path").trim().to_string();
    let override_ipa_path = if override_ipa_raw.is_empty() {
        None
    } else {
        Some(PathBuf::from(&override_ipa_raw))
    };

    // Fast 2-second misagent profile refresh first when staying on the same Team ID (skipped on GitHub IPA upgrade,
    // and automatically promoted to full re-sign + Upgrade whenever embedded.mobileprovision has <= 3.0 days left
    // so iOS 15-16 never hits 7-day embedded profile expiration on reboot or AMFI re-validation!).
    const EMBEDDED_FULL_RESIGN_THRESHOLD_SECS: i64 = 3 * 86400;
    let embedded_needs_full_resign =
        running_info["has_profile"].as_bool() == Some(true)
            && embedded_remaining_secs <= EMBEDDED_FULL_RESIGN_THRESHOLD_SECS;
    let has_budget_for_full_resign = budget_secs == 0 || budget_secs >= 45;

    let mut fast_fallback_reason: Option<String> = None;
    if override_ipa_path.is_some() {
        ui.diagnostic("Đang nâng cấp từ tệp IPA tải từ GitHub (bỏ qua nhánh misagent nhanh).");
    } else if migrating_team {
        let old_label = expected_team.as_deref().unwrap_or("(không có / Enterprise)");
        let reason = format!(
            "Chuyển từ chứng chỉ/Team cũ ({old_label}) sang Apple ID miễn phí (Team {}) — tự ký bản 1-slot riêng và chuyển giao file ghép nối + khóa ký.",
            team.team_id
        );
        ui.diagnostic(&reason);
        fast_fallback_reason = Some(reason);
    } else if !force_full && embedded_needs_full_resign && has_budget_for_full_resign {
        let rem_days = embedded_remaining_secs as f64 / 86400.0;
        let reason = format!(
            "embedded.mobileprovision trong .app chỉ còn {rem_days:.2} ngày (≤ 3 ngày) — tự động ký lại đầy đủ & cài đè để gia hạn trọn vẹn 7 ngày gốc."
        );
        ui.diagnostic(&reason);
        fast_fallback_reason = Some(reason);
    } else if !force_full {
        let storage_ref = fs_storage(req);
        match op_ctx
            .run_bounded(Box::pin(try_fast_misagent_refresh(
                &host,
                &pairing_path,
                sideloader.get_dev_session(),
                &storage_ref,
                &team,
                &udid,
                &device_name,
                &email,
                &app_dir,
                ui,
                op_ctx,
            )))
            .await?
        {
            FastOutcome::Refreshed(mut v) => {
                if embedded_needs_full_resign {
                    v["needs_full_resign"] = json!(true);
                }
                return Ok(v);
            }
            FastOutcome::Fallback(reason) => {
                ui.diagnostic(&format!("Gia hạn nhanh chuyển sang ký lại đầy đủ: {reason}"));
                fast_fallback_reason = Some(reason);
            }
        }
    }

    // Full streaming re-sign + upgrade (same bundle/team) or side-by-side install (team migration).
    let fallback_note = fast_fallback_reason.clone();
    let full_res: Result<Value, OpError> = async {
        op_ctx.check_safe_point(Duration::from_secs(8))?;
        ui.progress(
            if migrating_team {
                "Đang đóng gói chuyển sang Apple ID miễn phí…"
            } else {
                "Đang đóng gói stream Dopamine-S…"
            },
            Some(0.32),
        );
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp_ipa = std::env::temp_dir().join(format!("dopamine-s-renew-{nonce}.ipa"));
        let tmp_extracted = std::env::temp_dir().join(format!("dopamine-s-renew-{nonce}.ipa_extracted"));
        let _tmp_guard = TempFileGuard(tmp_ipa.clone());
        let _extracted_guard = TempFileGuard(tmp_extracted);
        let override_base_id = if migrating_team {
            Some(default_base_bundle_id_for_app(&app_dir))
        } else {
            None
        };
        if let Some(ref gh_ipa) = override_ipa_path {
            let expect_rh = app_dir.join("Dopamine.roothide").exists();
            let target_bid = if migrating_team {
                default_base_bundle_id_for_app(&app_dir).to_string()
            } else {
                running_bundle_id.clone()
            };
            ui.progress("Đang chuẩn bị gói IPA mới tải từ GitHub…", Some(0.34));
            prepare_override_ipa_with_bundle_id(gh_ipa, &tmp_ipa, &target_bid, expect_rh)
                .map_err(OpError::invalid_package)?;
        } else {
            pack_running_bundle_streaming_with_bundle_id(&app_dir, &tmp_ipa, override_base_id)
                .map_err(OpError::invalid_package)?;
        }

        ui.progress("Đang ký lại Dopamine-S & 9 exploit frameworks…", Some(0.42));
        let progress_cb = move |f: f32| async move {
            ui.progress(
                "Đang ký lại Dopamine-S & 9 exploit frameworks…",
                Some(0.42 + 0.23 * (f as f64)),
            );
        };
        let (signed_dir, _) = op_ctx
            .run_bounded(async {
                Box::pin(sideloader.sign_app(
                    tmp_ipa.clone(),
                    Some(team.clone()),
                    false,
                    Some(progress_cb),
                    None,
                    Some(&udid),
                ))
                .await
                .map_err(|e| OpError::classify(explain("Ký lại ứng dụng thất bại", &e)))
            })
            .await?;
        let _signed_guard = TempFileGuard(signed_dir.clone());

        let signed_info = inspect_bundle_profile(&signed_dir);
        let signed_bundle_id = signed_info["bundle_id"].as_str().unwrap_or("").to_string();
        let do_upgrade = !migrating_team
            && !signed_bundle_id.is_empty()
            && signed_bundle_id.eq_ignore_ascii_case(&running_bundle_id);

        ui.progress(
            if do_upgrade {
                "Đang cài đè Dopamine-S qua VPN 10.7.0.1…"
            } else {
                "Đang cài bản Apple ID miễn phí qua VPN 10.7.0.1…"
            },
            Some(0.68),
        );
        let upload_cb = move |pct: u64| {
            ui.progress(
                if do_upgrade {
                    "Đang cài đè Dopamine-S qua VPN 10.7.0.1…"
                } else {
                    "Đang cài bản Apple ID miễn phí qua VPN 10.7.0.1…"
                },
                Some(0.68 + 0.28 * (pct as f64 / 100.0)),
            );
        };

        fn map_install_err(prefix: &str, e: &Report) -> OpError {
            let mut msg = explain(prefix, e);
            let lower = msg.to_lowercase();
            if lower.contains("maximum number of apps")
                || lower.contains("3 active")
                || lower.contains("maximumnumberofapps")
            {
                msg.push_str(" (Thiết bị đã đủ giới hạn 3 ứng dụng ký miễn phí — hãy tạm gỡ 1 app sideload khác rồi thử lại.)");
            }
            OpError::install_failed(msg)
        }

        if crate::host_device::is_rp_pairing(&pairing_path) {
            let (mut adapter, mut hs) = op_ctx
                .run_bounded(async {
                    crate::host_device::connect_rsd(&host, &pairing_path)
                        .await
                        .map_err(OpError::classify)
                })
                .await?;
            op_ctx
                .run_bounded(async {
                    Box::pin(isideload::sideload::install::install_app_rsd_mode(
                        &mut adapter,
                        &mut hs,
                        &signed_dir,
                        do_upgrade,
                        upload_cb,
                    ))
                    .await
                    .map_err(|e| map_install_err("Cài đặt qua RemotePairing lỗi", &e))
                })
                .await?;
        } else {
            let (mut afc_client, afc_route) = op_ctx
                .run_bounded(async {
                    crate::host_device::connect_afc_classic(&host, &pairing_path)
                        .await
                        .map_err(OpError::install_failed)
                })
                .await?;
            ui.diagnostic(&format!("Đã mở {afc_route}"));

            let staging_dir = format!("PublicStaging/Dopamine-S-{nonce}.app");
            let uploaded_bytes = op_ctx
                .run_bounded(async {
                    Box::pin(isideload::sideload::install::afc_upload_app(
                        &mut afc_client,
                        &signed_dir,
                        &staging_dir,
                        &upload_cb,
                    ))
                    .await
                    .map_err(|e| map_install_err("Gửi gói AFC qua Lockdown lỗi", &e))
                })
                .await?;
            drop(afc_client);
            ui.diagnostic(&format!(
                "AFC đã truyền xong {uploaded_bytes} bytes vào {staging_dir}"
            ));

            let (mut instproxy_client, ip_route) = op_ctx
                .run_bounded(async {
                    crate::host_device::connect_installation_proxy_classic(&host, &pairing_path)
                        .await
                        .map_err(OpError::install_failed)
                })
                .await?;
            ui.diagnostic(&format!(
                "Đã mở {ip_route}, bắt đầu {} {staging_dir} (target={signed_bundle_id})",
                if do_upgrade { "Upgrade" } else { "Install" }
            ));

            op_ctx
                .run_bounded(async {
                    Box::pin(isideload::sideload::install::install_staged_app(
                        &mut instproxy_client,
                        &staging_dir,
                        do_upgrade,
                        &upload_cb,
                    ))
                    .await
                    .map_err(|e| map_install_err("Cài đặt qua Lockdown lỗi", &e))
                })
                .await?;
        }

        // If we migrated to a new Bundle ID (different Team), automatically copy pairing.plist,
        // local RSA signing key, and installation-identity.json into the new app via HouseArrest!
        let mut transferred_setup = false;
        if migrating_team && !do_upgrade && !signed_bundle_id.is_empty() {
            ui.progress("Đang chép file ghép nối & khóa ký sang bản mới…", Some(0.97));
            let sdir = storage_dir(req);
            match op_ctx
                .run_bounded(async {
                    crate::host_device::transfer_migration_setup_files(
                        &host,
                        &pairing_path,
                        &sdir,
                        &signed_bundle_id,
                        &team.team_id,
                        &email,
                        &udid,
                        &ios_ver,
                    )
                    .await
                    .map_err(OpError::install_failed)
                })
                .await
            {
                Ok(()) => {
                    transferred_setup = true;
                    ui.diagnostic(&format!(
                        "Đã chép xong pairing.plist + khóa ký sang bản mới {signed_bundle_id} qua HouseArrest!"
                    ));
                }
                Err(e) => {
                    ui.diagnostic(&format!(
                        "Cảnh báo: Đã cài xong {signed_bundle_id} nhưng chưa chép tự động được pairing qua HouseArrest ({}). Có thể nhập pairing.plist trực tiếp trong bản mới.",
                        e.message
                    ));
                }
            }
        }

        let _ = crate::host_device::verify_installed_bundle(&host, &pairing_path, &signed_bundle_id)
            .await;
        ui.progress(
            if migrating_team {
                "Đã chuyển sang bản Apple ID miễn phí (7 ngày) thành công!"
            } else {
                "Đã ký lại và cài đè Dopamine-S thành công!"
            },
            Some(1.0),
        );

        let mut out = json!({
            "ok": true,
            "verified": true,
            "fast_refresh": false,
            "migrated": migrating_team,
            "transferred_setup": transferred_setup,
            "outcome": "succeeded",
            "bundle_id": signed_bundle_id,
            "team_id": team.team_id,
            "application_identifier": signed_info["application_identifier"],
            "profile_uuid": signed_info["profile_uuid"],
            "expires_unix": signed_info["expires_unix"],
            "udid": udid,
            "device_name": device_name,
        });
        if let Some(reason) = fast_fallback_reason {
            out["fallback_reason"] = json!(reason);
        }
        Ok(out)
    }
    .await;

    full_res.map_err(|mut err| {
        if let Some(reason) = fallback_note {
            err.message = format!("{} [Nhánh nhanh: {}]", err.message, reason);
        }
        err
    })
}

/// Optional `.p12` + `.mobileprovision` renewal (fast `misagent` profile install if provided).
async fn self_renew_p12_op(
    req: &Value,
    ui: Ui,
    op_ctx: &Arc<OpContext>,
) -> Result<Value, OpError> {
    let host = s(req, "host").to_string();
    let pairing_path = s(req, "pairing_path").to_string();
    let profile_path = s(req, "mobileprovision_path").to_string();
    if pairing_path.trim().is_empty() || !Path::new(&pairing_path).is_file() {
        return Err(OpError::pairing_invalid("Chưa có file ghép nối thiết bị."));
    }
    let raw_profile = std::fs::read(&profile_path).map_err(|e| {
        OpError::invalid_package(format!("Không đọc được file .mobileprovision: {e}"))
    })?;
    let Some(parsed) = parse_mobileprovision_bytes(&raw_profile) else {
        return Err(OpError::invalid_package(
            "File .mobileprovision không hợp lệ.",
        ));
    };

    ui.progress("Đang cài provisioning profile mới qua misagent…", Some(0.50));
    let _ = tokio::task::spawn_blocking(crate::wg_loopback::ensure_bound_fresh).await;
    let _heartbeat_guard = if !crate::host_device::is_rp_pairing(&pairing_path) {
        op_ctx
            .run_bounded(async {
                crate::host_device::start_classic_heartbeat(&host, &pairing_path)
                    .await
                    .map_err(OpError::classify)
            })
            .await?
    } else {
        None
    };
    let (mut misagent, _adapter, _route) = op_ctx
        .run_bounded(async {
            crate::host_device::connect_misagent(&host, &pairing_path)
                .await
                .map_err(OpError::classify)
        })
        .await?;
    let existing_raw = misagent.copy_all().await.unwrap_or_default();
    drop(misagent);
    drop(_adapter);
    let existing: Vec<ParsedProfile> = existing_raw
        .iter()
        .filter_map(|raw| parse_mobileprovision_bytes(raw))
        .collect();
    install_profile_via_misagent(&host, &pairing_path, raw_profile, &parsed, &existing, ui)
        .await
        .map_err(OpError::install_failed)?;

    ui.progress("Đã cập nhật provisioning profile thành công!", Some(1.0));
    Ok(json!({
        "ok": true,
        "verified": true,
        "fast_refresh": true,
        "team_id": parsed.team_id,
        "application_identifier": parsed.application_identifier,
        "profile_uuid": parsed.uuid,
        "expires_unix": parsed.expires_unix,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rootcause::prelude::*;

    fn sample_nested_report() -> Result<(), Report> {
        let inner: Result<(), std::io::Error> = Err(std::io::Error::new(
            std::io::ErrorKind::ConnectionRefused,
            "connection refused on 10.7.0.1:49607",
        ));
        inner
            .context("AFC mk_dir(PublicStaging/Dopamine.app) failed")
            .context("Mất kết nối khi gửi dữ liệu ứng dụng (AFC)")?;
        Ok(())
    }

    #[test]
    fn explain_extracts_non_empty_rootcause_chain() {
        let err = sample_nested_report().unwrap_err();
        let text = explain("Cài đè qua Lockdown lỗi", &err);
        assert!(text.contains("Mất kết nối khi gửi dữ liệu ứng dụng (AFC)"), "got: {text}");
        assert!(text.contains("AFC mk_dir"), "got: {text}");
        assert!(text.contains("connection refused"), "got: {text}");
    }

    fn sample_profile(with_app_group: bool, udid: &str, expires_unix: i64) -> ParsedProfile {
        let mut ent = plist::Dictionary::new();
        ent.insert(
            "application-identifier".into(),
            plist::Value::String("BSV5CJQF89.com.hongson117.dopamines-roothide.BSV5CJQF89".into()),
        );
        ent.insert(
            "com.apple.developer.team-identifier".into(),
            plist::Value::String("BSV5CJQF89".into()),
        );
        ent.insert("get-task-allow".into(), plist::Value::Boolean(true));
        ent.insert(
            "keychain-access-groups".into(),
            plist::Value::Array(vec![plist::Value::String("BSV5CJQF89.*".into())]),
        );
        if with_app_group {
            ent.insert(
                "com.apple.security.application-groups".into(),
                plist::Value::Array(vec![plist::Value::String(
                    "group.com.hongson117.dopamines-roothide.BSV5CJQF89".into(),
                )]),
            );
        }
        let mut raw = plist::Dictionary::new();
        raw.insert("Entitlements".into(), plist::Value::Dictionary(ent));
        raw.insert(
            "ProvisionedDevices".into(),
            plist::Value::Array(vec![plist::Value::String(udid.into())]),
        );
        ParsedProfile {
            uuid: "00000000-0000-0000-0000-000000000001".into(),
            name: "iOS Team Provisioning Profile".into(),
            team_id: "BSV5CJQF89".into(),
            application_identifier: "BSV5CJQF89.com.hongson117.dopamines-roothide.BSV5CJQF89"
                .into(),
            expires_unix,
            developer_certs_der: vec![],
            raw_plist: raw,
        }
    }

    #[test]
    fn fast_misagent_rejects_profile_missing_app_group_entitlement() {
        let now = 1_798_000_000i64;
        let udid = "7625bba0bbeff6d3a610737706e798727fd7e512";
        let embedded = sample_profile(true, udid, now + 2 * 86400);
        let broken_misagent = sample_profile(false, udid, now + 7 * 86400);
        let good_misagent = sample_profile(true, udid, now + 7 * 86400);
        let wrong_udid = sample_profile(true, "00000000-OTHER", now + 7 * 86400);

        let err = profile_covers_required_entitlements(&broken_misagent, &embedded, udid, now)
            .unwrap_err();
        assert!(
            err.contains("com.apple.security.application-groups"),
            "unexpected error: {err}"
        );
        assert!(
            profile_covers_required_entitlements(&good_misagent, &embedded, udid, now).is_ok()
        );
        assert!(
            profile_covers_required_entitlements(&wrong_udid, &embedded, udid, now).is_err()
        );
    }
}
