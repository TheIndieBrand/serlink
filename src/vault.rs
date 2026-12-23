use anyhow::{Context, Result, bail};
use chrono::Local;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;

/// The write would leave the account above its storage limit.
#[derive(Debug)]
pub struct QuotaExceeded {
    pub used: u64,
    pub limit: u64,
}

impl std::fmt::Display for QuotaExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.limit == 0 {
            return write!(f, "no queda espacio en el cerebro de quien lo comparte");
        }
        let mb = |bytes: u64| format!("{:.1}", bytes as f64 / 1_048_576.0).replace('.', ",");
        write!(
            f,
            "no queda espacio en el cerebro ({} de {} MB). Borra o acorta notas para hacer sitio",
            mb(self.used),
            mb(self.limit)
        )
    }
}

impl std::error::Error for QuotaExceeded {}

/// Storage shared by every brain of one account: one limit, one write lock.
pub struct Account {
    pub root: PathBuf,
    /// Storage limit in bytes; 0 means unlimited.
    limit: AtomicU64,
    /// Serializes writes so two of them cannot both fit in the last free bytes.
    writing: Mutex<()>,
}

impl Account {
    pub fn new(root: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            root,
            limit: AtomicU64::new(0),
            writing: Mutex::new(()),
        })
    }

    pub fn set_limit(&self, bytes: u64) {
        self.limit.store(bytes, Ordering::Relaxed);
    }

    pub fn limit(&self) -> u64 {
        self.limit.load(Ordering::Relaxed)
    }

    /// Bytes on disk across every brain of the account, attachments included.
    pub fn usage(&self) -> u64 {
        WalkDir::new(&self.root)
            .follow_links(false)
            .into_iter()
            .flatten()
            .filter(|entry| entry.file_type().is_file())
            .filter_map(|entry| entry.metadata().ok())
            .map(|meta| meta.len())
            .sum()
    }
}

/// A Markdown vault: the source of truth is a directory full of `.md` files.
/// A shared node is a vault too, rooted at the shared folder (or holding a
/// single note), so nothing outside it can be listed, searched or linked.
#[derive(Clone)]
pub struct Vault {
    pub root: PathBuf,
    pub daily_dir: String,
    pub account: Arc<Account>,
    /// Only this note is visible (a shared single note).
    pub only: Option<String>,
    /// Seen through a share: hides account details and unresolved links.
    pub shared: bool,
    /// Appended to `/api/files/...` URLs so attachments load from this brain.
    pub files_query: String,
}

