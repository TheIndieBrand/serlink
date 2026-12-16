use crate::auth::{self, Identity};
use crate::index::Index;
use crate::login;
use crate::markdown;
use crate::{AppState, VERSION};
use axum::{
    Extension, Json,
    body::Body,
    extract::{Path as AxPath, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use include_dir::{Dir, include_dir};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path as FsPath;
use std::sync::Arc;

static WEB: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/web");

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    pub fn bad_request(message: impl std::fmt::Display) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message.to_string())
    }

    pub fn not_found(message: impl std::fmt::Display) -> Self {
        Self::new(StatusCode::NOT_FOUND, message.to_string())
    }

    pub fn conflict(message: impl std::fmt::Display) -> Self {
        Self::new(StatusCode::CONFLICT, message.to_string())
    }

    pub fn internal(error: impl std::fmt::Display) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, error.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({ "error": self.message, "status": self.status.as_u16() })),
        )
            .into_response()
    }
}

type ApiResult = Result<Json<Value>, ApiError>;

fn brain(state: &AppState, identity: &Identity) -> Result<Arc<Index>, ApiError> {
    state.brain(&identity.user_id).map_err(ApiError::internal)
}

/// Creating or revoking tokens requires a real browser session, so a leaked
/// API token cannot mint replacements for itself.
fn require_web_session(identity: &Identity) -> Result<(), ApiError> {
    if identity.is_token() {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "gestiona los tokens desde la web, no con un token de API",
        ));
    }
    Ok(())
}

fn note_json(index: &Index, rel: &str) -> Result<Value, ApiError> {
    let note = index
        .get(rel)
        .ok_or_else(|| ApiError::not_found(format!("no existe la nota {rel}")))?;
    let html = index.render(&note.path, &note.content);
    let backlinks = index.backlinks(&note.path);
    Ok(json!({
        "note": {
            "path": note.path,
            "stem": note.stem,
            "title": note.title,
            "tags": note.tags,
            "aliases": note.aliases,
            "mtime": note.mtime,
            "size": note.size,
            "content": note.content,
        },
        "html": html,
        "backlinks": backlinks,
        "links": note.resolved,
    }))
}

fn refresh_next(index: &Index, rel: &str) {
    index.refresh_note(rel);
}

pub async fn me(
    State(state): State<Arc<AppState>>,
    identity: Option<Extension<Identity>>,
) -> Response {
    let base = json!({
        "version": VERSION,
        "name": state.cfg.site_name,
        "login_url": state.login.login_url(),
        "logout_url": state.login.logout_url(),
    });
    let Some(Extension(identity)) = identity else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "authenticated": false,
                "auth_required": true,
                "version": VERSION,
                "name": state.cfg.site_name,
                "login_url": state.login.login_url(),
                "logout_url": state.login.logout_url(),
            })),
        )
            .into_response();
    };
    let mut body = base;
    body["authenticated"] = json!(true);
    body["user"] = json!({
        "id": identity.user_id,
        "name": identity.name,
        "avatar_url": identity.avatar,
    });
    body["via"] = json!(if identity.is_token() {
        "token"
    } else {
        "login"
    });
    body["token_id"] = json!(identity.token_id);
    Json(body).into_response()
}

pub async fn logout(State(state): State<Arc<AppState>>) -> Response {
    Json(json!({
        "ok": true,
        "logout_url": state.login.logout_url(),
    }))
    .into_response()
}

/// Public plain-text guide for agents. No authentication and no secrets.
pub async fn agent_txt(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let base = public_base(&state, &headers);
    let body = crate::guide::render(&base, &state.login.login_url());
    let mut response = Response::new(Body::from(body));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

fn public_base(state: &AppState, headers: &HeaderMap) -> String {
    if let Some(base) = &state.cfg.public_url {
        return base.clone();
    }
    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| *value == "http" || *value == "https")
        .unwrap_or("http");
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| valid_host(value))
        .unwrap_or("127.0.0.1:8787");
    format!("{scheme}://{host}")
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 255
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'))
}

#[derive(Deserialize)]
pub struct TokenBody {
    #[serde(default)]
    name: Option<String>,
}

