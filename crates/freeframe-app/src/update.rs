//! In-app updates from the project's GitHub releases.
//!
//! The app asks GitHub for the latest release, compares its version with its
//! own, and on request downloads the archive for this platform, checks it
//! against the release's SHA256SUMS file, and replaces its own programs.
//! Installs that the system package manager owns (for example /usr/bin from
//! the Arch package) are left alone: update those with pacman.
// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The GitHub repository releases come from. A fork can build with
/// `FREEFRAME_UPDATE_REPO=owner/name` to point at its own releases.
pub const REPO: &str = match option_env!("FREEFRAME_UPDATE_REPO") {
    Some(r) => r,
    None => "KicksuppDev/freeframe",
};

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

const BINARIES: [&str; 3] = ["freeframe", "freeframe-overlay", "freeframe-cli"];

fn platform() -> Result<(&'static str, &'static str)> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Ok(("linux-x86_64", "tar.gz"))
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Ok(("windows-x86_64", "zip"))
    } else {
        bail!("there are no ready-made updates for this system yet")
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Clone)]
pub struct Update {
    pub version: String,
    pub notes: String,
    archive_name: String,
    archive_url: String,
    sums_url: Option<String>,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(120)))
        .user_agent(concat!("freeframe-updater/", env!("CARGO_PKG_VERSION")))
        // Trust the system's certificates, so proxies and custom CAs work.
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

/// Returns the newer release, if there is one.
pub fn check() -> Result<Option<Update>> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let mut resp = match agent().get(&url).header("Accept", "application/vnd.github+json").call() {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(404)) => {
            bail!("no releases to update from yet (updates work once the GitHub repository is public and has a release)")
        }
        Err(e) => return Err(anyhow!("couldn't reach GitHub: {e}")),
    };
    let release: Release = resp.body_mut().read_json().context("unexpected answer from GitHub")?;
    if release.draft {
        return Ok(None);
    }
    let latest = semver::Version::parse(release.tag_name.trim_start_matches('v')).context("release tag isn't a version")?;
    let current = semver::Version::parse(CURRENT)?;
    if latest <= current {
        return Ok(None);
    }
    let (plat, ext) = platform()?;
    let archive_name = format!("freeframe-{latest}-{plat}.{ext}");
    let archive = release
        .assets
        .iter()
        .find(|a| a.name == archive_name)
        .ok_or_else(|| anyhow!("version {latest} has no download for this system yet"))?;
    let sums = release.assets.iter().find(|a| a.name == "SHA256SUMS");
    Ok(Some(Update {
        version: latest.to_string(),
        notes: release.body,
        archive_name,
        archive_url: archive.browser_download_url.clone(),
        sums_url: sums.map(|s| s.browser_download_url.clone()),
    }))
}

fn download(url: &str) -> Result<Vec<u8>> {
    // Only follow links that GitHub itself gave for this repository's releases.
    if !url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) {
        bail!("unexpected download address");
    }
    let mut resp = agent().get(url).call().map_err(|e| anyhow!("download failed: {e}"))?;
    let mut buf = Vec::new();
    resp.body_mut().with_config().limit(512 * 1024 * 1024).reader().read_to_end(&mut buf)?;
    Ok(buf)
}

fn install_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().context("no install folder")?.to_path_buf();
    #[cfg(target_os = "linux")]
    if dir.starts_with("/usr") {
        bail!("FreeFrame was installed by your package manager; update it there (for example with pacman)");
    }
    // Make sure we may write there before downloading anything.
    let probe = dir.join(".freeframe-write-test");
    std::fs::write(&probe, b"").with_context(|| format!("can't write to {}", dir.display()))?;
    let _ = std::fs::remove_file(probe);
    Ok(dir)
}

fn binary_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

