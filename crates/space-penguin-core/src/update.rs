//! GitHub release checker and self-updater for `spacepenguin` and `spacepenguin-gui`.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use flate2::read::GzDecoder;
use serde::Deserialize;
use tar::Archive;

use crate::{Error, Result};

/// Public GitHub repository slug (`owner/repo`).
pub const GITHUB_REPO: &str = "PlepperGuy/space-penguin";

/// Compile-time crate version.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Summary of the latest GitHub release.
#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub name: String,
    pub body: String,
    pub html_url: String,
    pub tarball_asset_url: Option<String>,
    pub tarball_asset_name: Option<String>,
    pub tarball_size: Option<u64>,
    pub is_newer: bool,
}

/// How the current binary is installed on the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallKind {
    /// Installed in a directory writable by the current user (e.g. `~/.local/bin`).
    WritableDir(PathBuf),
    /// Installed inside `/nix/store` (managed by Nix / NixOS).
    NixStore,
    /// Installed in a system directory not writable by the current user (e.g. `/usr/bin`).
    ReadOnlyDir(PathBuf),
}

/// Result of a completed self-update.
#[derive(Debug, Clone)]
pub struct UpdateOutcome {
    pub version: String,
    pub updated_binaries: Vec<PathBuf>,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    body: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Parse a semver string like `"v0.1.2"` or `"0.1.2-rc1"` into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches('v').trim_start_matches('V');
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` if `latest` represents a strictly newer version than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// Detect whether the running executable's directory can be updated in-place.
pub fn detect_install_kind() -> InstallKind {
    let Ok(exe) = std::env::current_exe() else {
        return InstallKind::ReadOnlyDir(PathBuf::from("/usr/local/bin"));
    };
    let canonical = fs::canonicalize(&exe).unwrap_or(exe);
    if canonical.starts_with("/nix/store") {
        return InstallKind::NixStore;
    }
    let Some(dir) = canonical.parent() else {
        return InstallKind::ReadOnlyDir(PathBuf::from("/usr/local/bin"));
    };
    if is_dir_writable(dir) {
        InstallKind::WritableDir(dir.to_path_buf())
    } else {
        InstallKind::ReadOnlyDir(dir.to_path_buf())
    }
}

fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".space-penguin-write-probe-{}", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Query GitHub Releases for the latest public release of `PlepperGuy/space-penguin`.
pub fn check_latest_release() -> Result<ReleaseInfo> {
    let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let resp = ureq::get(&url)
        .set("User-Agent", &format!("spacepenguin/{CURRENT_VERSION}"))
        .set("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(10))
        .call()
        .map_err(|e| Error::Update(format!("GitHub API request failed: {e}")))?;

    let gh: GithubRelease = resp
        .into_json()
        .map_err(|e| Error::Update(format!("Failed to parse GitHub release JSON: {e}")))?;

    let version = gh.tag_name.trim_start_matches('v').to_string();
    let is_newer = is_newer_version(CURRENT_VERSION, &gh.tag_name);

    let tarball = gh
        .assets
        .into_iter()
        .find(|a| a.name.ends_with("-x86_64-linux.tar.gz"));

    Ok(ReleaseInfo {
        tag_name: gh.tag_name,
        version,
        name: gh.name,
        body: gh.body,
        html_url: gh.html_url,
        tarball_asset_url: tarball.as_ref().map(|a| a.browser_download_url.clone()),
        tarball_asset_name: tarball.as_ref().map(|a| a.name.clone()),
        tarball_size: tarball.map(|a| a.size),
        is_newer,
    })
}

/// Download the Linux tarball for `release` and atomically replace `spacepenguin` and `spacepenguin-gui`
/// in the current executable's directory.
pub fn self_update(release: &ReleaseInfo) -> Result<UpdateOutcome> {
    let install_dir = match detect_install_kind() {
        InstallKind::WritableDir(dir) => dir,
        InstallKind::NixStore => {
            return Err(Error::Update(
                "Installed via Nix (/nix/store). Update your flake input or run `nix profile upgrade`."
                    .into(),
            ));
        }
        InstallKind::ReadOnlyDir(dir) => {
            return Err(Error::Update(format!(
                "Install directory {} is not writable by the current user. Run `sudo spacepenguin update` or download from GitHub.",
                dir.display()
            )));
        }
    };

    let Some(asset_url) = &release.tarball_asset_url else {
        return Err(Error::Update(format!(
            "Release {} does not contain an x86_64-linux.tar.gz asset",
            release.tag_name
        )));
    };

    let resp = ureq::get(asset_url)
        .set("User-Agent", &format!("spacepenguin/{CURRENT_VERSION}"))
        .timeout(Duration::from_secs(60))
        .call()
        .map_err(|e| Error::Update(format!("Failed to download release archive: {e}")))?;

    let mut bytes = Vec::new();
    resp.into_reader()
        .take(64 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::Update(format!("Failed reading release archive: {e}")))?;

    let gz = GzDecoder::new(&bytes[..]);
    let mut archive = Archive::new(gz);

    let mut updated_binaries = Vec::new();
    let entries = archive
        .entries()
        .map_err(|e| Error::Update(format!("Invalid tar.gz archive: {e}")))?;

    for entry in entries {
        let mut entry = entry.map_err(|e| Error::Update(format!("Tar entry error: {e}")))?;
        let path = entry
            .path()
            .map_err(|e| Error::Update(format!("Tar path error: {e}")))?
            .into_owned();

        let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };

        if file_name == "spacepenguin" || file_name == "spacepenguin-gui" {
            let dest = install_dir.join(file_name);
            let tmp = install_dir.join(format!(".{file_name}.update-tmp"));
            let mut out = fs::File::create(&tmp)?;
            std::io::copy(&mut entry, &mut out)?;
            drop(out);

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
            }

            fs::rename(&tmp, &dest)?;
            updated_binaries.push(dest);
        }
    }

    if updated_binaries.is_empty() {
        return Err(Error::Update(
            "Release archive did not contain `spacepenguin` or `spacepenguin-gui` binaries".into(),
        ));
    }

    Ok(UpdateOutcome {
        version: release.version.clone(),
        updated_binaries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_handles_v_prefix_and_prerelease() {
        assert_eq!(parse_semver("v0.1.1"), Some((0, 1, 1)));
        assert_eq!(parse_semver("0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_semver("v1.10.3-rc1"), Some((1, 10, 3)));
        assert_eq!(parse_semver("invalid"), None);
    }

    #[test]
    fn version_comparison_detects_newer_releases() {
        assert!(is_newer_version("0.1.1", "v0.1.2"));
        assert!(is_newer_version("0.1.1", "v0.2.0"));
        assert!(is_newer_version("0.1.1", "v1.0.0"));
        assert!(!is_newer_version("0.1.1", "v0.1.1"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
    }
}
