use super::*;
use std::io::{Read, Write};

const OLD_RELEASE: &str = "third-party-2026-12-19-1111111";
const NEW_RELEASE: &str = "third-party-2026-12-26-abcdef0";
const NEW_COMMIT: &str = "abcdef0123456789abcdef0123456789abcdef01";
const NEW_UPSTREAM: &str = "1234567890abcdef1234567890abcdef12345678";

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("horizon-fork-update-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn bundle_files(windows: bool) -> Vec<(String, Vec<u8>)> {
    let exe = if windows { ".exe" } else { "" };
    let mut files: Vec<(String, Vec<u8>)> = vec![
        (format!("horizon-client{exe}"), b"new client".to_vec()),
        (format!("horizon-ctl{exe}"), b"new ctl".to_vec()),
        (format!("horizon-prepare{exe}"), b"new prepare".to_vec()),
        (format!("horizon-server{exe}"), b"new server".to_vec()),
        ("horizon-wasm-std.wasm".into(), b"new wasm".to_vec()),
        (COMPLETE.into(), Vec::new()),
    ];
    if windows {
        files.extend([
            ("dxcompiler.dll".to_string(), b"new dxc".to_vec()),
            ("DXC-LICENSE-MS.txt".to_string(), b"ms licence".to_vec()),
            ("DXC-LICENSE-LLVM.txt".to_string(), b"llvm licence".to_vec()),
            ("DXC-NOTICE.txt".to_string(), b"notice".to_vec()),
        ]);
    }
    files
}

fn write_bundle(dir: &Path, windows: bool, contents: &[u8]) {
    fs::create_dir_all(dir).unwrap();
    for (name, data) in bundle_files(windows) {
        let bytes = if name == "horizon-client" || name == "horizon-client.exe" {
            contents.to_vec()
        } else {
            data
        };
        fs::write(dir.join(name), bytes).unwrap();
    }
}

fn make_archive(windows: bool, with_complete: bool, contents: &[u8]) -> Vec<u8> {
    let files: Vec<(String, Vec<u8>)> = bundle_files(windows)
        .into_iter()
        .filter(|(name, _)| with_complete || name != COMPLETE)
        .map(|(name, data)| {
            if name == "horizon-client" || name == "horizon-client.exe" {
                (name, contents.to_vec())
            } else {
                (name, data)
            }
        })
        .collect();
    let root_dir = if windows {
        "horizon-windows-x64"
    } else {
        "horizon-linux-x86_64"
    };
    if windows {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in files {
            writer
                .start_file(format!("{root_dir}/{BUNDLE_DIR}/{name}"), options)
                .unwrap();
            writer.write_all(&data).unwrap();
        }
        writer.finish().unwrap().into_inner()
    } else {
        let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        for (name, data) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(
                    &mut header,
                    format!("{root_dir}/{BUNDLE_DIR}/{name}"),
                    data.as_slice(),
                )
                .unwrap();
        }
        builder.into_inner().unwrap().finish().unwrap()
    }
}

fn release_body() -> String {
    format!(
        "Third-party build of Horizon.\n\n\
         - Fork commit: `{NEW_COMMIT}`\n\
         - Upstream base commit: `{NEW_UPSTREAM}` ([upstream commit](https://example.invalid/commit/{NEW_UPSTREAM}))\n"
    )
}

#[allow(clippy::too_many_arguments)]
fn release_json_with(
    tag: &str,
    asset: &str,
    asset_url: &str,
    sums_url: &str,
    size: u64,
    target: &str,
    draft: bool,
    prerelease: bool,
    with_assets: bool,
) -> String {
    let assets = if with_assets {
        serde_json::json!([
            {"name": asset, "size": size, "browser_download_url": asset_url},
            {"name": horizon_release_sign::SUMS, "size": 128, "browser_download_url": sums_url},
        ])
    } else {
        serde_json::json!([])
    };
    serde_json::json!({
        "tag_name": tag,
        "name": format!("Horizon {tag}"),
        "body": release_body(),
        "draft": draft,
        "prerelease": prerelease,
        "target_commitish": target,
        "assets": assets,
    })
    .to_string()
}

