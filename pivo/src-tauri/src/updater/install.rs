//! Portable PIVO packages. Transaction and running-image rename adapted from VODKA 0.7.1.
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{Read, Seek},
    path::{Path, PathBuf},
};
use zip::ZipArchive;

const LAUNCHER: &str = "pivo-launcher.exe";
pub(super) const OLD: &str = ".pivo-launcher.previous.exe";
type Package = BTreeMap<String, Vec<u8>>;

// Only package-owned files. In particular, never change the portable marker, saves,
// configuration, bindings, mods, caches or separately installed graphics libraries.
fn member(raw: &str) -> Option<&str> {
    let name = raw.strip_prefix("PIVO/")?;
    match name {
        LAUNCHER
        | "pivo.exe"
        | "SDL3.dll"
        | "sdl3-license.txt"
        | "LICENSE"
        | "README.md"
        | "D3D12/D3D12Core.dll"
        | "D3D12/LICENSE.txt" => Some(name),
        _ => {
            if let Some(file) = name.strip_prefix("licenses/") {
                let stem = file.strip_suffix(".txt")?;
                return (stem.contains('-')
                    && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
                .then_some(name);
            }
            let shader = name.strip_prefix("shader-replace/")?;
            (shader == crate::pcsetup::SHADOW_OD || crate::pcsetup::release_shader_name(shader))
                .then_some(name)
        }
    }
}

pub(super) fn unpack(file: impl Read + Seek, version: &str) -> Result<Package> {
    let mut archive = ZipArchive::new(file)?;
    let mut package = Package::new();
    let mut names = HashSet::new();
    let mut remaining = super::MAX_SIZE;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let normalized = entry.name().replace('\\', "/");
        if entry.is_dir() || normalized == "PIVO/pivo-portable.txt" {
            continue;
        }
        let name = member(&normalized)
            .with_context(|| format!("Unexpected file in PIVO package: {normalized}"))?;
        ensure!(
            entry.is_file() && names.insert(name.to_ascii_lowercase()),
            "Invalid or duplicate file: {name}"
        );
        let size = entry.size();
        ensure!(
            size <= remaining.min(128 * 1024 * 1024),
            "Update archive exceeds size limit"
        );
        let mut data = Vec::new();
        entry.by_ref().take(size + 1).read_to_end(&mut data)?;
        ensure!(data.len() as u64 == size, "Invalid file size: {name}");
        remaining -= size;
        package.insert(name.to_owned(), data);
    }
    for (file, prefix) in [(LAUNCHER, "PIVO"), ("pivo.exe", "WHISKEY")] {
        let id = format!("{prefix}-BUILD-ID:pivo-{version}-win64;");
        let bytes = package
            .get(file)
            .with_context(|| format!("Missing {file}"))?;
        ensure!(
            bytes.starts_with(b"MZ") && bytes.windows(id.len()).any(|s| s == id.as_bytes()),
            "Wrong build of {file}"
        );
    }
    for file in ["SDL3.dll", "D3D12/D3D12Core.dll"] {
        ensure!(
            package
                .get(file)
                .is_some_and(|data| data.starts_with(b"MZ")),
            "Missing or invalid {file}"
        );
    }
    ensure!(
        package
            .keys()
            .any(|name| name.starts_with("shader-replace/")
                && name.ends_with(".dxil")
                && name.matches('/').count() == 1),
        "Missing PIVO shaders"
    );
    check_shaders(&package)?;
    Ok(package)
}

fn check_shaders(package: &Package) -> Result<()> {
    for (path, bytes) in package.iter().filter(|(p, _)| p.starts_with("shader-replace/")) {
        ensure!(!bytes.is_empty(), "Empty shader file: {path}");
        let (stem, ext) = path.rsplit_once('.').context("Invalid shader file")?;
        if ext != "dxil" {
            ensure!(package.contains_key(&format!("{stem}.dxil")), "Orphaned shader declaration: {path}");
        }
    }
    for file in crate::pcsetup::RELEASE_SHADERS {
        let Some((stem, "cbvs" | "srvs" | "tsrvs" | "tuavs")) = file.rsplit_once('.') else {
            continue;
        };
        if package.contains_key(&format!("shader-replace/{stem}.dxil")) {
            ensure!(package.get(&format!("shader-replace/{file}")).is_some_and(|data| !data.is_empty()),
                "Missing shader binding: {file}");
        }
    }
    Ok(())
}

