//! Filesystem paths + logging setup.
//!
//! Mirrors `exelyn_constants.get_exelyn_home()` from the Python CLI:
//!   Windows: %LOCALAPPDATA%\exelyn
//!   macOS:   ~/.exelyn
//!   Linux:   ~/.exelyn  (override via $EXELYN_HOME)
//!
//! NOTE (macOS): Python's get_exelyn_home(), scripts/install.sh, and the
//! Electron desktop's resolveExelynHome() ALL use ~/.exelyn on macOS — there
//! is no ~/Library/Application Support branch anywhere else. An earlier
//! version of this file used Application Support, which drifted from every
//! other component: the installer wrote the install to one dir and the
//! desktop looked for it in another, so first launch never found the backend.
//!
//! IMPORTANT: this must match exactly. Drift here means install.ps1
//! writes to one place and the installer reads from another, breaking
//! the bootstrap-complete check.

use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::Command;
use tracing_appender::non_blocking::WorkerGuard;

/// Returns the canonical Exelyn home directory, respecting $EXELYN_HOME if set.
pub fn exelyn_home() -> PathBuf {
    if let Ok(override_path) = std::env::var("EXELYN_HOME") {
        if !override_path.trim().is_empty() {
            return PathBuf::from(override_path);
        }
    }
    platform_default_home()
}

/// Root of the profile tree that holds this process's home. Mirrors
/// `exelyn_constants.get_default_exelyn_root()`: a EXELYN_HOME under the
/// platform default resolves to the default; otherwise a
/// `<root>/profiles/<name>` home resolves to `<root>`; any other EXELYN_HOME
/// is its own root; unset means the platform default. Host-wide state (the
/// update marker) must live here, never in a per-profile home.
pub fn exelyn_root() -> PathBuf {
    let env_home = std::env::var("EXELYN_HOME").ok();
    exelyn_root_from(env_home.as_deref(), &platform_default_home())
}

fn exelyn_root_from(env_home: Option<&str>, native_home: &Path) -> PathBuf {
    let Some(env_home) = env_home.map(str::trim).filter(|s| !s.is_empty()) else {
        return native_home.to_path_buf();
    };
    let env_path = PathBuf::from(env_home);
    let canonical = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    if canonical(&env_path).starts_with(canonical(native_home)) {
        return native_home.to_path_buf();
    }
    match (env_path.parent(), env_path.parent().and_then(Path::parent)) {
        (Some(parent), Some(grandparent))
            if parent.file_name().is_some_and(|name| name == "profiles") =>
        {
            grandparent.to_path_buf()
        }
        _ => env_path,
    }
}

fn platform_default_home() -> PathBuf {
    platform_default_home_with(&std::env::var("EXELYN_DATA_DIR_SUFFIX").unwrap_or_default())
}

/// `suffix` is EXELYN_DATA_DIR_SUFFIX, appended literally to the leaf exactly as
/// `exelyn_constants._get_platform_default_exelyn_home()` and the desktop's
/// `platformDefaultExelynHome()` do: channel builds keep their own data dir,
/// and with it their own update marker.
fn platform_default_home_with(suffix: &str) -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        // %LOCALAPPDATA%\exelyn — matches scripts/install.ps1's $ExelynHome.
        if let Some(local_app_data) = dirs::data_local_dir() {
            return local_app_data.join(format!("exelyn{suffix}"));
        }
    }

    // macOS + Linux + fallback: ~/.exelyn (matches Python get_exelyn_home(),
    // install.sh, and the Electron desktop's resolveExelynHome()).
    if let Some(home) = dirs::home_dir() {
        return home.join(format!(".exelyn{suffix}"));
    }

    // Last resort — current dir, almost certainly wrong but at least
    // doesn't panic.
    PathBuf::from(format!(".exelyn{suffix}"))
}

pub fn log_dir() -> PathBuf {
    exelyn_home().join("logs")
}

pub fn log_path() -> PathBuf {
    log_dir().join("bootstrap-installer.log")
}

pub fn bootstrap_cache_dir() -> PathBuf {
    exelyn_home().join("bootstrap-cache")
}

/// Stable location the installer copies itself to after a successful install.
/// The desktop app re-invokes this with `--update`, and the start-menu /
/// desktop shortcuts can point users back to it. Lives directly under
/// EXELYN_HOME so it survives repo checkout deletion (unlike anything under
/// exelyn-agent/).
///
/// On Windows this is `%LOCALAPPDATA%\exelyn\exelyn-setup.exe`; on other
/// platforms the extension differs but the directory is the same.
pub fn installer_dest() -> PathBuf {
    let name = if cfg!(target_os = "windows") {
        "exelyn-setup.exe"
    } else {
        "exelyn-setup"
    };
    exelyn_home().join(name)
}

/// Marker the updater writes for the duration of an in-app update and removes
/// when it finishes (see update.rs `UpdateMarkerGuard`). A freshly-launched
/// desktop checks this before spawning its own local backend: spawning one
/// mid-update re-locks the venv shim and triggers `force_kill_other_exelyn`,
/// which then kills that legitimate backend in a respawn loop (#50238).
///
/// Lives directly under the profile-tree ROOT (`exelyn_root`), never a
/// `profiles/<name>` home: it is one host-wide lock shared with
/// `exelyn_cli/update_lock.py` and the Electron gate, so a profile-scoped
/// EXELYN_HOME must not split it into a second, unguarded file.
pub fn update_in_progress_marker() -> PathBuf {
    exelyn_root().join(".exelyn-update-in-progress")
}

