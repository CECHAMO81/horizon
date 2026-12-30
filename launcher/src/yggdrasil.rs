//! Third-party accounts: Yggdrasil, the API authlib-injector servers speak, and the metadata
//! they publish (docs/third-party-accounts.md). A service is one base URL; its metadata names it
//! and lists the domains its skins come from, and its authserver signs players in, refreshes
//! tokens and gives profiles. Tokens and the `textures` property go to the keychain with the
//! Microsoft ones; the game gets what it needs in its session file.
use serde_json::{json, Value};
use std::time::Duration;

/// LittleSkin's API, and Ely.by's authlib-injector endpoint.
pub const LITTLESKIN: &str = horizon_addresses::LITTLESKIN;
pub const ELYBY: &str = horizon_addresses::ELYBY;

/// What a service says about itself: its name, where players register, and the domains its
/// texture URLs may use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    pub name: String,
    pub register: Option<String>,
    pub skin_domains: Vec<String>,
}

/// A profile's `textures` property, kept exactly as the service signed it: the game decodes it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TexturesProperty {
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

/// A game profile and its skin and cape, as the service gives them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// Without dashes, lower case.
    pub uuid: String,
    pub name: String,
    pub textures: Option<TexturesProperty>,
}

/// A successful sign-in or refresh.
#[derive(Clone, Debug)]
pub struct Tokens {
    pub access_token: String,
    pub client_token: String,
    /// The selected profile, when the answer names one (it may have no textures yet).
    pub profile: Option<Profile>,
}

/// A whole third-party sign-in.
#[derive(Debug)]
pub struct Login {
    pub access_token: String,
    pub client_token: String,
    pub profile: Profile,
    pub skin_domains: Vec<String>,
}

/// The account's access token was refused: sign in again.
pub const SIGN_IN_AGAIN: &str = "Your third-party sign-in expired. Sign in again.";

/// Why a profile request failed.
#[derive(Debug)]
pub enum ProfileError {
    /// The access token was refused (401/403): it may need a refresh.
    Unauthorized,
    /// No answer, or a server error.
    Unavailable(String),
}

fn agent(url: &str) -> ureq::Agent {
    crate::proxy::agent(
        ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(20))
            .user_agent(&format!("horizon-launcher/{}", crate::backend::VERSION)),
        url,
    )
    .build()
}

/// One GET of JSON; `None` when the body isn't JSON.
fn get(url: &str) -> Result<(u16, Value), String> {
    let response = match agent(url).get(url).set("Accept", "application/json").call() {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(ureq::Error::Transport(_)) => {
            return Err("Could not reach the service. Check your internet connection.".into())
        }
    };
    let status = response.status();
    let text = response.into_string().unwrap_or_default();
    Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
}

fn post(url: &str, body: &Value) -> Result<(u16, Value), String> {
    let response = match agent(url)
        .post(url)
        .set("Accept", "application/json")
        .send_json(body.clone())
    {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(ureq::Error::Transport(_)) => {
            return Err("Could not reach the service. Check your internet connection.".into())
        }
    };
    let status = response.status();
    let text = response.into_string().unwrap_or_default();
    Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
}