/// A complete release fixture served over loopback: `/latest`, `/assets/SHA256SUMS` and the
/// platform package. `archive` and `listed_hash` let a test break the checksum or archive.
struct Fixture {
    base: String,
    asset: String,
    tag: String,
}

fn fixture(_name: &str, archive: Vec<u8>, listed_hash: Option<&str>) -> Fixture {
    let windows = cfg!(windows);
    let asset = if windows {
        FORK_WINDOWS_ASSET
    } else {
        FORK_LINUX_ASSET
    };
    let tag = NEW_RELEASE;
    let hash = listed_hash
        .map(str::to_owned)
        .unwrap_or_else(|| horizon_release_sign::sha256_hex(&archive));
    let sums = horizon_release_sign::sums_file(&[(asset.to_string(), hash)]);
    // Bind a placeholder base first, then serve with URLs naming that same listener's address.
    // The routes are built after the listener address is known.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asset_url = format!("{base}/assets/{asset}");
    let sums_url = format!("{base}/assets/{}", horizon_release_sign::SUMS);
    let latest = release_json_with(
        tag,
        asset,
        &asset_url,
        &sums_url,
        archive.len() as u64,
        NEW_COMMIT,
        false,
        false,
        true,
    );
    let routes = [
        ("/latest".to_string(), latest.into_bytes()),
        (
            format!("/assets/{}", horizon_release_sign::SUMS),
            sums.into_bytes(),
        ),
        (format!("/assets/{asset}"), archive.clone()),
    ];
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut request = Vec::new();
            let mut buf = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => request.extend_from_slice(&buf[..n]),
                }
            }
            let text = String::from_utf8_lossy(&request);
            let path = text
                .split(' ')
                .nth(1)
                .unwrap_or("")
                .split('?')
                .next()
                .unwrap_or("");
            let Some((_, body)) = routes.iter().find(|(p, _)| p == path) else {
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream
                .write_all(head.as_bytes())
                .and_then(|()| stream.write_all(body));
        }
    });
    Fixture {
        base,
        asset: asset.to_string(),
        tag: tag.to_string(),
    }
}

impl Fixture {
    fn release(&self) -> ForkRelease {
        let text = read_json(&format!("{}/latest", self.base))
            .unwrap()
            .unwrap();
        parse_fork_release_json(&text, &self.asset)
            .unwrap()
            .unwrap()
    }
}

fn platform_archive(with_complete: bool, client_bytes: &[u8]) -> Vec<u8> {
    make_archive(cfg!(windows), with_complete, client_bytes)
}

