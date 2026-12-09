//! Low-RAM streaming self-packer and Team ID verifier for Dopamine-S.
//!
//! Improvements over 4AppleTV-S (addressing 3 GB RAM iPhone 8 Plus + 60 MB Dopamine bundle):
//! - Streams files directly from the running `.app` into the ZIP using a 64 KB buffer
//!   (no staging directory copy, zero whole-file `std::fs::read`).
//! - Preserves symlinks verbatim inside the ZIP instead of flattening or dropping them.
//! - Uses `CompressionMethod::Stored` for already-compressed resources (`.zst`, `.tar.zst`,
//!   `.xz`, `.gz`, `.png`, `.jpg`, `.car`, `.deb`) to minimize CPU & memory usage.
//! - Skips `_CodeSignature` cleanly at every bundle level so `apple-codesign-quick` writes
//!   fresh signatures for the main binary and all 9 nested exploit `.framework`s.

use std::io::Read;
use std::path::{Path, PathBuf};

use isideload::dev::teams::DeveloperTeam;
use serde_json::{json, Value};

/// RAII temporary path guard so failed renewals never leave 60 MB artifacts behind.
pub struct TempFileGuard(pub PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.0.is_dir() {
            let _ = std::fs::remove_dir_all(&self.0);
        } else {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

pub fn installed_team_from_app_optional(app_dir: &Path) -> Option<String> {
    let profile_path = app_dir.join("embedded.mobileprovision");
    let bytes = std::fs::read(&profile_path).ok()?;
    if bytes.len() > 2 * 1024 * 1024 {
        return None;
    }
    let profile = apple_codesign_quick::ProvisioningProfile::parse(&bytes).ok()?;
    let id = profile.team_id();
    if id.len() != 10 || !id.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(id.to_string())
}

pub fn installed_team_from_app(app_dir: &Path) -> Result<String, String> {
    installed_team_from_app_optional(app_dir).ok_or_else(|| {
        "Không đọc được Team ID từ embedded.mobileprovision của Dopamine-S đang chạy.".to_string()
    })
}

pub fn select_team(
    teams: &[DeveloperTeam],
    expected: &str,
    account: &str,
) -> Result<DeveloperTeam, String> {
    teams
        .iter()
        .find(|t| t.team_id.eq_ignore_ascii_case(expected))
        .cloned()
        .ok_or_else(|| {
            format!(
                "Apple ID {account} không thuộc Team {expected} đang ký Dopamine-S. Hãy đăng nhập đúng Apple ID đã dùng để cài bản ban đầu."
            )
        })
}

/// Selects the matching team if the signed-in Apple ID owns the current installation's team
/// (`migrating = false`), OR automatically switches to the signed-in Apple ID's own team
/// (`migrating = true`) when transitioning from an Enterprise / ESign / KSign / `.p12` /
/// different Apple ID installation to free 7-day self-renewal.
pub fn select_team_or_migrate(
    teams: &[DeveloperTeam],
    expected: Option<&str>,
    account: &str,
) -> Result<(DeveloperTeam, bool), String> {
    if let Some(exp) = expected.filter(|s| !s.is_empty()) {
        if let Some(matched) = teams.iter().find(|t| t.team_id.eq_ignore_ascii_case(exp)) {
            return Ok((matched.clone(), false));
        }
    }
    let first = teams.first().cloned().ok_or_else(|| {
        format!("Apple ID {account} không có Developer Team nào để ký ứng dụng.")
    })?;
    Ok((first, true))
}

/// Returns true for Dopamine-S / Dopamine-RH bundles even if initially re-signed under a custom
/// Bundle ID by ESign / KSign / Scarlet / Enterprise tools.
pub fn is_dopamine_bundle(bundle_path: &Path) -> bool {
    let info = crate::owner_setup::inspect_bundle_profile(bundle_path);
    let bundle_id = info["bundle_id"].as_str().unwrap_or("");
    if crate::owner_setup::own_id(bundle_id) {
        return true;
    }
    let info_dict = plist::Value::from_file(bundle_path.join("Info.plist"))
        .ok()
        .and_then(|v| v.into_dictionary());
    let exec = info_dict
        .as_ref()
        .and_then(|d| d.get("CFBundleExecutable"))
        .and_then(|v| v.as_string())
        .unwrap_or("");
    exec == "Dopamine"
        && (bundle_path.join("Dopamine.roothide").exists()
            || bundle_path.join("Frameworks/ClearSword.framework").exists()
            || bundle_path.join("basebin.tar").exists())
}

pub fn default_base_bundle_id_for_app(bundle_path: &Path) -> &'static str {
    if bundle_path.join("Dopamine.roothide").exists() {
        crate::owner_setup::BASE_ROOTHIDE_BUNDLE_ID
    } else {
        crate::owner_setup::BASE_BUNDLE_ID
    }
}

fn is_precompressed(path: &Path) -> bool {
    let lower = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    [
        ".zst", ".xz", ".gz", ".bz2", ".zip", ".ipa", ".deb", ".png", ".jpg", ".jpeg", ".webp",
        ".car", ".mp4", ".m4a",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

#[cfg(unix)]
fn unix_mode_bits(md: &std::fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    md.permissions().mode() & 0o777
}

#[cfg(not(unix))]
fn unix_mode_bits(_md: &std::fs::Metadata) -> u32 {
    0o755
}

/// Streams the running `.app` directly into `Payload/<App>.app/...` inside `output_path`.
pub fn pack_running_bundle_streaming(
    bundle_path: &Path,
    output_path: &Path,
) -> Result<Value, String> {
    pack_running_bundle_streaming_with_bundle_id(bundle_path, output_path, None)
}

/// Streams the running `.app` into `output_path`, optionally rewriting the root `Info.plist`
/// `CFBundleIdentifier` to `override_bundle_id` (used when migrating from Enterprise / ESign /
/// another Apple ID to a clean 1-slot free Apple ID installation) and ensuring `UIFileSharingEnabled`
/// stays true so `HouseArrest` can transfer `pairing.plist` and the signing key to the new copy.
pub fn pack_running_bundle_streaming_with_bundle_id(
    bundle_path: &Path,
    output_path: &Path,
    override_bundle_id: Option<&str>,
) -> Result<Value, String> {
    if !bundle_path.is_dir() || !bundle_path.join("Info.plist").is_file() {
        return Err("Không tìm thấy bundle Dopamine-S đang chạy.".into());
    }
    let info = crate::owner_setup::inspect_bundle_profile(bundle_path);
    let bundle_id = info["bundle_id"].as_str().unwrap_or("");
    if !is_dopamine_bundle(bundle_path) {
        return Err(format!(
            "Bundle '{bundle_id}' không thuộc dòng ứng dụng Dopamine-S / Dopamine-RH."
        ));
    }

    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let app_dir_name = bundle_path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| n.ends_with(".app"))
        .unwrap_or("Dopamine.app");

    let out_file =
        std::fs::File::create(output_path).map_err(|e| format!("Không tạo được IPA tạm: {e}"))?;
    let mut zip = zip::ZipWriter::new(out_file);
    let root_prefix = format!("Payload/{app_dir_name}");
    let root_info_zip_path = format!("{root_prefix}/Info.plist");
    let mut buf = vec![0u8; 64 * 1024];

    let mut stack: Vec<(PathBuf, String)> = vec![(bundle_path.to_path_buf(), root_prefix)];
    while let Some((dir, zip_rel)) = stack.pop() {
        zip.add_directory(
            format!("{zip_rel}/"),
            zip::write::SimpleFileOptions::default().unix_permissions(0o755),
        )
        .map_err(|e| e.to_string())?;

        let mut entries: Vec<_> = std::fs::read_dir(&dir)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        entries.sort_by_key(|e| e.file_name());

        for entry in entries {
            let fname_os = entry.file_name();
            let fname = fname_os.to_string_lossy();
            if fname == "_CodeSignature" || fname == "SC_Info" {
                continue;
            }
            let path = entry.path();
            let entry_zip_path = format!("{zip_rel}/{fname}");
            let md = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;

            if md.file_type().is_symlink() {
                let target = std::fs::read_link(&path).map_err(|e| e.to_string())?;
                zip.add_symlink(
                    entry_zip_path,
                    target.to_string_lossy(),
                    zip::write::SimpleFileOptions::default(),
                )
                .map_err(|e| e.to_string())?;
            } else if md.is_dir() {
                stack.push((path, entry_zip_path));
            } else if md.is_file() {
                if let Some(new_base_id) = override_bundle_id {
                    if entry_zip_path == root_info_zip_path {
                        let mut dict = plist::Value::from_file(&path)
                            .map_err(|e| format!("Không đọc được Info.plist: {e}"))?
                            .into_dictionary()
                            .ok_or_else(|| "Info.plist không phải dictionary.".to_string())?;
                        dict.insert(
                            "CFBundleIdentifier".into(),
                            plist::Value::String(new_base_id.to_string()),
                        );
                        dict.insert("UIFileSharingEnabled".into(), plist::Value::Boolean(true));
                        let mut xml_bytes = Vec::new();
                        plist::to_writer_xml(&mut xml_bytes, &plist::Value::Dictionary(dict))
                            .map_err(|e| format!("Không ghi được Info.plist mới: {e}"))?;
                        let opts = zip::write::SimpleFileOptions::default()
                            .compression_method(zip::CompressionMethod::Deflated)
                            .unix_permissions(unix_mode_bits(&md));
                        zip.start_file(entry_zip_path, opts)
                            .map_err(|e| e.to_string())?;
                        std::io::Write::write_all(&mut zip, &xml_bytes)
                            .map_err(|e| e.to_string())?;
                        continue;
                    }
                }
                let method = if is_precompressed(&path) {
                    zip::CompressionMethod::Stored
                } else {
                    zip::CompressionMethod::Deflated
                };
                let opts = zip::write::SimpleFileOptions::default()
                    .compression_method(method)
                    .unix_permissions(unix_mode_bits(&md))
                    .large_file(md.len() > 0xFFFF_0000);
                zip.start_file(entry_zip_path, opts)
                    .map_err(|e| e.to_string())?;
                let mut reader = std::fs::File::open(&path).map_err(|e| e.to_string())?;
                loop {
                    let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    std::io::Write::write_all(&mut zip, &buf[..n]).map_err(|e| e.to_string())?;
                }
            }
        }
    }

    zip.finish()
        .map_err(|e| format!("Hoàn tất đóng gói IPA tạm thất bại: {e}"))?;

    Ok(json!({
        "ok": true,
        "ipa_path": output_path.to_string_lossy(),
        "bundle_id": override_bundle_id.unwrap_or(bundle_id),
        "name": info["name"],
        "version": info["version"],
    }))
}

/// Validates a downloaded GitHub update `.ipa` and streams it into `output_path` with its root
/// `Info.plist` `CFBundleIdentifier` aligned to `target_bundle_id` (for seamless in-place upgrade
/// preserving pairing.plist, credentials, and jailbreak data) and stale signatures stripped.
pub fn prepare_override_ipa_with_bundle_id(
    source_ipa: &Path,
    output_path: &Path,
    target_bundle_id: &str,
    expect_roothide: bool,
) -> Result<Value, String> {
    if !source_ipa.is_file() {
        return Err("Không tìm thấy tệp IPA cập nhật đã tải.".into());
    }
    if target_bundle_id.trim().is_empty() {
        return Err("Thiếu Bundle ID đích khi chuẩn bị bản cập nhật.".into());
    }

    let in_file = std::fs::File::open(source_ipa)
        .map_err(|e| format!("Không mở được IPA cập nhật: {e}"))?;
    let mut archive = zip::ZipArchive::new(in_file)
        .map_err(|e| format!("Tệp IPA cập nhật không phải gói ZIP hợp lệ: {e}"))?;

    let mut app_prefix: Option<String> = None;
    let mut has_roothide_marker = false;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name();
        if app_prefix.is_none() && name.starts_with("Payload/") && name.ends_with(".app/Info.plist") {
            let parts: Vec<&str> = name.split('/').collect();
            if parts.len() == 3 {
                app_prefix = Some(format!("{}/{}/", parts[0], parts[1]));
            }
        }
        if name.starts_with("Payload/") && name.ends_with(".app/Dopamine.roothide") {
            has_roothide_marker = true;
        }
    }
    let Some(app_prefix) = app_prefix else {
        return Err("IPA tải về không chứa Payload/*.app/Info.plist hợp lệ.".into());
    };
    if has_roothide_marker != expect_roothide {
        return Err(if expect_roothide {
            "Tệp IPA tải về là bản Rootless (không khớp Dopamine-RH RootHide đang chạy).".into()
        } else {
            "Tệp IPA tải về là bản RootHide (không khớp Dopamine-S Rootless đang chạy).".into()
        });
    }

    let root_plist_path = format!("{app_prefix}Info.plist");
    let mut plist_bytes = Vec::new();
    {
        let mut entry = archive
            .by_name(&root_plist_path)
            .map_err(|e| format!("Không đọc được Info.plist trong IPA cập nhật: {e}"))?;
        entry.read_to_end(&mut plist_bytes).map_err(|e| e.to_string())?;
    }
    let mut dict = plist::from_bytes::<plist::Value>(&plist_bytes)
        .map_err(|e| format!("Info.plist trong IPA cập nhật bị lỗi: {e}"))?
        .into_dictionary()
        .ok_or_else(|| "Info.plist trong IPA cập nhật không đúng định dạng dictionary.".to_string())?;

    let exec = dict
        .get("CFBundleExecutable")
        .and_then(|v| v.as_string())
        .unwrap_or("");
    if exec != "Dopamine" {
        return Err(format!(
            "IPA tải về không phải Dopamine (CFBundleExecutable={exec})."
        ));
    }

    let new_ver = dict
        .get("CFBundleShortVersionString")
        .and_then(|v| v.as_string())
        .unwrap_or("3.0.13")
        .to_string();
    let new_tag = dict
        .get("DSReleaseTag")
        .and_then(|v| v.as_string())
        .unwrap_or("")
        .to_string();
    dict.insert(
        "CFBundleIdentifier".into(),
        plist::Value::String(target_bundle_id.to_string()),
    );
    dict.insert("UIFileSharingEnabled".into(), plist::Value::Boolean(true));
    let mut patched_plist = Vec::new();
    plist::to_writer_xml(&mut patched_plist, &plist::Value::Dictionary(dict))
        .map_err(|e| format!("Ghi lại Info.plist cho bản cập nhật thất bại: {e}"))?;

    if let Some(parent) = output_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let out_file = std::fs::File::create(output_path)
        .map_err(|e| format!("Không tạo được tệp IPA cập nhật tạm: {e}"))?;
    let mut writer = zip::ZipWriter::new(out_file);
    let mut buf = vec![0u8; 64 * 1024];

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().to_string();
        if name.contains("/_CodeSignature/")
            || name.ends_with("/_CodeSignature")
            || name.ends_with("/embedded.mobileprovision")
        {
            continue;
        }
        let mode = entry.unix_mode().unwrap_or(if entry.is_dir() { 0o755 } else { 0o644 });
        if entry.is_dir() {
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .unix_permissions(mode);
            writer.add_directory(name, opts).map_err(|e| e.to_string())?;
            continue;
        }
        if name == root_plist_path {
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .unix_permissions(0o644);
            writer.start_file(name, opts).map_err(|e| e.to_string())?;
            std::io::Write::write_all(&mut writer, &patched_plist).map_err(|e| e.to_string())?;
            continue;
        }
        let method = if is_precompressed(Path::new(&name)) {
            zip::CompressionMethod::Stored
        } else {
            zip::CompressionMethod::Deflated
        };
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(method)
            .unix_permissions(mode)
            .large_file(entry.size() > 0xFFFF_0000);
        writer.start_file(name, opts).map_err(|e| e.to_string())?;
        loop {
            let n = entry.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            std::io::Write::write_all(&mut writer, &buf[..n]).map_err(|e| e.to_string())?;
        }
    }

    writer
        .finish()
        .map_err(|e| format!("Hoàn tất đóng gói IPA cập nhật thất bại: {e}"))?;

    Ok(json!({
        "ok": true,
        "ipa_path": output_path.to_string_lossy(),
        "bundle_id": target_bundle_id,
        "version": new_ver,
        "release_tag": new_tag,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team(id: &str) -> DeveloperTeam {
        DeveloperTeam {
            name: None,
            team_id: id.into(),
            r#type: None,
            status: None,
        }
    }

    #[test]
    fn team_selection_fails_closed() {
        let teams = vec![team("OTHER12345"), team("AQ6QUP3REN")];
        assert_eq!(
            select_team(&teams, "AQ6QUP3REN", "owner@example.com")
                .unwrap()
                .team_id,
            "AQ6QUP3REN"
        );
        assert!(select_team(&[team("OTHER12345")], "AQ6QUP3REN", "a@b.com").is_err());

        // Cross-profile migration: same team -> migrating=false; different team or no profile -> migrating=true.
        let (t1, mig1) = select_team_or_migrate(&teams, Some("AQ6QUP3REN"), "owner@example.com").unwrap();
        assert_eq!(t1.team_id, "AQ6QUP3REN");
        assert!(!mig1);

        let (t2, mig2) = select_team_or_migrate(&[team("FREE123456")], Some("ENT9999999"), "free@example.com").unwrap();
        assert_eq!(t2.team_id, "FREE123456");
        assert!(mig2);

        let (t3, mig3) = select_team_or_migrate(&[team("FREE123456")], None, "free@example.com").unwrap();
        assert_eq!(t3.team_id, "FREE123456");
        assert!(mig3);
    }

    #[test]
    fn streaming_packer_skips_codesign_and_stores_precompressed() {
        let root = std::env::temp_dir().join(format!(
            "dopamine-s-pack-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _guard = TempFileGuard(root.clone());
        let app = root.join("Dopamine.app");
        std::fs::create_dir_all(app.join("_CodeSignature")).unwrap();
        std::fs::create_dir_all(app.join("Frameworks/ClearSword.framework/_CodeSignature")).unwrap();

        let mut info = plist::Dictionary::new();
        info.insert(
            "CFBundleIdentifier".into(),
            "com.hongson117.dopamines.AQ6QUP3REN".into(),
        );
        info.insert("CFBundleName".into(), "Dopamine-S".into());
        info.insert("CFBundleShortVersionString".into(), "3.0.13".into());
        plist::to_file_xml(app.join("Info.plist"), &info).unwrap();

        std::fs::write(app.join("Dopamine"), b"macho-main").unwrap();
        std::fs::write(app.join("_CodeSignature/CodeResources"), b"stale").unwrap();
        std::fs::write(app.join("bootstrap-iphoneos-arm64.tar.zst"), b"zstd-payload").unwrap();
        std::fs::write(
            app.join("Frameworks/ClearSword.framework/ClearSword"),
            b"macho-exploit",
        )
        .unwrap();
        std::fs::write(
            app.join("Frameworks/ClearSword.framework/_CodeSignature/CodeResources"),
            b"stale-nested",
        )
        .unwrap();

        let ipa = root.join("out.ipa");
        let res = pack_running_bundle_streaming(&app, &ipa).unwrap();
        assert_eq!(res["ok"], true);

        let mut archive = zip::ZipArchive::new(std::fs::File::open(&ipa).unwrap()).unwrap();
        let names: Vec<String> = (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().to_string())
            .collect();
        assert!(names.iter().any(|n| n == "Payload/Dopamine.app/Dopamine"));
        assert!(names
            .iter()
            .any(|n| n == "Payload/Dopamine.app/Frameworks/ClearSword.framework/ClearSword"));
        assert!(!names.iter().any(|n| n.contains("_CodeSignature")));

        let zst = archive
            .by_name("Payload/Dopamine.app/bootstrap-iphoneos-arm64.tar.zst")
            .unwrap();
        assert_eq!(zst.compression(), zip::CompressionMethod::Stored);
    }

    #[test]
    fn override_ipa_rewrites_bundle_id_and_rejects_wrong_variant() {
        let root = std::env::temp_dir().join(format!(
            "dopamine-s-override-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _guard = TempFileGuard(root.clone());
        std::fs::create_dir_all(&root).unwrap();

        let src_ipa = root.join("src.ipa");
        {
            let f = std::fs::File::create(&src_ipa).unwrap();
            let mut w = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            let mut info = plist::Dictionary::new();
            info.insert("CFBundleIdentifier".into(), "com.hongson117.dopamines".into());
            info.insert("CFBundleExecutable".into(), "Dopamine".into());
            info.insert("CFBundleShortVersionString".into(), "3.0.13".into());
            info.insert("DSReleaseTag".into(), "v3.0.13-s10".into());
            let mut buf = Vec::new();
            plist::to_writer_xml(&mut buf, &plist::Value::Dictionary(info)).unwrap();
            w.start_file("Payload/Dopamine.app/Info.plist", opts).unwrap();
            std::io::Write::write_all(&mut w, &buf).unwrap();
            w.start_file("Payload/Dopamine.app/Dopamine", opts).unwrap();
            std::io::Write::write_all(&mut w, b"macho").unwrap();
            w.start_file("Payload/Dopamine.app/_CodeSignature/CodeResources", opts).unwrap();
            std::io::Write::write_all(&mut w, b"oldsig").unwrap();
            w.finish().unwrap();
        }

        // Wrong variant (expect roothide, given rootless) must fail closed
        let bad_out = root.join("bad.ipa");
        assert!(prepare_override_ipa_with_bundle_id(
            &src_ipa,
            &bad_out,
            "com.hongson117.dopamines-roothide.TEAM123456",
            true
        )
        .is_err());

        // Matching variant succeeds, rewrites bundle ID, strips _CodeSignature
        let ok_out = root.join("ok.ipa");
        let res = prepare_override_ipa_with_bundle_id(
            &src_ipa,
            &ok_out,
            "com.hongson117.dopamines.BSV5CJQF89",
            false,
        )
        .unwrap();
        assert_eq!(res["bundle_id"], "com.hongson117.dopamines.BSV5CJQF89");
        assert_eq!(res["release_tag"], "v3.0.13-s10");

        let mut arch = zip::ZipArchive::new(std::fs::File::open(&ok_out).unwrap()).unwrap();
        assert!(arch.by_name("Payload/Dopamine.app/_CodeSignature/CodeResources").is_err());
        let mut plist_raw = Vec::new();
        arch.by_name("Payload/Dopamine.app/Info.plist")
            .unwrap()
            .read_to_end(&mut plist_raw)
            .unwrap();
        let parsed = plist::from_bytes::<plist::Value>(&plist_raw)
            .unwrap()
            .into_dictionary()
            .unwrap();
        assert_eq!(
            parsed.get("CFBundleIdentifier").and_then(|v| v.as_string()),
            Some("com.hongson117.dopamines.BSV5CJQF89")
        );
        assert_eq!(
            parsed.get("UIFileSharingEnabled").and_then(|v| v.as_boolean()),
            Some(true)
        );
    }
}
