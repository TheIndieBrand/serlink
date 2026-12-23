//! Letting an app or an AI get its own token: it asks for access, the person
//! presses "Permitir" in the browser, and only the app that asked receives it.
//!
//! The danger is a stranger sending their own link to someone else. When the
//! browser and the app are on different networks (or whoever approves asks for
//! it), the browser shows a code that has to be typed into the app.

use crate::api::{ApiError, ApiResult, new_token, require_web_session};
use crate::auth::Identity;
use crate::login;
use crate::{AppState, api};
use axum::{
    Extension, Json,
    extract::{Path as AxPath, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIFETIME: Duration = Duration::from_secs(600);
const INTERVAL: u64 = 3;
const MAX_PENDING: usize = 2000;
const MAX_PER_NETWORK: usize = 10;
const MAX_TRIES: u8 = 5;
/// No vowels (no words) and nothing that looks like something else.
const ALPHABET: &[u8] = b"BCDFGHJKLMNPQRSTVWXZ";

enum Answer {
    Waiting,
    Denied,
    Allowed {
        user_id: String,
        confirm: Option<String>,
        tries: u8,
    },
}

pub struct Request {
    device_hash: String,
    name: String,
    network: String,
    created: Instant,
    answer: Answer,
}

pub type Requests = HashMap<String, Request>;

fn fresh(requests: &mut Requests) {
    requests.retain(|_, r| r.created.elapsed() < LIFETIME);
}

fn random_bytes<const N: usize>() -> Result<[u8; N], ApiError> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(ApiError::internal)?;
    Ok(buf)
}

fn new_user_code() -> Result<String, ApiError> {
    let bytes: [u8; 8] = random_bytes()?;
    let letters: String = bytes
        .iter()
        .map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char)
        .collect();
    Ok(format!("{}-{}", &letters[..4], &letters[4..]))
}

fn new_confirm_code() -> Result<String, ApiError> {
    let n = u32::from_le_bytes(random_bytes()?);
    Ok(format!("{:06}", n % 1_000_000))
}

/// "abcdefgh" and "ABCD-EFGH" are the same code.
fn clean_code(raw: &str) -> Option<String> {
    let letters: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (raw.len() <= 12 && letters.len() == 8).then(|| format!("{}-{}", &letters[..4], &letters[4..]))
}

/// The name is chosen by whoever asks and shown to the person: plain text only.
pub fn clean_name(raw: &str) -> String {
    let name: String = raw
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| c.is_alphanumeric() || " -_.,()·'+/".contains(*c))
        .take(60)
        .collect();
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Same connection to the internet: the IPv4 address or the IPv6 /64. The proxy
/// sets X-Real-IP; without a proxy everything is this machine.
fn network(headers: &HeaderMap) -> String {
    let raw = headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    match raw.trim().parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.to_string(),
        Ok(std::net::IpAddr::V6(ip)) => match ip.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => format!("{:x?}", &ip.segments()[..4]),
        },
        Err(_) => "local".to_string(),
    }
}

fn gone() -> ApiError {
    ApiError::new(
        StatusCode::GONE,
        "esta petición ha caducado o ya se usó; pide otra",
    )
}

#[derive(Deserialize)]
pub struct StartBody {
    name: String,
}

/// An app asks for access. Public: it gives nothing until someone allows it.
pub async fn start(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<StartBody>,
) -> ApiResult {
    let name = clean_name(&body.name);
    if name.is_empty() {
        return Err(ApiError::bad_request(
            "di quién eres en name, p. ej. «Claude en el portátil»",
        ));
    }
    let network = network(&headers);
    let device: [u8; 32] = random_bytes()?;
    let device_code: String = device.iter().map(|b| format!("{b:02x}")).collect();
    let mut requests = state.connects.lock().unwrap_or_else(|e| e.into_inner());
    fresh(&mut requests);
    let mine = requests.values().filter(|r| r.network == network).count();
    if mine >= MAX_PER_NETWORK || requests.len() >= MAX_PENDING {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "demasiadas peticiones; espera unos minutos",
        ));
    }
    let mut code = new_user_code()?;
    while requests.contains_key(&code) {
        code = new_user_code()?;
    }
    requests.insert(
        code.clone(),
        Request {
            device_hash: login::sha256_hex(&device_code),
            name: name.clone(),
            network,
            created: Instant::now(),
            answer: Answer::Waiting,
        },
    );
    let base = api::public_base(&state, &headers);
    Ok(Json(json!({
        "device_code": device_code,
        "connect_url": format!("{base}/?connect={code}"),
        "user_code": code,
        "name": name,
        "expires_in": LIFETIME.as_secs(),
        "interval": INTERVAL,
    })))
}

/// What the person sees before deciding.
pub async fn show(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    headers: HeaderMap,
    AxPath(code): AxPath<String>,
) -> ApiResult {
    require_web_session(&identity)?;
    let code = clean_code(&code).ok_or_else(gone)?;
    let mut requests = state.connects.lock().unwrap_or_else(|e| e.into_inner());
    fresh(&mut requests);
    let request = requests.get(&code).ok_or_else(gone)?;
    if !matches!(request.answer, Answer::Waiting) {
        return Err(gone());
    }
    Ok(Json(json!({
        "user_code": code,
        "name": request.name,
        "same_network": request.network == network(&headers),
    })))
}

