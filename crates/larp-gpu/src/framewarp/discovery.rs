//! Shared lookup for the launcher and the NGX backend. Presence alone does not mean NGX can run it.
use std::path::{Path, PathBuf};

const DLL: &str = "nvngx_latewarp.dll";

pub fn find(root: &Path, [dlss, streamline]: [Option<PathBuf>; 2]) -> Option<PathBuf> {
    let custom = std::env::var_os("LARP_LATEWARP_PATH").map(PathBuf::from);
    [custom, dlss, streamline, Some(root.to_owned()), Some(root.join("dlss")), Some(root.join("streamline"))]
        .into_iter().flatten().filter(|d| !d.as_os_str().is_empty())
        .map(|dir| dir.join(DLL)).find(|dll| dll.is_file())
        .or_else(|| {
            let base = std::env::var_os("ProgramData").map_or_else(|| PathBuf::from(r"C:\ProgramData"), PathBuf::from);
            model(&base.join(r"NVIDIA\NGX\models\latewarp"), 4)
        })
}

fn model(dir: &Path, depth: usize) -> Option<PathBuf> {
    if depth == 0 { return None; }
    let dll = dir.join(DLL);
    if dll.is_file() { return Some(dll); }
    std::fs::read_dir(dir).ok()?.flatten()
        .filter(|e| e.file_type().is_ok_and(|kind| kind.is_dir()))
        .find_map(|e| model(&e.path(), depth - 1))
}