fn str_field(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// The host of a service URL.
fn host(url: &str) -> &str {
    url.split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split('/')
        .next()
        .unwrap_or(url)
}

/// The domains a service's textures may come from. A service that publishes no `skinDomains`
/// (or no metadata at all) still serves its own pictures: its host is the fallback.
pub fn skin_domains(service: &str, declared: Vec<String>) -> Vec<String> {
    if declared.is_empty() {
        vec![host(service).to_owned()]
    } else {
        declared
    }
}

/// A service as the launcher names it.
pub fn service_label(url: &str) -> String {
    let url = url.trim_end_matches('/');
    if url.eq_ignore_ascii_case(LITTLESKIN) {
        "LittleSkin".into()
    } else if url.eq_ignore_ascii_case(ELYBY)
        || horizon_addresses::ELYBY_SITE
            .iter()
            .any(|site| url.eq_ignore_ascii_case(site))
    {
        "Ely.by".into()
    } else {
        host(url).to_owned()
    }
}

/// `littleskin`, `ely.by`, or a URL, as the service's base URL. Bare hosts get `https://`.
pub fn normalize_service(input: &str) -> Result<String, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Enter a third-party service: littleskin, ely.by, or its URL.".into());
    }
    let url = match input.to_ascii_lowercase().as_str() {
        "littleskin" | "little_skin" => LITTLESKIN.to_owned(),
        "ely" | "ely.by" | "elyby" => ELYBY.to_owned(),
        _ if input.contains("://") => input.to_owned(),
        _ => format!("https://{input}"),
    };
    let url = match url.trim_end_matches('/').to_ascii_lowercase().as_str() {
        // The websites, not their API roots: the form and the docs name these.
        site if horizon_addresses::LITTLESKIN_SITE
            .iter()
            .any(|known| site.eq_ignore_ascii_case(known)) =>
        {
            LITTLESKIN.to_owned()
        }
        site if horizon_addresses::ELYBY_SITE
            .iter()
            .any(|known| site.eq_ignore_ascii_case(known)) =>
        {
            ELYBY.to_owned()
        }
        _ => url,
    };
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err("The service URL needs http:// or https://.".into());
    };
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return Err("The service URL needs http:// or https://.".into());
    }
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.is_empty()
        || authority.contains('@')
        || url.contains('?')
        || url.contains('#')
        || url.contains(char::is_whitespace)
    {
        return Err("That isn't a service URL.".into());
    }
    Ok(url.trim_end_matches('/').to_owned())
}

/// A keychain-safe id for a service (the account key carries it, so two services may know the
/// same UUID).
pub fn key(url: &str) -> String {
    use sha1::{Digest, Sha1};
    let digest = Sha1::digest(url.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The service's metadata document (`GET <base>`).
pub fn metadata(base: &str) -> Result<Metadata, String> {
    let base = base.trim_end_matches('/');
    let (status, v) = get(base)?;
    if status != 200 {
        return Err(format!(
            "{} did not answer with a service description (HTTP {status}).",
            service_label(base)
        ));
    }
    let meta = v.get("meta");
    let skin_domains = v
        .get("skinDomains")
        .and_then(Value::as_array)
        .map(|domains| {
            domains
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|d| {
                    !d.is_empty()
                        && d.chars().all(|c| {
                            c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '*')
                        })
                })
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Ok(Metadata {
        name: meta
            .and_then(|m| str_field(m, "serverName"))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| service_label(base)),
        register: meta
            .and_then(|m| m.pointer("/links/register"))
            .and_then(Value::as_str)
            .filter(|r| !r.is_empty())
            .map(str::to_owned),
        skin_domains,
    })
}

/// The service's message for the player, from an error body.
fn refused(v: &Value, status: u16) -> String {
    match str_field(v, "errorMessage").as_deref() {
        Some(message)
            if message.contains("Invalid credentials")
                || message.contains("Invalid credential information") =>
        {
            "Invalid username or password.".into()
        }
        Some(message) if !message.is_empty() => message.to_owned(),
        _ if status == 429 => {
            "Too many sign-ins in a short time. Wait a minute and try again.".into()
        }
        _ if status == 401 || status == 403 => {
            "Invalid username or password, or the service refused the sign-in.".into()
        }
        _ => format!("The service refused the sign-in (HTTP {status})."),
    }
}

fn profile_from(v: &Value) -> Option<Profile> {
    let uuid = str_field(v, "id")
        .or_else(|| str_field(v, "uuid"))?
        .replace('-', "")
        .to_lowercase();
    if uuid.len() != 32 || !uuid.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let name = str_field(v, "name")?;
    let textures = v
        .get("properties")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|p| p.get("name").and_then(Value::as_str) == Some("textures"))
        .and_then(|p| {
            Some(TexturesProperty {
                value: str_field(p, "value")?,
                signature: str_field(p, "signature"),
            })
        });
    Some(Profile {
        uuid,
        name,
        textures,
    })
}

fn tokens(status: u16, v: &Value) -> Result<Tokens, String> {
    let Some(access_token) = str_field(v, "accessToken").filter(|_| status == 200) else {
        return Err(refused(v, status));
    };
    let client_token = str_field(v, "clientToken").unwrap_or_default();
    let profile = v.get("selectedProfile").and_then(profile_from).or_else(|| {
        v.get("availableProfiles")
            .and_then(Value::as_array)
            .and_then(|p| p.first())
            .and_then(profile_from)
    });
    Ok(Tokens {
        access_token,
        client_token,
        profile,
    })
}

