use crate::markdown;
use crate::vault::{Vault, now_secs};
use anyhow::Result;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use regex::Regex;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Clone, Debug)]
pub struct LinkRef {
    pub target: String,
    pub label: String,
    /// true when the link came from `[text](path.md)` instead of `[[wikilink]]`
    pub markdown: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResolvedLink {
    pub target: String,
    pub label: String,
    pub path: Option<String>,
}

impl ResolvedLink {
    pub fn resolved(&self) -> bool {
        self.path.is_some()
    }
}

#[derive(Clone, Debug)]
pub struct Note {
    pub path: String,
    pub stem: String,
    pub title: String,
    pub tags: Vec<String>,
    pub aliases: Vec<String>,
    pub links: Vec<LinkRef>,
    pub resolved: Vec<ResolvedLink>,
    pub content: String,
    pub mtime: u64,
    pub size: u64,
    pub hash: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct NoteMeta {
    pub path: String,
    pub title: String,
    pub tags: Vec<String>,
    pub mtime: u64,
    pub size: u64,
}

impl Note {
    pub fn meta(&self) -> NoteMeta {
        NoteMeta {
            path: self.path.clone(),
            title: self.title.clone(),
            tags: self.tags.clone(),
            mtime: self.mtime,
            size: self.size,
        }
    }
}

struct IndexData {
    notes: BTreeMap<String, Note>,
    lookup: HashMap<String, Vec<String>>,
}

pub struct Index {
    pub vault: Vault,
    inner: RwLock<IndexData>,
    _watcher: Mutex<Option<RecommendedWatcher>>,
}

impl Index {
    pub fn open(vault: Vault) -> Result<Arc<Self>> {
        let index = Arc::new(Self {
            vault,
            inner: RwLock::new(IndexData {
                notes: BTreeMap::new(),
                lookup: HashMap::new(),
            }),
            _watcher: Mutex::new(None),
        });
        index.rebuild()?;
        index.start_watcher()?;
        Ok(index)
    }

    pub fn rebuild(&self) -> Result<usize> {
        let mut notes = BTreeMap::new();
        for scanned in self.vault.scan() {
            match std::fs::read_to_string(&scanned.path) {
                Ok(content) => {
                    let note = parse_note(&scanned.rel, &content, scanned.mtime, scanned.size);
                    notes.insert(note.path.clone(), note);
                }
                Err(err) => {
                    tracing::warn!("no se pudo indexar {}: {err}", scanned.rel);
                }
            }
        }
        let mut data = self.inner.write().unwrap();
        data.notes = notes;
        data.resolve_all();
        Ok(data.notes.len())
    }

    fn start_watcher(self: &Arc<Self>) -> Result<()> {
        let (tx, mut rx) = mpsc::unbounded_channel::<PathBuf>();
        let mut watcher = notify::recommended_watcher(
            move |res: std::result::Result<notify::Event, notify::Error>| {
                if let Ok(event) = res {
                    for path in event.paths {
                        let _ = tx.send(path);
                    }
                }
            },
        )?;
        watcher.watch(&self.vault.root, RecursiveMode::Recursive)?;
        *self._watcher.lock().unwrap() = Some(watcher);

        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            while let Some(first) = rx.recv().await {
                let mut paths = HashSet::new();
                paths.insert(first);
                let deadline = tokio::time::sleep(Duration::from_millis(250));
                tokio::pin!(deadline);
                loop {
                    tokio::select! {
                        next = rx.recv() => {
                            match next {
                                Some(p) => { paths.insert(p); }
                                None => break,
                            }
                        }
                        _ = &mut deadline => break,
                    }
                }
                if let Some(index) = weak.upgrade() {
                    index.refresh_paths(paths);
                }
            }
        });
        Ok(())
    }

