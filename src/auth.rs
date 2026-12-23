use crate::AppState;
use crate::login::{LOGIN_COOKIE, plausible_session, sha256_hex};
use axum::{
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn random_token() -> String {
    random_hex(32)
}

pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    if getrandom::fill(&mut buf).is_err() {
        // Extremely unlikely fallback; still better than nothing.
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        now().hash(&mut hasher);
        std::process::id().hash(&mut hasher);
        let seed = hasher.finish().to_le_bytes();
        for (i, byte) in buf.iter_mut().enumerate() {
            *byte = seed[i % seed.len()] ^ (i as u8).wrapping_mul(31);
        }
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Who is making the request. Inserted into request extensions by the middleware.
#[derive(Clone, Debug)]
pub struct Identity {
    pub user_id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub via: AuthVia,
    /// Set when the request used an API token (so the UI can mark it as "current").
    pub token_id: Option<String>,
    /// Brain or share the request is about (`?brain=`), `main` by default.
    pub brain: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthVia {
    Login,
    Token,
    /// Nobody signed in: only public shares can be read.
    Public,
}

impl Identity {
    pub fn anonymous(brain: String) -> Self {
        Self {
            user_id: String::new(),
            name: String::new(),
            avatar: None,
            via: AuthVia::Public,
            token_id: None,
            brain,
        }
    }

    /// Identity for `serlink mcp` on this machine: treated like an API token.
    pub fn local(user_id: &str) -> Self {
        Self {
            user_id: user_id.to_string(),
            name: String::new(),
            avatar: None,
            via: AuthVia::Token,
            token_id: None,
            brain: crate::spaces::MAIN.to_string(),
        }
    }

    pub fn is_anonymous(&self) -> bool {
        self.via == AuthVia::Public
    }

    pub fn is_token(&self) -> bool {
        self.via == AuthVia::Token
    }
}

pub fn header_token(headers: &HeaderMap) -> Option<String> {
    if let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        let value = value.trim();
        if let Some(token) = value
            .strip_prefix("Bearer ")
            .or_else(|| value.strip_prefix("bearer "))
        {
            return Some(token.trim().to_string());
        }
    }
    headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let cookies = headers.get(header::COOKIE)?.to_str().ok()?;
    for cookie in cookies.split(';') {
        let cookie = cookie.trim();
        if let Some((key, value)) = cookie.split_once('=')
            && key.trim() == name
        {
            return Some(value.trim().to_string());
        }
    }
    None
}

/// Read-only routes a visitor without an account may use on a public share.
fn public_read(path: &str) -> bool {
    matches!(
        path,
        "/api/list"
            | "/api/search"
            | "/api/tags"
            | "/api/tag"
            | "/api/graph"
            | "/api/stats"
            | "/api/recent"
            | "/api/space"
    ) || path.starts_with("/api/notes/")
        || path.starts_with("/api/files/")
}

pub fn query_token(uri: &axum::http::Uri) -> Option<String> {
    query_param(uri, "token")
}

pub fn query_param(uri: &axum::http::Uri, name: &str) -> Option<String> {
    uri.query()?.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        if key == name {
            Some(
                percent_encoding::percent_decode_str(value)
                    .decode_utf8_lossy()
                    .to_string(),
            )
        } else {
            None
        }
    })
}

async fn resolve(state: &Arc<AppState>, headers: &HeaderMap, uri: &axum::http::Uri) -> Resolved {
    // API tokens first: they are cheap and never touch the login server.
    let token = header_token(headers).or_else(|| {
        if uri.path() == "/mcp" {
            query_token(uri)
        } else {
            None
        }
    });
    if let Some(token) = token {
        let hash = sha256_hex(&token);
        if let Ok(Some((user, token_id))) = state.db.user_for_token(&hash) {
            let _ = state.db.touch_token(&hash, now() as i64);
            return Resolved {
                identity: Some(Identity {
                    user_id: user.id,
                    name: user.name,
                    avatar: user.avatar,
                    via: AuthVia::Token,
                    token_id: Some(token_id),
                    brain: String::new(),
                }),
                login_down: false,
            };
        }
    }

    if let Some(session) = cookie_value(headers, LOGIN_COOKIE)
        && plausible_session(&session)
    {
        match state.login.user_for_session(&session).await {
            Ok(Some(user)) => {
                let _ = state.db.upsert_user(
                    &user.id,
                    &user.name,
                    user.avatar.as_deref(),
                    now() as i64,
                );
                return Resolved {
                    identity: Some(Identity {
                        user_id: user.id,
                        name: user.name,
                        avatar: user.avatar,
                        via: AuthVia::Login,
                        token_id: None,
                        brain: String::new(),
                    }),
                    login_down: false,
                };
            }
            Ok(None) => {}
            Err(error) => {
                tracing::warn!("login no disponible: {error}");
                return Resolved {
                    identity: None,
                    login_down: true,
                };
            }
        }
    }

    Resolved {
        identity: None,
        login_down: false,
    }
}

struct Resolved {
    identity: Option<Identity>,
    login_down: bool,
}

pub async fn require_auth(
    State(state): State<Arc<AppState>>,
    mut request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();
    let api = path.starts_with("/api/");
    // An app that has no token yet asks for one here (see connect.rs).
    let connecting = path == "/api/connect" || path == "/api/connect/token";
    let gated = path == "/mcp" || (api && path != "/api/me" && !connecting);
    let needs_identity = gated || path == "/api/me";
    if !needs_identity {
        return next.run(request).await;
    }

    let brain =
        query_param(request.uri(), "brain").unwrap_or_else(|| crate::spaces::MAIN.to_string());
    let resolved = resolve(&state, request.headers(), request.uri()).await;
    if let Some(mut identity) = resolved.identity {
        identity.brain = brain;
        request.extensions_mut().insert(identity);
        return next.run(request).await;
    }
    // Public shares can be read without an account.
    if brain.starts_with('s') && request.method() == axum::http::Method::GET && public_read(&path) {
        request.extensions_mut().insert(Identity::anonymous(brain));
        return next.run(request).await;
    }
    if resolved.login_down {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(json!({
                "error": "el servicio de login no responde; inténtalo en un momento",
                "login_unavailable": true,
                "login_url": state.login.login_url(),
            })),
        )
            .into_response();
    }
    if !gated {
        // /api/me can answer 401 itself with the login URL.
        return next.run(request).await;
    }
    (
        StatusCode::UNAUTHORIZED,
        axum::Json(json!({
            "error": "no autenticado",
            "auth_required": true,
            "login_url": state.login.login_url(),
            "logout_url": state.login.logout_url(),
        })),
    )
        .into_response()
}