/// `POST /authserver/authenticate`.
pub fn authenticate(
    base: &str,
    username: &str,
    password: &str,
    client_token: &str,
) -> Result<Tokens, String> {
    let (status, v) = post(
        &format!("{}/authserver/authenticate", base.trim_end_matches('/')),
        &json!({
            "agent": { "name": "Minecraft", "version": 1 },
            "username": username,
            "password": password,
            "clientToken": client_token,
            "requestUser": false,
        }),
    )?;
    tokens(status, &v)
}

/// `POST /authserver/refresh`: a new access token from an old one.
pub fn refresh(base: &str, access_token: &str, client_token: &str) -> Result<Tokens, String> {
    let (status, v) = post(
        &format!("{}/authserver/refresh", base.trim_end_matches('/')),
        &json!({
            "accessToken": access_token,
            "clientToken": client_token,
            "requestUser": false,
        }),
    )?;
    if status == 401 || status == 403 {
        return Err(SIGN_IN_AGAIN.into());
    }
    tokens(status, &v).map_err(|_| SIGN_IN_AGAIN.to_owned())
}

/// `POST /authserver/validate`: whether the access token is still good.
pub fn validate(base: &str, access_token: &str, client_token: &str) -> Result<bool, String> {
    let (status, v) = post(
        &format!("{}/authserver/validate", base.trim_end_matches('/')),
        &json!({ "accessToken": access_token, "clientToken": client_token }),
    )?;
    match status {
        200..=204 => Ok(true),
        401 | 403 => Ok(false),
        _ => Err(refused(&v, status)),
    }
}

/// `GET /sessionserver/session/minecraft/profile/{uuid}`.
pub fn fetch_profile(base: &str, uuid: &str) -> Result<Option<Profile>, ProfileError> {
    let uuid = uuid.replace('-', "").to_lowercase();
    // `unsigned=false` asks for the signed `textures` property: a service may leave it out
    // otherwise, and a game only trusts a signature from a service it knows.
    let url = format!(
        "{}/sessionserver/session/minecraft/profile/{uuid}?unsigned=false",
        base.trim_end_matches('/')
    );
    let (status, v) = get(&url).map_err(ProfileError::Unavailable)?;
    match status {
        200 => profile_from(&v)
            .map(Some)
            .ok_or_else(|| ProfileError::Unavailable("Could not read the profile.".into())),
        204 | 404 => Ok(None),
        401 | 403 => Err(ProfileError::Unauthorized),
        _ => Err(ProfileError::Unavailable(format!(
            "Could not read the profile (HTTP {status})."
        ))),
    }
}

/// `POST /sessionserver/session/minecraft/join`: tell the service that `selected_profile` is
/// joining an online-mode server with `server_id`, as authlib-injector does for Java Edition.
pub fn join(
    base: &str,
    access_token: &str,
    selected_profile: &str,
    server_id: &str,
) -> Result<(), String> {
    let (status, v) = post(
        &format!(
            "{}/sessionserver/session/minecraft/join",
            base.trim_end_matches('/')
        ),
        &json!({
            "accessToken": access_token,
            "selectedProfile": selected_profile,
            "serverId": server_id,
        }),
    )?;
    match status {
        200..=204 => Ok(()),
        401 | 403 => Err(SIGN_IN_AGAIN.into()),
        _ => Err(refused(&v, status)),
    }
}

