//! authlib-injector: the Java agent that points Minecraft: Java Edition's authlib at a
//! third-party Yggdrasil service (LittleSkin, Ely.by, any authlib-injector server). The jar comes
//! from the project's official artifact service, checked against the SHA-256 it publishes, and is
//! kept beside the launcher's data so later launches need no network.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where the project publishes the newest build and its checksum.
const LATEST: &str = "https://authlib-injector.yushi.moe/artifact/latest.json";

fn agent(url: &str) -> ureq::Agent {
    crate::proxy::agent(
        ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(60))
            .user_agent(&format!("horizon-launcher/{}", crate::backend::VERSION)),
        url,
    )
    .build()
}

/// The jar's folder in the launcher's data, and its name there.
fn dir() -> PathBuf {
    crate::backend::data_dir().join("authlib-injector")
}
const JAR: &str = "authlib-injector.jar";
const SHA: &str = "authlib-injector.sha256";

/// The authlib-injector jar, downloading it once if it isn't here (or doesn't match its saved
/// checksum). The caller passes it to Java with [`agent_args`].
pub fn jar() -> Result<PathBuf, String> {
    let dir = dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(JAR);
    if let Some(path) = cached(&dir) {
        return Ok(path);
    }
    let (url, sha) = latest()?;
    let bytes = download(&url)?;
    let got = hex(&Sha256::digest(&bytes));
    if !got.eq_ignore_ascii_case(&sha) {
        return Err(format!(
            "The authlib-injector download doesn't match its checksum (got {got}, expected {sha})."
        ));
    }
    // Write beside the jar, then move both into place: a half-written jar never looks usable.
    let part = dir.join("authlib-injector.jar.part");
    std::fs::write(&part, &bytes).map_err(|e| format!("{}: {e}", part.display()))?;
    // Windows refuses to rename over an existing file: a cached jar that failed its checksum
    // still has to go.
    let _ = std::fs::remove_file(&path);
    std::fs::rename(&part, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    std::fs::write(dir.join(SHA), format!("{sha}\n")).map_err(|e| e.to_string())?;
    Ok(path)
}

/// The cached jar, when it is still the one its saved checksum names.
fn cached(dir: &Path) -> Option<PathBuf> {
    let path = dir.join(JAR);
    let saved = std::fs::read_to_string(dir.join(SHA)).ok()?;
    let saved = saved.trim();
    if saved.is_empty() || !path.is_file() {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    (hex(&Sha256::digest(&bytes)) == saved.to_ascii_lowercase()).then_some(path)
}

/// The newest build's download URL and SHA-256.
fn latest() -> Result<(String, String), String> {
    let response = agent(LATEST).get(LATEST).call().map_err(|e| match e {
        ureq::Error::Status(status, _) => {
            format!("Could not ask for authlib-injector (HTTP {status}).")
        }
        ureq::Error::Transport(_) => {
            "Could not reach authlib-injector's download service. Check your internet connection."
                .into()
        }
    })?;
    let v: Value = response
        .into_json()
        .map_err(|e| format!("Could not read authlib-injector's download information: {e}"))?;
    let url = v
        .get("download_url")
        .and_then(Value::as_str)
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .ok_or("authlib-injector's download service named no download.")?;
    let sha = v
        .pointer("/checksums/sha256")
        .and_then(Value::as_str)
        .filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or("authlib-injector's download service gave no SHA-256.")?;
    Ok((url.to_owned(), sha.to_owned()))
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    let response = agent(url).get(url).call().map_err(|e| match e {
        ureq::Error::Status(status, _) => {
            format!("Could not download authlib-injector (HTTP {status}).")
        }
        ureq::Error::Transport(_) => {
            "Could not reach authlib-injector's download service. Check your internet connection."
                .into()
        }
    })?;
    let mut body = Vec::new();
    response
        .into_reader()
        .read_to_end(&mut body)
        .map_err(|e| format!("Could not read authlib-injector: {e}"))?;
    Ok(body)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The JVM arguments that load authlib-injector for `service`: the agent itself, and its client
/// side (the same pair XMCL passes).
pub fn agent_args(jar: &Path, service: &str) -> Vec<String> {
    vec![
        format!("-javaagent:{}={service}", jar.display()),
        "-Dauthlibinjector.side=client".into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_arguments_name_the_jar_and_service() {
        let args = agent_args(
            Path::new("/data/authlib-injector.jar"),
            "https://littleskin.cn/api/yggdrasil",
        );
        assert_eq!(
            args,
            [
                "-javaagent:/data/authlib-injector.jar=https://littleskin.cn/api/yggdrasil",
                "-Dauthlibinjector.side=client"
            ]
        );
    }

    #[test]
    fn a_checksum_is_lowercase_hex() {
        assert_eq!(hex(&[0x00, 0xab, 0xff]), "00abff");
    }
}