/// Copy the currently-running installer binary to `installer_dest()` so it's
/// available for future `--update` runs and shortcut launches.
///
/// No-ops (returns Ok) when the running exe is ALREADY the destination — which
/// is exactly the case during an `--update` run (the desktop launched us FROM
/// that path), where copying onto ourselves would be a Windows sharing
/// violation. Best-effort: a failure here must not fail the install, so the
/// caller logs and continues.
///
/// NOTE: because of that no-op, a user's staged installer is only ever written
/// by a full install/repair. Every later `--update` runs the ORIGINAL binary,
/// so an installer-protocol change can strand the whole installed base on a
/// binary that predates it (see `restage_from_checkout`, which repairs this
/// from the freshly-updated checkout).
pub fn copy_self_to_exelyn_home() -> std::io::Result<()> {
    let src = std::env::current_exe()?;
    let dest = installer_dest();

    // Skip if we're already running from the destination (update re-invocation
    // or a prior copy). canonicalize both so symlinks / 8.3 short paths / case
    // differences don't trick us into a self-copy.
    let same = match (src.canonicalize(), dest.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => src == dest,
    };
    if same {
        tracing::info!(?dest, "installer already at destination; skipping self-copy");
        return Ok(());
    }

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(&src, &dest)?;
    repair_macos_installer_helper(&dest);
    tracing::info!(?src, ?dest, "copied installer to EXELYN_HOME");
    Ok(())
}

#[cfg(target_os = "macos")]
fn repair_macos_installer_helper(path: &Path) {
    // The staged helper may inherit quarantine from the downloaded installer.
    // Desktop later launches this exact file for in-app updates, so make it
    // executable before the update handoff reaches LaunchServices/Gatekeeper.
    let _ = Command::new("/usr/bin/xattr")
        .args(["-cr"])
        .arg(path)
        .status();

    let verify = Command::new("/usr/bin/codesign")
        .arg("--verify")
        .arg(path)
        .status();

    if !matches!(verify, Ok(status) if status.success()) {
        let _ = Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-"])
            .arg(path)
            .status();
    }
}

#[cfg(not(target_os = "macos"))]
fn repair_macos_installer_helper(_path: &Path) {}

/// Where the bootstrap-complete marker lives (existence-only for the Rust
/// installer fast path; JSON schema-checked by the Electron app). Per main.ts:
///   const BOOTSTRAP_COMPLETE_MARKER = path.join(ACTIVE_EXELYN_ROOT, '.exelyn-bootstrap-complete')
/// We don't always know ACTIVE_EXELYN_ROOT until install.ps1 reports it, so
/// this is a probe helper, not a definitive path.
pub fn likely_bootstrap_marker(install_root: &Path) -> PathBuf {
    install_root.join(".exelyn-bootstrap-complete")
}

/// Initializes tracing to bootstrap-installer.log under EXELYN_HOME/logs/.
/// Returns a guard that flushes the appender on drop — keep it alive for
/// the lifetime of the process.
pub fn init_logging() -> Option<WorkerGuard> {
    let dir = log_dir();
    if let Err(err) = std::fs::create_dir_all(&dir) {
        // No log dir → log to stderr only. Don't panic; the installer
        // should still be usable on an exotic filesystem.
        eprintln!("[exelyn-setup] could not create log dir {dir:?}: {err}");
        return None;
    }

    let file_appender = tracing_appender::rolling::never(&dir, "bootstrap-installer.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let env_filter = tracing_subscriber::EnvFilter::try_from_env("EXELYN_BOOTSTRAP_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_writer(non_blocking)
        .with_ansi(false)
        .with_target(true)
        .init();

    Some(guard)
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn get_log_path() -> String {
    log_path().to_string_lossy().into_owned()
}

#[tauri::command]
pub fn get_exelyn_home() -> String {
    exelyn_home().to_string_lossy().into_owned()
}

#[tauri::command]
pub fn open_log_dir(app: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let path = log_dir();
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_home_resolves_to_its_tree_root() {
        let native = Path::new("/nonexistent-native/.exelyn");
        assert_eq!(
            exelyn_root_from(Some("/srv/exelyn-root/profiles/work"), native),
            PathBuf::from("/srv/exelyn-root"),
            "a profiles/<name> home must share the root's single update marker"
        );
        assert_eq!(
            exelyn_root_from(Some("/srv/exelyn-root"), native),
            PathBuf::from("/srv/exelyn-root")
        );
        assert_eq!(
            exelyn_root_from(Some("/nonexistent-native/.exelyn/profiles/work"), native),
            native.to_path_buf(),
            "a home under the platform default resolves to the default"
        );
        assert_eq!(exelyn_root_from(None, native), native.to_path_buf());
        assert_eq!(exelyn_root_from(Some("  "), native), native.to_path_buf());
    }

    #[test]
    fn data_dir_suffix_names_the_default_home_and_its_marker_root() {
        let plain = platform_default_home_with("");
        let channel = platform_default_home_with("-channel-build-x");
        assert_eq!(channel.parent(), plain.parent());
        assert_eq!(
            channel.file_name().unwrap().to_string_lossy(),
            format!(
                "{}-channel-build-x",
                plain.file_name().unwrap().to_string_lossy()
            ),
            "the suffix is appended to the leaf, as Python and the desktop do"
        );
        assert_eq!(exelyn_root_from(None, &channel), channel);
    }
}
