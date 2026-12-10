//! Pinned HTTPS downloads and durable local copies. No USB access.

use crate::catalog::{self, Release};
use crate::fot::{self, Kind};
use crate::format::ensure;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;
use ureq::http::Uri;

const HOST: &str = "files.creative.com";
const LATEST_URL: &str =
    "https://files.creative.com/creative/bin/firmware/fwureleases/MF1730/MF1730_release.json";
const MAX_REDIRECTS: usize = 5;

pub fn check_url(url: &str) -> Result<(), String> {
    let ok = url.parse::<Uri>().is_ok_and(|uri| {
        uri.scheme_str() == Some("https")
            // The whole authority, so no user name or other port gets through.
            && uri.authority().is_some_and(|a| a.as_str() == HOST || a.as_str() == format!("{HOST}:443"))
    });
    ensure(ok, format!("Firmware downloads must remain on https://{HOST}"))
}

/// Where a redirect leads, if that is still Creative's server.
fn redirect(location: &str) -> Result<String, String> {
    let target = if location.starts_with('/') && !location.starts_with("//") {
        format!("https://{HOST}{location}")
    } else {
        location.to_string()
    };
    check_url(&target)?;
    Ok(target)
}

/// The body, at most `limit + 1` bytes of it, and the length the server announced.
fn get(url: &str, limit: usize) -> Result<(Vec<u8>, Option<usize>), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(180)))
        .build()
        .into();
    let mut url = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        check_url(&url)?;
        let mut response = agent
            .get(&url)
            .header("User-Agent", concat!("firmob/", env!("CARGO_PKG_VERSION")))
            .header("Accept-Encoding", "identity")
            .call()
            .map_err(|error| format!("Could not reach Creative’s firmware server: {error}"))?;
        let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
        if response.status().is_redirection() {
            url = redirect(&header("location").ok_or("The firmware server sent a redirect without a location")?)?;
            continue;
        }
        ensure(
            response.status() == 200,
            format!("Creative’s firmware server returned HTTP {}", response.status().as_u16()),
        )?;
        let length = header("content-length").and_then(|v| v.parse().ok());
        let mut body = Vec::new();
        response
            .body_mut()
            .as_reader()
            .take(limit as u64 + 1)
            .read_to_end(&mut body)
            .map_err(|error| format!("The firmware download was interrupted: {error}"))?;
        return Ok((body, length));
    }
    Err("The firmware server redirected too many times".into())
}

fn check_official(release: &Release, data: &[u8], length: Option<usize>) -> Result<(), String> {
    ensure(length.is_none_or(|n| n == release.size), "Unexpected firmware download size")?;
    ensure(
        data.len() == release.size && fot::sha256(data) == release.stock_sha256,
        "Downloaded firmware failed size/SHA-256 validation; nothing saved",
    )?;
    fot::identify(data).map(drop)
}

/// Picks the release the feed names. The feed cannot authorize firmware by itself.
fn reviewed(feed: &[u8]) -> Result<&'static Release, String> {
    ensure(feed.len() <= 65536, "Unexpectedly large firmware release feed")?;
    let feed: serde_json::Value =
        serde_json::from_slice(feed).map_err(|_| "Firmware release feed is not valid JSON")?;
    let version = feed["latestVersion"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or("Firmware release feed has no valid latestVersion")?;
    catalog::find(version).ok_or_else(|| {
        format!(
            "Creative lists official firmware {version}, which this app has not reviewed. \
             Update this app before restoring the latest release. No firmware was sent."
        )
    })
}

pub fn latest_official_release() -> Result<&'static Release, String> {
    reviewed(&get(LATEST_URL, 65536)?.0)
}

/// Atomic, no-overwrite save; an identical existing copy is reused.
fn save_copy(path: &Path, data: &[u8]) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("Could not save {}: {error}", path.display());
    let directory = path.parent().ok_or("Firmware path has no folder")?;
    fs::create_dir_all(directory).map_err(failed)?;
    ensure(!path.is_symlink(), format!("Refusing symlink output: {}", path.display()))?;
    if path.exists() {
        return ensure(
            fs::read(path).map_err(failed)? == data,
            format!("Existing file differs; refusing to overwrite: {}", path.display()),
        );
    }
    let nonce = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos());
    let temporary = directory.join(format!(".xf1-{}-{nonce}", std::process::id()));
    let write = || {
        let mut file: File = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temporary)?;
        file.write_all(data)?;
        file.sync_all()?;
        file.set_permissions(fs::Permissions::from_mode(0o444))?;
        // Linking is atomic, and fails if another process created the target.
        fs::hard_link(&temporary, path)
    };
    let result = write();
    let _ = fs::remove_file(&temporary);
    result.map_err(failed)
}

