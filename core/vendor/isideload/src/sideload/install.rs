use idevice::{
    IdeviceService, RsdService,
    afc::AfcClient,
    installation_proxy::InstallationProxyClient,
    provider::{IdeviceProvider, RsdProvider},
    rsd::RsdHandshake,
};
use plist_macro::plist;
use rootcause::option_ext::OptionExt;
use rootcause::prelude::*;

use crate::SideloadError as Error;
use std::pin::Pin;
use std::{future::Future, path::Path};

const AFC_UPLOAD_CHUNK_SIZE: usize = if cfg!(target_arch = "wasm32") {
    8 * 1024
} else if cfg!(target_os = "ios") {
    256 * 1024
} else {
    1024 * 1024
};

/// Installs an ***already signed*** app onto your device.
/// To sign and install an app, see [`crate::sideload::sideload_app`]
pub async fn install_app(
    provider: &impl IdeviceProvider,
    app_path: &Path,
    progress_callback: impl Fn(u64) + Send + Sync,
) -> Result<(), Report> {
    install_app_mode(provider, app_path, false, progress_callback).await
}

/// Uploads an already-signed `.app` directory into AFC `staging_dir` (e.g. `PublicStaging/Dopamine-S-<nonce>.app`),
/// returning total bytes uploaded. Ensures `PublicStaging` parent exists and attaches exact operation/path context.
pub async fn afc_upload_app(
    afc_client: &mut AfcClient,
    app_path: &Path,
    staging_dir: &str,
    progress_callback: impl Fn(u64) + Send + Sync,
) -> Result<u64, Report> {
    if let Some((parent, _)) = staging_dir.rsplit_once('/') {
        if !parent.is_empty() {
            let _ = afc_client.mk_dir(parent).await;
        }
    }
    let total_size = get_dir_size(app_path).unwrap_or(1).max(1) as f64;
    let mut uploaded = 0u64;
    let cb = |progress: f64| {
        progress_callback((progress * 70.0) as u64);
    };
    afc_upload_dir(
        afc_client,
        app_path,
        staging_dir,
        &cb,
        &mut uploaded,
        total_size,
    )
    .await
    .context("Mất kết nối khi gửi dữ liệu ứng dụng (AFC)")?;
    Ok(uploaded)
}

/// Runs InstallationProxy `Upgrade` or `Install` for an already-staged `staging_dir` on an existing client.
pub async fn install_staged_app(
    instproxy_client: &mut InstallationProxyClient,
    staging_dir: &str,
    upgrade: bool,
    progress_callback: impl Fn(u64) + Send + Sync,
) -> Result<(), Report> {
    let options = plist!(dict {
        "PackageType": "Developer"
    });
    let cb = async |(percentage, _): (u64, ())| {
        progress_callback((70.0 + 0.3 * percentage as f64) as u64);
    };
    if upgrade {
        instproxy_client
            .upgrade_with_callback(
                staging_dir.to_string(),
                Some(plist::Value::Dictionary(options)),
                cb,
                (),
            )
            .await
            .map_err(Error::IdeviceError)
            .context(format!(
                "Lỗi khi chờ iOS cài đè ứng dụng (Upgrade {staging_dir})"
            ))?;
    } else {
        instproxy_client
            .install_with_callback(
                staging_dir.to_string(),
                Some(plist::Value::Dictionary(options)),
                cb,
                (),
            )
            .await
            .map_err(Error::IdeviceError)
            .context(format!(
                "Lỗi khi chờ iOS cài ứng dụng (Install {staging_dir})"
            ))?;
    }
    Ok(())
}

/// Installs (or upgrades in-place when `upgrade` is true) an ***already signed*** app over Lockdown.
pub async fn install_app_mode(
    provider: &impl IdeviceProvider,
    app_path: &Path,
    upgrade: bool,
    progress_callback: impl Fn(u64) + Send + Sync,
) -> Result<(), Report> {
    let mut afc_client = AfcClient::connect(provider)
        .await
        .map_err(Error::IdeviceError)
        .context("Không mở được dịch vụ truyền file AFC (Lockdown)")?;

    let dir = format!(
        "PublicStaging/{}",
        app_path.file_name().ok_or_report()?.to_string_lossy()
    );
    afc_upload_app(&mut afc_client, app_path, &dir, &progress_callback).await?;

    let mut instproxy_client = InstallationProxyClient::connect(provider)
        .await
        .map_err(Error::IdeviceError)
        .context("Không mở được dịch vụ cài ứng dụng (Lockdown)")?;

    install_staged_app(&mut instproxy_client, &dir, upgrade, &progress_callback).await
}

/// Unofficial fork: `install_app_rsd`, or Upgrade over the installed app when `upgrade`.
pub async fn install_app_rsd(
    provider: &mut impl RsdProvider,
    handshake: &mut RsdHandshake,
    app_path: &Path,
    progress_callback: impl Fn(u64) + Send + Sync,
) -> Result<(), Report> {
    install_app_rsd_mode(provider, handshake, app_path, false, progress_callback).await
}