#[test]
fn only_third_party_release_tags_are_accepted() {
    assert!(is_fork_tag("third-party-2026-12-29-abcdef0"));
    assert!(!is_fork_tag("launcher@0.3.0"));
    assert!(!is_fork_tag("v1.0.0"));
    assert!(!is_fork_tag("third-party-"));
    assert_eq!(
        fork_tag_commit("third-party-2026-12-29-abcdef0").as_deref(),
        Some("abcdef0")
    );
    assert_eq!(
        fork_tag_date("third-party-2026-12-29-abcdef0"),
        Some("2026-12-29")
    );
    assert_eq!(fork_tag_date("third-party-latest"), None);

    let asset = "horizon-linux-x86_64.tar.gz";
    let base = "http://127.0.0.1:9";
    let upstream = release_json_with(
        "launcher@0.3.0",
        asset,
        &format!("{base}/a"),
        &format!("{base}/s"),
        1,
        "main",
        false,
        false,
        true,
    );
    assert!(parse_fork_release_json(&upstream, asset).unwrap().is_none());

    for (draft, prerelease) in [(true, false), (false, true)] {
        let text = release_json_with(
            "third-party-2026-12-29-abcdef0",
            asset,
            &format!("{base}/a"),
            &format!("{base}/s"),
            1,
            "main",
            draft,
            prerelease,
            true,
        );
        assert!(parse_fork_release_json(&text, asset).unwrap().is_none());
    }

    let good = release_json_with(
        NEW_RELEASE,
        asset,
        &format!("{base}/a"),
        &format!("{base}/s"),
        12,
        NEW_COMMIT,
        false,
        false,
        true,
    );
    let parsed = parse_fork_release_json(&good, asset).unwrap().unwrap();
    assert_eq!(parsed.tag, NEW_RELEASE);
    assert_eq!(parsed.commit.as_deref(), Some(NEW_COMMIT));
    assert_eq!(parsed.upstream.as_deref(), Some(NEW_UPSTREAM));
    assert_eq!(parsed.asset, asset);
    assert_eq!(parsed.size, Some(12));

    let missing = release_json_with(
        NEW_RELEASE,
        "launcher-linux.tar.gz",
        &format!("{base}/a"),
        &format!("{base}/s"),
        12,
        NEW_COMMIT,
        false,
        false,
        true,
    );
    let error = parse_fork_release_json(&missing, asset).unwrap_err();
    assert!(error.contains(asset), "{error}");

    let insecure = release_json_with(
        NEW_RELEASE,
        asset,
        "ftp://example.invalid/a",
        &format!("{base}/s"),
        12,
        NEW_COMMIT,
        false,
        false,
        true,
    );
    let error = parse_fork_release_json(&insecure, asset).unwrap_err();
    assert!(error.contains("insecure"), "{error}");
}

#[test]
fn installed_tag_or_commit_suppresses_the_same_or_older_release() {
    let base = "http://127.0.0.1:9";
    let asset = "horizon-linux-x86_64.tar.gz";
    let text = release_json_with(
        NEW_RELEASE,
        asset,
        &format!("{base}/a"),
        &format!("{base}/s"),
        1,
        NEW_COMMIT,
        false,
        false,
        true,
    );
    let release = parse_fork_release_json(&text, asset).unwrap().unwrap();
    assert!(fork_update_available(None, &release));

    let installed_same_tag = ForkInstalled {
        tag: NEW_RELEASE.to_string(),
        commit: Some(NEW_COMMIT.to_string()),
        upstream: None,
    };
    assert!(!fork_update_available(Some(&installed_same_tag), &release));

    let installed_short_commit = ForkInstalled {
        tag: OLD_RELEASE.to_string(),
        commit: Some(NEW_COMMIT[..7].to_string()),
        upstream: None,
    };
    assert!(!fork_update_available(
        Some(&installed_short_commit),
        &release
    ));

    let installed_older = ForkInstalled {
        tag: OLD_RELEASE.to_string(),
        commit: Some("1111111111111111111111111111111111111111".to_string()),
        upstream: None,
    };
    assert!(fork_update_available(Some(&installed_older), &release));

    let installed_newer = ForkInstalled {
        tag: "third-party-2027-01-01-2222222".to_string(),
        commit: Some("2222222222222222222222222222222222222222".to_string()),
        upstream: None,
    };
    assert!(!fork_update_available(Some(&installed_newer), &release));

    let mut wrong_prefix = release.clone();
    wrong_prefix.tag = "launcher@0.3.0".into();
    assert!(!fork_update_available(None, &wrong_prefix));
}

#[test]
fn a_platform_package_maps_to_the_fixed_fork_filenames() {
    assert_eq!(asset_for("linux", "x86_64"), Some(FORK_LINUX_ASSET));
    assert_eq!(asset_for("windows", "x86_64"), Some(FORK_WINDOWS_ASSET));
    assert_eq!(asset_for("macos", "aarch64"), None);
    assert_eq!(asset_for("linux", "aarch64"), None);
    assert_eq!(asset_for("windows", "aarch64"), None);
}