    /// Update the index for an explicit set of absolute paths (after an API write).
    pub fn refresh_paths(&self, paths: HashSet<PathBuf>) {
        let mut changed = false;
        let mut data = self.inner.write().unwrap();
        for path in paths {
            let Ok(rel) = path.strip_prefix(&self.vault.root) else {
                continue;
            };
            let Some(rel) = rel.to_str() else { continue };
            let rel = rel.replace('\\', "/");
            if rel.split('/').any(|p| p.starts_with('.'))
                || self.vault.only.as_deref().is_some_and(|only| only != rel)
            {
                continue;
            }
            let is_md = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
                .unwrap_or(false);
            if !is_md {
                continue;
            }
            if path.is_file() {
                match std::fs::read_to_string(&path) {
                    Ok(content) => {
                        let meta = std::fs::metadata(&path).ok();
                        let mtime = meta
                            .as_ref()
                            .and_then(|m| m.modified().ok())
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_secs())
                            .unwrap_or_else(now_secs);
                        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                        let note = parse_note(&rel, &content, mtime, size);
                        data.notes.insert(note.path.clone(), note);
                        changed = true;
                    }
                    Err(err) => {
                        tracing::warn!("lectura fallida de {rel}: {err}");
                    }
                }
            } else if data.notes.remove(&rel).is_some() {
                changed = true;
            }
        }
        if changed {
            data.resolve_all();
        }
    }

    pub fn refresh_note(&self, rel: &str) {
        self.refresh_paths(HashSet::from([self.vault.root.join(rel)]));
    }

    pub fn refresh_notes(&self, rels: &[&str]) {
        self.refresh_paths(rels.iter().map(|r| self.vault.root.join(r)).collect());
    }

    pub fn snapshot(&self) -> Vec<Note> {
        let data = self.inner.read().unwrap();
        data.notes.values().cloned().collect()
    }

    pub fn metas(&self) -> Vec<NoteMeta> {
        let data = self.inner.read().unwrap();
        data.notes.values().map(Note::meta).collect()
    }

    pub fn get(&self, input: &str) -> Option<Note> {
        let rel = self.vault.note_path(input).ok()?.0;
        let data = self.inner.read().unwrap();
        data.notes.get(&rel).cloned()
    }

    pub fn resolve(&self, target: &str, from: &str) -> Option<String> {
        let data = self.inner.read().unwrap();
        data.resolve_target(target, from, false)
    }

    pub fn backlinks(&self, input: &str) -> Vec<NoteMeta> {
        let rel = self
            .vault
            .note_path(input)
            .map(|(r, _)| r)
            .unwrap_or_else(|_| input.to_string());
        let data = self.inner.read().unwrap();
        let mut out: Vec<NoteMeta> = data
            .notes
            .values()
            .filter(|n| n.path != rel && n.resolved.iter().any(|l| l.path.as_deref() == Some(&rel)))
            .map(Note::meta)
            .collect();
        out.sort_by_key(|n| std::cmp::Reverse(n.mtime));
        out
    }

    pub fn recent(&self, limit: usize) -> Vec<NoteMeta> {
        let data = self.inner.read().unwrap();
        let mut out: Vec<NoteMeta> = data.notes.values().map(Note::meta).collect();
        out.sort_by(|a, b| b.mtime.cmp(&a.mtime).then_with(|| a.path.cmp(&b.path)));
        out.truncate(limit);
        out
    }

    pub fn tags(&self) -> Vec<TagCount> {
        let data = self.inner.read().unwrap();
        let mut map: HashMap<String, usize> = HashMap::new();
        for note in data.notes.values() {
            for tag in &note.tags {
                *map.entry(tag.clone()).or_insert(0) += 1;
            }
        }
        let mut out: Vec<TagCount> = map
            .into_iter()
            .map(|(tag, count)| TagCount { tag, count })
            .collect();
        out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.tag.cmp(&b.tag)));
        out
    }

    pub fn notes_with_tag(&self, tag: &str) -> Vec<NoteMeta> {
        let tag = tag.trim_start_matches('#').to_lowercase();
        let data = self.inner.read().unwrap();
        let mut out: Vec<NoteMeta> = data
            .notes
            .values()
            .filter(|n| n.tags.contains(&tag))
            .map(Note::meta)
            .collect();
        out.sort_by_key(|a| a.title.to_lowercase());
        out
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        let tokens: Vec<String> = query
            .to_lowercase()
            .split_whitespace()
            .map(|s| s.trim_matches('"').to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if tokens.is_empty() {
            return Vec::new();
        }
        let data = self.inner.read().unwrap();
        let mut hits = Vec::new();
        for note in data.notes.values() {
            let title_l = note.title.to_lowercase();
            let path_l = note.path.to_lowercase();
            let tags_l = note.tags.join(" ").to_lowercase();
            let body = markdown::strip_frontmatter(&note.content);
            let body_l = body.to_lowercase();
            if !tokens.iter().all(|t| {
                title_l.contains(t)
                    || path_l.contains(t)
                    || tags_l.contains(t)
                    || body_l.contains(t)
            }) {
                continue;
            }
            let mut score = 0f32;
            for token in &tokens {
                if title_l.contains(token) {
                    score += 9.0;
                }
                if path_l.contains(token) {
                    score += 3.0;
                }
                let count = body_l.matches(token).count().min(12);
                score += count as f32;
            }
            let snippet = make_snippet(body, &tokens);
            hits.push(SearchHit {
                path: note.path.clone(),
                title: note.title.clone(),
                tags: note.tags.clone(),
                snippet,
                score,
                mtime: note.mtime,
            });
        }
        hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.mtime.cmp(&a.mtime))
        });
        hits.truncate(limit.clamp(1, 200));
        hits
    }

    pub fn graph(&self) -> Graph {
        let data = self.inner.read().unwrap();
        let mut degree: HashMap<String, usize> = HashMap::new();
        let mut edges: HashSet<(String, String)> = HashSet::new();
        for note in data.notes.values() {
            for link in &note.resolved {
                if let Some(target) = &link.path
                    && target != &note.path
                {
                    edges.insert((note.path.clone(), target.clone()));
                    *degree.entry(target.clone()).or_insert(0) += 1;
                    *degree.entry(note.path.clone()).or_insert(0) += 1;
                }
            }
        }
        let nodes = data
            .notes
            .values()
            .map(|n| GraphNode {
                id: n.path.clone(),
                title: n.title.clone(),
                folder: n
                    .path
                    .rsplit_once('/')
                    .map(|(f, _)| f.to_string())
                    .unwrap_or_default(),
                tags: n.tags.clone(),
                degree: *degree.get(&n.path).unwrap_or(&0),
            })
            .collect();
        let links = edges
            .into_iter()
            .map(|(source, target)| GraphEdge { source, target })
            .collect();
        Graph { nodes, links }
    }

    pub fn stats(&self) -> Stats {
        let data = self.inner.read().unwrap();
        let mut tags = HashSet::new();
        let mut words = 0usize;
        let mut resolved_links = 0usize;
        for note in data.notes.values() {
            tags.extend(note.tags.iter().cloned());
            words += note.content.split_whitespace().count();
            resolved_links += note.resolved.iter().filter(|l| l.resolved()).count();
        }
        let mut linked = HashSet::new();
        for note in data.notes.values() {
            for link in &note.resolved {
                if let Some(target) = &link.path
                    && target != &note.path
                {
                    linked.insert(note.path.clone());
                    linked.insert(target.clone());
                }
            }
        }
        Stats {
            notes: data.notes.len(),
            links: resolved_links,
            tags: tags.len(),
            words,
            orphans: data.notes.len().saturating_sub(linked.len()),
            used_bytes: if self.vault.shared {
                0
            } else {
                self.vault.usage()
            },
            limit_bytes: if self.vault.shared {
                0
            } else {
                self.vault.limit()
            },
        }
    }

    pub fn render(&self, note_path: &str, content: &str) -> String {
        let data = self.inner.read().unwrap();
        let options = markdown::RenderOptions {
            files_query: self.vault.files_query.clone(),
            shared: self.vault.shared,
        };
        markdown::render_with(
            content,
            note_path,
            |target| data.resolve_target(target, note_path, true),
            &options,
        )
    }
}

