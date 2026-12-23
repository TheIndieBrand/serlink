use crate::AppState;
use crate::auth::Identity;
use crate::index::Index;
use axum::{
    Extension, Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub(crate) const PROTOCOL_VERSION: &str = "2025-06-18";

const INSTRUCTIONS: &str = "Este es el cerebro Markdown de SerLink, una cuenta privada. Puede tener varios cerebros y partes que otras personas le compartieron: list_brains los enumera y cada herramienta acepta brain (por defecto el principal). Antes de escribir, busca conocimiento existente con search_notes y, si existe, lee 'Sistema/Protocolo IA'. Prefiere append_note sobre write_note para no destruir contenido. Enlaza siempre con [[wikilinks]] a notas existentes o pendientes. No borres ni renombres notas sin confirmación explícita del humano.";

pub fn tools() -> Value {
    let mut tools = base_tools();
    let brain = json!({
        "type": "string",
        "description": "Cerebro o parte compartida (ref de list_brains). Por defecto, el principal."
    });
    if let Some(list) = tools.as_array_mut() {
        for tool in list.iter_mut() {
            if let Some(props) = tool
                .pointer_mut("/inputSchema/properties")
                .and_then(Value::as_object_mut)
            {
                props.insert("brain".into(), brain.clone());
            }
        }
        list.push(json!({
            "name": "list_brains",
            "description": "Enumera los cerebros de la cuenta y las partes que otras personas le compartieron, con su ref y si se puede escribir.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }));
    }
    tools
}

fn base_tools() -> Value {
    json!([
        {
            "name": "list_notes",
            "description": "Lista las notas del cerebro (ruta, título y etiquetas). Puedes filtrar por carpeta.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "folder": { "type": "string", "description": "Prefijo de carpeta, p. ej. 'Proyectos'. Opcional." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 2000, "description": "Máximo de notas a devolver (por defecto 500)." }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "search_notes",
            "description": "Busca por texto en títulos y contenido. Devuelve ruta, título y un fragmento.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Palabras a buscar." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Máximo de resultados (por defecto 20)." }
                },
                "required": ["query"],
                "additionalProperties": false
            }
        },
        {
            "name": "read_note",
            "description": "Lee el contenido Markdown completo de una nota.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Ruta relativa, con o sin .md, p. ej. 'Proyectos/Serlink'." }
                },
                "required": ["path"],
                "additionalProperties": false
            }
        },
        {
            "name": "write_note",
            "description": "Crea o reemplaza por completo una nota. Usa append_note si la nota ya existe y solo quieres añadir.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Ruta relativa de la nota." },
                    "content": { "type": "string", "description": "Contenido Markdown completo." }
                },
                "required": ["path", "content"],
                "additionalProperties": false
            }
        },
        {
            "name": "append_note",
            "description": "Añade contenido al final de una nota (la crea si no existe). Preferido para notas existentes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Ruta relativa de la nota." },
                    "content": { "type": "string", "description": "Markdown a añadir." }
                },
                "required": ["path", "content"],
                "additionalProperties": false
            }
        },
        {
            "name": "create_note",
            "description": "Crea una nota nueva; falla si ya existe.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Ruta relativa de la nota." },
                    "content": { "type": "string", "description": "Contenido Markdown inicial. Opcional." }
                },
                "required": ["path"],
                "additionalProperties": false
            }
        },
        {
            "name": "delete_note",
            "description": "Borra una nota. Requiere confirm: true de forma explícita.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Ruta relativa de la nota." },
                    "confirm": { "type": "boolean", "description": "Debe ser true." }
                },
                "required": ["path", "confirm"],
                "additionalProperties": false
            }
        },
        {
            "name": "move_note",
            "description": "Mueve o renombra una nota. Los enlaces existentes no se reescriben automáticamente.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "from": { "type": "string", "description": "Ruta actual." },
                    "to": { "type": "string", "description": "Ruta nueva." }
                },
                "required": ["from", "to"],
                "additionalProperties": false
            }
        },
        {
            "name": "get_backlinks",
            "description": "Lista las notas que enlazan a una nota dada.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Ruta relativa de la nota." }
                },
                "required": ["path"],
                "additionalProperties": false
            }
        },
        {
            "name": "daily_note",
            "description": "Abre (y crea si hace falta) la nota diaria de una fecha. Sin fecha usa hoy.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "date": { "type": "string", "description": "Fecha YYYY-MM-DD. Opcional." }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "list_tags",
            "description": "Lista las etiquetas del cerebro con su número de notas.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "recent_notes",
            "description": "Notas modificadas más recientemente.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100 }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "graph",
            "description": "Devuelve el grafo de notas (nodos y enlaces) para orientarse.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "vault_stats",
            "description": "Resumen del cerebro: notas, enlaces, etiquetas, palabras, huérfanas y espacio usado.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }
    ])
}

