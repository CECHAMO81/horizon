//! Checking for and installing this fork's bundled game-client updates.
//!
//! Upstream launcher self-updates stay disabled in this fork (`SELF_UPDATE_SUPPORTED` is false):
//! an upstream launcher would bring an unpatched game client. Instead a packaged fork launcher
//! may replace only its adjacent `horizon-client/` folder from the latest `third-party-*` GitHub
//! Release of `CECHAMO81/horizon`, after verifying the archive against the release's
//! `SHA256SUMS`. A failed download, checksum or replacement leaves the existing bundle untouched,
//! and the installed release marker lives in the launcher's data folder, outside the bundle.

use super::*;
use std::io::Read;

/// The filename of the installed-release marker in [`data_dir`].
pub const FORK_MARKER_FILE: &str = "third-party-release.json";
/// The prefix every fork release tag starts with (`third-party-YYYY-MM-DD-<short_sha>`).
pub const FORK_TAG_PREFIX: &str = "third-party-";
/// The fixed platform package filenames this fork publishes and the updater installs.
pub const FORK_LINUX_ASSET: &str = "horizon-linux-x86_64.tar.gz";
pub const FORK_WINDOWS_ASSET: &str = "horizon-windows-x64.zip";
/// The release metadata JSON may be a little large (release notes), but never unbounded.
const MAX_FORK_RELEASE_JSON: u64 = 2 << 20;

/// The installed fork release recorded by the updater (or compiled into a packaged launcher).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ForkInstalled {
    pub tag: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
}

/// A newer `third-party-*` release and the fixed platform package needed to install its client
/// bundle.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ForkRelease {
    pub tag: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    /// The fixed package filename for this platform (`horizon-linux-x86_64.tar.gz` or
    /// `horizon-windows-x64.zip`).
    pub asset: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Direct download address of the fixed platform package asset.
    #[serde(skip)]
    pub asset_url: String,
    /// Direct download address of the release's `SHA256SUMS` asset.
    #[serde(skip)]
    pub sums_url: String,
}

/// The package asset this fork publishes for `(os, arch)`, or None where the fork has no updater.
fn asset_for(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("linux", "x86_64") => Some(FORK_LINUX_ASSET),
        ("windows", "x86_64") => Some(FORK_WINDOWS_ASSET),
        _ => None,
    }
}

/// The fixed package filename for the platform this launcher runs on.
pub(super) fn platform_asset() -> Option<&'static str> {
    asset_for(std::env::consts::OS, std::env::consts::ARCH)
}

/// Whether this launcher's platform has a fork client package.
pub fn fork_update_supported() -> bool {
    platform_asset().is_some()
}

/// Accept only this fork's release tags; upstream tags never name a bundled fork release.
fn is_fork_tag(tag: &str) -> bool {
    tag.strip_prefix(FORK_TAG_PREFIX)
        .is_some_and(|rest| !rest.is_empty())
}

/// The `YYYY-MM-DD` date in a fork tag, when the tag carries a valid-looking one.
fn fork_tag_date(tag: &str) -> Option<&str> {
    let rest = tag.strip_prefix(FORK_TAG_PREFIX)?;
    let date = rest.get(..10)?;
    let b = date.as_bytes();
    (b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..].iter().all(u8::is_ascii_digit)
        && rest.as_bytes().get(10) == Some(&b'-'))
    .then_some(date)
}

/// The short commit at the end of `third-party-YYYY-MM-DD-<short_sha>`.
fn fork_tag_commit(tag: &str) -> Option<String> {
    let rest = tag.strip_prefix(FORK_TAG_PREFIX)?;
    let suffix = rest.strip_prefix(fork_tag_date(tag)?)?;
    let commit = suffix.strip_prefix('-')?;
    (commit.len() >= 7 && commit.len() <= 64 && commit.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| commit.to_ascii_lowercase())
}

/// Whether `a` and `b` name the same commit, allowing a short form of at least 7 hex digits.
fn same_commit(a: &str, b: &str) -> bool {
    let valid = |commit: &str| {
        (7..=64).contains(&commit.len()) && commit.bytes().all(|b| b.is_ascii_hexdigit())
    };
    let (a, b) = (a.trim(), b.trim());
    if !valid(a) || !valid(b) {
        return false;
    }
    a.eq_ignore_ascii_case(b)
        || (a.len() < b.len() && b[..a.len()].eq_ignore_ascii_case(a))
        || (b.len() < a.len() && a[..b.len()].eq_ignore_ascii_case(b))
}