impl IndexData {
    fn resolve_all(&mut self) {
        let mut lookup: HashMap<String, Vec<String>> = HashMap::new();
        for note in self.notes.values() {
            let mut keys = vec![
                strip_ext(&note.path).to_lowercase(),
                note.stem.to_lowercase(),
                note.title.to_lowercase(),
            ];
            keys.extend(note.aliases.iter().map(|a| a.to_lowercase()));
            for key in keys {
                if key.trim().is_empty() {
                    continue;
                }
                let entry = lookup.entry(key).or_default();
                if !entry.contains(&note.path) {
                    entry.push(note.path.clone());
                }
            }
        }
        for paths in lookup.values_mut() {
            paths.sort_by_key(|p| (p.matches('/').count(), p.len(), p.clone()));
        }
        for note in self.notes.values_mut() {
            let note_path = note.path.clone();
            note.resolved = note
                .links
                .iter()
                .map(|link| ResolvedLink {
                    target: link.target.clone(),
                    label: link.label.clone(),
                    path: resolve_link(&lookup, link, &note_path),
                })
                .collect();
        }
        self.lookup = lookup;
    }

    fn resolve_target(&self, target: &str, from: &str, _for_render: bool) -> Option<String> {
        let link = LinkRef {
            target: target.to_string(),
            label: target.to_string(),
            markdown: target.to_lowercase().ends_with(".md") || target.contains(".md#"),
        };
        resolve_link(&self.lookup, &link, from)
    }
}

