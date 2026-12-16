use anyhow::{Result, anyhow};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Cookie set by login.theindiebrand.es for `.theindiebrand.es`.
pub const LOGIN_COOKIE: &str = "session";

const POSITIVE_TTL: Duration = Duration::from_secs(60);
const NEGATIVE_TTL: Duration = Duration::from_secs(15);
const MAX_CACHE: usize = 4096;

#[derive(Clone, Debug)]
pub struct LoginUser {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
}

#[derive(Clone)]
struct CacheEntry {
    at: Instant,
    user: Option<LoginUser>,
}

/// Validates sessions against the shared login server. Nothing is stored except a
/// short-lived in-memory cache keyed by a hash of the cookie.
pub struct LoginClient {
    base: String,
    http: reqwest::Client,
    cache: Mutex<HashMap<String, CacheEntry>>,
}

impl LoginClient {
    pub fn new(base: &str) -> Result<Self> {
        let base = base.trim().trim_end_matches('/').to_string();
        if !(base.starts_with("https://") || base.starts_with("http://")) {
            return Err(anyhow!(
                "SERLINK_LOGIN_URL debe empezar por https:// (o http:// en local)"
            ));
        }
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(6))
            .connect_timeout(Duration::from_secs(4))
            .user_agent(format!("serlink/{}", crate::VERSION))
            .build()?;
        Ok(Self {
            base,
            http,
            cache: Mutex::new(HashMap::new()),
        })
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn login_url(&self) -> String {
        format!("{}/login", self.base)
    }

    pub fn logout_url(&self) -> String {
        format!("{}/logout", self.base)
    }

    /// `Ok(None)` means the login server rejected the cookie (401/403).
    /// `Err` means the login server could not be reached or answered unexpectedly:
    /// callers must fail closed (503), never treat it as anonymous success.
    pub async fn user_for_session(&self, session: &str) -> Result<Option<LoginUser>> {
        if !plausible_session(session) {
            return Ok(None);
        }
        let key = sha256_hex(session);
        if let Some(entry) = self.cache_get(&key) {
            return Ok(entry);
        }
        let user = self.fetch(session).await?;
        self.cache_put(key, user.clone());
        Ok(user)
    }

    async fn fetch(&self, session: &str) -> Result<Option<LoginUser>> {
        let response = self
            .http
            .get(format!("{}/me", self.base))
            .header(reqwest::header::COOKIE, format!("{LOGIN_COOKIE}={session}"))
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|error| anyhow!("login no disponible: {error}"))?;

        match response.status().as_u16() {
            200 => {
                let body: MeResponse = response
                    .json()
                    .await
                    .map_err(|error| anyhow!("respuesta inválida de /me: {error}"))?;
                let id = match body.id {
                    serde_json::Value::String(value) => value,
                    serde_json::Value::Number(value) => value.to_string(),
                    _ => return Err(anyhow!("respuesta inválida de /me: id vacío")),
                };
                if id.trim().is_empty() || !valid_user_id(&id) {
                    return Err(anyhow!("el login devolvió un id de usuario no válido"));
                }
                let name = body.name.trim();
                Ok(Some(LoginUser {
                    id,
                    name: if name.is_empty() {
                        "sin nombre".to_string()
                    } else {
                        name.to_string()
                    },
                    avatar: body.avatar_url.filter(|a| !a.trim().is_empty()),
                }))
            }
            401 | 403 => Ok(None),
            other => Err(anyhow!("el login respondió con estado {other}")),
        }
    }

    fn cache_get(&self, key: &str) -> Option<Option<LoginUser>> {
        let cache = self.cache.lock().ok()?;
        let entry = cache.get(key)?;
        let ttl = if entry.user.is_some() {
            POSITIVE_TTL
        } else {
            NEGATIVE_TTL
        };
        if entry.at.elapsed() <= ttl {
            Some(entry.user.clone())
        } else {
            None
        }
    }

    fn cache_put(&self, key: String, user: Option<LoginUser>) {
        let Ok(mut cache) = self.cache.lock() else {
            return;
        };
        if cache.len() >= MAX_CACHE {
            cache.retain(|_, entry| {
                let ttl = if entry.user.is_some() {
                    POSITIVE_TTL
                } else {
                    NEGATIVE_TTL
                };
                entry.at.elapsed() <= ttl
            });
            if cache.len() >= MAX_CACHE {
                cache.clear();
            }
        }
        cache.insert(
            key,
            CacheEntry {
                at: Instant::now(),
                user,
            },
        );
    }

    /// Drop a cached session (used by tests and future explicit logout support).
    #[allow(dead_code)]
    pub fn forget(&self, session: &str) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.remove(&sha256_hex(session));
        }
    }
}

#[derive(Deserialize)]
struct MeResponse {
    id: serde_json::Value,
    #[serde(default)]
    name: String,
    #[serde(default)]
    avatar_url: Option<String>,
}

pub fn sha256_hex(input: &str) -> String {
    sha256_bytes(input.as_bytes())
}

pub fn sha256_bytes(input: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Cheap sanity check before forwarding a cookie to the login server.
pub fn plausible_session(session: &str) -> bool {
    let len = session.len();
    (10..=4096).contains(&len)
        && session
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'=')
}

/// User ids become directory names, so keep them boring.
pub fn valid_user_id(id: &str) -> bool {
    let len = id.len();
    (1..=64).contains(&len)
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_stable() {
        assert_eq!(
            sha256_hex("hola"),
            "b221d9dbb083a7f33428d7c2a3c3198ae925614d70210e28716ccaa7cd4ddb79"
        );
        assert_ne!(sha256_hex("hola"), sha256_hex("hola "));
    }

    #[test]
    fn session_and_user_validation() {
        assert!(plausible_session("eyJhbGciOi.eyJzdWIiOiIxIn0.abc-_123"));
        assert!(!plausible_session("short"));
        assert!(!plausible_session("tiene espacios y barras/locas"));
        assert!(!plausible_session("salto\nlinea"));

        assert!(valid_user_id("123456789012345678"));
        assert!(valid_user_id("dev-1"));
        assert!(!valid_user_id("../../etc"));
        assert!(!valid_user_id(""));
        assert!(!valid_user_id(&"x".repeat(65)));
    }
}
