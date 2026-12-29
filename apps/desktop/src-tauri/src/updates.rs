//! Asking GitHub whether a newer version exists, and fetching it after a check of its SHA-256.
//! Nothing is sent but the request itself; it happens only when the person asks or allows it.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const LATEST: &str = "https://api.github.com/repos/kosandra0/Final-Hope/releases/latest";
/// An installer is about 6 MB and an APK about 20 MB.
const MOST_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Update {
    pub version: String,
    pub newer: bool,
    pub page: String,
    /// The file for this system, if the release has one with a checksum.
    pub file: Option<Asset>,
    /// The release's notes as written on GitHub (plain text, cut to NOTES_CHARS), shown before installing.
    pub notes: String,
}

/// How much of a release's notes the app shows.
const NOTES_CHARS: usize = 4000;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

fn client() -> Result<reqwest::Client, &'static str> {
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    // The same `ring` back end as the internet connections; it lacks only post-quantum key exchange.
    #[allow(deprecated)]
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|_| "update_unavailable")?
        .with_root_certificates(roots)
        .with_no_client_auth();
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .user_agent("FINAL-HOPE-update-check")
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|_| "update_unavailable")
}

/// "1.2.10" is newer than "1.2.9". Anything that is not three numbers is never newer.
pub fn is_newer(found: &str, mine: &str) -> bool {
    let parse = |text: &str| -> Option<[u64; 3]> {
        let mut parts = text.trim_start_matches('v').split('.').map(|part| part.parse::<u64>().ok());
        let made = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(made)
    };
    matches!((parse(found), parse(mine)), (Some(found), Some(mine)) if found > mine)
}

/// The file meant for this system: the Windows installer or the Android APK.
fn pick(assets: Vec<ReleaseAsset>) -> Option<Asset> {
    let wanted = |name: &str| {
        if cfg!(target_os = "android") { name.ends_with(".apk") } else { name.ends_with("_x64-setup.exe") }
    };
    assets.into_iter().find(|asset| wanted(&asset.name)).and_then(|asset| {
        let sha256 = asset.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let safe = !asset.name.is_empty()
            && asset.name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
            && asset.browser_download_url.starts_with("https://github.com/kosandra0/Final-Hope/releases/download/");
        (safe && sha256.len() == 64 && asset.size <= MOST_BYTES).then_some(Asset {
            name: asset.name,
            url: asset.browser_download_url,
            size: asset.size,
            sha256,
        })
    })
}

pub async fn check(mine: &str) -> Result<Update, &'static str> {
    let release: Release = client()?
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| "update_unavailable")?
        .bytes()
        .await
        .map_err(|_| "update_unavailable")
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|_| "update_unavailable"))?;
    let version = release.tag_name.trim_start_matches('v').to_owned();
    let notes = release.body.unwrap_or_default().chars().take(NOTES_CHARS).collect();
    Ok(Update { newer: is_newer(&version, mine), version, page: release.html_url, file: pick(release.assets), notes })
}

/// Saves the file in `folder` only if its size and SHA-256 are the ones GitHub gave.
pub async fn fetch(asset: &Asset, folder: &Path) -> Result<PathBuf, &'static str> {
    let mut answer = client()?
        .get(&asset.url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| "update_unavailable")?;
    let mut bytes = Vec::with_capacity(usize::try_from(asset.size).unwrap_or(0));
    while let Some(part) = answer.chunk().await.map_err(|_| "update_unavailable")? {
        bytes.extend_from_slice(&part);
        if bytes.len() as u64 > asset.size {
            return Err("update_damaged");
        }
    }
    let sum: String = Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    if bytes.len() as u64 != asset.size || sum != asset.sha256 {
        return Err("update_damaged");
    }
    std::fs::create_dir_all(folder).map_err(|_| "storage_unavailable")?;
    let path = folder.join(&asset.name);
    std::fs::write(&path, bytes).map_err(|_| "storage_unavailable")?;
    Ok(path)
}

/// The person's choice to look for updates by themselves, kept beside the profile.
pub fn checks_by_itself(folder: &Path) -> bool {
    folder.join("checks-updates").exists()
}

pub fn set_checks_by_itself(folder: &Path, enabled: bool) -> bool {
    let file = folder.join("checks-updates");
    if enabled { std::fs::write(file, b"yes").is_ok() } else { std::fs::remove_file(&file).is_ok() || !file.exists() }
}

/// At most one automatic look a day.
pub fn due(folder: &Path) -> bool {
    let last = folder.join("last-update-check");
    let age = std::fs::metadata(&last).and_then(|meta| meta.modified()).ok().and_then(|time| time.elapsed().ok());
    age.is_none_or(|age| age > Duration::from_secs(24 * 60 * 60))
}

pub fn looked(folder: &Path) {
    let _ = std::fs::write(folder.join("last-update-check"), b"");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_three_part_version_is_newer() {
        assert!(is_newer("1.2.1", "1.2.0"));
        assert!(is_newer("v1.10.0", "1.9.9"));
        assert!(!is_newer("1.2.0", "1.2.0"));
        assert!(!is_newer("1.1.9", "1.2.0"));
        assert!(!is_newer("1.3", "1.2.0"));
        assert!(!is_newer("1.3.0-beta", "1.2.0"));
    }

    #[test]
    fn only_a_checked_file_from_this_project_is_offered() {
        let asset = |name: &str, url: &str, digest: Option<&str>| ReleaseAsset {
            name: name.into(),
            browser_download_url: url.into(),
            size: 10,
            digest: digest.map(Into::into),
        };
        let base = "https://github.com/kosandra0/Final-Hope/releases/download/v1.2.0/";
        let sum = format!("sha256:{}", "a".repeat(64));
        let name = if cfg!(target_os = "android") { "FINAL-HOPE_1.2.0.apk" } else { "FINAL-HOPE_1.2.0_x64-setup.exe" };
        assert!(pick(vec![asset(name, &format!("{base}{name}"), Some(&sum))]).is_some());
        assert!(pick(vec![asset(name, &format!("{base}{name}"), None)]).is_none());
        assert!(pick(vec![asset(name, &format!("https://example.com/{name}"), Some(&sum))]).is_none());
        assert!(pick(vec![asset("../x_x64-setup.exe", &format!("{base}x"), Some(&sum))]).is_none());
    }
}