fn arg_str(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("falta el argumento '{key}'"))
}

fn opt_str(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty())
}

fn opt_usize(args: &Value, key: &str, default: usize) -> usize {
    args.get(key)
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(default)
}

pub fn call_tool(index: &Index, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "list_notes" => {
            let folder = opt_str(args, "folder")
                .unwrap_or_default()
                .trim_matches('/')
                .to_string();
            let limit = opt_usize(args, "limit", 500).clamp(1, 2000);
            let mut notes: Vec<Value> = index
                .metas()
                .into_iter()
                .filter(|n| folder.is_empty() || n.path.starts_with(&format!("{folder}/")))
                .take(limit)
                .map(|n| {
                    json!({
                        "path": n.path,
                        "title": n.title,
                        "tags": n.tags,
                    })
                })
                .collect();
            if notes.len() == limit {
                notes.push(json!({"nota": format!("resultado limitado a {limit}; usa folder o search_notes para afinar")}));
            }
            serde_json::to_string_pretty(&notes).map_err(|e| e.to_string())
        }
        "search_notes" => {
            let query = arg_str(args, "query")?;
            let limit = opt_usize(args, "limit", 20).clamp(1, 100);
            let hits = index.search(&query, limit);
            serde_json::to_string_pretty(&hits).map_err(|e| e.to_string())
        }
        "read_note" => {
            let path = arg_str(args, "path")?;
            let (_, content) = index.vault.read_note(&path).map_err(|e| e.to_string())?;
            Ok(content)
        }
        "write_note" => {
            let path = arg_str(args, "path")?;
            let content = arg_str(args, "content")?;
            let rel = index
                .vault
                .write_note(&path, &content)
                .map_err(|e| e.to_string())?;
            index.refresh_note(&rel);
            let note = index.get(&rel);
            let backlinks = index.backlinks(&rel).len();
            Ok(match note {
                Some(n) => format!(
                    "Guardada «{}» en {} ({} enlaces salientes, {} backlinks).",
                    n.title,
                    rel,
                    n.resolved.len(),
                    backlinks
                ),
                None => format!("Guardada en {rel}."),
            })
        }
        "append_note" => {
            let path = arg_str(args, "path")?;
            let content = arg_str(args, "content")?;
            let rel = index
                .vault
                .append_note(&path, &content)
                .map_err(|e| e.to_string())?;
            index.refresh_note(&rel);
            Ok(format!("Contenido añadido a {rel}."))
        }
        "create_note" => {
            let path = arg_str(args, "path")?;
            let content = opt_str(args, "content").unwrap_or_default();
            let content = if content.trim().is_empty() {
                let title = path
                    .rsplit('/')
                    .next()
                    .unwrap_or(&path)
                    .trim_end_matches(".md");
                format!("# {title}\n\n")
            } else {
                content
            };
            let rel = index
                .vault
                .create_note(&path, &content)
                .map_err(|e| e.to_string())?;
            index.refresh_note(&rel);
            Ok(format!("Nota creada en {rel}."))
        }
        "delete_note" => {
            let path = arg_str(args, "path")?;
            let confirm = args
                .get("confirm")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if !confirm {
                return Err(
                    "borrado cancelado: pasa confirm: true solo si el humano lo ha pedido"
                        .to_string(),
                );
            }
            let rel = index.vault.delete_note(&path).map_err(|e| e.to_string())?;
            index.refresh_notes(&[&rel]);
            Ok(format!("Nota borrada: {rel}."))
        }
        "move_note" => {
            let from = arg_str(args, "from")?;
            let to = arg_str(args, "to")?;
            let (from, to) = index
                .vault
                .rename_note(&from, &to)
                .map_err(|e| e.to_string())?;
            index.refresh_notes(&[&from, &to]);
            Ok(format!(
                "Movida de {from} a {to}. Revisa los enlaces entrantes."
            ))
        }
        "get_backlinks" => {
            let path = arg_str(args, "path")?;
            let backlinks = index.backlinks(&path);
            serde_json::to_string_pretty(&backlinks).map_err(|e| e.to_string())
        }
        "daily_note" => {
            let date = match opt_str(args, "date") {
                Some(date) => Some(
                    NaiveDate::parse_from_str(&date, "%Y-%m-%d")
                        .map_err(|_| "fecha inválida, usa YYYY-MM-DD".to_string())?,
                ),
                None => None,
            };
            let (rel, content) = index.vault.daily_note(date).map_err(|e| e.to_string())?;
            index.refresh_note(&rel);
            Ok(format!("{rel}\n\n{content}"))
        }
        "list_tags" => {
            let tags = index.tags();
            serde_json::to_string_pretty(&tags).map_err(|e| e.to_string())
        }
        "recent_notes" => {
            let limit = opt_usize(args, "limit", 15).clamp(1, 100);
            let notes = index.recent(limit);
            serde_json::to_string_pretty(&notes).map_err(|e| e.to_string())
        }
        "graph" => {
            let graph = index.graph();
            serde_json::to_string(&graph).map_err(|e| e.to_string())
        }
        "vault_stats" => {
            let stats = index.stats();
            serde_json::to_string_pretty(&stats).map_err(|e| e.to_string())
        }
        _ => Err(format!("herramienta desconocida: {name}")),
    }
}

