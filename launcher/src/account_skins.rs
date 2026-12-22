//! The skin and cape of signed-in accounts, as the launcher shows them: the pictures their
//! profile names (Minecraft's, or a third-party service's) downloaded into the launcher's data
//! and checked as PNGs. The game gets the account's `textures` in its session file (or through
//! authlib-injector); these files are only the launcher's own face and preview.
use crate::account::Account;
use crate::skins;
use std::path::{Path, PathBuf};

/// A picture larger than this is not a skin or a cape (and not worth keeping).
const MAX_PICTURE: usize = 4 * 1024 * 1024;

/// Where the launcher keeps the pictures it downloaded for signed-in accounts.
pub fn dir() -> PathBuf {
    crate::backend::data_dir().join("skins").join("accounts")
}

/// A file-safe key for an account's pictures: services may know the same UUID.
pub fn key(account: &Account) -> String {
    account.cache_key()
}

/// The account's skin and cape files in `dir`.
pub fn files(dir: &Path, account: &Account) -> (PathBuf, PathBuf) {
    let key = key(account);
    (
        dir.join(format!("{key}.png")),
        dir.join(format!("{key}.cape.png")),
    )
}

/// The skin's model, as the account's profile names it.
pub fn model(account: &Account) -> skins::Model {
    match account.skin.as_ref().map(|(_, model)| model.as_str()) {
        Some("slim") => skins::Model::Slim,
        _ => skins::Model::Classic,
    }
}

fn download(url: &str, cape: bool) -> Result<Vec<u8>, String> {
    let bytes = crate::backend::get_bytes(url)?;
    if bytes.len() > MAX_PICTURE {
        return Err(format!("{url}: the picture is too large."));
    }
    match cape {
        false => skins::read_skin(&bytes).map(|_| bytes),
        true => skins::read_cape(&bytes).map(|_| bytes),
    }
}

/// Downloads the skin and cape `account` names into `dir`, checked as PNGs. A URL the account no
/// longer has removes the kept picture; one that fails keeps the last picture (a service that is
/// briefly down does not make the player's face vanish).
pub fn refresh(dir: &Path, account: &Account) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let (skin_file, cape_file) = files(dir, account);
    let mut first_error = None;
    let mut keep = |url: Option<&str>, file: &Path, cape: bool| match url {
        None => {
            let _ = std::fs::remove_file(file);
        }
        Some(url) => match download(url, cape) {
            Ok(bytes) => {
                if let Err(e) = std::fs::write(file, bytes) {
                    first_error.get_or_insert(format!("{}: {e}", file.display()));
                }
            }
            Err(e) => {
                first_error.get_or_insert(e);
            }
        },
    };
    keep(
        account.skin.as_ref().map(|(url, _)| url.as_str()),
        &skin_file,
        false,
    );
    keep(account.cape.as_deref(), &cape_file, true);
    match first_error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// The kept skin and cape, if both are still valid PNGs of the right size.
pub fn pictures(
    dir: &Path,
    account: &Account,
) -> (Option<image::RgbaImage>, Option<image::RgbaImage>) {
    let (skin_file, cape_file) = files(dir, account);
    let read = |file: &Path, cape: bool| {
        let bytes = std::fs::read(file).ok()?;
        match cape {
            false => skins::read_skin(&bytes).ok(),
            true => skins::read_cape(&bytes).ok(),
        }
    };
    (read(&skin_file, false), read(&cape_file, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn png(w: u32, h: u32, color: [u8; 4]) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(w, h, image::Rgba(color));
        let mut out = Vec::new();
        image
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    /// A server with one body per path, answering everything else with 404.
    fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let path = line.split_whitespace().nth(1).unwrap_or("").to_owned();
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                        break;
                    }
                }
                let found = files.iter().find(|(name, _)| *name == path.as_str());
                let (status, body): (u16, &[u8]) = match found {
                    Some((_, body)) => (200, body.as_slice()),
                    None => (404, b"not found"),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(body);
            }
        });
        base
    }

    fn account(base: &str, uuid: &str) -> Account {
        Account {
            uuid: uuid.into(),
            name: "Third".into(),
            skin: Some((format!("{base}/skin.png"), "slim".into())),
            cape: Some(format!("{base}/cape.png")),
            provider: Some("https://example.test/api".into()),
        }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "horizon-account-skins-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn downloads_the_skin_and_cape_after_checking_them() {
        let dir = temp("downloads");
        let base = serve(vec![
            ("/skin.png", png(64, 64, [1, 2, 3, 255])),
            ("/cape.png", png(64, 32, [4, 5, 6, 255])),
        ]);
        let account = account(&base, "069a79f444e94726a5befca90e38aaf5");
        assert_eq!(refresh(&dir, &account), Ok(()));
        let (skin, cape) = pictures(&dir, &account);
        assert_eq!(skin.unwrap().dimensions(), (64, 64));
        assert_eq!(cape.unwrap().dimensions(), (64, 32));
        assert_eq!(model(&account), skins::Model::Slim);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_that_is_not_a_skin_is_refused_and_nothing_is_kept() {
        let dir = temp("invalid");
        let base = serve(vec![("/skin.png", b"not a png".to_vec())]);
        let account = account(&base, "069a79f444e94726a5befca90e38aaf5");
        assert!(refresh(&dir, &account).is_err());
        let (skin_file, cape_file) = files(&dir, &account);
        assert!(!skin_file.exists() && !cape_file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removing_a_url_removes_its_picture() {
        let dir = temp("removed");
        let base = serve(vec![
            ("/skin.png", png(64, 64, [1, 2, 3, 255])),
            ("/cape.png", png(64, 32, [4, 5, 6, 255])),
        ]);
        let mut account = account(&base, "069a79f444e94726a5befca90e38aaf5");
        refresh(&dir, &account).unwrap();
        account.skin = None;
        account.cape = None;
        refresh(&dir, &account).unwrap();
        let (skin_file, cape_file) = files(&dir, &account);
        assert!(!skin_file.exists() && !cape_file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_same_uuid_on_two_services_keeps_two_sets_of_pictures() {
        let microsoft = Account {
            uuid: "069a79f444e94726a5befca90e38aaf5".into(),
            name: "Notch".into(),
            skin: None,
            cape: None,
            provider: None,
        };
        let mut third = microsoft.clone();
        third.provider = Some("https://example.test/api".into());
        assert_ne!(key(&microsoft), key(&third));
    }
}
