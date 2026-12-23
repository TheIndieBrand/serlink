use crate::auth::{self, Identity};
use crate::index::Index;
use crate::login;
use crate::markdown;
use crate::spaces::{Access, Role};
use crate::vault::{Conflict, QuotaExceeded};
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
    pub message: String,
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

pub type ApiResult = Result<Json<Value>, ApiError>;

/// The brain (or shared part) this request is about, with what the caller may do.
pub async fn access(state: &AppState, identity: &Identity) -> Result<Access, ApiError> {
    state.open(identity, &identity.brain).await
}

pub fn write_error(error: anyhow::Error) -> ApiError {
    if error.is::<QuotaExceeded>() {
        return ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, error.to_string());
    }
    if error.is::<Conflict>() {
        return ApiError::conflict(error.to_string());
    }
    ApiError::bad_request(error)
}

/// Creating or revoking tokens, publishing or inviting requires a real browser
/// session, so a leaked API token (or an AI) cannot do it.
pub fn require_web_session(identity: &Identity) -> Result<(), ApiError> {
    if identity.is_token() || identity.is_anonymous() {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "esto solo se puede hacer desde la web",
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
            "hash": note.hash,
            "content": note.content,
        },
        "html": html,
        "backlinks": backlinks,
        "links": note.resolved,
    }))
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
    if !identity.is_token() {
        body["user"]["handle"] = json!(crate::share_api::ensure_handle(
            &state,
            &identity.user_id,
            &identity.name
        ));
    }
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

pub fn public_base(state: &AppState, headers: &HeaderMap) -> String {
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
        "limit": MAX_TOKENS,
    })))
}

pub async fn tokens_create(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Json(body): Json<TokenBody>,
) -> ApiResult {
    require_web_session(&identity)?;
    let name = crate::connect::clean_name(&body.name.unwrap_or_default());
    let name = if name.is_empty() { "token" } else { &name };
    let (plain, row) = new_token(&state, &identity.user_id, name)?;
    Ok(Json(json!({
        "token": plain,
        "id": row.id,
        "name": row.name,
        "prefix": row.prefix,
        "created_at": row.created_at,
    })))
}

/// Tokens an account can have at once: one per app or AI.
pub const MAX_TOKENS: i64 = 20;

pub fn check_token_room(state: &AppState, user_id: &str) -> Result<(), ApiError> {
    if state.db.count_tokens(user_id).map_err(ApiError::internal)? >= MAX_TOKENS {
        return Err(ApiError::conflict(format!(
            "ya hay {MAX_TOKENS} tokens; borra alguno que no uses"
        )));
    }
    Ok(())
}

/// Create a token and return it in clear, the only time it can be seen.
pub fn new_token(
    state: &AppState,
    user_id: &str,
    name: &str,
) -> Result<(String, crate::db::TokenRow), ApiError> {
    check_token_room(state, user_id)?;
    let plain = format!("slk_{}", auth::random_token());
    let prefix: String = plain.chars().take(12).collect();
    let row = state
        .db
        .create_token(
            &auth::random_hex(8),
            user_id,
            name,
            &login::sha256_hex(&plain),
            &prefix,
            auth::now() as i64,
        )
        .map_err(ApiError::internal)?;
    Ok((plain, row))
}

/// From the web, any token of the account. A token can only delete itself
/// (`current`), so an app can disconnect without leaving it alive.
pub async fn tokens_delete(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(id): AxPath<String>,
) -> ApiResult {
    let id = match identity.token_id.as_deref() {
        Some(own) if id == "current" || id == own => own.to_string(),
        _ => {
            require_web_session(&identity)?;
            id
        }
    };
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
    let acc = access(&state, &identity).await?;
    Ok(Json(json!({ "notes": acc.index.metas() })))
}

pub async fn get_note(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(path): AxPath<String>,
) -> ApiResult {
    let acc = access(&state, &identity).await?;
    let (rel, _) = acc
        .index
        .vault
        .note_path(&path)
        .map_err(|_| ApiError::not_found("no existe la nota"))?;
    Ok(Json(note_json(&acc.index, &rel)?))
}

#[derive(Deserialize)]
pub struct WriteBody {
    content: String,
    /// Hash of the note when it was opened: refuse to overwrite newer changes.
    #[serde(default)]
    base: Option<String>,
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
    let acc = access(&state, &identity).await?;
    let (rel, _) = acc
        .index
        .vault
        .note_path(&path)
        .map_err(ApiError::bad_request)?;
    acc.check_write(&state, &identity, &[&rel])?;
    let rel = acc
        .index
        .vault
        .write_note_if(&rel, &body.content, body.base.as_deref())
        .map_err(write_error)?;
    acc.index.refresh_note(&rel);
    Ok(Json(note_json(&acc.index, &rel)?))
}

