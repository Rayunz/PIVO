use super::*;

/// NGX discovers *all* models in the paths passed to Streamline, even when
/// the engine never requests feature 18. Give it a private directory for
/// this run, leaving the installed files available for the next launch.
pub(super) fn without_neural_model(
    command: &mut Command,
    key: &str,
    root: &Path,
) -> Result<Option<tempfile::TempDir>> {
    let Some(source) = command.get_envs().find_map(|(name, value)| {
        if name == key { value.map(PathBuf::from) } else { None }
    }) else { return Ok(None) };
    if !source.join("nvngx_dlssnr.dll").try_exists()? {
        return Ok(None);
    }
    // Keep the path stable for the pipeline manifest. Never reuse a folder
    // left by a crashed or concurrent launcher.
    let prefix = format!(".pivo-base-{key}");
    let clean = tempfile::Builder::new().prefix(&prefix).rand_bytes(0).tempdir_in(root)
        .or_else(|_| tempfile::Builder::new().prefix(&prefix).tempdir_in(root))?;
    for entry in fs::read_dir(&source)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_string_lossy().eq_ignore_ascii_case("nvngx_dlssnr.dll")
            || !entry.file_type()?.is_file()
        {
            continue;
        }
        let dest = clean.path().join(name);
        if fs::hard_link(entry.path(), &dest).is_err() {
            fs::copy(entry.path(), &dest)?;
        }
    }
    command.env(key, clean.path());
    Ok(Some(clean))
}

pub fn runtime_dir(exe: &Path) -> Result<PathBuf> {
    config::validate_path("larpExe", exe)?;
    Ok(exe
        .parent()
        .context("The LARP executable needs a parent directory")?
        .to_owned())
}

pub(crate) fn resolve_runtime_dir(
    root: &Path,
    game_dir: &Path,
    subdir: &str,
    marker: &str,
) -> Option<PathBuf> {
    [root.join(subdir), game_dir.join("bin").join(subdir)]
        .into_iter()
        .find(|dir| dir.join(marker).is_file())
}

pub(super) fn resolve_mfg_unlocker(
    root: &Path,
    game_dir: &Path,
    launch: &config::LaunchOptions,
    streamline_present: bool,
) -> Result<Option<PathBuf>> {
    if !launch.use_mfg_unlocker || !streamline_present {
        return Ok(None);
    }
    if !launch.mfg_unlocker.as_os_str().is_empty() {
        config::validate_path("mfgUnlocker", &launch.mfg_unlocker)?;
        return Ok(Some(launch.mfg_unlocker.clone()));
    }
    Ok([
        root.join("mfg").join("MFGUnlocker.dll"),
        game_dir.join("bin").join("mfg").join("MFGUnlocker.dll"),
    ]
    .into_iter()
    .find(|file| file.is_file()))
}

/// The MFG Unlocker's overlay settings, beside the working directory.
pub(super) const MFG_UI_INI: &str = "RTX40MFG-UI.ini";

/// `text` (an `RTX40MFG-UI.ini`) with `[Overlay] FirstLaunchMenuShown=1`, so
/// the unlocker does not open its menu over the game on the first start, or
/// `None` when it already says so. Users still open it with its hotkey.
pub(super) fn mfg_menu_marked_seen(text: &str) -> Option<String> {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let mut section = String::new();
    let mut overlay_end = None;
    for (i, line) in lines.iter_mut().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = trimmed.to_ascii_lowercase();
            continue;
        }
        if section == "[overlay]" {
            overlay_end = Some(i + 1);
            if let Some((key, value)) = trimmed.split_once('=')
                && key.trim().eq_ignore_ascii_case("FirstLaunchMenuShown")
            {
                if value.trim() == "1" {
                    return None;
                }
                *line = "FirstLaunchMenuShown=1".to_owned();
                return Some(lines.join("\r\n") + "\r\n");
            }
        }
    }
    match overlay_end.or_else(|| {
        lines
            .iter()
            .position(|l| l.trim().eq_ignore_ascii_case("[overlay]"))
            .map(|i| i + 1)
    }) {
        Some(at) => lines.insert(at, "FirstLaunchMenuShown=1".to_owned()),
        None => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push("[Overlay]".to_owned());
            lines.push("FirstLaunchMenuShown=1".to_owned());
        }
    }
    Some(lines.join("\r\n") + "\r\n")
}

pub(super) fn mark_mfg_menu_seen(root: &Path) {
    // PIVO already configures the unlocker: keep its first-launch menu closed.
    let ini = root.join(MFG_UI_INI);
    // Only a missing file is an empty one: a file that cannot be read as
    // text keeps the user's settings instead of being replaced.
    let text = match fs::read_to_string(&ini) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(String::new()),
        Err(error) => {
            eprintln!("could not read {}: {error}", ini.display());
            None
        }
    };
    if let Some(seen) = text.as_deref().and_then(mfg_menu_marked_seen)
        && let Err(error) = fs::write(&ini, seen)
    {
        eprintln!("could not write {}: {error}", ini.display());
    }
}