/// Whether `release` is newer than `installed` and should be offered. Matching tag or commit means
/// installed; an older fork tag date is never offered as an update.
fn fork_update_available(installed: Option<&ForkInstalled>, release: &ForkRelease) -> bool {
    if !is_fork_tag(&release.tag) {
        return false;
    }
    let Some(installed) = installed else {
        return true;
    };
    if installed.tag == release.tag {
        return false;
    }
    if installed
        .commit
        .as_deref()
        .zip(release.commit.as_deref())
        .is_some_and(|(a, b)| same_commit(a, b))
    {
        return false;
    }
    if let (Some(installed_date), Some(release_date)) =
        (fork_tag_date(&installed.tag), fork_tag_date(&release.tag))
    {
        if release_date < installed_date {
            return false;
        }
    }
    true
}

/// The first commit-looking token after `label` in a release note line.
fn note_commit(body: &str, label: &str) -> Option<String> {
    let line = body.lines().find_map(|line| {
        let line = line.trim();
        let line = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .unwrap_or(line);
        line.strip_prefix(label)
    })?;
    line.split(|c: char| !c.is_ascii_alphanumeric())
        .find(|token| {
            (7..=64).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_hexdigit())
        })
        .map(str::to_ascii_lowercase)
        .filter(|token| token.len() >= 7)
}

fn commit_from_target(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    ((7..=64).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase())
}

fn asset_url(asset: &serde_json::Value, tag: &str, name: &str) -> Result<String, String> {
    let url = asset
        .get("browser_download_url")
        .and_then(serde_json::Value::as_str)
        .filter(|url| !url.is_empty())
        .ok_or_else(|| format!("{tag}'s {name} asset has no download address."))?;
    if !crate::proxy::secure_url(url) {
        return Err(format!(
            "{tag}'s {name} asset has an insecure download address."
        ));
    }
    Ok(url.to_owned())
}

/// Parse GitHub's release JSON and select `asset_name`. Drafts, pre-releases and tags that are not
/// this fork's are rejected as "no release" (None). Missing platform assets are errors.
fn parse_fork_release_json(text: &str, asset_name: &str) -> Result<Option<ForkRelease>, String> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| format!("The fork release metadata is invalid: {e}"))?;
    let draft = value
        .get("draft")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let prerelease = value
        .get("prerelease")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    if draft || prerelease {
        return Ok(None);
    }
    let tag = value
        .get("tag_name")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "The fork release metadata has no tag.".to_string())?
        .trim();
    if !is_fork_tag(tag) {
        return Ok(None);
    }
    let name = value
        .get("name")
        .and_then(serde_json::Value::as_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(tag)
        .to_string();
    let body = value
        .get("body")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let upstream =
        note_commit(body, "Upstream base commit:").or_else(|| note_commit(body, "Upstream base:"));
    let commit = note_commit(body, "Fork commit:")
        .or_else(|| {
            commit_from_target(
                value
                    .get("target_commitish")
                    .and_then(serde_json::Value::as_str),
            )
        })
        .or_else(|| fork_tag_commit(tag));
    let assets = value
        .get("assets")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| format!("{tag} has no release assets."))?;
    let find = |name: &str| -> Result<&serde_json::Value, String> {
        assets
            .iter()
            .find(|asset| asset.get("name").and_then(serde_json::Value::as_str) == Some(name))
            .ok_or_else(|| format!("{tag} has no {name} asset."))
    };
    let package = find(asset_name)?;
    let sums = find(horizon_release_sign::SUMS)?;
    let size = package
        .get("size")
        .and_then(serde_json::Value::as_u64)
        .filter(|size| *size > 0);
    Ok(Some(ForkRelease {
        tag: tag.to_owned(),
        name,
        commit,
        upstream,
        asset: asset_name.to_owned(),
        size,
        asset_url: asset_url(package, tag, asset_name)?,
        sums_url: asset_url(sums, tag, horizon_release_sign::SUMS)?,
    }))
}

fn read_json(url: &str) -> Result<Option<String>, String> {
    let Some(response) = get_unless_missing(url)? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    crate::dist::AtMost::new(response.into_reader(), MAX_FORK_RELEASE_JSON, url)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Download interrupted: {e}"))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| format!("{url}: the release metadata is not UTF-8."))?;
    Ok(Some(text))
}