pub async fn delete_note(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(path): AxPath<String>,
) -> ApiResult {
    let acc = access(&state, &identity).await?;
    if !acc.can_delete() {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "no puedes borrar aquí",
        ));
    }
    if !acc.index.vault.exists(&path) {
        return Err(ApiError::not_found("no existe la nota"));
    }
    let (rel, _) = acc
        .index
        .vault
        .note_path(&path)
        .map_err(ApiError::bad_request)?;
    if acc.writable {
        acc.check_write(&state, &identity, &[&rel])?;
    }
    let rel = acc
        .index
        .vault
        .delete_note(&rel)
        .map_err(ApiError::bad_request)?;
    acc.index.refresh_note(&rel);
    let _ = state
        .db
        .move_paths(&acc.owner_id, &acc.brain_id, &acc.full_path(&rel), None);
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
    let acc = access(&state, &identity).await?;
    let (rel, path) = acc
        .index
        .vault
        .note_path(&body.path)
        .map_err(ApiError::bad_request)?;
    acc.check_write(&state, &identity, &[&rel])?;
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
    let rel = acc
        .index
        .vault
        .create_note(&rel, &content)
        .map_err(write_error)?;
    acc.index.refresh_note(&rel);
    let mut detail = note_json(&acc.index, &rel)?;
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
    let acc = access(&state, &identity).await?;
    let from = acc
        .index
        .vault
        .note_path(&body.from)
        .map_err(ApiError::bad_request)?
        .0;
    let to = acc
        .index
        .vault
        .note_path(&body.to)
        .map_err(ApiError::bad_request)?
        .0;
    acc.check_move()?;
    acc.check_write(&state, &identity, &[&from, &to])?;
    let (from, to) = acc.index.vault.rename_note(&from, &to).map_err(|e| {
        let message = e.to_string();
        if message.contains("ya existe") {
            ApiError::conflict(message)
        } else if message.contains("no existe") {
            ApiError::not_found(message)
        } else {
            ApiError::bad_request(message)
        }
    })?;
    acc.index.refresh_notes(&[&from, &to]);
    let _ = state.db.move_paths(
        &acc.owner_id,
        &acc.brain_id,
        &acc.full_path(&from),
        Some(&acc.full_path(&to)),
    );
    Ok(Json(
        json!({ "from": from, "to": to, "note": note_json(&acc.index, &to)?["note"].clone() }),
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
    let acc = access(&state, &identity).await?;
    let path = body
        .path
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| "Inbox/Nota.md".to_string());
    let rel = match acc.index.vault.note_path(&path) {
        Ok((rel, _)) => rel,
        Err(_) => "Nota.md".to_string(),
    };
    let html = acc.index.render(&rel, &body.content);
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
    let acc = access(&state, &identity).await?;
    let q = query.q.unwrap_or_default();
    let limit = query.limit.unwrap_or(30);
    Ok(Json(json!({ "results": acc.index.search(&q, limit) })))
}

pub async fn tags(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
) -> ApiResult {
    let acc = access(&state, &identity).await?;
    Ok(Json(json!({ "tags": acc.index.tags() })))
}

pub async fn tag_notes(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Query(query): Query<SearchQuery>,
) -> ApiResult {
    let acc = access(&state, &identity).await?;
    let tag = query.q.unwrap_or_default();
    Ok(Json(json!({
        "tag": tag,
        "notes": acc.index.notes_with_tag(&tag)
    })))
}

pub async fn graph(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
) -> ApiResult {
    let acc = access(&state, &identity).await?;
    let mut graph = json!(acc.index.graph());
    if acc.whole_own() {
        crate::share_api::add_bridges(&state, &identity, &acc, &mut graph).await;
    }
    Ok(Json(graph))
}