/// Pulls the program files out of the archive, keyed by file name.
fn extract(archive_name: &str, data: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let wanted: Vec<String> = BINARIES.iter().map(|b| binary_name(b)).collect();
    let mut out = Vec::new();
    if archive_name.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data))?;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i)?;
            let name = Path::new(f.name()).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if wanted.contains(&name) {
                let mut buf = Vec::new();
                f.read_to_end(&mut buf)?;
                out.push((name, buf));
            }
        }
    } else {
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(data));
        for entry in tar.entries()? {
            let mut e = entry?;
            let name = e.path()?.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if wanted.contains(&name) {
                let mut buf = Vec::new();
                e.read_to_end(&mut buf)?;
                out.push((name, buf));
            }
        }
    }
    if !out.iter().any(|(n, _)| *n == binary_name("freeframe")) {
        bail!("the download doesn't contain FreeFrame");
    }
    Ok(out)
}

/// Downloads, verifies and installs `update`. The overlay must not be running.
/// Restart the app afterwards to use the new version.
pub fn install(update: &Update) -> Result<()> {
    let dir = install_dir()?;
    let data = download(&update.archive_url)?;
    let sums_url = update.sums_url.as_deref().context("the release has no checksum file, so it can't be verified")?;
    let sums = String::from_utf8(download(sums_url)?)?;
    let expected = sums
        .lines()
        .filter_map(|l| l.split_once(char::is_whitespace))
        .find(|(_, name)| name.trim().trim_start_matches('*') == update.archive_name)
        .map(|(h, _)| h.trim().to_lowercase())
        .context("the checksum file doesn't list this download")?;
    let actual = format!("{:x}", Sha256::digest(&data));
    if actual != expected {
        bail!("the download is damaged (checksum mismatch); nothing was changed");
    }

    let files = extract(&update.archive_name, &data)?;
    let me = binary_name("freeframe");
    for (name, bytes) in &files {
        let tmp = dir.join(format!("{name}.new"));
        std::fs::write(&tmp, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
        }
        if *name == me {
            // The running program can't simply be overwritten on Windows.
            self_replace::self_replace(&tmp)?;
            let _ = std::fs::remove_file(&tmp);
        } else {
            std::fs::rename(&tmp, dir.join(name))?;
        }
    }
    Ok(())
}

/// Starts the (new) app again and exits this one.
pub fn restart() -> ! {
    if let Some(exe) = program_path() {
        let _ = std::process::Command::new(exe).spawn();
    }
    std::process::exit(0);
}

/// The program's path. After an update on Linux, the running program's file
/// has been replaced and the kernel reports its old path with " (deleted)".
fn program_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(strip_deleted(exe))
}

fn strip_deleted(exe: PathBuf) -> PathBuf {
    match exe.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        Some(s) => PathBuf::from(s),
        None => exe,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut b = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (name, data) in files {
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(0o755);
            h.set_cksum();
            b.append_data(&mut h, name, *data).unwrap();
        }
        b.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    #[cfg(not(windows))]
    fn extracts_programs_from_release_archive() {
        let data = tar_gz(&[
            ("freeframe-9.9.9-linux-x86_64/freeframe", b"app"),
            ("freeframe-9.9.9-linux-x86_64/freeframe-overlay", b"overlay"),
            ("freeframe-9.9.9-linux-x86_64/README.md", b"readme"),
        ]);
        let files = extract("freeframe-9.9.9-linux-x86_64.tar.gz", &data).unwrap();
        let names: Vec<_> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["freeframe", "freeframe-overlay"]);
    }

    #[test]
    fn rejects_archive_without_app() {
        let data = tar_gz(&[("x/README.md", b"readme")]);
        assert!(extract("freeframe-9.9.9-linux-x86_64.tar.gz", &data).is_err());
    }

    #[test]
    fn restart_uses_the_new_program_file() {
        assert_eq!(strip_deleted(PathBuf::from("/opt/ff/freeframe (deleted)")), PathBuf::from("/opt/ff/freeframe"));
        assert_eq!(strip_deleted(PathBuf::from("/opt/ff/freeframe")), PathBuf::from("/opt/ff/freeframe"));
    }

    #[test]
    fn refuses_foreign_download_links() {
        assert!(download("https://example.com/freeframe.tar.gz").is_err());
    }
}