/// Check `release_url` for a fork release newer than `installed`, using the platform asset
/// `asset_name` (None: this platform has no fork updater). A missing latest release is None.
fn check_fork_update_from(
    release_url: &str,
    asset_name: Option<&str>,
    installed: Option<&ForkInstalled>,
) -> Result<Option<ForkRelease>, String> {
    let Some(asset_name) = asset_name else {
        return Ok(None);
    };
    let Some(text) = read_json(release_url)? else {
        return Ok(None);
    };
    let Some(release) = parse_fork_release_json(&text, asset_name)? else {
        return Ok(None);
    };
    Ok(fork_update_available(installed, &release).then_some(release))
}

/// Ask the fork repository's latest release for a newer bundled game client.
pub fn check_fork_update() -> Result<Option<ForkRelease>, String> {
    check_fork_update_from(
        FORK_RELEASE_API,
        platform_asset(),
        installed_fork_release().as_ref(),
    )
}

/// The release tag and commit embedded in a packaged fork build when no installed marker exists.
fn compiled_fork_release() -> Option<ForkInstalled> {
    let tag = option_env!("HORIZON_FORK_TAG")
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)?;
    let commit = option_env!("HORIZON_FORK_COMMIT")
        .filter(|commit| !commit.is_empty())
        .map(str::to_ascii_lowercase);
    let upstream = option_env!("HORIZON_FORK_UPSTREAM")
        .filter(|upstream| !upstream.is_empty())
        .map(str::to_ascii_lowercase);
    Some(ForkInstalled {
        tag,
        commit,
        upstream,
    })
}

fn installed_fork_release_from(marker: &Path) -> Option<ForkInstalled> {
    let installed = fs::read(marker)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<ForkInstalled>(&bytes).ok())
        .filter(|installed| !installed.tag.trim().is_empty());
    installed.or_else(compiled_fork_release)
}

/// The fork release whose client bundle is installed: the marker in [`data_dir`], else the tag
/// and commit compiled into this packaged launcher.
pub fn installed_fork_release() -> Option<ForkInstalled> {
    installed_fork_release_from(&data_dir().join(FORK_MARKER_FILE))
}

fn write_fork_marker(data_dir: &Path, installed: &ForkInstalled) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|e| format!("{}: {e}", data_dir.display()))?;
    let marker = data_dir.join(FORK_MARKER_FILE);
    let temp = data_dir.join(format!(".{FORK_MARKER_FILE}.part-{}", std::process::id()));
    let bytes = serde_json::to_vec_pretty(installed).map_err(|e| e.to_string())?;
    let saved = fs::write(&temp, bytes)
        .and_then(|()| fs::rename(&temp, &marker))
        .map_err(|e| format!("{}: {e}", marker.display()));
    if saved.is_err() {
        let _ = fs::remove_file(&temp);
    }
    saved
}

/// Download and parse `release`'s `SHA256SUMS`, returning the SHA-256 it lists for `release.asset`.
fn release_asset_sha256(release: &ForkRelease) -> Result<String, String> {
    let Some(response) = get_unless_missing(&release.sums_url)? else {
        return Err(format!(
            "{} has no {} asset.",
            release.tag,
            horizon_release_sign::SUMS
        ));
    };
    let mut bytes = Vec::new();
    crate::dist::AtMost::new(
        response.into_reader(),
        crate::dist::MAX_SUMS,
        &release.sums_url,
    )
    .read_to_end(&mut bytes)
    .map_err(|e| format!("Download interrupted: {e}"))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| {
        format!(
            "{}'s {} is not text.",
            release.tag,
            horizon_release_sign::SUMS
        )
    })?;
    let matches: Vec<String> = horizon_release_sign::parse_sums(text)?
        .into_iter()
        .filter(|(name, _)| name == &release.asset)
        .map(|(_, sha256)| sha256)
        .collect();
    match matches.as_slice() {
        [sha256] => Ok(sha256.clone()),
        [] => Err(format!(
            "{}'s {} does not list {}.",
            release.tag,
            horizon_release_sign::SUMS,
            release.asset
        )),
        _ => Err(format!(
            "{}'s {} lists {} more than once.",
            release.tag,
            horizon_release_sign::SUMS,
            release.asset
        )),
    }
}

