//! Managing brains, shares, invitations, bridges and the public profile.
//! Everything that opens something to other people needs Plus and a web session.

use crate::api::{ApiError, ApiResult, require_web_session};
use crate::auth::{self, Identity};
use crate::db::{BridgeRow, ShareRow};
use crate::spaces::{
    Access, MAIN, MAX_BRAINS, MAX_MEMBERS, MAX_SHARES, handle_from_name, new_id, not_found,
    plus_required, valid_handle, valid_ref,
};
use crate::{AppState, login};
use axum::{
    Extension, Json,
    extract::{Path as AxPath, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const INVITE_DAYS: i64 = 7;

fn now() -> i64 {
    auth::now() as i64
}

fn clean_name(raw: &str) -> Result<String, ApiError> {
    let name: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect();
    if name.is_empty() {
        return Err(ApiError::bad_request("ponle un nombre"));
    }
    Ok(name)
}

async fn require_plus(state: &AppState, user: &str, what: &str) -> Result<(), ApiError> {
    if state.plus.refresh(&state.db, user).await {
        Ok(())
    } else {
        Err(plus_required(what))
    }
}

/// The brain a share or bridge starts from must be one of the caller's own.
fn own_brain(state: &AppState, user: &str, brain: &str) -> Result<(), ApiError> {
    if brain == MAIN {
        return Ok(());
    }
    match state.db.brain(brain).map_err(ApiError::internal)? {
        Some(row) if row.owner_id == user => Ok(()),
        _ => Err(not_found()),
    }
}

/// Give an account a handle for `/:handle` the first time it is needed.
pub fn ensure_handle(state: &AppState, user: &str, name: &str) -> Option<String> {
    let (handle, _) = state.db.profile(user).ok()?;
    if handle.is_some() {
        return handle;
    }
    let base = handle_from_name(name);
    let base = if valid_handle(&base) {
        base
    } else {
        format!("cerebro{}", &user[user.len().saturating_sub(4)..])
    };
    for n in 0..50 {
        let candidate = if n == 0 {
            base.clone()
        } else {
            format!("{base}{n}")
        };
        if valid_handle(&candidate) && state.db.set_handle(user, &candidate).ok()? {
            return Some(candidate);
        }
    }
    None
}

fn share_json(state: &AppState, share: &ShareRow) -> Value {
    json!({
        "id": share.id,
        "brain": share.brain_id,
        "brain_name": state.brain_name(&share.owner_id, &share.brain_id),
        "path": share.path,
        "name": state.share_name(share),
        "public": share.public,
        "ai_write": share.ai_write,
        "members": share.members,
    })
}

fn user_name(state: &AppState, id: &str) -> String {
    state
        .db
        .user(id)
        .ok()
        .flatten()
        .map(|u| u.name)
        .unwrap_or_else(|| "alguien".into())
}

pub async fn spaces(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
) -> ApiResult {
    let user = identity.user_id.as_str();
    let plus = state.plus.refresh(&state.db, user).await;
    let brains: Vec<Value> = state
        .db
        .brains(user)
        .map_err(ApiError::internal)?
        .into_iter()
        .map(|b| json!({ "ref": b.id, "name": b.name, "created_at": b.created_at }))
        .collect();
    let mut joined = Vec::new();
    for (share, role) in state.db.joined(user).map_err(ApiError::internal)? {
        // Only while the owner keeps Plus.
        if !state.plus.known(&state.db, &share.owner_id) {
            continue;
        }
        joined.push(json!({
            "ref": share.id,
            "name": state.share_name(&share),
            "owner": user_name(&state, &share.owner_id),
            "role": role,
            "public": share.public,
            "kind": share_kind(&share),
        }));
    }
    let shares: Vec<Value> = state
        .db
        .shares_of(user)
        .map_err(ApiError::internal)?
        .iter()
        .map(|s| share_json(&state, s))
        .collect();
    let names = target_names(&state, user);
    let bridges: Vec<Value> = state
        .db
        .bridges(user)
        .map_err(ApiError::internal)?
        .into_iter()
        .map(|b| {
            json!({
                "id": b.id,
                "brain": b.brain_id,
                "path": b.path,
                "target": b.target,
                "target_name": names.get(&b.target).cloned().unwrap_or_else(|| "(ya no disponible)".into()),
            })
        })
        .collect();
    let (handle, hidden) = state.db.profile(user).map_err(ApiError::internal)?;
    let handle = handle.or_else(|| ensure_handle(&state, user, &identity.name));
    Ok(Json(json!({
        "main": { "ref": MAIN, "name": "Principal" },
        "brains": brains,
        "joined": joined,
        "shares": shares,
        "bridges": bridges,
        "plus": plus,
        "handle": handle,
        "hide_constellation": hidden,
        "max_brains": MAX_BRAINS,
    })))
}

fn share_kind(share: &ShareRow) -> &'static str {
    if share.path.is_empty() {
        "brain"
    } else if share.path.ends_with(".md") {
        "note"
    } else {
        "folder"
    }
}

/// Names of every brain the user can point a bridge at.
fn target_names(state: &AppState, user: &str) -> HashMap<String, String> {
    let mut names = HashMap::from([(MAIN.to_string(), "Principal".to_string())]);
    for brain in state.db.brains(user).unwrap_or_default() {
        names.insert(brain.id, brain.name);
    }
    for (share, _) in state.db.joined(user).unwrap_or_default() {
        names.insert(share.id.clone(), state.share_name(&share));
    }
    names
}

/// What the current reference is, for the header of the web app.
pub async fn space(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
) -> ApiResult {
    let acc = state.open(&identity, &identity.brain).await?;
    Ok(Json(space_json(&state, &acc)))
}

fn space_json(state: &AppState, acc: &Access) -> Value {
    json!({
        "ref": acc.reference,
        "name": acc.name,
        "role": acc.role,
        "writable": acc.writable,
        "public": acc.share.as_ref().is_some_and(|s| s.public),
        "kind": acc.share.as_ref().map(share_kind).unwrap_or("brain"),
        "owner": user_name(state, &acc.owner_id),
        "brain": if acc.share.is_none() { Some(acc.brain_id.clone()) } else { None },
    })
}

#[derive(Deserialize)]
pub struct NameBody {
    name: String,
}

pub async fn create_brain(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Json(body): Json<NameBody>,
) -> ApiResult {
    require_web_session(&identity)?;
    let user = identity.user_id.as_str();
    require_plus(&state, user, "Tener más de un cerebro").await?;
    let name = clean_name(&body.name)?;
    if state.db.brains(user).map_err(ApiError::internal)?.len() >= MAX_BRAINS {
        return Err(ApiError::conflict(format!(
            "como mucho {MAX_BRAINS} cerebros"
        )));
    }
    let id = new_id('b');
    std::fs::create_dir_all(state.brain_root(user, &id)).map_err(ApiError::internal)?;
    state
        .db
        .create_brain(&id, user, &name, now())
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "ref": id, "name": name })))
}

