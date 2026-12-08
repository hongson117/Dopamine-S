//! Identity, embedded provisioning profile parsing, and bundle matching for Dopamine-S.
//! Completely independent from 4AppleTV-S and InfinitySideload.

use std::path::Path;
use std::time::UNIX_EPOCH;

use serde_json::{json, Value};

pub const BASE_BUNDLE_ID: &str = "com.hongson117.dopamines";
pub const BASE_ROOTHIDE_BUNDLE_ID: &str = "com.hongson117.dopamines-roothide";

/// Matches `com.hongson117.dopamines` or `com.hongson117.dopamines-roothide` (with optional `.TEAMID` suffix),
/// and tolerates upstream `com.opa334.Dopamine` / `com.opa334.Dopamine-roothide` if re-signed directly.
pub fn own_id(bundle_id: &str) -> bool {
    matches_prefix(bundle_id, BASE_BUNDLE_ID)
        || matches_prefix(bundle_id, BASE_ROOTHIDE_BUNDLE_ID)
        || matches_prefix(bundle_id, "com.opa334.Dopamine")
        || matches_prefix(bundle_id, "com.opa334.Dopamine-roothide")
}

fn matches_prefix(bundle_id: &str, base: &str) -> bool {
    if bundle_id == base {
        return true;
    }
    let Some(suffix) = bundle_id.strip_prefix(base).and_then(|s| s.strip_prefix('.')) else {
        return false;
    };
    suffix.len() == 10 && suffix.bytes().all(|c| c.is_ascii_alphanumeric())
}

pub fn strip_team_suffix(bundle_id: &str) -> String {
    if let Some((prefix, tail)) = bundle_id.rsplit_once('.') {
        if tail.len() == 10 && tail.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
            return prefix.to_string();
        }
    }
    bundle_id.to_string()
}

#[derive(Debug, Clone)]
pub struct ParsedProfile {
    pub uuid: String,
    pub name: String,
    pub team_id: String,
    pub application_identifier: String,
    pub expires_unix: i64,
    pub developer_certs_der: Vec<Vec<u8>>,
    pub raw_plist: plist::Dictionary,
}

/// Extract XML plist payload embedded inside CMS/PKCS#7 `.mobileprovision` bytes.
pub fn parse_mobileprovision_bytes(raw: &[u8]) -> Option<ParsedProfile> {
    let start_marker = b"<?xml";
    let end_marker = b"</plist>";
    let start = raw
        .windows(start_marker.len())
        .position(|w| w == start_marker)?;
    let end_rel = raw[start..]
        .windows(end_marker.len())
        .position(|w| w == end_marker)?;
    let xml = &raw[start..start + end_rel + end_marker.len()];
    let value = plist::Value::from_reader_xml(xml).ok()?;
    let dict = value.as_dictionary()?.clone();

    let uuid = dict
        .get("UUID")
        .and_then(|v| v.as_string())
        .unwrap_or_default()
        .to_string();
    let name = dict
        .get("Name")
        .and_then(|v| v.as_string())
        .unwrap_or_default()
        .to_string();
    let team_id = dict
        .get("TeamIdentifier")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_string())
        .unwrap_or_default()
        .to_string();
    let application_identifier = dict
        .get("Entitlements")
        .and_then(|v| v.as_dictionary())
        .and_then(|e| e.get("application-identifier"))
        .and_then(|v| v.as_string())
        .unwrap_or_default()
        .to_string();
    let expires_unix = dict
        .get("ExpirationDate")
        .and_then(|v| v.as_date())
        .and_then(|d| {
            let st: std::time::SystemTime = d.into();
            st.duration_since(UNIX_EPOCH).ok().map(|dur| dur.as_secs() as i64)
        })
        .unwrap_or(0);
    let developer_certs_der = dict
        .get("DeveloperCertificates")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_data().map(|b| b.to_vec()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Some(ParsedProfile {
        uuid,
        name,
        team_id,
        application_identifier,
        expires_unix,
        developer_certs_der,
        raw_plist: dict,
    })
}

