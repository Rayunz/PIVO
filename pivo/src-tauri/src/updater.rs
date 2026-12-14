//! Stable Windows releases of Rayunz/PIVO. The UI selects a version, never a URL or a destination.
mod install;

use std::{
    io::{Read, Seek, Write},
    path::Path,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use reqwest::blocking::Client;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

// Claim either shutdown or the file transaction under one lock. A separate
// "busy" flag checked only by CloseRequested would race a finishing download.
// The UI thread never waits while the installer is modifying/restoring files.
#[derive(Default)]
struct CloseGate(std::sync::Mutex<bool>);

impl CloseGate {
    fn begin_close(&self) -> bool {
        match self.0.try_lock() {
            Ok(mut closing) => {
                *closing = true;
                true
            }
            Err(std::sync::TryLockError::WouldBlock) => false,
            Err(std::sync::TryLockError::Poisoned(_)) => true,
        }
    }

    fn begin_install(&self) -> Result<std::sync::MutexGuard<'_, bool>> {
        let closing = self.0.try_lock().map_err(|_| anyhow::anyhow!("Another update is in progress"))?;
        ensure!(!*closing, "PIVO is closing");
        Ok(closing)
    }
}

static CLOSE_GATE: CloseGate = CloseGate(std::sync::Mutex::new(false));

pub(crate) fn begin_file_transaction() -> Result<std::sync::MutexGuard<'static, bool>> {
    CLOSE_GATE.begin_install()
}

pub fn begin_close() -> bool {
    CLOSE_GATE.begin_close()
}

pub const CURRENT_VERSION: &str = CURRENT;
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/Rayunz/PIVO/releases/latest";
const ARCHIVE: &str = "PIVO-win64.zip";
const MAX_SIZE: u64 = 256 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    current_version: &'static str,
    latest_version: String,
    update_available: bool,
    release_name: String,
    release_url: String,
    notes: String,
    source: &'static str,
    asset_url: String,
    checksums_url: String,
    asset_size: u64,
    #[serde(skip)]
    digest: String,
}

#[derive(Clone, Serialize)]
pub struct UpdateProgress {
    pub stage: String,
    pub message: String,
    pub bytes: u64,
    pub total: Option<u64>,
}

fn emit_progress(app: &AppHandle, stage: &str, message: impl Into<String>, bytes: u64, total: Option<u64>) {
    let _ = app.emit("update-progress", UpdateProgress {
        stage: stage.into(), message: message.into(), bytes, total,
    });
}

pub(crate) fn installed_build_id(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(128 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
    if !bytes.starts_with(b"MZ") { return None; }
    let re = regex::bytes::Regex::new(r"WHISKEY-BUILD-ID:(pivo-([0-9]+\.[0-9]+\.[0-9]+)-win64);").ok()?;
    let mut matches = re.captures_iter(&bytes);
    let stamp = matches.next()?;
    if matches.next().is_some() { return None; }
    Version::parse(std::str::from_utf8(&stamp[2]).ok()?).ok()?;
    Some(std::str::from_utf8(&stamp[1]).ok()?.to_owned())
}

fn select(release: Release, current: &str) -> Result<Option<UpdateInfo>> {
    let tag = release
        .tag_name
        .strip_prefix('v')
        .context("Invalid PIVO release tag")?;
    let version = Version::parse(tag)?;
    if release.draft
        || release.prerelease
        || !version.pre.is_empty()
        || !version.build.is_empty()
        || version < Version::new(0, 1, 3)
    {
        return Ok(None);
    }
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == ARCHIVE)
        .context("PIVO-win64.zip is missing from the release")?;
    ensure!(
        (1..=MAX_SIZE).contains(&asset.size),
        "Update archive exceeds size limit"
    );
    let digest = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        .context("GitHub did not provide the SHA-256 of PIVO-win64.zip")?;
    let asset_url = format!("https://github.com/Rayunz/PIVO/releases/download/v{version}/{ARCHIVE}");
    Ok(Some(UpdateInfo {
        current_version: CURRENT,
        update_available: version > Version::parse(current)?,
        release_name: release.name.unwrap_or_else(|| format!("PIVO v{tag}")),
        release_url: format!("https://github.com/Rayunz/PIVO/releases/tag/v{tag}"),
        notes: release.body.unwrap_or_default(),
        source: "GitHub",
        checksums_url: format!("{asset_url}.sha256"),
        asset_url,
        latest_version: tag.to_owned(),
        asset_size: asset.size,
        digest: digest.to_ascii_lowercase(),
    }))
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(concat!("PIVO/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(300))
        .build()?)
}

pub fn check() -> Result<UpdateInfo> {
    let response = client()?
        .get(LATEST)
        .timeout(Duration::from_secs(15))
        .send()?
        .error_for_status()?;
    select(
        serde_json::from_reader(response.take(1024 * 1024))?,
        CURRENT,
    )?.context("Invalid stable PIVO release")
}

pub fn previous_releases() -> Result<Vec<UpdateInfo>> {
    let response = client()?.get("https://api.github.com/repos/Rayunz/PIVO/releases?per_page=30")
        .timeout(Duration::from_secs(15)).send()?.error_for_status()?;
    let releases: Vec<Release> = serde_json::from_reader(response.take(4 * 1024 * 1024))?;
    Ok(releases.into_iter().filter_map(|r| select(r, CURRENT).ok().flatten())
        .filter(|u| !u.update_available && u.latest_version != CURRENT).collect())
}

fn download(
    mut input: impl Read,
    update: &UpdateInfo,
    progress: impl Fn(u64),
) -> Result<std::fs::File> {
    let mut file = tempfile::tempfile()?;
    let mut hash = Sha256::new();
    let mut bytes = 0;
    let mut last = 0;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        ensure!(
            bytes <= update.asset_size,
            "Update archive exceeded size limit"
        );
        hash.update(&buf[..n]);
        file.write_all(&buf[..n])?;
        if bytes - last >= 256 * 1024 || bytes == update.asset_size {
            progress(bytes);
            last = bytes;
        }
    }
    ensure!(
        bytes == update.asset_size && format!("{:x}", hash.finalize()) == update.digest,
        "PIVO-win64.zip failed SHA-256 verification"
    );
    file.rewind()?;
    Ok(file)
}