/// Whether `dir` holds all files a complete bundled game folder needs (the same components the
/// launcher and its packager require; Windows also needs the DirectX shader compiler files).
fn validate_fork_bundle_for(dir: &Path, windows: bool) -> Result<(), String> {
    if !fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir()) {
        return Err(format!("The update has no {BUNDLE_DIR}/ folder."));
    }
    let exe = if windows { ".exe" } else { "" };
    let mut required = vec![
        format!("horizon-client{exe}"),
        format!("horizon-ctl{exe}"),
        format!("horizon-prepare{exe}"),
        format!("horizon-server{exe}"),
        "horizon-wasm-std.wasm".to_string(),
        COMPLETE.to_string(),
    ];
    if windows {
        required.extend(
            [
                "dxcompiler.dll",
                "DXC-LICENSE-MS.txt",
                "DXC-LICENSE-LLVM.txt",
                "DXC-NOTICE.txt",
            ]
            .map(str::to_string),
        );
    }
    for name in required {
        let path = dir.join(&name);
        let meta = fs::symlink_metadata(&path)
            .map_err(|_| format!("The update's {BUNDLE_DIR}/ is missing {name}."))?;
        if !meta.is_file() {
            return Err(format!(
                "The update's {BUNDLE_DIR}/{name} is not a regular file."
            ));
        }
        if name != COMPLETE && meta.len() == 0 {
            return Err(format!("The update's {BUNDLE_DIR}/{name} is empty."));
        }
    }
    Ok(())
}

/// The `horizon-client/` folder inside an unpacked release archive (at its root or one wrapper
/// folder down, as both packaged archives lay it out).
fn locate_fork_bundle(unpacked: &Path, windows: bool) -> Result<PathBuf, String> {
    let mut roots = vec![unpacked.to_path_buf()];
    if let Ok(entries) = fs::read_dir(unpacked) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                roots.push(entry.path());
            }
        }
    }
    let mut first_error = None;
    for root in roots {
        let candidate = root.join(BUNDLE_DIR);
        if fs::symlink_metadata(&candidate).is_err() {
            continue;
        }
        match validate_fork_bundle_for(&candidate, windows) {
            Ok(()) => return Ok(candidate),
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    Err(first_error.unwrap_or_else(|| format!("The update has no {BUNDLE_DIR}/ folder.")))
}

/// A fresh hidden sibling of `target` for staging/backing up a bundle replacement.
fn unique_sibling(target: &Path, kind: &str) -> Result<PathBuf, String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("{} has no parent folder.", target.display()))?;
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    for _ in 0..16 {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).map_err(|e| e.to_string())?;
        let nonce: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let candidate = parent.join(format!(".{name}.{kind}-{}-{nonce}", std::process::id()));
        if fs::symlink_metadata(&candidate).is_err() {
            return Ok(candidate);
        }
    }
    Err(format!(
        "Could not find a free temporary name beside {}.",
        target.display()
    ))
}

/// Independent recursive copy: regular files only (fs::copy keeps their permissions), refusing
/// symlinks or special files from a downloaded archive.
fn copy_bundle_tree(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for entry in fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let source = entry.path();
        let destination = to.join(entry.file_name());
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            copy_bundle_tree(&source, &destination)?;
        } else if kind.is_file() {
            fs::copy(&source, &destination)
                .map_err(|e| format!("{}: {e}", destination.display()))?;
        } else {
            return Err(format!(
                "{} is not a regular file or folder.",
                source.display()
            ));
        }
    }
    Ok(())
}

/// Replace `target` with a copy of `new_bundle`, then write the installed marker. The old bundle
/// is put back if copying, swapping or recording the marker fails.
fn swap_fork_bundle(
    new_bundle: &Path,
    target: &Path,
    data_dir: &Path,
    installed: &ForkInstalled,
) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("{} has no parent folder.", target.display()))?;
    fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let staged = unique_sibling(target, "new")?;
    if let Err(e) = copy_bundle_tree(new_bundle, &staged) {
        let _ = fs::remove_dir_all(&staged);
        return Err(format!("Could not prepare the new {BUNDLE_DIR}/: {e}"));
    }
    let backup = unique_sibling(target, "old")?;
    let had_old = fs::symlink_metadata(target).is_ok();
    if had_old {
        if let Err(e) = fs::rename(target, &backup) {
            let _ = fs::remove_dir_all(&staged);
            return Err(format!(
                "Could not move the old {} aside: {e}",
                target.display()
            ));
        }
    }
    if let Err(e) = fs::rename(&staged, target) {
        if had_old {
            let _ = fs::rename(&backup, target);
        }
        let _ = fs::remove_dir_all(&staged);
        return Err(format!("Could not replace {}: {e}", target.display()));
    }
    if let Err(e) = write_fork_marker(data_dir, installed) {
        match unique_sibling(target, "failed") {
            Ok(discarded) if fs::rename(target, &discarded).is_ok() => {
                let _ = fs::remove_dir_all(&discarded);
            }
            _ => {
                let _ = fs::remove_dir_all(target);
            }
        }
        if had_old {
            let _ = fs::rename(&backup, target);
        }
        return Err(format!(
            "Could not record the installed fork release, so the old {BUNDLE_DIR}/ was kept: {e}"
        ));
    }
    if had_old {
        let _ = fs::remove_dir_all(&backup);
    }
    Ok(())
}