impl Vault {
    pub fn new(
        root: impl Into<PathBuf>,
        daily_dir: impl Into<String>,
        account: Arc<Account>,
    ) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root)
            .with_context(|| format!("no se pudo crear el vault en {}", root.display()))?;
        Self::open(root, daily_dir, account)
    }

    /// Open an existing directory without creating it.
    pub fn open(
        root: impl Into<PathBuf>,
        daily_dir: impl Into<String>,
        account: Arc<Account>,
    ) -> Result<Self> {
        let root = root.into();
        let root = fs::canonicalize(&root)
            .with_context(|| format!("no se pudo resolver el vault {}", root.display()))?;
        Ok(Self {
            root,
            daily_dir: normalize_rel(&daily_dir.into())?,
            account,
            only: None,
            shared: false,
            files_query: String::new(),
        })
    }

    pub fn limit(&self) -> u64 {
        self.account.limit()
    }

    pub fn usage(&self) -> u64 {
        self.account.usage()
    }

    /// Growing needs room; shrinking a note is always allowed, even over the limit.
    fn ensure_room(&self, path: &Path, new: u64) -> Result<()> {
        let limit = self.limit();
        let old = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if limit == 0 || new <= old {
            return Ok(());
        }
        let used = self.usage();
        if used.saturating_sub(old) + new > limit {
            let error = if self.shared {
                QuotaExceeded { used: 0, limit: 0 }
            } else {
                QuotaExceeded { used, limit }
            };
            return Err(error.into());
        }
        Ok(())
    }

    fn visible(&self, rel: &str) -> bool {
        self.only.as_deref().is_none_or(|only| only == rel)
    }

    /// Normalize a user supplied relative path, rejecting anything that could escape the vault.
    pub fn safe_path(&self, input: &str) -> Result<PathBuf> {
        let rel = normalize_rel(input)?;
        if self.only.is_some() {
            bail!("fuera de lo compartido");
        }
        self.path_for(&rel)
    }

    pub fn path_for(&self, rel: &str) -> Result<PathBuf> {
        let mut p = self.root.clone();
        for part in rel.split('/') {
            p.push(part);
        }
        self.ensure_within(&p)?;
        Ok(p)
    }

    /// Never creates anything: reads of missing paths must not leave folders behind.
    fn ensure_within(&self, p: &Path) -> Result<()> {
        let mut probe = p;
        while !probe.exists() {
            probe = probe
                .parent()
                .ok_or_else(|| anyhow::anyhow!("ruta fuera del vault"))?;
        }
        let canonical = fs::canonicalize(probe)
            .with_context(|| format!("no se pudo resolver {}", probe.display()))?;
        if !canonical.starts_with(&self.root) {
            bail!("ruta fuera del vault");
        }
        Ok(())
    }

    pub fn note_path(&self, input: &str) -> Result<(String, PathBuf)> {
        let mut rel = normalize_rel(input)?;
        if !rel.to_lowercase().ends_with(".md") {
            rel.push_str(".md");
        }
        if !rel.ends_with(".md") {
            bail!("solo se admiten notas .md");
        }
        if !self.visible(&rel) {
            bail!("fuera de lo compartido");
        }
        let p = self.path_for(&rel)?;
        Ok((rel, p))
    }

    pub fn read_note(&self, input: &str) -> Result<(String, String)> {
        let (rel, path) = self.note_path(input)?;
        let meta = fs::metadata(&path).with_context(|| format!("no existe la nota {}", rel))?;
        if meta.len() > 16 * 1024 * 1024 {
            bail!("la nota es demasiado grande");
        }
        let content =
            fs::read_to_string(&path).with_context(|| format!("no se pudo leer {}", rel))?;
        Ok((rel, content))
    }

    pub fn write_note(&self, input: &str, content: &str) -> Result<String> {
        let (rel, path) = self.note_path(input)?;
        if path.exists() && path.is_dir() {
            bail!("la ruta es un directorio");
        }
        self.write_atomic(&path, content)?;
        Ok(rel)
    }

    /// Write only if the note still matches `base` (its hash when it was read).
    pub fn write_note_if(&self, input: &str, content: &str, base: Option<&str>) -> Result<String> {
        let (rel, path) = self.note_path(input)?;
        if path.is_dir() {
            bail!("la ruta es un directorio");
        }
        let _guard = self
            .account
            .writing
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(base) = base {
            let current = fs::read(&path)
                .map(|bytes| content_hash(&bytes))
                .unwrap_or_default();
            if current != base {
                return Err(Conflict.into());
            }
        }
        self.write_locked(&path, content.as_bytes())?;
        Ok(rel)
    }

    pub fn create_note(&self, input: &str, content: &str) -> Result<String> {
        let (rel, path) = self.note_path(input)?;
        if path.exists() {
            bail!("ya existe una nota en {}", rel);
        }
        self.write_atomic(&path, content)?;
        Ok(rel)
    }

    fn write_atomic(&self, path: &Path, content: &str) -> Result<()> {
        let _guard = self
            .account
            .writing
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        self.write_locked(path, content.as_bytes())
    }

    /// Attachments and other files that are not notes.
    pub fn write_file(&self, input: &str, bytes: &[u8]) -> Result<String> {
        let rel = normalize_rel(input)?;
        let lower = rel.to_lowercase();
        if lower.ends_with(".md") || lower.ends_with(".markdown") {
            bail!("las notas se guardan con /api/notes");
        }
        let path = self.safe_path(&rel)?;
        if path.is_dir() {
            bail!("la ruta es un directorio");
        }
        let _guard = self
            .account
            .writing
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        self.write_locked(&path, bytes)?;
        Ok(rel)
    }

    pub fn delete_file(&self, input: &str) -> Result<String> {
        let rel = normalize_rel(input)?;
        let path = self.safe_path(&rel)?;
        if !path.is_file() {
            bail!("no existe el archivo {rel}");
        }
        fs::remove_file(&path)?;
        Ok(rel)
    }

    /// Every file, for clients that keep a copy in sync.
    pub fn manifest(&self) -> Vec<FileEntry> {
        let mut out = Vec::new();
        for entry in WalkDir::new(&self.root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| !e.file_name().to_str().is_some_and(|s| s.starts_with('.')))
            .flatten()
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(rel) = entry.path().strip_prefix(&self.root) else {
                continue;
            };
            let Some(rel) = rel.to_str().map(|r| r.replace('\\', "/")) else {
                continue;
            };
            if !self.visible(&rel) && self.only.is_some() {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let note = rel.to_lowercase().ends_with(".md");
            let hash = if note && meta.len() <= 16 * 1024 * 1024 {
                fs::read(entry.path()).ok().map(|b| content_hash(&b))
            } else {
                None
            };
            out.push(FileEntry {
                path: rel,
                size: meta.len(),
                mtime,
                note,
                hash,
            });
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }

    fn write_locked(&self, path: &Path, content: &[u8]) -> Result<()> {
        self.ensure_within(path)?;
        self.ensure_room(path, content.len() as u64)?;
        let parent = path.parent().unwrap_or(&self.root);
        fs::create_dir_all(parent)?;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = parent.join(format!(".serlink-{nonce}.tmp"));
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(content)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn delete_note(&self, input: &str) -> Result<String> {
        let (rel, path) = self.note_path(input)?;
        if !path.exists() {
            bail!("no existe la nota {}", rel);
        }
        fs::remove_file(&path)?;
        Ok(rel)
    }

    pub fn rename_note(&self, from: &str, to: &str) -> Result<(String, String)> {
        let (from_rel, from_path) = self.note_path(from)?;
        let (to_rel, to_path) = self.note_path(to)?;
        if !from_path.exists() {
            bail!("no existe la nota {}", from_rel);
        }
        self.ensure_within(&to_path)?;
        if to_path.exists() {
            bail!("ya existe una nota en {}", to_rel);
        }
        if let Some(parent) = to_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&from_path, &to_path)?;
        Ok((from_rel, to_rel))
    }

    pub fn append_note(&self, input: &str, content: &str) -> Result<String> {
        let (rel, path) = self.note_path(input)?;
        let existing = if path.exists() {
            fs::read_to_string(&path)?
        } else {
            String::new()
        };
        let mut out = existing;
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(content);
        if !out.ends_with('\n') {
            out.push('\n');
        }
        self.write_atomic(&path, &out)?;
        Ok(rel)
    }

    /// All markdown files, as (relative path, absolute path, size, mtime seconds).
    pub fn scan(&self) -> Vec<ScannedNote> {
        let mut out = Vec::new();
        for entry in WalkDir::new(&self.root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                !e.file_name()
                    .to_str()
                    .map(|s| s.starts_with('.'))
                    .unwrap_or(false)
            })
            .flatten()
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            if ext != "md" && ext != "markdown" {
                continue;
            }
            let Ok(rel) = path.strip_prefix(&self.root) else {
                continue;
            };
            let Some(rel) = rel.to_str() else { continue };
            let rel = rel.replace('\\', "/");
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            if meta.len() > 16 * 1024 * 1024 {
                continue;
            }
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            if !self.visible(&rel) {
                continue;
            }
            out.push(ScannedNote {
                rel,
                path: path.to_path_buf(),
                size: meta.len(),
                mtime,
            });
        }
        out.sort_by(|a, b| a.rel.cmp(&b.rel));
        out
    }

    pub fn exists(&self, input: &str) -> bool {
        self.note_path(input)
            .map(|(_, p)| p.exists())
            .unwrap_or(false)
    }

    /// Create the daily note for the given local date, seeding it from the template if present.
    pub fn daily_note(&self, date: Option<chrono::NaiveDate>) -> Result<(String, String)> {
        let date = date.unwrap_or_else(|| Local::now().date_naive());
        let rel = format!("{}/{}.md", self.daily_dir, date.format("%Y-%m-%d"));
        let (rel, path) = self.note_path(&rel)?;
        if path.exists() {
            let content = fs::read_to_string(&path)?;
            return Ok((rel, content));
        }

        let template = self
            .note_path("Plantillas/Diario")
            .ok()
            .filter(|(_, p)| p.exists())
            .and_then(|(_, p)| fs::read_to_string(p).ok());

        let prev = date.pred_opt().map(|d| d.format("%Y-%m-%d").to_string());
        let next = date.succ_opt().map(|d| d.format("%Y-%m-%d").to_string());
        let prev_link = prev
            .as_ref()
            .map(|d| format!("[[{d}]]"))
            .unwrap_or_default();
        let next_link = next
            .as_ref()
            .map(|d| format!("[[{d}]]"))
            .unwrap_or_default();
        let content = match template {
            Some(t) => t
                .replace("{{date}}", &date.format("%Y-%m-%d").to_string())
                .replace("{{fecha}}", &date.format("%d/%m/%Y").to_string())
                .replace("{{title}}", &date.format("%Y-%m-%d").to_string())
                .replace("{{prev_link}}", &prev_link)
                .replace("{{next_link}}", &next_link)
                .replace("{{prev}}", prev.as_deref().unwrap_or(""))
                .replace("{{next}}", next.as_deref().unwrap_or("")),
            None => {
                let mut c = format!(
                    "---\ntitle: {d}\ndate: {d}\ntags: [diario]\n---\n\n# {d}\n\n",
                    d = date.format("%Y-%m-%d")
                );
                if let Some(p) = &prev {
                    c.push_str(&format!("← [[{}]]", p));
                }
                if let Some(n) = &next {
                    c.push_str(&format!(" · [[{}]] →", n));
                }
                c.push_str("\n\n## Notas\n\n\n## Ideas\n\n\n## Hecho\n\n");
                c
            }
        };
        self.write_atomic(&path, &content)?;
        Ok((rel, content))
    }

    /// Seed a fresh vault with a small, useful starting point.
    pub fn seed_if_empty(&self) -> Result<usize> {
        let has_notes = self
            .scan()
            .iter()
            .any(|n| !n.rel.starts_with("Plantillas/"));
        if has_notes {
            return Ok(0);
        }
        let mut created = 0;
        for (rel, content) in SEED_NOTES {
            let (_, path) = self.note_path(rel)?;
            if path.exists() {
                continue;
            }
            self.write_atomic(&path, content)?;
            created += 1;
        }
        Ok(created)
    }
}