pub async fn rename_brain(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(id): AxPath<String>,
    Json(body): Json<NameBody>,
) -> ApiResult {
    require_web_session(&identity)?;
    let name = clean_name(&body.name)?;
    if !state
        .db
        .rename_brain(&id, &identity.user_id, &name)
        .map_err(ApiError::internal)?
    {
        return Err(not_found());
    }
    Ok(Json(json!({ "ref": id, "name": name })))
}

#[derive(Deserialize)]
pub struct ConfirmBody {
    confirm: String,
}

/// Deleting a brain removes its notes from disk: the caller types its name.
pub async fn delete_brain(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(id): AxPath<String>,
    Json(body): Json<ConfirmBody>,
) -> ApiResult {
    require_web_session(&identity)?;
    let user = identity.user_id.as_str();
    let row = state
        .db
        .brain(&id)
        .map_err(ApiError::internal)?
        .filter(|row| row.owner_id == user)
        .ok_or_else(not_found)?;
    if body.confirm.trim() != row.name {
        return Err(ApiError::bad_request(
            "escribe el nombre exacto del cerebro para borrarlo",
        ));
    }
    let shares: Vec<String> = state
        .db
        .shares_of(user)
        .map_err(ApiError::internal)?
        .into_iter()
        .filter(|s| s.brain_id == id)
        .map(|s| s.id)
        .collect();
    state
        .db
        .delete_brain(&id, user)
        .map_err(ApiError::internal)?;
    state.drop_indexes(&format!("b:{id}"));
    for share in shares {
        state.drop_indexes(&format!("s:{share}:"));
    }
    if let Some(dir) = state.brain_root(user, &id).parent() {
        let _ = std::fs::remove_dir_all(dir);
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct ShareBody {
    brain: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    public: Option<bool>,
}

/// Share a whole brain, a folder or a note. Calling it again returns the same share.
pub async fn create_share(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Json(body): Json<ShareBody>,
) -> ApiResult {
    require_web_session(&identity)?;
    let user = identity.user_id.as_str();
    require_plus(&state, user, "Compartir cerebros y nodos").await?;
    own_brain(&state, user, &body.brain)?;
    let path = normalize_share_path(&state, user, &body.brain, &body.path)?;
    if let Some(existing) = state
        .db
        .share_at(user, &body.brain, &path)
        .map_err(ApiError::internal)?
    {
        if let Some(public) = body.public {
            state
                .db
                .update_share(&existing.id, public, existing.ai_write)
                .map_err(ApiError::internal)?;
        }
        let share = state
            .db
            .share(&existing.id)
            .map_err(ApiError::internal)?
            .ok_or_else(not_found)?;
        return Ok(Json(share_json(&state, &share)));
    }
    if state.db.shares_of(user).map_err(ApiError::internal)?.len() >= MAX_SHARES {
        return Err(ApiError::conflict(format!(
            "como mucho {MAX_SHARES} partes compartidas"
        )));
    }
    let row = ShareRow {
        id: new_id('s'),
        owner_id: user.to_string(),
        brain_id: body.brain.clone(),
        path,
        public: body.public.unwrap_or(false),
        ai_write: false,
        created_at: now(),
        members: 0,
    };
    state.db.create_share(&row).map_err(ApiError::internal)?;
    Ok(Json(share_json(&state, &row)))
}

/// "" for the whole brain, `Carpeta` for a folder, `Carpeta/Nota.md` for a note.
fn normalize_share_path(
    state: &AppState,
    user: &str,
    brain: &str,
    raw: &str,
) -> Result<String, ApiError> {
    let raw = raw.trim().trim_matches('/');
    if raw.is_empty() {
        return Ok(String::new());
    }
    let rel = crate::vault::normalize_rel(raw).map_err(ApiError::bad_request)?;
    let root = state.brain_root(user, brain);
    let full = root.join(&rel);
    let canonical = std::fs::canonicalize(&full)
        .map_err(|_| ApiError::not_found("no existe esa nota o carpeta"))?;
    let root = std::fs::canonicalize(&root).map_err(ApiError::internal)?;
    if !canonical.starts_with(&root) {
        return Err(not_found());
    }
    if canonical.is_dir() {
        return Ok(rel);
    }
    if rel.to_lowercase().ends_with(".md") {
        return Ok(rel);
    }
    Err(ApiError::bad_request(
        "solo se pueden compartir notas, carpetas o cerebros",
    ))
}

fn own_share(state: &AppState, user: &str, id: &str) -> Result<ShareRow, ApiError> {
    state
        .db
        .share(id)
        .map_err(ApiError::internal)?
        .filter(|s| s.owner_id == user)
        .ok_or_else(not_found)
}

#[derive(Deserialize)]
pub struct ShareUpdate {
    public: Option<bool>,
    ai_write: Option<bool>,
}

pub async fn update_share(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(id): AxPath<String>,
    Json(body): Json<ShareUpdate>,
) -> ApiResult {
    require_web_session(&identity)?;
    let user = identity.user_id.as_str();
    let share = own_share(&state, user, &id)?;
    let public = body.public.unwrap_or(share.public);
    if public && !share.public {
        require_plus(&state, user, "Publicar cerebros y nodos").await?;
    }
    state
        .db
        .update_share(&id, public, body.ai_write.unwrap_or(share.ai_write))
        .map_err(ApiError::internal)?;
    let share = own_share(&state, user, &id)?;
    Ok(Json(share_json(&state, &share)))
}

pub async fn delete_share(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(id): AxPath<String>,
) -> ApiResult {
    require_web_session(&identity)?;
    own_share(&state, &identity.user_id, &id)?;
    state.db.delete_share(&id).map_err(ApiError::internal)?;
    state.drop_indexes(&format!("s:{id}:"));
    Ok(Json(json!({ "ok": true })))
}

pub async fn share_people(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(id): AxPath<String>,
) -> ApiResult {
    require_web_session(&identity)?;
    let share = own_share(&state, &identity.user_id, &id)?;
    let members = state.db.members(&id).map_err(ApiError::internal)?;
    let invites = state.db.invites(&id, now()).map_err(ApiError::internal)?;
    Ok(Json(
        json!({ "share": share_json(&state, &share), "members": members, "invites": invites }),
    ))
}

#[derive(Deserialize)]
pub struct InviteBody {
    role: String,
}

/// A single-use link, valid for a week. The secret is shown once.
pub async fn create_invite(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(id): AxPath<String>,
    Json(body): Json<InviteBody>,
) -> ApiResult {
    require_web_session(&identity)?;
    let user = identity.user_id.as_str();
    own_share(&state, user, &id)?;
    require_plus(&state, user, "Invitar a gente").await?;
    let role = match body.role.as_str() {
        "edit" | "read" => body.role.clone(),
        _ => return Err(ApiError::bad_request("el permiso es read o edit")),
    };
    let pending = state
        .db
        .invites(&id, now())
        .map_err(ApiError::internal)?
        .len();
    let members = state.db.members(&id).map_err(ApiError::internal)?.len();
    if pending + members >= MAX_MEMBERS {
        return Err(ApiError::conflict(format!(
            "como mucho {MAX_MEMBERS} personas por parte compartida"
        )));
    }
    let secret = auth::random_hex(24);
    let invite_id = auth::random_hex(8);
    let expires = now() + INVITE_DAYS * 86400;
    state
        .db
        .create_invite(
            &invite_id,
            &login::sha256_hex(&secret),
            &id,
            &role,
            now(),
            expires,
        )
        .map_err(ApiError::internal)?;
    Ok(Json(
        json!({ "id": invite_id, "code": secret, "role": role, "expires_at": expires }),
    ))
}

pub async fn delete_invite(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath((id, invite)): AxPath<(String, String)>,
) -> ApiResult {
    require_web_session(&identity)?;
    own_share(&state, &identity.user_id, &id)?;
    if !state
        .db
        .delete_invite(&invite, &id)
        .map_err(ApiError::internal)?
    {
        return Err(not_found());
    }
    Ok(Json(json!({ "ok": true })))
}

/// The owner removes someone, or someone leaves.
pub async fn remove_member(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath((id, member)): AxPath<(String, String)>,
) -> ApiResult {
    require_web_session(&identity)?;
    let share = state
        .db
        .share(&id)
        .map_err(ApiError::internal)?
        .ok_or_else(not_found)?;
    if share.owner_id != identity.user_id && member != identity.user_id {
        return Err(not_found());
    }
    if !state
        .db
        .remove_member(&id, &member)
        .map_err(ApiError::internal)?
    {
        return Err(not_found());
    }
    Ok(Json(json!({ "ok": true })))
}

fn valid_code(code: &str) -> bool {
    code.len() == 48 && code.bytes().all(|b| b.is_ascii_hexdigit())
}

pub async fn invite_preview(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(code): AxPath<String>,
) -> ApiResult {
    let invite = find_invite(&state, &code)?;
    let share = state
        .db
        .share(&invite.share_id)
        .map_err(ApiError::internal)?
        .ok_or_else(not_found)?;
    Ok(Json(json!({
        "name": state.share_name(&share),
        "kind": share_kind(&share),
        "owner": user_name(&state, &share.owner_id),
        "role": invite.role,
        "own": share.owner_id == identity.user_id,
        "ref": share.id,
    })))
}

fn find_invite(state: &AppState, code: &str) -> Result<crate::db::InviteRow, ApiError> {
    if !valid_code(code) {
        return Err(ApiError::not_found(
            "esta invitación no existe o ha caducado",
        ));
    }
    state
        .db
        .invite_by_hash(&login::sha256_hex(code), now())
        .map_err(ApiError::internal)?
        .ok_or_else(|| ApiError::not_found("esta invitación no existe, ya se usó o ha caducado"))
}

pub async fn accept_invite(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(code): AxPath<String>,
) -> ApiResult {
    require_web_session(&identity)?;
    let invite = find_invite(&state, &code)?;
    let share = state
        .db
        .share(&invite.share_id)
        .map_err(ApiError::internal)?
        .ok_or_else(not_found)?;
    if share.owner_id == identity.user_id {
        return Err(ApiError::conflict(
            "esta invitación es tuya: compártela con otra persona",
        ));
    }
    if !state
        .db
        .accept_invite(&invite, &identity.user_id, now())
        .map_err(ApiError::internal)?
    {
        return Err(ApiError::not_found("esta invitación ya se usó"));
    }
    Ok(Json(
        json!({ "ok": true, "ref": share.id, "name": state.share_name(&share) }),
    ))
}

#[derive(Deserialize)]
pub struct BridgeBody {
    brain: String,
    path: String,
    target: String,
}

/// A note that joins its brain with another one in the graph.
pub async fn create_bridge(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Json(body): Json<BridgeBody>,
) -> ApiResult {
    require_web_session(&identity)?;
    let user = identity.user_id.as_str();
    require_plus(&state, user, "Unir cerebros").await?;
    own_brain(&state, user, &body.brain)?;
    if !valid_ref(&body.target) || body.target == body.brain {
        return Err(ApiError::bad_request("elige otro cerebro"));
    }
    let mut probe = identity.clone();
    probe.brain = body.target.clone();
    let target = state.open(&probe, &body.target).await?;
    if target.share.as_ref().is_some_and(|s| s.owner_id == user) {
        return Err(ApiError::bad_request(
            "une tus cerebros directamente, no sus partes compartidas",
        ));
    }
    let path = crate::vault::normalize_rel(&body.path).map_err(ApiError::bad_request)?;
    if !state.brain_root(user, &body.brain).join(&path).is_file() {
        return Err(ApiError::not_found("no existe esa nota"));
    }
    if state.db.bridges(user).map_err(ApiError::internal)?.len() >= 50 {
        return Err(ApiError::conflict("como mucho 50 uniones"));
    }
    let row = BridgeRow {
        id: auth::random_hex(8),
        owner_id: user.to_string(),
        brain_id: body.brain,
        path,
        target: body.target,
        created_at: now(),
    };
    state.db.create_bridge(&row).map_err(ApiError::internal)?;
    Ok(Json(
        json!({ "ok": true, "id": row.id, "target_name": target.name }),
    ))
}

pub async fn delete_bridge(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    AxPath(id): AxPath<String>,
) -> ApiResult {
    require_web_session(&identity)?;
    if !state
        .db
        .delete_bridge(&id, &identity.user_id)
        .map_err(ApiError::internal)?
    {
        return Err(not_found());
    }
    Ok(Json(json!({ "ok": true })))
}

/// Add the brains joined through bridges to the graph of one of the user's brains.
/// A bridge note links to the most connected star of the other brain.
pub async fn add_bridges(state: &AppState, identity: &Identity, acc: &Access, graph: &mut Value) {
    if !state.plus.known(&state.db, &acc.owner_id) {
        return;
    }
    let Ok(rows) = state.db.bridges(&acc.owner_id) else {
        return;
    };
    let mut nodes = graph["nodes"].as_array().cloned().unwrap_or_default();
    let mut links = graph["links"].as_array().cloned().unwrap_or_default();
    let mut loaded: HashMap<String, Option<(String, String)>> = HashMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut budget = 600usize;
    for row in rows {
        // (note side, other brain): the note may live here or in the other brain.
        let (local, note_path, other) = if row.brain_id == acc.brain_id {
            (true, row.path.clone(), row.target.clone())
        } else if row.target == acc.brain_id {
            (false, row.path.clone(), row.brain_id.clone())
        } else {
            continue;
        };
        let entry = match loaded.get(&other) {
            Some(entry) => entry.clone(),
            None => {
                let mut probe = identity.clone();
                probe.brain = other.clone();
                let entry = match state.open(&probe, &other).await {
                    Ok(target) => {
                        let foreign = target.index.graph();
                        let hub = foreign
                            .nodes
                            .iter()
                            .find(|n| n.id == "Inicio.md")
                            .or_else(|| foreign.nodes.iter().max_by_key(|n| n.degree))
                            .map(|n| n.id.clone());
                        if seen.insert(other.clone()) {
                            for node in foreign.nodes.iter().take(budget) {
                                nodes.push(json!({
                                    "id": format!("{other}|{}", node.id),
                                    "title": node.title,
                                    "folder": target.name,
                                    "tags": [],
                                    "degree": node.degree,
                                    "brain": other,
                                    "path": node.id,
                                }));
                            }
                            budget = budget.saturating_sub(foreign.nodes.len());
                            for edge in &foreign.links {
                                links.push(json!({
                                    "source": format!("{other}|{}", edge.source),
                                    "target": format!("{other}|{}", edge.target),
                                }));
                            }
                        }
                        hub.map(|hub| (hub, target.name))
                    }
                    Err(_) => None,
                };
                loaded.insert(other.clone(), entry.clone());
                entry
            }
        };
        let Some((hub, _)) = entry else { continue };
        let (source, target) = if local {
            (note_path, format!("{other}|{hub}"))
        } else {
            (format!("{other}|{note_path}"), hub_local(graph))
        };
        if target.is_empty() {
            continue;
        }
        links.push(json!({ "source": source, "target": target, "bridge": true }));
    }
    graph["nodes"] = Value::Array(nodes);
    graph["links"] = Value::Array(links);
}

fn hub_local(graph: &Value) -> String {
    let nodes = graph["nodes"].as_array().cloned().unwrap_or_default();
    let local = nodes.iter().filter(|n| n.get("brain").is_none());
    let inicio = local.clone().find(|n| n["id"] == "Inicio.md");
    inicio
        .or_else(|| local.max_by_key(|n| n["degree"].as_u64().unwrap_or(0)))
        .and_then(|n| n["id"].as_str().map(str::to_string))
        .unwrap_or_default()
}

#[derive(Deserialize)]
pub struct ProfileBody {
    handle: Option<String>,
    hide_constellation: Option<bool>,
}

pub async fn update_profile(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Json(body): Json<ProfileBody>,
) -> ApiResult {
    require_web_session(&identity)?;
    let user = identity.user_id.as_str();
    if let Some(handle) = body.handle {
        let handle = handle.trim().to_lowercase();
        if !valid_handle(&handle) {
            return Err(ApiError::bad_request(
                "de 2 a 32 letras minúsculas, números, _ o punto, y no solo números",
            ));
        }
        if !state
            .db
            .set_handle(user, &handle)
            .map_err(ApiError::internal)?
        {
            return Err(ApiError::conflict("ese nombre ya lo tiene otra cuenta"));
        }
    }
    if let Some(hide) = body.hide_constellation {
        state
            .db
            .set_hide_constellation(user, hide)
            .map_err(ApiError::internal)?;
        state
            .constellations
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(user);
    }
    let (handle, hidden) = state.db.profile(user).map_err(ApiError::internal)?;
    Ok(Json(
        json!({ "handle": handle, "hide_constellation": hidden }),
    ))
}