pub async fn tokens_list(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
) -> ApiResult {
    let tokens = state
        .db
        .list_tokens(&identity.user_id)
        .map_err(ApiError::internal)?;
    Ok(Json(json!({
        "tokens": tokens,
        "current": identity.token_id,
        "limit": 1,
    })))
}

pub async fn tokens_create(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Json(body): Json<TokenBody>,
) -> ApiResult {
    require_web_session(&identity)?;
    let count = state
        .db
        .count_tokens(&identity.user_id)
        .map_err(ApiError::internal)?;
    if count >= 1 {
        return Err(ApiError::conflict(
            "ya tienes un token activo; bórralo antes de crear otro",
        ));
    }
    let name = body
        .name
        .unwrap_or_default()
        .trim()
        .chars()
        .take(60)
        .collect::<String>();
    let name = if name.is_empty() {
        "token".to_string()
    } else {
        name
    };
    let plain = format!("slk_{}", auth::random_token());
    let hash = login::sha256_hex(&plain);
    let prefix: String = plain.chars().take(12).collect();
    let id = auth::random_hex(8);
    let row = state
        .db
        .create_token(
            &id,
            &identity.user_id,
            &name,
            &hash,
            &prefix,
            auth::now() as i64,
        )
        .map_err(ApiError::internal)?;
    Ok(Json(json!({
        "token": plain,
        "id": row.id,
        "name": row.name,
        "prefix": row.prefix,
        "created_at": row.created_at,
    })))
}

pub async fn tokens_delete(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(id): AxPath<String>,
) -> ApiResult {
    require_web_session(&identity)?;
    let deleted = state
        .db
        .delete_token(&identity.user_id, &id)
        .map_err(ApiError::internal)?;
    if !deleted {
        return Err(ApiError::not_found("ese token no existe"));
    }
    Ok(Json(json!({ "ok": true, "id": id })))
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
) -> ApiResult {
    let index = brain(&state, &identity)?;
    Ok(Json(json!({ "notes": index.metas() })))
}

pub async fn get_note(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(path): AxPath<String>,
) -> ApiResult {
    let index = brain(&state, &identity)?;
    let (rel, _) = index
        .vault
        .note_path(&path)
        .map_err(ApiError::bad_request)?;
    Ok(Json(note_json(&index, &rel)?))
}

#[derive(Deserialize)]
pub struct WriteBody {
    content: String,
}

pub async fn put_note(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(path): AxPath<String>,
    Json(body): Json<WriteBody>,
) -> ApiResult {
    if body.content.len() > 15 * 1024 * 1024 {
        return Err(ApiError::bad_request("la nota es demasiado grande"));
    }
    let index = brain(&state, &identity)?;
    let rel = index
        .vault
        .write_note(&path, &body.content)
        .map_err(ApiError::bad_request)?;
    refresh_next(&index, &rel);
    Ok(Json(note_json(&index, &rel)?))
}

pub async fn delete_note(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(path): AxPath<String>,
) -> ApiResult {
    let index = brain(&state, &identity)?;
    if !index.vault.exists(&path) {
        return Err(ApiError::not_found("no existe la nota"));
    }
    let rel = index
        .vault
        .delete_note(&path)
        .map_err(ApiError::bad_request)?;
    refresh_next(&index, &rel);
    Ok(Json(json!({ "ok": true, "path": rel })))
}

#[derive(Deserialize)]
pub struct CreateBody {
    path: String,
    #[serde(default)]
    content: Option<String>,
}

pub async fn create_note(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Json(body): Json<CreateBody>,
) -> ApiResult {
    let index = brain(&state, &identity)?;
    let (rel, path) = index
        .vault
        .note_path(&body.path)
        .map_err(ApiError::bad_request)?;
    if path.exists() {
        return Err(ApiError::conflict(format!("ya existe una nota en {rel}")));
    }
    let title = rel
        .rsplit('/')
        .next()
        .unwrap_or(&rel)
        .trim_end_matches(".md")
        .to_string();
    let content = body.content.unwrap_or_else(|| format!("# {title}\n\n"));
    let rel = index
        .vault
        .create_note(&rel, &content)
        .map_err(ApiError::bad_request)?;
    refresh_next(&index, &rel);
    let mut detail = note_json(&index, &rel)?;
    detail["created"] = json!(true);
    Ok(Json(detail))
}

