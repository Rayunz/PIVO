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

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/Rayunz/PIVO/releases/latest";
const ARCHIVE: &str = "PIVO-win64.zip";
const MAX_SIZE: u64 = 256 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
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
pub struct Update {
    latest_version: String,
    asset_size: u64,
    #[serde(skip)]
    digest: String,
}

#[derive(Clone, Serialize)]
struct Progress {
    message: &'static str,
    bytes: u64,
    total: u64,
}

fn select(release: Release, current: &str) -> Result<Option<Update>> {
    let tag = release
        .tag_name
        .strip_prefix('v')
        .context("Invalid PIVO release tag")?;
    let version = Version::parse(tag)?;
    if release.draft
        || release.prerelease
        || !version.pre.is_empty()
        || !version.build.is_empty()
        || version <= Version::parse(current)?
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
    Ok(Some(Update {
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

pub fn check() -> Result<Option<Update>> {
    let response = client()?
        .get(LATEST)
        .timeout(Duration::from_secs(15))
        .send()?
        .error_for_status()?;
    select(
        serde_json::from_reader(response.take(1024 * 1024))?,
        CURRENT,
    )
}

fn download(
    mut input: impl Read,
    update: &Update,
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

pub fn install(app: &AppHandle, version: &str, selected: &Path) -> Result<()> {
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
    let update = check()?
        .filter(|u| u.latest_version == version)
        .context("The release changed. Check for updates again.")?;
    let url = format!("https://github.com/Rayunz/PIVO/releases/download/v{version}/{ARCHIVE}");
    let emit = |message, bytes, total| {
        let _ = app.emit(
            "update-progress",
            Progress {
                message,
                bytes,
                total,
            },
        );
    };
    emit("Downloading…", 0, update.asset_size);
    let response = client()?.get(url).send()?.error_for_status()?;
    let zip = download(response, &update, |bytes| {
        emit("Downloading…", bytes, update.asset_size)
    })?;
    emit("Installing verified files", 0, 0);
    let package = install::unpack(zip, version)?;
    install::apply(root, package, || {
        std::process::Command::new(&exe)
            .arg("--pivo-updated")
            .current_dir(root)
            .spawn()
            .context("Restarting PIVO")?;
        Ok(())
    })
}

pub fn cleanup() {
    if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new("--pivo-updated")) {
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
        assert!(select(release(), "0.1.9").unwrap().is_some());
        assert!(select(release(), "0.1.10").unwrap().is_none());
        assert!(select(release(), "0.2.0").unwrap().is_none());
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