pub fn install_and_restart(app: &AppHandle, base: &Path, selected: &Path, request: Option<&str>) -> Result<UpdateInfo> {
    let exe = std::env::current_exe()?;
    let root = exe.parent().context("Missing launcher folder")?;
    let core = root.join("pivo.exe");
    ensure!(
        exe.file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("pivo-launcher.exe"))
            && core.is_file()
            && (selected.as_os_str().is_empty()
                || selected.canonicalize()? == core.canonicalize()?),
        "Select pivo.exe beside pivo-launcher.exe before updating."
    );
    // Protect against simultaneous installs from multiple windows of the same portable copy.
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join(".pivo-update.lock"))?;
    lock.try_lock()
        .context("Another installation or update is already in progress")?;
    let update = if let Some(tag) = request.and_then(|r| r.strip_prefix('v')) {
        previous_releases()?.into_iter().find(|u| u.latest_version == tag)
            .context("This version is no longer available")?
    } else {
        let latest = check()?;
        ensure!(latest.update_available && request == Some(latest.latest_version.as_str()),
            "The release changed. Check for updates again.");
        latest
    };
    let version = &update.latest_version;
    emit_progress(app, "checking", format!("Fetching checksums for v{}…", version), 0, None);
    let response = client()?.get(&update.asset_url).send().and_then(|r| r.error_for_status()).context("Downloading PIVO-win64.zip")?;
    let zip = download(response, &update, |bytes| {
        emit_progress(app, "downloading", format!("Downloading PIVO v{}…", version), bytes, Some(update.asset_size))
    })?;
    emit_progress(app, "verifying", "Verifying SHA-256 checksum…", update.asset_size, None);
    let package = install::unpack(zip, version)?;
    let _transaction = begin_file_transaction()?;
    let _installation = crate::instance::lock_install_pair(root, &exe)?;
    ensure!(selected.as_os_str().is_empty() || selected.canonicalize()? == core.canonicalize()?, "PIVO folder changed");
    emit_progress(app, "installing", format!("Installing PIVO v{}…", version), 0, None);
    crate::save_import::before_update(base, version)?;
    install::apply(root, package, || {
        emit_progress(app, "restarting", format!("Installed v{} - restarting PIVO...", version), 0, None);
        crate::instance::restart(app, &exe)
    })?;
    drop(_transaction);
    app.exit(0);
    Ok(update)
}

pub fn cleanup_old_launcher() {
    if !std::env::args_os().nth(1).is_some_and(|a| a == "--pivo-updated" || a.to_string_lossy().starts_with("--after-update=")) {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_file_name(install::OLD);
        std::thread::spawn(move || {
            for _ in 0..40 {
                match std::fs::remove_file(&old) {
                    Ok(()) => break,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                    Err(_) => std::thread::sleep(Duration::from_millis(250)),
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release() -> Release {
        Release {
            tag_name: "v0.1.10".into(),
            name: None,
            body: None,
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name: ARCHIVE.into(),
                size: 3,
                digest: Some(format!("sha256:{:x}", Sha256::digest(b"zip"))),
            }],
        }
    }

    #[test]
    fn offers_only_newer_stable_releases_with_a_digest() {
        assert!(select(release(), "0.1.9").unwrap().unwrap().update_available);
        assert!(!select(release(), "0.1.10").unwrap().unwrap().update_available);
        assert!(!select(release(), "0.2.0").unwrap().unwrap().update_available);
        let mut beta = release();
        beta.tag_name.push_str("-rc.1");
        assert!(select(beta, "0.1.9").unwrap().is_none());
        let mut bad = release();
        bad.assets[0].digest = None;
        assert!(select(bad, "0.1.9").is_err());
    }

    #[test]
    fn rejects_truncated_oversized_and_corrupt_downloads() {
        let update = select(release(), "0.1.9").unwrap().unwrap();
        for data in ["zi", "zip!", "zap"] {
            assert!(download(data.as_bytes(), &update, |_| {}).is_err());
        }
        let mut file = download(&b"zip"[..], &update, |_| {}).unwrap();
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        assert_eq!(text, "zip");
    }
}