#[derive(Deserialize)]
pub struct RenameBody {
    from: String,
    to: String,
}

pub async fn rename_note(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Json(body): Json<RenameBody>,
) -> ApiResult {
    let index = brain(&state, &identity)?;
    let (from, to) = index.vault.rename_note(&body.from, &body.to).map_err(|e| {
        let message = e.to_string();
        if message.contains("ya existe") {
            ApiError::conflict(message)
        } else if message.contains("no existe") {
            ApiError::not_found(message)
        } else {
            ApiError::bad_request(message)
        }
    })?;
    index.refresh_notes(&[&from, &to]);
    Ok(Json(
        json!({ "from": from, "to": to, "note": note_json(&index, &to)?["note"].clone() }),
    ))
}

#[derive(Deserialize)]
pub struct RenderBody {
    path: Option<String>,
    content: String,
}

pub async fn render(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Json(body): Json<RenderBody>,
) -> ApiResult {
    let index = brain(&state, &identity)?;
    let path = body
        .path
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| "Inbox/Nota.md".to_string());
    let (rel, _) = index
        .vault
        .note_path(&path)
        .map_err(ApiError::bad_request)?;
    let html = index.render(&rel, &body.content);
    Ok(Json(json!({ "html": html })))
}

#[derive(Deserialize)]
pub struct SearchQuery {
    q: Option<String>,
    limit: Option<usize>,
}

pub async fn search(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Query(query): Query<SearchQuery>,
) -> ApiResult {
    let index = brain(&state, &identity)?;
    let q = query.q.unwrap_or_default();
    let limit = query.limit.unwrap_or(30);
    let hits = index.search(&q, limit);
    Ok(Json(json!({ "results": hits })))
}

pub async fn tags(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
) -> ApiResult {
    let index = brain(&state, &identity)?;
    Ok(Json(json!({ "tags": index.tags() })))
}

pub async fn tag_notes(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Query(query): Query<SearchQuery>,
) -> ApiResult {
    let index = brain(&state, &identity)?;
    let tag = query.q.unwrap_or_default();
    Ok(Json(json!({
        "tag": tag,
        "notes": index.notes_with_tag(&tag)
    })))
}

pub async fn graph(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
) -> ApiResult {
    let index = brain(&state, &identity)?;
    Ok(Json(json!(index.graph())))
}

pub async fn stats(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
) -> ApiResult {
    let index = brain(&state, &identity)?;
    Ok(Json(json!(index.stats())))
}

#[derive(Deserialize)]
pub struct RecentQuery {
    limit: Option<usize>,
}

pub async fn recent(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Query(query): Query<RecentQuery>,
) -> ApiResult {
    let index = brain(&state, &identity)?;
    Ok(Json(
        json!({ "notes": index.recent(query.limit.unwrap_or(20)) }),
    ))
}

#[derive(Deserialize)]
pub struct DailyBody {
    date: Option<String>,
}

pub async fn daily(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    body: Option<Json<DailyBody>>,
) -> ApiResult {
    let index = brain(&state, &identity)?;
    let date = body
        .and_then(|b| b.0.date)
        .map(|d| {
            NaiveDate::parse_from_str(&d, "%Y-%m-%d")
                .map_err(|_| ApiError::bad_request("fecha inválida, usa YYYY-MM-DD"))
        })
        .transpose()?;
    let (rel, _) = index
        .vault
        .daily_note(date)
        .map_err(ApiError::bad_request)?;
    refresh_next(&index, &rel);
    Ok(Json(note_json(&index, &rel)?))
}