/// The note changed since it was read.
#[derive(Debug)]
pub struct Conflict;

impl std::fmt::Display for Conflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "la nota ha cambiado desde que la abriste")
    }
}

impl std::error::Error for Conflict {}

#[derive(serde::Serialize)]
pub struct FileEntry {
    pub path: String,
    pub size: u64,
    pub mtime: u64,
    pub note: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

/// Short content hash used for conflict checks and sync.
pub fn content_hash(bytes: &[u8]) -> String {
    crate::login::sha256_bytes(bytes)[..16].to_string()
}

pub struct ScannedNote {
    pub rel: String,
    pub path: PathBuf,
    pub size: u64,
    pub mtime: u64,
}

/// Validate and normalize a relative path. Rejects absolute paths, `..` and dotfiles.
pub fn normalize_rel(input: &str) -> Result<String> {
    let cleaned = input.trim().replace('\\', "/");
    if cleaned.is_empty() {
        bail!("ruta vacía");
    }
    if cleaned.starts_with('/') {
        bail!("no se admiten rutas absolutas");
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in cleaned.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            bail!("no se admite '..' en la ruta");
        }
        if part.starts_with('.') {
            bail!("no se admiten archivos o carpetas ocultas");
        }
        if part.contains('\0') {
            bail!("ruta inválida");
        }
        if part.len() > 200 {
            bail!("componente de ruta demasiado largo");
        }
        parts.push(part);
    }
    if parts.is_empty() {
        bail!("ruta vacía");
    }
    Ok(parts.join("/"))
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

const SEED_NOTES: &[(&str, &str)] = &[
    (
        "Inicio.md",
        r#"---
title: Inicio
tags:
  - mapa
---

# Inicio

Tu segundo cerebro, en Markdown, bajo tu control. Todo lo que hay aquí son archivos
`.md` normales: puedes editarlos desde la web, desde un editor de texto o desde una IA.

## Puntos de entrada

- [[Protocolo IA]] — cómo deben leer y escribir aquí los agentes.
- [[Convenciones]] — nombres, carpetas, etiquetas y frontmatter.
- [[Primeros pasos]] — el flujo básico para empezar hoy.

## Zonas del cerebro

| Carpeta | Para qué |
| --- | --- |
| `Proyectos/` | Estado vivo de cada proyecto. |
| `Ideas/` | Chispas, ocurrencias, hipótesis. |
| `Referencias/` | Fuentes, apuntes de libros y enlaces. |
| `Personas/` | Gente, contexto y conversaciones. |
| `Decisiones/` | Decisiones con fecha y motivo. |
| `Diario/` | Notas diarias, una por día. |
| `Sistema/` | Cómo funciona el cerebro. |

## Regla de oro

>Cada nota debe estar enlazada con al menos otra. Un cerebro no son cajas sueltas: son caminos.

Si algo no está enlazado, probablemente está muerto. Búscalo y conéctalo.
"#,
    ),
    (
        "Sistema/Protocolo IA.md",
        r#"---
title: Protocolo IA
tags:
  - sistema
  - ia
---

# Protocolo IA

Instrucciones para cualquier agente (Claude, GPT, Codex, un script…) que use este cerebro.

## Antes de escribir

1. `search_notes` con las palabras clave del tema.
2. Lee lo que ya existe con `read_note`. No dupliques conocimiento.
3. Si hay una nota canónica, **añade** en ella (`append_note`); no crees otra casi igual.

## Cómo escribir una nota

- Título descriptivo y específico: `Reunión con Ana 2026-12-11`, no `Notas`.
- Frontmatter mínimo:

```markdown
---
title: Título legible
tags: [proyecto, decision]
date: 2026-12-11
---
```

- Un H1 que repita el título y secciones H2 cortas.
- Enlaza siempre con `[[Nombre exacto de otra nota]]`. Si mencionas una entidad que debería
  tener nota, enlázala aunque aún no exista: la marca como pendiente.
- Escribe una idea por nota. Si una nota crece demasiado, sepárala y enlaza.
- Fechas siempre en ISO 8601: `2026-12-11`.

## Dónde va cada cosa

- Evento del día → nota en `Diario/YYYY-MM-DD.md` (o `daily_note`).
- Estado de un proyecto → `Proyectos/Nombre del proyecto.md`.
- Decisión → `Decisiones/YYYY-MM-DD Tema.md`, con contexto, alternativas y porqué.
- Persona → `Personas/Nombre.md` con relación, contexto y última conversación.
- Fuente → `Referencias/Título.md` con enlace, autor y tus conclusiones.

## Herramientas MCP

- `list_notes` / `search_notes` — explorar.
- `read_note` — leer una nota completa.
- `write_note` — crear o reemplazar.
- `append_note` — añadir sin destruir (preferido para notas existentes).
- `move_note`, `delete_note` (este último exige `confirm: true`).
- `get_backlinks` — ver quién apunta a una nota.
- `daily_note` — abrir/crear el día de hoy.
- `list_tags`, `graph`, `recent_notes` — orientarse.

## Límites

- No borres notas sin que el humano lo pida explícitamente.
- No renombres carpetas ni notas canónicas por gusto.
- No metas secretos, tokens ni contraseñas en las notas.
- Si dudas, deja una nota con la pregunta y enlázala; no inventes.
"#,
    ),
    (
        "Sistema/Convenciones.md",
        r#"---
title: Convenciones
tags:
  - sistema
---

# Convenciones

## Nombres de archivo

- Sin tildes, sin `ñ`, sin espacios raros: `Reunion con Ana.md` (el título puede llevar tildes).
- Singular y concreto: `Personas/Ana.md`, no `Personas/Anas.md`.
- Fechas al principio cuando ordenan: `2026-12-11 Lanzamiento.md`.
- Extension `.md`, siempre.

## Carpetas

```
Inicio.md
Diario/
Proyectos/
Ideas/
Referencias/
Personas/
Decisiones/
Sistema/
Plantillas/
```

Puedes añadir carpetas, pero mantén estas como raíces conocidas.

## Frontmatter

```yaml
---
title: Título legible
tags: [proyecto, ia]
aliases: [otro nombre]
date: 2026-12-11
---
```

Campos usados por SerLink: `title`, `tags`, `aliases`, `date`.

## Etiquetas

- Minúsculas, sin `#`, separadas por `-`: `machine-learning`, `decision`.
- De tipo, no de tema: `proyecto`, `persona`, `idea`, `referencia`, `decision`, `diario`, `sistema`, `mapa`.
- El tema va en el título y en los enlaces; la etiqueta dice **qué clase de cosa** es.

## Enlaces

- Wikilink: `[[Personas/Ana]]` o, si el nombre es único, `[[Ana]]`.
- Alias: `[[Ana|mi jefa]]`.
- Sección: `[[Protocolo IA#Antes de escribir]]`.
- Enlaces externos en Markdown normal: `[texto](https://...)`.
"#,
    ),
    (
        "Sistema/Primeros pasos.md",
        r#"---
title: Primeros pasos
tags:
  - sistema
---

# Primeros pasos

1. **Crea tu primera nota** con el botón `+` de la barra lateral.
2. **Enlaza** escribiendo `[[` y eligiendo una nota del autocompletado.
3. **Abre el grafo** (barra lateral) para ver cómo se conecta todo.
4. **Abre el diario** y apunta lo que ha pasado hoy.
5. **Conecta una IA** por MCP y pídele que lea [[Protocolo IA]] antes de escribir.

## Atajos

| Atajo | Acción |
| --- | --- |
| `Ctrl/Cmd + K` | Buscar notas y comandos |
| `Ctrl/Cmd + S` | Guardar ahora |
| `Ctrl/Cmd + E` | Alternar edición / vista previa |
| `Alt + N` | Nueva nota |
| `Esc` | Cerrar paneles |

## La idea

SerLink no es una app cerrada: es una carpeta con Markdown y un servidor pequeño.
Tus notas sobreviven a la app. Eso es el punto.
"#,
    ),
    (
        "Plantillas/Diario.md",
        r#"---
date: {{date}}
tags: [diario]
---

# {{date}}

← {{prev_link}} · {{next_link}} →

## Notas

- 

## Ideas

- 

## Hecho

- 
"#,
    ),
];

#[cfg(test)]
mod quota_tests {
    use super::*;