pub async fn stats(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
) -> ApiResult {
    let acc = access(&state, &identity).await?;
    let mut body = json!(acc.index.stats());
    body["role"] = json!(acc.role);
    body["writable"] = json!(acc.writable);
    if acc.role != Role::Owner || acc.share.is_some() {
        return Ok(Json(body));
    }
    let plus = state.plus.known(&state.db, &identity.user_id);
    body["plus"] = json!(plus);
    body["free_limit_bytes"] = json!(state.cfg.free_limit);
    body["plus_limit_bytes"] = json!(state.cfg.plus_limit);
    if !plus
        && state.plus.enabled()
        && let Some(plan) = &state.cfg.plus_plan
    {
        body["subscribe_url"] = json!(format!("https://theindiebrand.es/suscribirse/?plan={plan}"));
    }
    Ok(Json(body))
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
    let acc = access(&state, &identity).await?;
    Ok(Json(
        json!({ "notes": acc.index.recent(query.limit.unwrap_or(20)) }),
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
    let acc = access(&state, &identity).await?;
    let date = body
        .and_then(|b| b.0.date)
        .map(|d| {
            NaiveDate::parse_from_str(&d, "%Y-%m-%d")
                .map_err(|_| ApiError::bad_request("fecha inválida, usa YYYY-MM-DD"))
        })
        .transpose()?;
    let day = date.unwrap_or_else(|| chrono::Local::now().date_naive());
    let rel = format!(
        "{}/{}.md",
        acc.index.vault.daily_dir,
        day.format("%Y-%m-%d")
    );
    if !acc.index.vault.exists(&rel) {
        acc.check_write(&state, &identity, &[&rel])?;
    }
    let (rel, _) = acc.index.vault.daily_note(Some(day)).map_err(write_error)?;
    acc.index.refresh_note(&rel);
    Ok(Json(note_json(&acc.index, &rel)?))
}

pub async fn file(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(path): AxPath<String>,
) -> Response {
    let acc = match access(&state, &identity).await {
        Ok(acc) => acc,
        Err(error) => return error.into_response(),
    };
    let path = match acc.index.vault.safe_path(&path) {
        Ok(p) => p,
        Err(_) => return ApiError::not_found("archivo no encontrado").into_response(),
    };
    let meta = match tokio::fs::metadata(&path).await {
        Ok(m) if m.is_file() => m,
        _ => return ApiError::not_found("archivo no encontrado").into_response(),
    };
    if meta.len() > 128 * 1024 * 1024 {
        return ApiError::bad_request("archivo demasiado grande").into_response();
    }
    let bytes = match tokio::fs::read(&path).await {
        Ok(b) => b,
        Err(e) => return ApiError::internal(e).into_response(),
    };
    let mut response = Response::new(Body::from(bytes));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(file_mime(&path)),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // Files can come from other people: opened directly they run nothing.
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'; img-src 'self' data:; media-src 'self'; style-src 'unsafe-inline'"),
    );
    response
}

/// Like `mime_for`, but code is never served as something a browser would run.
fn file_mime(path: &FsPath) -> &'static str {
    match mime_for(path) {
        "text/html; charset=utf-8"
        | "text/css; charset=utf-8"
        | "text/javascript; charset=utf-8"
        | "application/xml; charset=utf-8"
        | "image/svg+xml"
        | "application/json"
        | "application/manifest+json" => "text/plain; charset=utf-8",
        other => other,
    }
}

/// Upload or replace an attachment (images, PDFs...). Notes use /api/notes.
pub async fn put_file(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(path): AxPath<String>,
    body: axum::body::Bytes,
) -> ApiResult {
    if body.len() > 25 * 1024 * 1024 {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "archivo de más de 25 MB",
        ));
    }
    let acc = access(&state, &identity).await?;
    let rel = crate::vault::normalize_rel(&path).map_err(ApiError::bad_request)?;
    acc.check_write(&state, &identity, &[&rel])?;
    let rel = acc
        .index
        .vault
        .write_file(&rel, &body)
        .map_err(write_error)?;
    Ok(Json(json!({ "ok": true, "path": rel, "size": body.len() })))
}

pub async fn delete_file(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(path): AxPath<String>,
) -> ApiResult {
    let acc = access(&state, &identity).await?;
    if !acc.can_delete() {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "no puedes borrar aquí",
        ));
    }
    let rel = crate::vault::normalize_rel(&path).map_err(ApiError::bad_request)?;
    if acc.writable {
        acc.check_write(&state, &identity, &[&rel])?;
    }
    let rel = acc
        .index
        .vault
        .delete_file(&rel)
        .map_err(ApiError::not_found)?;
    Ok(Json(json!({ "ok": true, "path": rel })))
}

/// Every file with size, date and (for notes) hash: what a synced folder compares.
pub async fn sync_manifest(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
) -> ApiResult {
    let acc = access(&state, &identity).await?;
    if identity.is_anonymous() {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "no autenticado"));
    }
    let index = acc.index.clone();
    let files = tokio::task::spawn_blocking(move || index.vault.manifest())
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(json!({
        "brain": acc.reference,
        "writable": acc.writable,
        "files": files,
    })))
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

