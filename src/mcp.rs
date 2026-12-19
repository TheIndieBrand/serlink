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

const INSTRUCTIONS: &str = "Este es el cerebro Markdown de SerLink, una cuenta privada. Antes de escribir, busca conocimiento existente con search_notes y, si existe, lee 'Sistema/Protocolo IA'. Prefiere append_note sobre write_note para no destruir contenido. Enlaza siempre con [[wikilinks]] a notas existentes o pendientes. No borres ni renombres notas sin confirmación explícita del humano.";

pub fn tools() -> Value {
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
            "description": "Resumen del cerebro: notas, enlaces, etiquetas, palabras y huérfanas.",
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

fn handle_one(index: &Index, request: &Value) -> Option<Value> {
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
            match call_tool(index, name, &args) {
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

fn handle_value(index: &Index, value: &Value) -> Vec<Value> {
    if let Some(array) = value.as_array() {
        array
            .iter()
            .filter_map(|item| handle_one(index, item))
            .collect()
    } else {
        handle_one(index, value).into_iter().collect()
    }
}

pub async fn http_handler(
    State(state): State<Arc<AppState>>,
    Extension(identity): Extension<Identity>,
    Json(value): Json<Value>,
) -> Response {
    let Ok(index) = state.brain(&identity.user_id) else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "no se pudo abrir el cerebro" })),
        )
            .into_response();
    };
    let responses = handle_value(&index, &value);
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

pub async fn run_stdio(index: Arc<Index>) -> anyhow::Result<()> {
    let stdin = tokio::io::stdin();
    let mut lines = BufReader::new(stdin).lines();
    let mut stdout = tokio::io::stdout();
    tracing::info!("servidor MCP escuchando por stdio");
    while let Some(line) = lines.next_line().await? {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(value) => {
                for response in handle_value(&index, &value) {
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