pub async fn file(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(path): AxPath<String>,
) -> Response {
    let Ok(index) = state.brain(&identity.user_id) else {
        return ApiError::internal("no se pudo abrir el cerebro").into_response();
    };
    let path = match index.vault.safe_path(&path) {
        Ok(p) => p,
        Err(e) => return ApiError::bad_request(e.to_string()).into_response(),
    };
    if !path.is_file() {
        return ApiError::not_found("archivo no encontrado").into_response();
    }
    let meta = match tokio::fs::metadata(&path).await {
        Ok(m) => m,
        Err(_) => return ApiError::not_found("archivo no encontrado").into_response(),
    };
    if meta.len() > 128 * 1024 * 1024 {
        return ApiError::bad_request("archivo demasiado grande").into_response();
    }
    let bytes = match tokio::fs::read(&path).await {
        Ok(b) => b,
        Err(e) => return ApiError::internal(e).into_response(),
    };
    let mime = mime_for(&path);
    let mut response = Response::new(Body::from(bytes));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    response
}

fn mime_for(path: &FsPath) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("woff2") => "font/woff2",
        Some("avif") => "image/avif",
        Some("ico") => "image/x-icon",
        Some("pdf") => "application/pdf",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("ogg") => "audio/ogg",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("txt" | "md" | "markdown") => "text/plain; charset=utf-8",
        Some("json") => "application/json",
        Some("xml") => "application/xml; charset=utf-8",
        Some("webmanifest") => "application/manifest+json",
        Some("zip") => "application/zip",
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn static_mime(path: &str) -> &'static str {
    mime_for(FsPath::new(path))
}

/// Short content hash of an embedded asset, used to bust browser caches.
fn asset_version(name: &str) -> Option<String> {
    let file = WEB.get_file(name)?;
    Some(login::sha256_bytes(file.contents())[..12].to_string())
}

/// `index.html` with `?v=<hash>` appended to its asset URLs. Bumping the query
/// guarantees a fresh app.js after every deploy, even if a browser still holds
/// an old copy with a long `max-age`, which previously left users stuck on
/// "abriendo el cerebro…" with a stale bundle.
fn versioned_index() -> Vec<u8> {
    let Some(file) = WEB.get_file("index.html") else {
        return Vec::new();
    };
    let Ok(html) = std::str::from_utf8(file.contents()) else {
        return file.contents().to_vec();
    };
    let mut html = html.to_string();
    for asset in ["app.css", "app.js"] {
        if let Some(version) = asset_version(asset) {
            html = html.replace(&format!("\"{asset}\""), &format!("\"{asset}?v={version}\""));
        }
    }
    html.into_bytes()
}

pub async fn static_files(uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") || path == "mcp" {
        return ApiError::not_found("ruta no encontrada").into_response();
    }
    let requested = if path.is_empty() { "index.html" } else { path };
    let file = WEB.get_file(requested).or_else(|| {
        if !requested.rsplit('/').next().unwrap_or("").contains('.') {
            WEB.get_file("index.html")
        } else {
            None
        }
    });
    let Some(file) = file else {
        return ApiError::not_found("archivo no encontrado").into_response();
    };
    let resolved = file.path().to_string_lossy().replace('\\', "/");
    let (body, mime) = if resolved == "index.html" {
        (versioned_index(), "text/html; charset=utf-8")
    } else {
        (file.contents().to_vec(), static_mime(&resolved))
    };
    let etag = format!("\"{}\"", login::sha256_bytes(&body));
    let revalidated = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(',').any(|tag| tag.trim() == etag))
        .unwrap_or(false);
    if revalidated {
        let mut response = Response::new(Body::empty());
        *response.status_mut() = StatusCode::NOT_MODIFIED;
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        response.headers_mut().insert(
            header::ETAG,
            HeaderValue::from_str(&etag).unwrap_or(HeaderValue::from_static("\"\"")),
        );
        return response;
    }
    // Assets change on every deploy: always revalidate, but answer 304 cheaply.
    let mut response = Response::new(Body::from(body));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response.headers_mut().insert(
        header::ETAG,
        HeaderValue::from_str(&etag).unwrap_or(HeaderValue::from_static("\"\"")),
    );
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline';              img-src 'self' data: https:; media-src 'self' https:; font-src 'self' data:;              connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self';              frame-ancestors 'none'",
        ),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

/// Render a markdown fragment without a note context (used by tests and tools).
#[allow(dead_code)]
pub fn render_fragment(content: &str) -> String {
    markdown::render(content, "Inbox/Nota.md", |_| None)
}