async fn handle_one(state: &AppState, identity: &Identity, request: &Value) -> Option<Value> {
    let id = request.get("id").cloned();
    let id_value = id.clone().unwrap_or(Value::Null);
    let method = request.get("method").and_then(|m| m.as_str()).unwrap_or("");
    id.as_ref()?;
    let result: Result<Value, (i64, String)> = match method {
        "initialize" => {
            let protocol = request
                .pointer("/params/protocolVersion")
                .and_then(|v| v.as_str())
                .filter(|v| !v.is_empty())
                .unwrap_or(PROTOCOL_VERSION);
            Ok(json!({
                "protocolVersion": protocol,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "serlink", "version": crate::VERSION },
                "instructions": INSTRUCTIONS
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => {
            let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
            let Some(name) = params.get("name").and_then(|v| v.as_str()) else {
                return Some(error_response(id_value, -32602, "falta params.name"));
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match run_tool(state, identity, name, &args).await {
                Ok(text) => Ok(json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": false
                })),
                Err(message) => Ok(json!({
                    "content": [{ "type": "text", "text": message }],
                    "isError": true
                })),
            }
        }
        _ => Err((-32601, format!("método no soportado: {method}"))),
    };
    Some(match result {
        Ok(value) => json!({ "jsonrpc": "2.0", "id": id_value, "result": value }),
        Err((code, message)) => error_response(id_value, code, &message),
    })
}

fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

async fn handle_value(state: &AppState, identity: &Identity, value: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    match value.as_array() {
        Some(array) => {
            for item in array.iter().take(50) {
                out.extend(handle_one(state, identity, item).await);
            }
        }
        None => out.extend(handle_one(state, identity, value).await),
    }
    out
}

/// Tools that change notes, with the paths they touch.
fn written_paths(name: &str, args: &Value) -> Option<Vec<String>> {
    let get = |key: &str| {
        args.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    match name {
        "write_note" | "append_note" | "create_note" | "delete_note" => Some(vec![get("path")]),
        "move_note" => Some(vec![get("from"), get("to")]),
        _ => None,
    }
}

/// Check what the caller may do in the chosen brain, then run the tool there.
async fn run_tool(
    state: &AppState,
    identity: &Identity,
    name: &str,
    args: &Value,
) -> Result<String, String> {
    if name == "list_brains" {
        return list_brains(state, identity).await;
    }
    let reference = opt_str(args, "brain").unwrap_or_else(|| identity.brain.clone());
    if name == "search_notes"
        && opt_str(args, "brain").is_none()
        && reference == crate::spaces::MAIN
    {
        return search_everywhere(state, identity, args).await;
    }
    let acc = state
        .open(identity, &reference)
        .await
        .map_err(|e| e.message)?;
    if let Some(paths) = written_paths(name, args) {
        let mut rels = Vec::new();
        for path in &paths {
            rels.push(
                acc.index
                    .vault
                    .note_path(path)
                    .map_err(|e| e.to_string())?
                    .0,
            );
        }
        if name == "move_note" {
            acc.check_move().map_err(|e| e.message)?;
        }
        if name == "delete_note" && !acc.can_delete() {
            return Err("no puedes borrar aquí".into());
        }
        if name == "delete_note" && !acc.writable {
        } else {
            let refs: Vec<&str> = rels.iter().map(String::as_str).collect();
            acc.check_write(state, identity, &refs)
                .map_err(|e| e.message)?;
        }
    }
    if name == "daily_note" {
        let date = opt_str(args, "date")
            .and_then(|d| NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok())
            .unwrap_or_else(|| chrono::Local::now().date_naive());
        let rel = format!(
            "{}/{}.md",
            acc.index.vault.daily_dir,
            date.format("%Y-%m-%d")
        );
        if !acc.index.vault.exists(&rel) {
            acc.check_write(state, identity, &[&rel])
                .map_err(|e| e.message)?;
        }
    }
    let result = call_tool(&acc.index, name, args)?;
    match name {
        "delete_note" | "move_note" => {
            let from = opt_str(args, if name == "move_note" { "from" } else { "path" })
                .unwrap_or_default();
            if let Ok((from, _)) = acc.index.vault.note_path(&from) {
                let to = opt_str(args, "to")
                    .and_then(|to| acc.index.vault.note_path(&to).ok())
                    .map(|(to, _)| acc.full_path(&to));
                let _ = state.db.move_paths(
                    &acc.owner_id,
                    &acc.brain_id,
                    &acc.full_path(&from),
                    to.as_deref(),
                );
            }
        }
        _ => {}
    }
    Ok(result)
}

async fn list_brains(state: &AppState, identity: &Identity) -> Result<String, String> {
    let user = identity.user_id.as_str();
    let plus = state.plus.refresh(&state.db, user).await;
    let mut out = vec![json!({ "ref": "main", "name": "Principal", "escribir": true })];
    for brain in state.db.brains(user).map_err(|e| e.to_string())? {
        out.push(json!({ "ref": brain.id, "name": brain.name, "escribir": plus }));
    }
    for (share, role) in state.db.joined(user).map_err(|e| e.to_string())? {
        if !state.plus.known(&state.db, &share.owner_id) {
            continue;
        }
        out.push(json!({
            "ref": share.id,
            "name": state.share_name(&share),
            "compartido_por": state.db.user(&share.owner_id).ok().flatten().map(|u| u.name),
            "escribir": role == "edit",
        }));
    }
    serde_json::to_string_pretty(&out).map_err(|e| e.to_string())
}

/// Without `brain`, search covers every brain of the account.
async fn search_everywhere(
    state: &AppState,
    identity: &Identity,
    args: &Value,
) -> Result<String, String> {
    let query = arg_str(args, "query")?;
    let limit = opt_usize(args, "limit", 20).clamp(1, 100);
    let mut refs = vec![crate::spaces::MAIN.to_string()];
    refs.extend(
        state
            .db
            .brains(&identity.user_id)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|b| b.id),
    );
    if refs.len() == 1 {
        let acc = state
            .open(identity, &refs[0])
            .await
            .map_err(|e| e.message)?;
        return serde_json::to_string_pretty(&acc.index.search(&query, limit))
            .map_err(|e| e.to_string());
    }
    let mut hits = Vec::new();
    for reference in refs {
        let Ok(acc) = state.open(identity, &reference).await else {
            continue;
        };
        for hit in acc.index.search(&query, limit) {
            let mut value = json!(hit);
            value["brain"] = json!(acc.reference);
            value["brain_name"] = json!(acc.name);
            hits.push(value);
        }
    }
    hits.sort_by(|a, b| {
        b["score"]
            .as_f64()
            .unwrap_or(0.0)
            .partial_cmp(&a["score"].as_f64().unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits.truncate(limit);
    serde_json::to_string_pretty(&hits).map_err(|e| e.to_string())
}

pub async fn http_handler(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Json(value): Json<Value>,
) -> Response {
    let responses = handle_value(&state, &identity, &value).await;
    if responses.is_empty() {
        return StatusCode::ACCEPTED.into_response();
    }
    if responses.len() == 1 {
        Json(responses.into_iter().next().unwrap()).into_response()
    } else {
        Json(Value::Array(responses)).into_response()
    }
}

pub async fn http_info() -> Response {
    (
        StatusCode::METHOD_NOT_ALLOWED,
        [(
            axum::http::header::ALLOW,
            axum::http::HeaderValue::from_static("POST"),
        )],
        Json(json!({
            "service": "serlink",
            "transport": "mcp",
            "hint": "Envía JSON-RPC 2.0 por POST a /mcp con Authorization: Bearer <token>."
        })),
    )
        .into_response()
}

pub async fn run_stdio(state: Arc<AppState>, user_id: String) -> anyhow::Result<()> {
    let stdin = tokio::io::stdin();
    let mut lines = BufReader::new(stdin).lines();
    let mut stdout = tokio::io::stdout();
    let identity = Identity::local(&user_id);
    tracing::info!("servidor MCP escuchando por stdio");
    while let Some(line) = lines.next_line().await? {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(value) => {
                for response in handle_value(&state, &identity, &value).await {
                    let payload = serde_json::to_string(&response)?;
                    stdout.write_all(payload.as_bytes()).await?;
                    stdout.write_all(b"\n").await?;
                    stdout.flush().await?;
                }
            }
            Err(error) => {
                let response =
                    error_response(Value::Null, -32700, &format!("JSON inválido: {error}"));
                stdout
                    .write_all(serde_json::to_string(&response)?.as_bytes())
                    .await?;
                stdout.write_all(b"\n").await?;
                stdout.flush().await?;
            }
        }
    }
    Ok(())
}

/// Unused but kept handy for clients that want the tool catalogue over REST.
#[allow(dead_code)]
pub fn catalog() -> Value {
    let tools = tools();
    let mut names = HashSet::new();
    if let Some(array) = tools.as_array() {
        for tool in array {
            if let Some(name) = tool.get("name").and_then(|v| v.as_str()) {
                names.insert(name.to_string());
            }
        }
    }
    json!({ "tools": tools, "names": names })
}
