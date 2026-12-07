//! Installer-only signing identity handoff for LiveContainerTV.
//! Called before resource sealing, with the exact identity used by the signer.
use std::io::Write;
use std::path::Path;
use plist::{Dictionary, Value};
use rootcause::prelude::*;
use sha1::{Digest, Sha1};
use x509_cert::der::Encode;
use crate::sideload::cert_identity::CertificateIdentity;

pub const LIVE_CONTAINER_TV: &str = "com.hongson117.livecontainertv";

pub fn is_livecontainertv(bundle_id: &str) -> bool {
    bundle_id == LIVE_CONTAINER_TV || bundle_id.strip_prefix(LIVE_CONTAINER_TV)
        .and_then(|suffix| suffix.strip_prefix('.'))
        .is_some_and(|team| team.len() == 10 && team.bytes().all(|c| c.is_ascii_alphanumeric()))
}

pub async fn inject_livecontainertv_identity(bundle_dir: &Path, identity: &CertificateIdentity) -> Result<(), Report> {
    let identity_id = uuid::Uuid::new_v4().to_string().to_uppercase();
    // These passwords and private bytes must never enter logs, JSON replies, or source artifacts.
    let password = format!("{}{}", uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let p12 = identity.as_p12(&password).await.context("Could not prepare LiveContainerTV signing identity")?;
    let fingerprint = hex::encode_upper(Sha1::digest(identity.certificate.to_der()?));
    let mut payload = Dictionary::new();
    payload.insert("Version".into(), Value::Integer(1u64.into()));
    payload.insert("IdentityID".into(), Value::String(identity_id));
    payload.insert("PKCS12Data".into(), Value::Data(p12));
    payload.insert("Password".into(), Value::String(password));
    payload.insert("CertificateSHA1".into(), Value::String(fingerprint));
    payload.insert("Installer".into(), Value::String("TVSideload".into()));
    // Both Full and Lite re-sign the bundle on refresh; its embedded profile is current.
    payload.insert("ExpiryMode".into(), Value::String("embedded".into()));
    let mut bytes = Vec::new();
    plist::to_writer_binary(&mut bytes, &payload).context("Could not encode LiveContainerTV identity package")?;
    let path = bundle_dir.join("LCTVBootstrap.plist");
    let mut file = isideload_vfs::fs::File::create(&path).context("Could not create LiveContainerTV identity package")?;
    file.write_all(&bytes).context("Could not save LiveContainerTV identity package")?;
    Ok(())
}