pub async fn static_files(
    State(state): State<Arc<AppState>>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") || path == "mcp" {
        return ApiError::not_found("ruta no encontrada").into_response();
    }
    let requested = match path.trim_end_matches('/') {
        "" => "index.html",
        "privacidad" => "privacidad.html",
        "terminos" => "terminos.html",
        _ => path,
    };
    if WEB.get_file(requested).is_none()
        && let Some(page) = profile_page(&state, requested, &headers)
    {
        return page;
    }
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

/// Account behind `/:handle` or `/:id`, unless it chose to hide its constellation.
fn profile_user(state: &AppState, segment: &str) -> Option<crate::db::User> {
    if segment.contains('/') || segment.len() > 64 {
        return None;
    }
    let segment = percent_encoding::percent_decode_str(segment)
        .decode_utf8()
        .ok()?
        .to_lowercase();
    let id = if segment.bytes().all(|b| b.is_ascii_digit()) {
        segment
    } else if crate::spaces::valid_handle(&segment) {
        state.db.user_by_handle(&segment).ok()??
    } else {
        return None;
    };
    let user = state.db.user(&id).ok()??;
    let (_, hidden) = state.db.profile(&user.id).ok()?;
    (!hidden).then_some(user)
}

/// A page that link previews (Discord and others) read for the image, and that
/// sends people on to the public brain or the home page.
fn profile_page(state: &AppState, segment: &str, headers: &HeaderMap) -> Option<Response> {
    let user = profile_user(state, segment)?;
    let base = public_base(state, headers);
    let public = state
        .db
        .shares_of(&user.id)
        .ok()?
        .into_iter()
        .find(|s| s.public && s.path.is_empty() && s.brain_id == crate::spaces::MAIN);
    let target = match public {
        Some(share) if state.plus.known(&state.db, &user.id) => format!("/?brain={}", share.id),
        _ => "/".to_string(),
    };
    let name = html_escape(&user.name);
    let bucket = auth::now() / 600;
    let html = format!(
        r##"<!doctype html>
<html lang="es">
<head>
<meta charset="utf-8">
<title>La constelación de {name} · SerLink</title>
<meta name="robots" content="noindex">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta property="og:type" content="profile">
<meta property="og:site_name" content="SerLink">
<meta property="og:title" content="La constelación de {name}">
<meta property="og:description" content="Su segundo cerebro en SerLink, dibujado como una galaxia.">
<meta property="og:image" content="{base}/c/{id}.png?v={bucket}">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="Una galaxia de estrellas de colores: cada estrella es una nota">
<meta name="twitter:card" content="summary_large_image">
<meta name="theme-color" content="#0e1a2b">
<meta http-equiv="refresh" content="0;url={target}">
</head>
<body style="background:#0e1a2b;color:#d8e1ea;font-family:system-ui,sans-serif">
<p><a style="color:#e0c36a" href="{target}">Ir a SerLink</a></p>
</body>
</html>
"##,
        id = user.id,
    );
    let mut response = Response::new(Body::from(html));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'"),
    );
    Some(response)
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `/c/<id>.png`: the constellation image, cached for ten minutes.
pub async fn constellation(
    State(state): State<Arc<AppState>>,
    AxPath(file): AxPath<String>,
) -> Response {
    static RENDERING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let Some(id) = file
        .strip_suffix(".png")
        .filter(|id| login::valid_user_id(id))
    else {
        return ApiError::not_found("no existe").into_response();
    };
    let Some(user) = profile_user(&state, id) else {
        return ApiError::not_found("no existe").into_response();
    };
    let cached = {
        let cache = state
            .constellations
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        cache
            .get(&user.id)
            .filter(|(at, _)| at.elapsed() < std::time::Duration::from_secs(600))
            .map(|(_, png)| png.clone())
    };
    let png = match cached {
        Some(png) => png,
        None => {
            let Ok(_permit) = RENDERING.acquire().await else {
                return ApiError::internal("ocupado").into_response();
            };
            let worker = state.clone();
            let user_id = user.id.clone();
            let rendered = tokio::task::spawn_blocking(move || {
                let index = worker.brain(&user_id).ok()?;
                crate::constellation::render(&index.graph())
            })
            .await
            .ok()
            .flatten();
            let Some(png) = rendered else {
                return ApiError::internal("no se pudo dibujar").into_response();
            };
            let png = Arc::new(png);
            let mut cache = state
                .constellations
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if cache.len() > 256 {
                cache.clear();
            }
            cache.insert(user.id.clone(), (std::time::Instant::now(), png.clone()));
            png
        }
    };
    let mut response = Response::new(Body::from(png.as_ref().clone()));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=600"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}