fn exists(path: &Path, directory: bool) -> Result<bool> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Linked path: {}",
            path.display()
        );
    }
    ensure!(
        if directory {
            meta.is_dir()
        } else {
            meta.is_file()
        },
        "Unexpected path: {}",
        path.display()
    );
    Ok(true)
}

// Unlike rename, never overwrite a file created by another process during the swap.
fn move_file(from: &Path, to: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use windows::{Win32::Storage::FileSystem::MoveFileW, core::HSTRING};
        // Both path strings live for the duration of the Windows API call.
        unsafe {
            MoveFileW(
                &HSTRING::from(from.as_os_str()),
                &HSTRING::from(to.as_os_str()),
            )
        }?;
    }
    #[cfg(not(windows))]
    {
        fs::hard_link(from, to)?;
        fs::remove_file(from)?;
    }
    Ok(())
}

struct Change {
    target: PathBuf,
    old: Option<PathBuf>,
    staged: Option<PathBuf>,
    installed: bool,
}

impl Change {
    fn undo(&self) -> Result<()> {
        if self.installed {
            move_file(&self.target, self.staged.as_ref().unwrap())?;
        }
        if let Some(old) = &self.old {
            move_file(old, &self.target)?;
        }
        Ok(())
    }
}

pub(super) fn apply(
    root: &Path,
    package: Package,
    restart: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let work = tempfile::Builder::new()
        .prefix(".pivo-restore-")
        .tempdir_in(root)?;
    let mut files: Vec<_> = package.keys().cloned().collect();
    // Move stale pack members through the same transaction as the update.
    // Keep the quarantine outside the active folder after a successful restart.
    let mut quarantine = None;
    let shaders = root.join("shader-replace");
    if package.keys().any(|p| p.starts_with("shader-replace/")) && exists(&shaders, true)? {
        let incoming: HashSet<_> = files.iter().map(|n| n.to_ascii_lowercase()).collect();
        for entry in fs::read_dir(&shaders)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else { continue };
            let lower = name.to_ascii_lowercase();
            if lower != ".shader-pack-version" && !crate::pcsetup::release_shader_name(&lower) { continue; }
            if incoming.contains(&format!("shader-replace/{lower}")) { continue; }
            if quarantine.is_none() {
                quarantine = Some(tempfile::Builder::new().prefix(".pivo-shaders-").tempdir_in(root)?);
            }
            files.push(format!("shader-replace/{name}"));
        }
    }
    files.sort_by_key(|s| match s.as_str() {
        "pivo.exe" => 0,
        LAUNCHER => 2,
        _ => 1,
    });
    let mut changes = Vec::new();
    let mut created = Vec::new();
    let result = (|| -> Result<()> {
        let mut staged = Vec::new();
        for (i, name) in files.iter().enumerate() {
            let mut parent = root.to_owned();
            for part in Path::new(name).parent().unwrap().components() {
                parent.push(part);
                if !exists(&parent, true)? {
                    fs::create_dir(&parent)?;
                    created.push(parent.clone());
                }
            }
            let target = root.join(name);
            let old = if exists(&target, false)? {
                Some(if name == LAUNCHER {
                    root.join(OLD)
                } else if !package.contains_key(name) {
                    quarantine.as_ref().context("Missing quarantine")?.path().join(target.file_name().unwrap())
                } else {
                    work.path().join(format!("old-{i}"))
                })
            } else {
                None
            };
            let path = if let Some(bytes) = package.get(name) {
                let path = work.path().join(format!("new-{i}"));
                fs::write(&path, bytes)?;
                Some(path)
            } else {
                None
            };
            staged.push(Change {
                target,
                old,
                staged: path,
                installed: false,
            });
        }
        for change in staged {
            if let Some(old) = &change.old {
                move_file(&change.target, old)
                    .with_context(|| format!("Backing up {}", change.target.display()))?;
            }
            changes.push(change);
            let change = changes.last_mut().unwrap();
            if let Some(path) = &change.staged {
                move_file(path, &change.target)?;
                change.installed = true;
            }
        }
        restart()
    })();
    if let Err(error) = result {
        let mut failures = Vec::new();
        for change in changes.iter().rev() {
            if let Err(e) = change.undo() {
                failures.push(format!("{}: {e}", change.target.display()));
            }
        }
        for path in created.iter().rev() {
            let _ = fs::remove_dir(path);
        }
        if !failures.is_empty() {
            if let Some(backup) = quarantine { let _ = backup.keep(); }
            bail!(
                "{error:#}. Restore failed: {}. Backups: {}",
                failures.join(", "),
                work.keep().display()
            );
        }
        return Err(error);
    }
    if let Some(backup) = quarantine { let _ = backup.keep(); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optimized_shaders_require_every_binding() {
        let mut package = Package::new();
        for ext in ["dxil", "cbvs", "srvs", "tsrvs", "tuavs"] {
            package.insert(format!("shader-replace/2dc364df5d3278b8.compute.{ext}"), vec![1]);
        }
        check_shaders(&package).unwrap();
        for ext in ["cbvs", "srvs", "tsrvs", "tuavs"] {
            let mut incomplete = package.clone();
            let name = format!("shader-replace/2dc364df5d3278b8.compute.{ext}");
            incomplete.remove(&name);
            assert!(check_shaders(&incomplete).is_err());
            incomplete.insert(name, vec![]);
            assert!(check_shaders(&incomplete).is_err());
        }
    }
    #[test]
    fn stale_shader_files_are_restored_on_failure_and_preserved_outside_the_active_pack_on_success() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("shader-replace");
        fs::create_dir(&dir)?;
        let old = "0123456789abcdef.compute.srvs";
        fs::write(dir.join(old), "old")?;
        fs::write(dir.join("personal.txt"), "keep")?;
        let package = Package::from([("shader-replace/aaaaaaaaaaaaaaaa.compute.dxil".to_owned(), vec![1])]);
        assert!(apply(root.path(), package.clone(), || bail!("restart failed")).is_err());
        assert_eq!(fs::read(dir.join(old))?, b"old");
        apply(root.path(), package, || Ok(()))?;
        assert!(!dir.join(old).exists());
        assert_eq!(fs::read(dir.join("personal.txt"))?, b"keep");
        assert!(fs::read_dir(root.path())?.flatten().any(|e| e.path().join(old).is_file()));
        Ok(())
    }

    #[test]
    fn only_package_paths_are_accepted() {
        for path in [
            "PIVO/data/save",
            "PIVO/launcher-config.json",
            "PIVO/bindings.ini",
            "PIVO/../pivo.exe",
            "PIVO/licenses/../../x.txt",
            "PIVO/shader-replace/a.dll",
            "VODKA/pivo.exe",
        ] {
            assert!(member(path).is_none(), "{path}");
        }
    }

    #[test]
    fn restart_failure_restores_originals_and_keeps_user_files() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        for name in [LAUNCHER, "pivo.exe", "launcher-config.json", "bindings.ini"] {
            fs::write(root.join(name), "original")?;
        }
        let package = Package::from([
            (LAUNCHER.into(), b"new".to_vec()),
            ("pivo.exe".into(), b"new".to_vec()),
            ("README.md".into(), b"new".to_vec()),
        ]);
        assert!(
            apply(root, package.clone(), || {
                assert_eq!(fs::read(root.join(LAUNCHER))?, b"new");
                bail!("restart failed")
            })
            .is_err()
        );
        assert!(!root.join("README.md").exists());
        assert!(!root.join(OLD).exists());
        for name in [LAUNCHER, "pivo.exe"] {
            assert_eq!(fs::read(root.join(name))?, b"original");
        }
        apply(root, package, || Ok(()))?;
        for name in [LAUNCHER, "pivo.exe"] {
            assert_eq!(fs::read(root.join(name))?, b"new");
        }
        for name in ["launcher-config.json", "bindings.ini"] {
            assert_eq!(fs::read(root.join(name))?, b"original");
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a packaged release"]
    fn packaged_release() -> Result<()> {
        let package = unpack(
            fs::File::open(std::env::var("PIVO_TEST_ZIP")?)?,
            super::super::CURRENT,
        )?;
        let temp = tempfile::tempdir()?;
        apply(temp.path(), package, || Ok(()))?;
        assert!(temp.path().join(LAUNCHER).is_file());
        Ok(())
    }
}