fn resolve_link(
    lookup: &HashMap<String, Vec<String>>,
    link: &LinkRef,
    from: &str,
) -> Option<String> {
    let raw = link.target.trim();
    let raw = raw.split('|').next().unwrap_or(raw);
    let (without_heading, _heading) = raw.split_once('#').unwrap_or((raw, ""));
    let mut target = without_heading.trim();
    if target.is_empty() {
        return None;
    }
    if let Some(stripped) = target.strip_suffix(".md") {
        target = stripped;
    }
    let mut target = target.replace('\\', "/");
    while let Some(stripped) = target.strip_prefix("./") {
        target = stripped.to_string();
    }
    target = target.trim_matches('/').to_string();
    if target.is_empty() {
        return None;
    }

    let dir = from.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let full_key = if link.markdown && !target.contains('/') && !dir.is_empty() {
        format!("{}/{}", dir, target).to_lowercase()
    } else {
        target.to_lowercase()
    };

    if let Some(paths) = lookup.get(&full_key) {
        return pick_best(paths, &target);
    }
    let base = target.rsplit('/').next().unwrap_or(&target).to_lowercase();
    if base != full_key
        && let Some(paths) = lookup.get(&base)
    {
        return pick_best(paths, &target);
    }
    None
}

fn pick_best(paths: &[String], target: &str) -> Option<String> {
    if paths.is_empty() {
        return None;
    }
    let target_base = target.rsplit('/').next().unwrap_or(target).to_lowercase();
    paths
        .iter()
        .min_by_key(|p| {
            let stem = p
                .rsplit('/')
                .next()
                .unwrap_or(p)
                .trim_end_matches(".md")
                .to_lowercase();
            let exact = if stem == target_base { 0 } else { 1 };
            (exact, p.matches('/').count(), p.len(), p.to_string())
        })
        .cloned()
}

fn strip_ext(path: &str) -> String {
    path.strip_suffix(".md")
        .or_else(|| path.strip_suffix(".markdown"))
        .unwrap_or(path)
        .to_string()
}

fn parse_note(rel: &str, content: &str, mtime: u64, size: u64) -> Note {
    let stem = rel
        .rsplit('/')
        .next()
        .unwrap_or(rel)
        .trim_end_matches(".md")
        .trim_end_matches(".markdown")
        .to_string();
    let (fm, body) = split_frontmatter(content);
    let mut title = fm
        .title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| stem.clone());
    if title.contains("{{") {
        title = stem.clone();
    }
    let mut tags: Vec<String> = fm.tags;
    for tag in inline_tags(body) {
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    tags.sort();
    tags.dedup();
    let links = extract_links(body);
    Note {
        path: rel.to_string(),
        stem,
        title,
        tags,
        aliases: fm.aliases,
        links,
        resolved: Vec::new(),
        content: content.to_string(),
        mtime,
        size,
        hash: crate::vault::content_hash(content.as_bytes()),
    }
}