/// Install `release`'s client bundle beside `launcher`, writing the marker under `data_dir`.
/// `appimage` refuses before touching anything: an AppImage's bundled folder is on its read-only
/// mount and cannot be replaced by this updater.
fn install_fork_release_for(
    release: &ForkRelease,
    appimage: bool,
    launcher: &Path,
    data_dir: &Path,
    progress: &impl Fn(f32),
) -> Result<ForkInstalled, String> {
    if appimage {
        return Err(
            "This Horizon launcher runs from an AppImage, whose bundled game folder is read-only. \
             Download a newer AppImage from the fork's releases instead."
                .to_string(),
        );
    }
    if !is_fork_tag(&release.tag) {
        return Err(format!(
            "{} is not a fork release tag (expected {FORK_TAG_PREFIX}...).",
            release.tag
        ));
    }
    let Some(expected_asset) = platform_asset() else {
        return Err("Fork client updates are not available on this platform.".to_string());
    };
    if release.asset != expected_asset {
        return Err(format!(
            "{} is not this platform's fixed package ({expected_asset}).",
            release.asset
        ));
    }
    progress(0.0);
    let sha256 = release_asset_sha256(release)?;
    progress(0.02);
    let work = data_dir.join(".launcher-update");
    let installed = ForkInstalled {
        tag: release.tag.clone(),
        commit: release.commit.clone(),
        upstream: release.upstream.clone(),
    };
    let stage = new_stage_folder(&work)?;
    let result = (|| -> Result<(), String> {
        let Some(response) = get_unless_missing(&release.asset_url)? else {
            return Err(format!(
                "{} has no {} asset at its download address.",
                release.tag, release.asset
            ));
        };
        let expected_size = release.size.or_else(|| {
            response
                .header("Content-Length")
                .and_then(|value| value.parse().ok())
        });
        let archive = stage.join(archive_name(&release.asset));
        let downloaded = match expected_size {
            Some(size) => {
                let reader =
                    crate::dist::AtMost::exactly(response.into_reader(), size, &release.asset_url);
                save_checked_until(
                    reader,
                    size,
                    &release.asset,
                    &sha256,
                    &archive,
                    &|p| progress(p * 0.85 + 0.02),
                    &|| Ok(()),
                )
            }
            None => {
                let reader = crate::dist::AtMost::new(
                    response.into_reader(),
                    crate::dist::MAX_BY_NAME,
                    &release.asset_url,
                );
                save_checked_until(
                    reader,
                    0,
                    &release.asset,
                    &sha256,
                    &archive,
                    &|p| progress(p * 0.85 + 0.02),
                    &|| Ok(()),
                )
            }
        };
        downloaded?;
        progress(0.9);
        let unpacked = stage.join(UNPACKED);
        unpack(&archive, &release.asset, &unpacked)?;
        let bundle = locate_fork_bundle(&unpacked, cfg!(windows))?;
        progress(0.94);
        let target = bundled_dir_for(launcher);
        swap_fork_bundle(&bundle, &target, data_dir, &installed)?;
        progress(1.0);
        Ok(())
    })();
    let _ = fs::remove_dir_all(&stage);
    result.map(|()| installed)
}

/// Download, verify and install `release`'s client bundle into the `horizon-client/` folder beside
/// this launcher, replacing only that folder. The old bundle stays on any failure.
pub fn install_fork_update(
    release: &ForkRelease,
    progress: impl Fn(f32),
) -> Result<ForkInstalled, String> {
    install_fork_release_for(
        release,
        appimage_path().is_some(),
        exe_path(),
        &data_dir(),
        &progress,
    )
}

#[cfg(test)]
#[path = "fork_update/tests.rs"]
mod tests;