#[test]
fn a_checksum_mismatch_keeps_the_existing_bundle() {
    let root = scratch("bad-checksum");
    let launcher = root.join("install/horizon-launcher");
    let target = bundled_dir_for(&launcher);
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("old.txt"), b"old bundle").unwrap();
    let data = root.join("data");
    let archive = platform_archive(true, b"new client");
    let fix = fixture("bad-checksum", archive, Some(&"0".repeat(64)));
    let release = fix.release();
    let error = install_fork_release_for(&release, false, &launcher, &data, &|_| {}).unwrap_err();
    assert!(error.contains("checksum"), "{error}");
    assert_eq!(fs::read(target.join("old.txt")).unwrap(), b"old bundle");
    assert!(!target.join(CLIENT).exists());
    assert!(!data.join(FORK_MARKER_FILE).exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_failed_download_keeps_the_existing_bundle() {
    let root = scratch("bad-download");
    let launcher = root.join("install/horizon-launcher");
    let target = bundled_dir_for(&launcher);
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("old.txt"), b"old bundle").unwrap();
    let data = root.join("data");
    let request = {
        // A release whose package address answers 404: the checksum list is valid, the download is not.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asset = if cfg!(windows) {
            FORK_WINDOWS_ASSET
        } else {
            FORK_LINUX_ASSET
        };
        let sums = horizon_release_sign::sums_file(&[(asset.to_string(), "a".repeat(64))]);
        let latest = release_json_with(
            NEW_RELEASE,
            asset,
            &format!("{base}/missing"),
            &format!("{base}/assets/{}", horizon_release_sign::SUMS),
            12,
            NEW_COMMIT,
            false,
            false,
            true,
        );
        let routes = [
            ("/latest".to_string(), latest.into_bytes()),
            (
                format!("/assets/{}", horizon_release_sign::SUMS),
                sums.into_bytes(),
            ),
        ];
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut request = Vec::new();
                let mut buf = [0u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                let text = String::from_utf8_lossy(&request);
                let path = text
                    .split(' ')
                    .nth(1)
                    .unwrap_or("")
                    .split('?')
                    .next()
                    .unwrap_or("");
                let body = routes
                    .iter()
                    .find(|(p, _)| p == path)
                    .map(|(_, b)| b.as_slice());
                let (status, body) = body.map_or(("404 Not Found", &[][..]), |b| ("200 OK", b));
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream
                    .write_all(head.as_bytes())
                    .and_then(|()| stream.write_all(body));
            }
        });
        base
    };
    let text = read_json(&format!("{request}/latest")).unwrap().unwrap();
    let asset = if cfg!(windows) {
        FORK_WINDOWS_ASSET
    } else {
        FORK_LINUX_ASSET
    };
    let release = parse_fork_release_json(&text, asset).unwrap().unwrap();
    let error = install_fork_release_for(&release, false, &launcher, &data, &|_| {}).unwrap_err();
    assert!(
        error.contains("404") || error.contains("missing") || error.contains("no"),
        "{error}"
    );
    assert_eq!(fs::read(target.join("old.txt")).unwrap(), b"old bundle");
    assert!(!data.join(FORK_MARKER_FILE).exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_incomplete_bundle_is_refused_without_replacing_the_old_one() {
    let root = scratch("incomplete");
    let launcher = root.join("install/horizon-launcher");
    let target = bundled_dir_for(&launcher);
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("old.txt"), b"old bundle").unwrap();
    let data = root.join("data");
    // A valid, checksummed archive whose horizon-client/ lacks `.installed`.
    let archive = platform_archive(false, b"new client");
    let fix = fixture("incomplete", archive, None);
    let release = fix.release();
    let error = install_fork_release_for(&release, false, &launcher, &data, &|_| {}).unwrap_err();
    assert!(
        error.contains(COMPLETE) || error.contains(BUNDLE_DIR),
        "{error}"
    );
    assert_eq!(fs::read(target.join("old.txt")).unwrap(), b"old bundle");
    assert!(!data.join(FORK_MARKER_FILE).exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_successful_update_replaces_only_the_bundle_and_records_the_release_outside_it() {
    let root = scratch("success");
    let launcher = root.join("install/horizon-launcher");
    fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    fs::write(&launcher, b"launcher").unwrap();
    let target = bundled_dir_for(&launcher);
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("old.txt"), b"old bundle").unwrap();
    let data = root.join("data");
    let archive = platform_archive(true, b"new client");
    let fix = fixture("success", archive, None);
    let release = fix.release();
    let installed = install_fork_release_for(&release, false, &launcher, &data, &|_| {}).unwrap();
    assert_eq!(installed.tag, NEW_RELEASE);
    assert_eq!(installed.commit.as_deref(), Some(NEW_COMMIT));
    assert_eq!(installed.upstream.as_deref(), Some(NEW_UPSTREAM));
    assert_eq!(fs::read(target.join(CLIENT)).unwrap(), b"new client");
    assert!(target.join(COMPLETE).is_file());
    assert!(target.join(WASM_STD).is_file());
    assert!(!target.join("old.txt").exists());
    let marker = data.join(FORK_MARKER_FILE);
    assert!(marker.is_file());
    assert!(!target.join(FORK_MARKER_FILE).exists());
    assert_eq!(installed_fork_release_from(&marker), Some(installed));
    // The launcher binary beside the bundle is untouched.
    assert_eq!(fs::read(&launcher).unwrap(), b"launcher");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn writing_the_marker_inside_the_bundle_never_happens() {
    let root = scratch("marker-outside");
    let data = root.join("data");
    let installed = ForkInstalled {
        tag: NEW_RELEASE.into(),
        commit: Some(NEW_COMMIT.into()),
        upstream: Some(NEW_UPSTREAM.into()),
    };
    write_fork_marker(&data, &installed).unwrap();
    assert!(data.join(FORK_MARKER_FILE).is_file());
    assert_eq!(
        installed_fork_release_from(&data.join(FORK_MARKER_FILE)),
        Some(installed)
    );
    // A broken marker is ignored, not treated as an installed release.
    fs::write(data.join(FORK_MARKER_FILE), b"not json").unwrap();
    assert_eq!(
        installed_fork_release_from(&data.join(FORK_MARKER_FILE)),
        None
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_failed_marker_write_restores_the_previous_bundle() {
    let root = scratch("rollback");
    let launcher = root.join("install/horizon-launcher");
    let target = bundled_dir_for(&launcher);
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("old.txt"), b"old bundle").unwrap();
    // A non-empty folder where the marker file should be makes the marker write fail after
    // the bundle swap, exercising the rollback.
    let data = root.join("data");
    let marker_dir = data.join(FORK_MARKER_FILE);
    fs::create_dir_all(&marker_dir).unwrap();
    fs::write(marker_dir.join("occupied"), b"x").unwrap();
    let archive = platform_archive(true, b"new client");
    let fix = fixture("rollback", archive, None);
    let release = fix.release();
    let error = install_fork_release_for(&release, false, &launcher, &data, &|_| {}).unwrap_err();
    assert!(error.contains("old") || error.contains("record"), "{error}");
    assert_eq!(fs::read(target.join("old.txt")).unwrap(), b"old bundle");
    assert!(!target.join(CLIENT).exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_appimage_refuses_before_downloading_or_touching_the_bundle() {
    let root = scratch("appimage");
    let launcher = root.join("install/horizon-launcher");
    let target = bundled_dir_for(&launcher);
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("old.txt"), b"old bundle").unwrap();
    let data = root.join("data");
    let archive = platform_archive(true, b"new client");
    let fix = fixture("appimage", archive, None);
    let release = fix.release();
    let error = install_fork_release_for(&release, true, &launcher, &data, &|_| {}).unwrap_err();
    assert!(error.contains("AppImage"), "{error}");
    assert_eq!(fs::read(target.join("old.txt")).unwrap(), b"old bundle");
    assert!(!data.join(FORK_MARKER_FILE).exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn checking_compares_the_installed_marker_with_the_latest_fork_release() {
    let archive = platform_archive(true, b"new client");
    let fix = fixture("checking", archive, None);
    let asset = fix.asset.as_str();
    let url = format!("{}/latest", fix.base);
    assert!(check_fork_update_from(&url, Some(asset), None)
        .unwrap()
        .is_some());
    let installed = ForkInstalled {
        tag: fix.tag.clone(),
        commit: Some(NEW_COMMIT.into()),
        upstream: None,
    };
    assert!(check_fork_update_from(&url, Some(asset), Some(&installed))
        .unwrap()
        .is_none());
    let older = ForkInstalled {
        tag: OLD_RELEASE.into(),
        commit: Some("1111111111111111111111111111111111111111".into()),
        upstream: None,
    };
    let found = check_fork_update_from(&url, Some(asset), Some(&older))
        .unwrap()
        .unwrap();
    assert_eq!(found.tag, NEW_RELEASE);
    assert_eq!(found.asset, asset);
    // No platform updater means no request and no release.
    assert!(check_fork_update_from(&url, None, None).unwrap().is_none());
    // A missing latest release is no update, not an error.
    let missing = format!("{}/no-such-release", fix.base);
    assert!(check_fork_update_from(&missing, Some(asset), None)
        .unwrap()
        .is_none());
}

#[test]
fn a_release_missing_the_platform_asset_is_an_error_not_a_silent_skip() {
    let archive = platform_archive(true, b"new client");
    let fix = fixture("missing-asset", archive, None);
    let other = if cfg!(windows) {
        FORK_LINUX_ASSET
    } else {
        FORK_WINDOWS_ASSET
    };
    let url = format!("{}/latest", fix.base);
    let error = check_fork_update_from(&url, Some(other), None).unwrap_err();
    assert!(error.contains(other), "{error}");
}

#[test]
fn bundle_validation_requires_the_programs_marker_and_windows_dxc_files() {
    let root = scratch("validation");
    let bundle = root.join("bundle");
    write_bundle(&bundle, false, b"client");
    validate_fork_bundle_for(&bundle, false).unwrap();
    // The same non-Windows files are not a complete Windows bundle.
    let error = validate_fork_bundle_for(&bundle, true).unwrap_err();
    assert!(error.contains("horizon-client.exe"), "{error}");

    let win_bundle = root.join("win-bundle");
    write_bundle(&win_bundle, true, b"client");
    validate_fork_bundle_for(&win_bundle, true).unwrap();
    fs::remove_file(win_bundle.join("dxcompiler.dll")).unwrap();
    let error = validate_fork_bundle_for(&win_bundle, true).unwrap_err();
    assert!(error.contains("dxcompiler.dll"), "{error}");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_updated_bundle_stays_below_the_game_bin_override() {
    let root = scratch("override");
    let launcher = root.join("install/horizon-launcher");
    let target = bundled_dir_for(&launcher);
    let data = root.join("data");
    let archive = platform_archive(true, b"new client");
    let fix = fixture("override", archive, None);
    let release = fix.release();
    install_fork_release_for(&release, false, &launcher, &data, &|_| {}).unwrap();
    let version = root.join("versions/nightly");
    fs::create_dir_all(&version).unwrap();
    fs::write(version.join(CLIENT), b"version client").unwrap();

    let launch = crate::backend::resolve_client_at(&launcher, None, &version, false).unwrap();
    assert_eq!(launch.program, target.join(CLIENT));
    let custom = root.join("custom/horizon-client");
    let launch =
        crate::backend::resolve_client_at(&launcher, Some(custom.as_os_str()), &version, false)
            .unwrap();
    assert_eq!(launch.program, custom);
    fs::remove_dir_all(&root).unwrap();
}