struct Frontmatter {
    title: Option<String>,
    tags: Vec<String>,
    aliases: Vec<String>,
}

fn split_frontmatter(content: &str) -> (Frontmatter, &str) {
    let mut fm = Frontmatter {
        title: None,
        tags: Vec::new(),
        aliases: Vec::new(),
    };
    let normalized = content.strip_prefix('\u{feff}').unwrap_or(content);
    if !normalized.starts_with("---") {
        return (fm, normalized);
    }
    let mut lines = normalized.lines();
    let first = lines.next().unwrap_or("");
    if first.trim() != "---" {
        return (fm, normalized);
    }
    let mut consumed = first.len() + 1;
    let mut current: Option<String> = None;
    let mut closed = false;
    for line in normalized.lines().skip(1) {
        consumed += line.len() + 1;
        let trimmed = line.trim();
        if trimmed == "---" {
            closed = true;
            break;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- ") {
            if let Some(key) = &current {
                let value = clean_scalar(rest);
                if !value.is_empty() {
                    match key.as_str() {
                        "tags" => fm.tags.push(value.to_lowercase()),
                        "aliases" | "alias" => fm.aliases.push(value),
                        _ => {}
                    }
                }
            }
            continue;
        }
        if let Some((key, value)) = trimmed.split_once(':') {
            let key = key.trim().to_lowercase();
            let value = value.trim();
            if value.is_empty() {
                current = Some(key);
                continue;
            }
            current = None;
            match key.as_str() {
                "title" => fm.title = Some(clean_scalar(value)),
                "tags" => fm.tags.extend(parse_inline_list(value)),
                "aliases" | "alias" => fm.aliases.extend(parse_inline_list(value)),
                _ => {}
            }
        }
    }
    if !closed {
        return (fm, normalized);
    }
    let body = normalized.get(consumed..).unwrap_or("");
    (fm, body)
}

fn clean_scalar(value: &str) -> String {
    value
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .to_string()
}

fn parse_inline_list(value: &str) -> Vec<String> {
    let value = value.trim();
    let inner = value
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .unwrap_or(value);
    inner
        .split(',')
        .map(clean_scalar)
        .filter(|v| !v.is_empty())
        .map(|v| v.to_lowercase())
        .collect()
}

fn inline_tags(body: &str) -> Vec<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?:^|[\s(])#([\p{L}\p{N}_][\p{L}\p{N}_/-]{0,63})").expect("tag regex")
    });
    let mut out = Vec::new();
    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            continue;
        }
        for cap in re.captures_iter(line) {
            let tag = cap[1].to_lowercase();
            if tag.chars().any(|c| c.is_alphabetic()) && !out.contains(&tag) {
                out.push(tag);
            }
        }
    }
    out
}

fn extract_links(body: &str) -> Vec<LinkRef> {
    static WIKI: OnceLock<Regex> = OnceLock::new();
    static MD: OnceLock<Regex> = OnceLock::new();
    let wiki_re =
        WIKI.get_or_init(|| Regex::new(r"\[\[([^\[\]\n]{1,300})\]\]").expect("wikilink regex"));
    let md_re = MD.get_or_init(|| {
        Regex::new(r"(!?)\[[^\]\n]*\]\(([^)\s]+\.md(?:#[^)\s]*)?)\)").expect("markdown link regex")
    });

    let body = strip_fenced_code(body);
    let mut out: Vec<LinkRef> = Vec::new();
    let mut seen = HashSet::new();
    for cap in wiki_re.captures_iter(&body) {
        let raw = cap[1].trim();
        if raw.is_empty() {
            continue;
        }
        let (target, label) = match raw.split_once('|') {
            Some((t, l)) => (t.trim().to_string(), l.trim().to_string()),
            None => {
                let label = raw.replace('#', " > ").trim_end_matches(".md").to_string();
                (raw.to_string(), label)
            }
        };
        if target.is_empty() {
            continue;
        }
        let key = format!("w:{}", target.to_lowercase());
        if seen.insert(key) {
            out.push(LinkRef {
                target,
                label,
                markdown: false,
            });
        }
    }
    for cap in md_re.captures_iter(&body) {
        if cap.get(1).map(|m| !m.as_str().is_empty()).unwrap_or(false) {
            continue;
        }
        let target = cap[2].trim().to_string();
        if target.is_empty() || target.contains("://") || target.starts_with('/') {
            continue;
        }
        let label = target
            .rsplit('/')
            .next()
            .unwrap_or(&target)
            .trim_end_matches(".md")
            .to_string();
        let key = format!("m:{}", target.to_lowercase());
        if seen.insert(key) {
            out.push(LinkRef {
                target,
                label,
                markdown: true,
            });
        }
    }
    out
}