#[derive(Deserialize)]
pub struct AnswerBody {
    allow: bool,
    /// Ask for the confirmation code even on the same network.
    #[serde(default)]
    confirm: bool,
}

pub async fn answer(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    headers: HeaderMap,
    AxPath(code): AxPath<String>,
    Json(body): Json<AnswerBody>,
) -> ApiResult {
    require_web_session(&identity)?;
    let code = clean_code(&code).ok_or_else(gone)?;
    if body.allow {
        api::check_token_room(&state, &identity.user_id)?;
    }
    let mut requests = state.connects.lock().unwrap_or_else(|e| e.into_inner());
    fresh(&mut requests);
    let request = requests.get_mut(&code).ok_or_else(gone)?;
    if !matches!(request.answer, Answer::Waiting) {
        return Err(gone());
    }
    if !body.allow {
        request.answer = Answer::Denied;
        return Ok(Json(json!({ "ok": true, "allowed": false })));
    }
    let confirm = if body.confirm || request.network != network(&headers) {
        Some(new_confirm_code()?)
    } else {
        None
    };
    request.answer = Answer::Allowed {
        user_id: identity.user_id.clone(),
        confirm: confirm.clone(),
        tries: 0,
    };
    Ok(Json(json!({
        "ok": true,
        "allowed": true,
        "name": request.name,
        "confirm_code": confirm,
    })))
}

#[derive(Deserialize)]
pub struct ClaimBody {
    device_code: String,
    #[serde(default)]
    confirm_code: Option<String>,
}

/// The app polls here with its secret; the token is created and shown once.
pub async fn claim(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<ClaimBody>,
) -> Result<Response, ApiError> {
    let hash = login::sha256_hex(&body.device_code);
    let waiting =
        |status: &str| (StatusCode::ACCEPTED, Json(json!({ "status": status }))).into_response();
    // The status tells an app whether to stop or to ask for the code again.
    let refused = |status: &str, error: &str| {
        (
            StatusCode::FORBIDDEN,
            Json(json!({ "status": status, "error": error })),
        )
            .into_response()
    };
    let (user_id, name) = {
        let mut requests = state.connects.lock().unwrap_or_else(|e| e.into_inner());
        fresh(&mut requests);
        let code = requests
            .iter()
            .find(|(_, r)| r.device_hash == hash)
            .map(|(code, _)| code.clone())
            .ok_or_else(gone)?;
        let request = requests.get_mut(&code).ok_or_else(gone)?;
        let owner = match &mut request.answer {
            Answer::Waiting => return Ok(waiting("pending")),
            Answer::Denied => {
                requests.remove(&code);
                return Ok(refused("denied", "la persona no ha dado permiso"));
            }
            Answer::Allowed {
                user_id,
                confirm,
                tries,
            } => {
                if let Some(expected) = confirm {
                    let Some(given) = &body.confirm_code else {
                        return Ok(waiting("confirm"));
                    };
                    let given: String = given.chars().filter(char::is_ascii_digit).collect();
                    if given != *expected {
                        *tries += 1;
                        if *tries >= MAX_TRIES {
                            requests.remove(&code);
                            return Err(gone());
                        }
                        return Ok(refused(
                            "wrong_code",
                            "el código no coincide con el del navegador",
                        ));
                    }
                }
                user_id.clone()
            }
        };
        // Removed before creating the token: two requests cannot both get one.
        let request = requests.remove(&code).ok_or_else(gone)?;
        (owner, request.name)
    };
    let user = state
        .db
        .user(&user_id)
        .map_err(ApiError::internal)?
        .ok_or_else(gone)?;
    let (plain, row) = new_token(&state, &user_id, &name)?;
    let base = api::public_base(&state, &headers);
    Ok(Json(json!({
        "status": "ok",
        "token": plain,
        "id": row.id,
        "name": row.name,
        "account": { "id": user.id, "name": user.name },
        "mcp_url": format!("{base}/mcp"),
        "guide_url": format!("{base}/llms.txt"),
    }))
    .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(ip: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("x-real-ip", ip.parse().unwrap());
        headers
    }

    #[test]
    fn codes_and_names() {
        let code = new_user_code().unwrap();
        assert_eq!(clean_code(&code.to_lowercase()), Some(code.clone()));
        assert_eq!(clean_code(&code.replace('-', "")), Some(code));
        assert_eq!(clean_code("ABC"), None);
        assert_eq!(new_confirm_code().unwrap().len(), 6);
        assert_eq!(
            clean_name("  Claude\n<b>en</b> \u{202e}PC "),
            "Claude ben/b PC"
        );
        assert_eq!(clean_name("\u{202e}\n"), "");
    }

    #[test]
    fn networks() {
        assert_eq!(network(&from("1.2.3.4")), network(&from("::ffff:1.2.3.4")));
        assert_ne!(network(&from("1.2.3.4")), network(&from("1.2.3.5")));
        assert_eq!(
            network(&from("2001:db8:1:2::1")),
            network(&from("2001:db8:1:2:aaaa::9"))
        );
        assert_ne!(
            network(&from("2001:db8:1:2::1")),
            network(&from("2001:db8:1:3::1"))
        );
        assert_eq!(network(&HeaderMap::new()), "local");
    }
}