    #[test]
    fn limits_growth_but_never_shrinking() {
        let dir = std::env::temp_dir().join(format!("serlink-q-{}", crate::auth::random_token()));
        let vault = Vault::new(dir.join("vault"), "Diario", Account::new(dir.clone())).unwrap();
        vault.write_note("a", &"x".repeat(600)).unwrap();
        vault.account.set_limit(1000);
        vault.write_note("b", &"x".repeat(400)).unwrap();
        assert_eq!(vault.usage(), 1000);

        let error = vault.append_note("a", "y").unwrap_err();
        assert!(error.is::<QuotaExceeded>());
        assert!(vault.create_note("c", "z").is_err());
        assert_eq!(vault.usage(), 1000);

        // Over the limit (Plus ended): reading and trimming still work.
        vault.account.set_limit(500);
        vault.write_note("a", &"x".repeat(550)).unwrap();
        assert!(vault.write_note("a", &"x".repeat(560)).is_err());
        vault.delete_note("b").unwrap();
        vault.write_note("a", "x").unwrap();
        vault.write_note("b", &"x".repeat(499)).unwrap();

        fs::remove_dir_all(dir).ok();
    }
}

#[cfg(test)]
mod share_tests {
    use super::*;

    #[test]
    fn shared_views_stay_inside() {
        let dir = std::env::temp_dir().join(format!("serlink-s-{}", crate::auth::random_token()));
        let account = Account::new(dir.clone());
        let vault = Vault::new(dir.join("vault"), "Diario", account.clone()).unwrap();
        vault.write_note("Publico/a", "# A [[Secreto]]").unwrap();
        vault.write_note("Publico2/b", "fuera").unwrap();
        vault.write_note("Secreto", "privado").unwrap();

        let folder = Vault::open(vault.root.join("Publico"), "Diario", account.clone()).unwrap();
        assert_eq!(folder.scan().len(), 1);
        assert!(folder.read_note("../Secreto").is_err());
        assert!(folder.safe_path("../Publico2/b.md").is_err());

        let mut single = Vault::open(vault.root.clone(), "Diario", account).unwrap();
        single.only = Some("Secreto.md".into());
        assert_eq!(single.scan().len(), 1);
        assert!(single.read_note("Publico/a").is_err());
        assert!(single.safe_path("Secreto.md").is_err());

        // Reading something missing must not create folders.
        assert!(vault.read_note("No/Existe").is_err());
        assert!(!vault.root.join("No").exists());

        let hash = content_hash(b"privado");
        assert!(vault.write_note_if("Secreto", "v2", Some("otro")).is_err());
        vault.write_note_if("Secreto", "v2", Some(&hash)).unwrap();
        fs::remove_dir_all(dir).ok();
    }
}