fn strip_fenced_code(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut in_fence = false;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            out.push('\n');
            continue;
        }
        if in_fence {
            out.push('\n');
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn make_snippet(content: &str, tokens: &[String]) -> String {
    let lower = content.to_lowercase();
    let mut pos = None;
    for token in tokens {
        if let Some(p) = lower.find(token) {
            pos = Some(p);
            break;
        }
    }
    let pos = pos.unwrap_or(0);
    let chars: Vec<char> = content.chars().collect();
    // Approximate byte position in chars; lowercasing rarely changes the used prefix.
    let approx = lower[..pos.min(lower.len())].chars().count();
    let start = approx.saturating_sub(50);
    let end = (approx + 110).min(chars.len());
    let mut snippet: String = chars[start..end].iter().collect();
    snippet = snippet.replace(['\n', '\r', '\t'], " ");
    while snippet.contains("  ") {
        snippet = snippet.replace("  ", " ");
    }
    let snippet = snippet.trim().to_string();
    if start > 0 {
        format!("…{snippet}")
    } else {
        snippet
    }
}

#[derive(Serialize)]
pub struct TagCount {
    pub tag: String,
    pub count: usize,
}

#[derive(Serialize)]
pub struct SearchHit {
    pub path: String,
    pub title: String,
    pub tags: Vec<String>,
    pub snippet: String,
    pub score: f32,
    pub mtime: u64,
}

#[derive(Serialize)]
pub struct Graph {
    pub nodes: Vec<GraphNode>,
    pub links: Vec<GraphEdge>,
}

#[derive(Serialize)]
pub struct GraphNode {
    pub id: String,
    pub title: String,
    pub folder: String,
    pub tags: Vec<String>,
    pub degree: usize,
}

#[derive(Serialize)]
pub struct GraphEdge {
    pub source: String,
    pub target: String,
}

#[derive(Serialize)]
pub struct Stats {
    pub notes: usize,
    pub links: usize,
    pub tags: usize,
    pub words: usize,
    pub orphans: usize,
    pub used_bytes: u64,
    /// 0 means unlimited.
    pub limit_bytes: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_frontmatter_and_links() {
        let content = "---\ntitle: Mi nota\ntags: [uno, Dos]\n---\n# Ignorado\n\nTexto [[Otra]] y [[Otra|alias]] y [[Tercera]] y #etiqueta\n";
        let note = parse_note("Carpeta/Mi nota.md", content, 1, 2);
        assert_eq!(note.title, "Mi nota");
        assert!(note.tags.contains(&"uno".to_string()));
        assert!(note.tags.contains(&"dos".to_string()));
        assert!(note.tags.contains(&"etiqueta".to_string()));
        assert_eq!(note.links.len(), 2);
    }

    #[test]
    fn resolves_by_stem() {
        let mut notes = BTreeMap::new();
        for path in ["Carpeta/Otra.md", "Otra cosa.md"] {
            notes.insert(path.to_string(), parse_note(path, "# X", 0, 0));
        }
        let mut data = IndexData {
            notes,
            lookup: HashMap::new(),
        };
        data.resolve_all();
        let other = data.notes.get("Carpeta/Otra.md").unwrap();
        assert_eq!(
            data.resolve_target("Otra", "Carpeta/Otra.md", true),
            Some(other.path.clone())
        );
    }
}
