//! Where the portal keeps its files: the snapshot database, its backups, the
//! lock files and the scheduled run's log live under the user's data
//! directory, never in a checkout or a build directory.

use std::path::{Path, PathBuf};

use pk_cli_core::CliError;

pub const APP: &str = "creator-portal";

/// `$CREATOR_PORTAL_DATA` when set (tests, a second portal), otherwise
/// `~/Library/Application Support/creator-portal` on macOS and
/// `${XDG_DATA_HOME:-~/.local/share}/creator-portal` elsewhere.
pub fn data_dir() -> Result<PathBuf, CliError> {
    if let Some(d) = std::env::var_os("CREATOR_PORTAL_DATA").filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(d));
    }
    let home = home()?;
    if cfg!(target_os = "macos") {
        return Ok(home.join("Library/Application Support").join(APP));
    }
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    Ok(base.join(APP))
}

pub fn home() -> Result<PathBuf, CliError> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| {
            CliError::Other("HOME is not set; the portal cannot find its data directory".into())
        })
}

/// The data directory, created owner-only when missing.
pub fn ensure_data_dir() -> Result<PathBuf, CliError> {
    let d = data_dir()?;
    ensure_private_dir(&d)?;
    Ok(d)
}

pub fn ensure_private_dir(d: &Path) -> Result<(), CliError> {
    std::fs::create_dir_all(d)
        .map_err(|e| CliError::Other(format!("cannot create {}: {e}", d.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

pub fn database(dir: &Path) -> PathBuf {
    dir.join("portal.db")
}

pub fn backups(dir: &Path) -> PathBuf {
    dir.join("backups")
}

pub fn locks(dir: &Path) -> PathBuf {
    dir.join("locks")
}

pub fn logs(dir: &Path) -> PathBuf {
    dir.join("logs")
}

/// `~/` at the start of a configured path is the home directory.
pub fn expand(p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/") {
        if let Ok(h) = home() {
            return h.join(rest);
        }
    }
    PathBuf::from(p)
}