/// The skin and cape a textures property names: the skin's URL and model, and the cape's URL.
pub fn look(textures: Option<&TexturesProperty>) -> (Option<(String, String)>, Option<String>) {
    let Some(decoded) = textures.and_then(|t| decode(&t.value)) else {
        return (None, None);
    };
    let texture = |kind: &str| {
        decoded
            .pointer(&format!("/textures/{kind}/url"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let skin = texture("SKIN").map(|url| {
        let model = decoded
            .pointer("/textures/SKIN/metadata/model")
            .and_then(Value::as_str)
            .unwrap_or("classic")
            .to_ascii_lowercase();
        (url, model)
    });
    (skin, texture("CAPE"))
}

fn decode(value: &str) -> Option<Value> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(value)
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// A new client token: 32 hex digits.
fn client_token() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A whole sign-in: metadata (its name and skin domains, when it answers), authenticate, then the
/// profile's textures. The profile's name is the service's.
pub fn sign_in(base: &str, username: &str, password: &str) -> Result<Login, String> {
    let base = normalize_service(base)?;
    // Not every Yggdrasil server publishes authlib-injector's metadata; sign-in still works.
    let meta = metadata(&base).unwrap_or_default();
    let client_token = client_token()?;
    let mut tokens = authenticate(&base, username, password, &client_token)?;
    let mut profile = tokens
        .profile
        .take()
        .ok_or("This account has no Minecraft profile on that service.")?;
    if profile.textures.is_none() {
        if let Ok(Some(full)) = fetch_profile(&base, &profile.uuid) {
            profile = full;
        }
    }
    Ok(Login {
        access_token: tokens.access_token,
        client_token: if tokens.client_token.is_empty() {
            client_token
        } else {
            tokens.client_token
        },
        profile,
        skin_domains: skin_domains(&base, meta.skin_domains),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const UUID: &str = "069a79f444e94726a5befca90e38aaf5";
    const TEXTURES: &str = "eyJ0aW1lc3RhbXAiOjEsInRleHR1cmVzIjp7IlNLSU4iOnsidXJsIjoiaHR0cHM6Ly9za2lucy5leGFtcGxlLnRlc3Qvc2tpbi9hYmMiLCJtZXRhZGF0YSI6eyJtb2RlbCI6InNsaW0ifX0sIkNBUEUiOnsidXJsIjoiaHR0cHM6Ly9za2lucy5leGFtcGxlLnRlc3QvY2FwZS9kZWYifX19";

    #[derive(Default)]
    struct Mock {
        log: Vec<(String, String, String)>,
        /// The `Accept` header of every request, in order.
        accepts: Vec<String>,
        metadata: bool,
        /// Metadata without `skinDomains`: the service host is the fallback.
        no_domains: bool,
        /// The profile names its textures only for `unsigned=false`.
        signed_only: bool,
        invalid: bool,
        join_refused: bool,
    }

    fn route(mock: &mut Mock, method: &str, path: &str, body: &str) -> (u16, Value) {
        let route = path.split('?').next().unwrap_or(path);
        match (method, route) {
            ("GET", "/") if mock.metadata => (
                200,
                if mock.no_domains {
                    json!({
                        "meta": {"serverName": "Example", "links": {"register": "https://example.test/register"}},
                    })
                } else {
                    json!({
                        "meta": {"serverName": "Example", "links": {"register": "https://example.test/register"}},
                        "skinDomains": ["skins.example.test", ".example.test"],
                    })
                },
            ),
            ("POST", "/authserver/authenticate") => {
                let v: Value = serde_json::from_str(body).unwrap();
                if mock.invalid {
                    return (
                        403,
                        json!({"error": "ForbiddenOperationException", "errorMessage": "Invalid credentials. Invalid username or password."}),
                    );
                }
                assert_eq!(v["username"], "player@example.test");
                assert_eq!(v["agent"]["name"], "Minecraft");
                assert!(!v["clientToken"].as_str().unwrap().is_empty());
                (
                    200,
                    json!({
                        "accessToken": "access-1",
                        "clientToken": v["clientToken"],
                        "selectedProfile": {"id": UUID, "name": "Player"},
                        "availableProfiles": [{"id": UUID, "name": "Player"}],
                    }),
                )
            }
            ("GET", p) if p == format!("/sessionserver/session/minecraft/profile/{UUID}") => {
                let signed = !mock.signed_only || path.contains("unsigned=false");
                (
                    200,
                    if signed {
                        json!({
                            "id": UUID, "name": "Player",
                            "properties": [{"name": "textures", "value": TEXTURES, "signature": "sig"}],
                        })
                    } else {
                        json!({"id": UUID, "name": "Player"})
                    },
                )
            }
            ("POST", "/authserver/refresh") => {
                let v: Value = serde_json::from_str(body).unwrap();
                assert_eq!(v["accessToken"], "access-1");
                (
                    200,
                    json!({
                        "accessToken": "access-2",
                        "clientToken": v["clientToken"],
                        "selectedProfile": {"id": UUID, "name": "Player"},
                    }),
                )
            }
            ("POST", "/authserver/validate") => (204, Value::Null),
            ("POST", "/sessionserver/session/minecraft/join") if !mock.join_refused => {
                (204, Value::Null)
            }
            ("POST", "/sessionserver/session/minecraft/join") => {
                (403, json!({"error": "ForbiddenOperationException"}))
            }
            _ => (404, json!({"error": "NotFound"})),
        }
    }

    fn serve(mock: Arc<Mutex<Mock>>) -> String {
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
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or("").to_owned();
                let path = parts.next().unwrap_or("").to_owned();
                let mut length = 0;
                let mut accept = String::new();
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    let header = header.trim_end();
                    if header.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = header.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            length = v.trim().parse().unwrap();
                        }
                        if k.eq_ignore_ascii_case("accept") {
                            accept = v.trim().to_owned();
                        }
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let body = String::from_utf8(body).unwrap();
                let (status, value) = {
                    let mut m = mock.lock().unwrap();
                    m.accepts.push(accept);
                    if (method.as_str(), path.as_str()) != ("GET", "/") {
                        m.log.push((method.clone(), path.clone(), body.clone()));
                    }
                    route(&mut m, &method, &path, &body)
                };
                let text = value.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                    text.len()
                );
            }
        });
        base
    }

    fn mock(f: impl FnOnce(&mut Mock)) -> (Arc<Mutex<Mock>>, String) {
        let mut m = Mock::default();
        f(&mut m);
        let m = Arc::new(Mutex::new(m));
        let base = serve(m.clone());
        (m, base)
    }

    #[test]
    fn services_have_names_and_urls() {
        assert_eq!(normalize_service("littleskin").unwrap(), LITTLESKIN);
        assert_eq!(normalize_service("Ely.by").unwrap(), ELYBY);
        assert_eq!(
            normalize_service("skin.example.test/api/yggdrasil").unwrap(),
            "https://skin.example.test/api/yggdrasil"
        );
        assert_eq!(normalize_service(LITTLESKIN).unwrap().as_str(), LITTLESKIN);
        assert!(normalize_service("ftp://example.test").is_err());
        assert!(normalize_service("https://user@example.test").is_err());
        assert_eq!(service_label(&format!("{LITTLESKIN}/")), "LittleSkin");
        assert_eq!(service_label(ELYBY), "Ely.by");
        assert_eq!(
            service_label("https://skin.example.test/x"),
            "skin.example.test"
        );
        assert_ne!(key(LITTLESKIN), key(ELYBY));
    }

    #[test]
    fn metadata_names_the_service_and_its_skin_domains() {
        let (_, base) = mock(|m| m.metadata = true);
        let meta = metadata(&base).unwrap();
        assert_eq!(meta.name, "Example");
        assert_eq!(
            meta.register.as_deref(),
            Some("https://example.test/register")
        );
        assert_eq!(meta.skin_domains, ["skins.example.test", ".example.test"]);
    }

    #[test]
    fn signing_in_authenticates_and_reads_the_skin() {
        let (m, base) = mock(|m| m.metadata = true);
        let login = sign_in(&base, "player@example.test", "secret").unwrap();
        assert_eq!(
            (login.profile.uuid.as_str(), login.profile.name.as_str()),
            (UUID, "Player")
        );
        assert_eq!(
            login
                .profile
                .textures
                .as_ref()
                .unwrap()
                .signature
                .as_deref(),
            Some("sig")
        );
        assert_eq!(login.skin_domains, ["skins.example.test", ".example.test"]);
        let (skin, cape) = look(login.profile.textures.as_ref());
        assert_eq!(
            skin,
            Some(("https://skins.example.test/skin/abc".into(), "slim".into()))
        );
        assert_eq!(cape.as_deref(), Some("https://skins.example.test/cape/def"));
        let mock = m.lock().unwrap();
        let paths: Vec<String> = mock.log.iter().map(|(_, p, _)| p.clone()).collect();
        assert_eq!(
            paths,
            vec![
                "/authserver/authenticate".to_string(),
                format!("/sessionserver/session/minecraft/profile/{UUID}?unsigned=false")
            ]
        );
        // The service only names the textures (and their signature) for this request.
        assert!(mock.accepts.iter().all(|a| a == "application/json"));
    }

    #[test]
    fn textures_come_signed_when_the_service_only_signs_them() {
        let (m, base) = mock(|m| {
            m.metadata = true;
            m.signed_only = true;
        });
        let login = sign_in(&base, "player@example.test", "secret").unwrap();
        let textures = login.profile.textures.expect("the signed property");
        assert_eq!(textures.value, TEXTURES);
        assert_eq!(textures.signature.as_deref(), Some("sig"));
        let (skin, cape) = look(Some(&textures));
        assert_eq!(skin.as_ref().map(|(_, model)| model.as_str()), Some("slim"));
        assert!(cape.is_some());
        let paths: Vec<String> = m
            .lock()
            .unwrap()
            .log
            .iter()
            .map(|(_, p, _)| p.clone())
            .collect();
        assert!(paths.iter().any(|p| p.ends_with("?unsigned=false")));
    }

    #[test]
    fn a_service_without_skin_domains_uses_its_own_host() {
        let (_, base) = mock(|m| {
            m.metadata = true;
            m.no_domains = true;
        });
        let login = sign_in(&base, "player@example.test", "secret").unwrap();
        assert_eq!(
            login.skin_domains,
            [base.trim_start_matches("http://").to_string()]
        );
        assert_eq!(
            skin_domains("https://example.test/api", vec![]),
            ["example.test"]
        );
        assert_eq!(
            skin_domains("https://example.test/api", vec![".example.test".into()]),
            [".example.test"]
        );
    }

    #[test]
    fn a_refused_password_is_a_message() {
        let (_, base) = mock(|m| m.invalid = true);
        assert_eq!(
            sign_in(&base, "player@example.test", "wrong").unwrap_err(),
            "Invalid username or password."
        );
    }

    #[test]
    fn a_server_join_goes_to_the_services_session_server() {
        let (m, base) = mock(|_| {});
        join(&base, "access-2", UUID, "server-hash").unwrap();
        let logged = m.lock().unwrap();
        assert_eq!(logged.log.len(), 1);
        assert_eq!(logged.log[0].0, "POST");
        assert_eq!(logged.log[0].1, "/sessionserver/session/minecraft/join");
        let body: Value = serde_json::from_str(&logged.log[0].2).unwrap();
        assert_eq!(
            body,
            json!({"accessToken": "access-2", "selectedProfile": UUID, "serverId": "server-hash"})
        );
        drop(logged);
        let (_, refused) = mock(|m| m.join_refused = true);
        assert_eq!(
            join(&refused, "access-2", UUID, "server-hash").unwrap_err(),
            SIGN_IN_AGAIN
        );
    }

    #[test]
    fn refreshes_and_validates() {
        let (_, base) = mock(|_| {});
        let tokens = refresh(&base, "access-1", "client").unwrap();
        assert_eq!(
            (tokens.access_token.as_str(), tokens.client_token.as_str()),
            ("access-2", "client")
        );
        assert_eq!(tokens.profile.unwrap().name, "Player");
        assert!(validate(&base, "access-1", "client").unwrap());
        let profile = fetch_profile(&base, UUID).unwrap().unwrap();
        assert_eq!(profile.textures.unwrap().value, TEXTURES);
    }

    #[test]
    fn services_are_normalized_and_named() {
        assert_eq!(normalize_service("littleskin").unwrap(), LITTLESKIN);
        assert_eq!(normalize_service("LittleSkin").unwrap(), LITTLESKIN);
        assert_eq!(normalize_service("ely.by").unwrap(), ELYBY);
        assert_eq!(normalize_service("https://ely.by").unwrap(), ELYBY);
        assert_eq!(
            normalize_service("https://littleskin.cn/").unwrap(),
            LITTLESKIN
        );
        assert_eq!(
            normalize_service("example.test/yggdrasil").unwrap(),
            "https://example.test/yggdrasil"
        );
        assert_eq!(
            normalize_service("http://127.0.0.1:8080/api").unwrap(),
            "http://127.0.0.1:8080/api"
        );
        assert!(normalize_service("ftp://example.test").is_err());
        assert!(normalize_service("https://user@example.test").is_err());
        assert!(normalize_service("https://example.test/api?x=1").is_err());
        assert!(normalize_service("https://example.test/api#frag").is_err());
        assert_eq!(service_label(LITTLESKIN), "LittleSkin");
        assert_eq!(service_label(ELYBY), "Ely.by");
        assert_eq!(service_label("https://example.test/api"), "example.test");
    }

    #[test]
    fn no_network_is_a_message() {
        let base = "http://127.0.0.1:9";
        assert!(sign_in(base, "player", "secret")
            .unwrap_err()
            .contains("Could not reach"));
        assert!(matches!(
            fetch_profile(base, UUID),
            Err(ProfileError::Unavailable(e)) if e.contains("Could not reach")
        ));
    }
}