pub fn inspect_bundle_profile(app_dir: &Path) -> Value {
    let info_path = app_dir.join("Info.plist");
    let info = plist::Value::from_file(&info_path)
        .ok()
        .and_then(|v| v.into_dictionary());
    let bundle_id = info
        .as_ref()
        .and_then(|d| d.get("CFBundleIdentifier"))
        .and_then(|v| v.as_string())
        .unwrap_or_default()
        .to_string();
    let display_name = info
        .as_ref()
        .and_then(|d| d.get("CFBundleDisplayName").or_else(|| d.get("CFBundleName")))
        .and_then(|v| v.as_string())
        .unwrap_or("Dopamine-S")
        .to_string();
    let version = info
        .as_ref()
        .and_then(|d| d.get("CFBundleShortVersionString"))
        .and_then(|v| v.as_string())
        .unwrap_or_default()
        .to_string();
    let build = info
        .as_ref()
        .and_then(|d| d.get("CFBundleVersion"))
        .and_then(|v| v.as_string())
        .unwrap_or_default()
        .to_string();

    let is_trollstore = app_dir
        .parent()
        .map(|p| p.join("_TrollStore").exists())
        .unwrap_or(false);

    let profile_path = app_dir.join("embedded.mobileprovision");
    let parsed = std::fs::read(&profile_path)
        .ok()
        .and_then(|raw| parse_mobileprovision_bytes(&raw));

    let now_unix = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    if let Some(p) = parsed {
        let remaining_secs = (p.expires_unix - now_unix).max(0);
        json!({
            "ok": true,
            "bundle_id": bundle_id,
            "name": display_name,
            "version": version,
            "build": build,
            "is_trollstore": is_trollstore,
            "has_profile": true,
            "profile_uuid": p.uuid,
            "profile_name": p.name,
            "team_id": p.team_id,
            "application_identifier": p.application_identifier,
            "expires_unix": p.expires_unix,
            "remaining_seconds": remaining_secs,
            "remaining_days": remaining_secs as f64 / 86400.0,
            "is_expired": p.expires_unix > 0 && now_unix >= p.expires_unix,
        })
    } else {
        json!({
            "ok": true,
            "bundle_id": bundle_id,
            "name": display_name,
            "version": version,
            "build": build,
            "is_trollstore": is_trollstore,
            "has_profile": false,
            "team_id": "",
            "application_identifier": "",
            "expires_unix": 0,
            "remaining_seconds": 0,
            "remaining_days": 0.0,
            "is_expired": false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_dopamine_s_bundle_ids() {
        assert!(own_id("com.hongson117.dopamines"));
        assert!(own_id("com.hongson117.dopamines.AQ6QUP3REN"));
        assert!(own_id("com.hongson117.dopamines-roothide"));
        assert!(own_id("com.hongson117.dopamines-roothide.AQ6QUP3REN"));
        assert!(own_id("com.opa334.Dopamine.A5CFR7SJU8"));
        assert!(own_id("com.opa334.Dopamine-roothide.A5CFR7SJU8"));
        assert!(!own_id("com.hongson117.fourappletv.AQ6QUP3REN"));
        assert!(!own_id("com.hongson117.dopamines.AQ6QUP3REN.widget"));
        assert!(!own_id("com.hongson117.dopamines-roothide.AQ6QUP3REN.widget"));
        assert!(!own_id("com.example.other"));
    }

    #[test]
    fn parses_mobileprovision_payload() {
        let mut ent = plist::Dictionary::new();
        ent.insert(
            "application-identifier".into(),
            plist::Value::String("TEAM123456.com.hongson117.dopamines.TEAM123456".into()),
        );
        let mut root = plist::Dictionary::new();
        root.insert("UUID".into(), plist::Value::String("uuid-1234".into()));
        root.insert("Name".into(), plist::Value::String("iOS Team Provisioning".into()));
        root.insert(
            "TeamIdentifier".into(),
            plist::Value::Array(vec![plist::Value::String("TEAM123456".into())]),
        );
        root.insert("Entitlements".into(), plist::Value::Dictionary(ent));
        root.insert(
            "ExpirationDate".into(),
            plist::Value::Date(plist::Date::from(
                UNIX_EPOCH + std::time::Duration::from_secs(1_900_000_000),
            )),
        );
        let mut xml = Vec::new();
        plist::to_writer_xml(&mut xml, &plist::Value::Dictionary(root)).unwrap();
        let mut wrapped = b"CMS_HEADER_PREFIX".to_vec();
        wrapped.extend_from_slice(&xml);
        wrapped.extend_from_slice(b"CMS_TRAILER_BYTES");

        let parsed = parse_mobileprovision_bytes(&wrapped).unwrap();
        assert_eq!(parsed.uuid, "uuid-1234");
        assert_eq!(parsed.team_id, "TEAM123456");
        assert_eq!(
            parsed.application_identifier,
            "TEAM123456.com.hongson117.dopamines.TEAM123456"
        );
        assert_eq!(parsed.expires_unix, 1_900_000_000);
    }
}