/// Installs an ***already signed*** app onto your device.
/// To sign and install an app, see [`crate::sideload::sideload_app`]
pub async fn install_app_rsd_mode(
    provider: &mut impl RsdProvider,
    handshake: &mut RsdHandshake,
    app_path: &Path,
    upgrade: bool,
    progress_callback: impl Fn(u64) + Send + Sync,
) -> Result<(), Report> {
    let mut afc_client = AfcClient::connect_rsd(provider, handshake)
        .await
        .map_err(Error::IdeviceError)
        .context("Không mở được dịch vụ truyền file AFC (Remote Pairing)")?;

    let dir = format!(
        "PublicStaging/{}",
        app_path.file_name().ok_or_report()?.to_string_lossy()
    );
    let total_size = get_dir_size(app_path).unwrap_or(1) as f64;
    let mut uploaded = 0;
    let cb = |pct: f64| {
        progress_callback((pct * 70.0) as u64);
    };
    afc_upload_dir(
        &mut afc_client,
        app_path,
        &dir,
        &cb,
        &mut uploaded,
        total_size,
    )
    .await
    .context("Mất kết nối khi gửi dữ liệu ứng dụng (AFC/Remote Pairing)")?;

    let mut instproxy_client = InstallationProxyClient::connect_rsd(provider, handshake)
        .await
        .map_err(Error::IdeviceError)
        .context("Không mở được dịch vụ cài ứng dụng (Remote Pairing)")?;

    let options = plist!(dict {
        "PackageType": "Developer"
    });

    let cb = async |(percentage, _): (u64, ())| {
        progress_callback((70.0 + 0.3 * percentage as f64) as u64);
    };
    if upgrade {
        instproxy_client
            .upgrade_with_callback(dir, Some(plist::Value::Dictionary(options)), cb, ())
            .await
            .map_err(Error::IdeviceError)
            .context("Lỗi khi chờ iOS cài đè ứng dụng (Remote Pairing)")?;
    } else {
        instproxy_client
            .install_with_callback(dir, Some(plist::Value::Dictionary(options)), cb, ())
            .await
            .map_err(Error::IdeviceError)
            .context("Lỗi khi chờ iOS cài ứng dụng (Remote Pairing)")?;
    }

    Ok(())
}

fn get_dir_size(path: &Path) -> Result<u64, Report> {
    let mut size = 0;
    for entry in isideload_vfs::fs::read_dir(path)? {
        let entry = entry?;
        let path = entry.path();
        let meta = isideload_vfs::fs::metadata(&path)?;
        if meta.is_dir() {
            size += get_dir_size(&path)?;
        } else {
            size += meta.len();
        }
    }
    Ok(size)
}

fn afc_upload_dir<'a>(
    afc_client: &'a mut AfcClient,
    path: &'a Path,
    afc_path: &'a str,
    cb: &'a (dyn Fn(f64) + Send + Sync),
    uploaded: &'a mut u64,
    total: f64,
) -> Pin<Box<dyn Future<Output = Result<(), Report>> + Send + 'a>> {
    Box::pin(async move {
        let entries = isideload_vfs::fs::read_dir(path)
            .context(format!("read_dir failed for {}", path.display()))?;
        afc_client
            .mk_dir(afc_path)
            .await
            .map_err(Error::IdeviceError)
            .context(format!("AFC mk_dir({afc_path}) failed"))?;

        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if isideload_vfs::fs::metadata(&path)
                .context(format!("metadata failed for {}", path.display()))?
                .is_dir()
            {
                let new_afc_path = format!(
                    "{}/{}",
                    afc_path,
                    path.file_name().ok_or_report()?.to_string_lossy()
                );
                afc_upload_dir(afc_client, &path, &new_afc_path, cb, uploaded, total).await?;
            } else {
                let remote_file = format!(
                    "{}/{}",
                    afc_path,
                    path.file_name().ok_or_report()?.to_string_lossy()
                );
                let mut file_handle = afc_client
                    .open(remote_file.clone(), idevice::afc::opcode::AfcFopenMode::WrOnly)
                    .await
                    .map_err(Error::IdeviceError)
                    .context(format!("AFC open({remote_file}) failed"))?;

                // Stream from disk in bounded chunks so large payloads (e.g. Dopamine's
                // bootstrap & basebin archives) never spike RAM on 3 GB iOS devices.
                use std::io::Read;
                let mut reader = std::fs::File::open(&path)
                    .context(format!("local File::open({}) failed", path.display()))?;
                let mut buf = vec![0u8; AFC_UPLOAD_CHUNK_SIZE];
                loop {
                    let n = reader
                        .read(&mut buf)
                        .context(format!("local read({}) failed", path.display()))?;
                    if n == 0 {
                        break;
                    }
                    file_handle
                        .write_entire(&buf[..n])
                        .await
                        .map_err(Error::IdeviceError)
                        .context(format!("AFC write({remote_file}, {n} B) failed"))?;
                    *uploaded += n as u64;
                    cb(*uploaded as f64 / total);
                }
                file_handle
                    .close()
                    .await
                    .map_err(Error::IdeviceError)
                    .context(format!("AFC close({remote_file}) failed"))?;
            }
        }
        Ok(())
    })
}