/// The official image, from the cache in `directory` or else from Creative.
pub fn official(directory: &Path, release: &'static Release) -> Result<Vec<u8>, String> {
    official_from(directory, release, || get(release.url, release.size))
}

fn official_from(
    directory: &Path,
    release: &'static Release,
    fetch: impl FnOnce() -> Result<(Vec<u8>, Option<usize>), String>,
) -> Result<Vec<u8>, String> {
    let path: PathBuf = directory.join(release.version).join(release.filename);
    ensure(!path.is_symlink(), format!("Refusing symlink firmware: {}", path.display()))?;
    if path.exists() {
        let data = fs::read(&path).map_err(|error| format!("Could not read {}: {error}", path.display()))?;
        return match fot::identify(&data) {
            Ok((found, Kind::Official)) if found == release => Ok(data),
            _ => Err(format!(
                "The saved copy of official firmware {} is damaged. Move {} to the Trash, then try again.",
                release.version,
                path.display()
            )),
        };
    }
    let (data, length) = fetch()?;
    check_official(release, &data, length)?;
    save_copy(&path, &data)?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{RELEASE, RELEASE_1_1};

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Temp {
            let path = std::env::temp_dir().join(format!("xf1-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Temp(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_the_official_https_host_is_allowed() {
        check_url(RELEASE.url).unwrap();
        check_url(RELEASE_1_1.url).unwrap();
        for url in [
            "http://files.creative.com/file",
            "https://evil.example/file",
            "https://files.creative.com.evil.example/file",
            "https://user@files.creative.com/file",
            "https://files.creative.com:8443/file",
            "/file",
        ] {
            assert!(check_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn redirects_stay_on_the_official_host() {
        assert_eq!(redirect("/a").unwrap(), "https://files.creative.com/a");
        for location in ["https://evil.example/a", "//evil.example/a", "http://files.creative.com/a", "a"] {
            assert!(redirect(location).is_err(), "{location}");
        }
    }

    #[test]
    fn saves_read_only_and_never_overwrites() {
        let temp = Temp::new("save");
        let path = temp.0.join("image.fot");
        save_copy(&path, b"synthetic").unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o222, 0);
        save_copy(&path, b"synthetic").unwrap();
        assert!(save_copy(&path, b"different").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"synthetic");
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
    }

    #[test]
    fn refuses_symlinks() {
        let temp = Temp::new("link");
        let path = temp.0.join("image.fot");
        std::os::unix::fs::symlink(temp.0.join("missing"), &path).unwrap();
        assert!(save_copy(&path, b"synthetic").is_err());
        let cached = temp.0.join(RELEASE.version).join(RELEASE.filename);
        fs::create_dir_all(cached.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(temp.0.join("missing"), &cached).unwrap();
        let error = official_from(&temp.0, &RELEASE, || panic!("downloaded")).unwrap_err();
        assert!(error.contains("symlink"));
    }

    #[test]
    fn a_corrupt_download_is_not_saved() {
        let temp = Temp::new("corrupt");
        let result = official_from(&temp.0, &RELEASE, || Ok((vec![0; RELEASE.size], Some(RELEASE.size))));
        assert!(result.unwrap_err().contains("SHA-256"));
        let result = official_from(&temp.0, &RELEASE, || Ok((vec![], Some(5))));
        assert!(result.unwrap_err().contains("download size"));
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 0);
    }

    #[test]
    fn a_damaged_saved_copy_says_so() {
        let temp = Temp::new("damaged");
        let path = temp.0.join(RELEASE.version).join(RELEASE.filename);
        save_copy(&path, b"damaged").unwrap();
        let error = official_from(&temp.0, &RELEASE, || panic!("downloaded")).unwrap_err();
        assert!(error.contains("damaged") && error.contains(RELEASE.filename), "{error}");
        assert_eq!(fs::read(&path).unwrap(), b"damaged");
    }

    #[test]
    fn the_feed_only_selects_reviewed_releases() {
        let feed = format!(r#"{{"latestVersion": "{}"}}"#, RELEASE.version);
        assert_eq!(reviewed(feed.as_bytes()).unwrap(), &RELEASE);
        for feed in ["{}", "[]", "x", r#"{"latestVersion": 123}"#, r#"{"latestVersion": ""}"#] {
            assert!(reviewed(feed.as_bytes()).is_err(), "{feed}");
        }
        assert!(reviewed(br#"{"latestVersion": "9.9.9"}"#).unwrap_err().contains("not reviewed"));
        assert!(reviewed(&vec![b' '; 65537]).unwrap_err().contains("large"));
    }
}
