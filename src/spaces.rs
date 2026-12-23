//! Who can open which brain. Every route (web, API, MCP, files) goes through
//! `open`, so a share can never show more than the part that was shared.

use crate::AppState;
use crate::api::ApiError;
use crate::auth::Identity;
use crate::db::{BrainRow, ShareRow};
use crate::index::Index;
use crate::vault::Vault;
use axum::http::StatusCode;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;

pub const MAIN: &str = "main";
pub const MAX_BRAINS: usize = 20;
pub const MAX_SHARES: usize = 100;
pub const MAX_MEMBERS: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Edit,
    Read,
}

pub struct Access {
    pub index: Arc<Index>,
    /// What the client sent: `main`, a brain id or a share id.
    pub reference: String,
    pub owner_id: String,
    /// `main` or the id of an extra brain.
    pub brain_id: String,
    /// Where the visible part starts inside the brain ("" = all of it).
    pub prefix: String,
    pub name: String,
    pub role: Role,
    pub share: Option<ShareRow>,
    /// Can create and change notes now (Plus may have ended).
    pub writable: bool,
}

impl Access {
    /// The visible part covers the whole brain of its owner.
    pub fn whole_own(&self) -> bool {
        self.role == Role::Owner && self.share.is_none()
    }

    /// Path inside the brain for a path inside the visible part.
    pub fn full_path(&self, rel: &str) -> String {
        match (&self.share, self.prefix.as_str()) {
            (Some(share), _) if share.path.ends_with(".md") => share.path.clone(),
            (_, "") => rel.to_string(),
            (_, prefix) => format!("{prefix}/{rel}"),
        }
    }

    pub fn can_delete(&self) -> bool {
        self.role == Role::Owner || (self.writable && !self.single_note())
    }

    /// Only one note was shared: guests may edit it, not delete or move it.
    pub fn single_note(&self) -> bool {
        self.share.as_ref().is_some_and(|s| s.path.ends_with(".md"))
    }

    pub fn check_move(&self) -> Result<(), ApiError> {
        if self.role != Role::Owner && self.single_note() {
            return Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "no puedes mover una nota que te compartieron",
            ));
        }
        Ok(())
    }

    /// Writes: allowed for the role, and never by an AI into something public
    /// unless whoever published it said so.
    pub fn check_write(
        &self,
        state: &AppState,
        identity: &Identity,
        rels: &[&str],
    ) -> Result<(), ApiError> {
        if !self.writable {
            return Err(match self.role {
                Role::Read => ApiError::new(StatusCode::FORBIDDEN, "solo puedes leer aquí"),
                _ if self.brain_id != MAIN => {
                    plus_required("Tus cerebros extra son de solo lectura sin Plus")
                }
                _ => ApiError::new(StatusCode::FORBIDDEN, "no puedes escribir aquí"),
            });
        }
        if !identity.is_token() {
            return Ok(());
        }
        let shares = state
            .db
            .shares_of(&self.owner_id)
            .map_err(ApiError::internal)?;
        for rel in rels {
            let full = self.full_path(rel);
            let blocked = shares.iter().any(|share| {
                share.brain_id == self.brain_id
                    && share.public
                    && !share.ai_write
                    && covers(&share.path, &full)
            });
            if blocked {
                return Err(ApiError::new(
                    StatusCode::FORBIDDEN,
                    format!(
                        "{full} es público: una IA solo puede escribir ahí si quien lo publicó lo permite desde la web. Avisa al humano."
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// A share on `prefix` covers `path` (segment boundaries: `A` covers `A/x`, not `AB/x`).
pub fn covers(prefix: &str, path: &str) -> bool {
    prefix.is_empty() || path == prefix || path.starts_with(&format!("{prefix}/"))
}

pub fn plus_required(message: &str) -> ApiError {
    ApiError::new(
        StatusCode::PAYMENT_REQUIRED,
        format!("{message}. Es parte de SerLink Plus."),
    )
}

pub fn not_found() -> ApiError {
    ApiError::not_found("no existe o ya no está disponible")
}

pub fn valid_ref(reference: &str) -> bool {
    reference == MAIN
        || ((reference.starts_with('b') || reference.starts_with('s'))
            && reference.len() == 17
            && reference[1..].bytes().all(|b| b.is_ascii_hexdigit()))
}

pub fn new_id(kind: char) -> String {
    format!("{kind}{}", crate::auth::random_hex(8))
}

impl AppState {
    /// Folder of a brain on disk.
    pub fn brain_root(&self, owner: &str, brain: &str) -> PathBuf {
        let base = self.cfg.data_dir.join("users").join(owner);
        if brain == MAIN {
            base.join("vault")
        } else {
            base.join("brains").join(brain).join("vault")
        }
    }

    /// Display name of a brain.
    pub fn brain_name(&self, owner: &str, brain: &str) -> String {
        if brain == MAIN {
            return "Principal".to_string();
        }
        self.db
            .brain(brain)
            .ok()
            .flatten()
            .filter(|row| row.owner_id == owner)
            .map(|row| row.name)
            .unwrap_or_else(|| "Cerebro".to_string())
    }

    /// Name shown for a share: the brain, the folder or the note.
    pub fn share_name(&self, share: &ShareRow) -> String {
        if share.path.is_empty() {
            return self.brain_name(&share.owner_id, &share.brain_id);
        }
        share
            .path
            .rsplit('/')
            .next()
            .unwrap_or(&share.path)
            .trim_end_matches(".md")
            .to_string()
    }

    /// Resolve a reference for this identity, or explain why not.
    pub async fn open(&self, identity: &Identity, reference: &str) -> Result<Access, ApiError> {
        let reference = if reference.is_empty() {
            MAIN
        } else {
            reference
        };
        if !valid_ref(reference) {
            return Err(ApiError::bad_request("cerebro no válido"));
        }
        let user = identity.user_id.as_str();
        let anonymous = user.is_empty();
        if reference == MAIN || reference.starts_with('b') {
            if anonymous {
                return Err(ApiError::new(StatusCode::UNAUTHORIZED, "no autenticado"));
            }
            let plus = self.plus.refresh(&self.db, user).await;
            if reference == MAIN {
                let index = self.brain(user).map_err(ApiError::internal)?;
                return Ok(Access {
                    index,
                    reference: MAIN.into(),
                    owner_id: user.into(),
                    brain_id: MAIN.into(),
                    prefix: String::new(),
                    name: "Principal".into(),
                    role: Role::Owner,
                    share: None,
                    writable: true,
                });
            }
            let row = self
                .db
                .brain(reference)
                .map_err(ApiError::internal)?
                .filter(|row| row.owner_id == user)
                .ok_or_else(not_found)?;
            let index = self.extra_brain(&row).map_err(ApiError::internal)?;
            return Ok(Access {
                index,
                reference: row.id.clone(),
                owner_id: user.into(),
                brain_id: row.id.clone(),
                prefix: String::new(),
                name: row.name,
                role: Role::Owner,
                share: None,
                writable: plus,
            });
        }

        let share = self
            .db
            .share(reference)
            .map_err(ApiError::internal)?
            .ok_or_else(not_found)?;
        let owner = share.owner_id.clone();
        let owner_plus = self.plus.refresh(&self.db, &owner).await;
        let role = if owner == user {
            Role::Owner
        } else {
            // Sharing is Plus: when it ends, others stop seeing it. Nothing is deleted.
            if !owner_plus {
                return Err(not_found());
            }
            match self
                .db
                .role(&share.id, user)
                .map_err(ApiError::internal)?
                .as_deref()
            {
                Some("edit") if !anonymous => Role::Edit,
                Some(_) if !anonymous => Role::Read,
                _ if share.public => Role::Read,
                _ if anonymous => {
                    return Err(ApiError::new(StatusCode::UNAUTHORIZED, "no autenticado"));
                }
                _ => return Err(not_found()),
            }
        };
        if share.brain_id != MAIN
            && self
                .db
                .brain(&share.brain_id)
                .map_err(ApiError::internal)?
                .is_none_or(|b| b.owner_id != owner)
        {
            return Err(not_found());
        }
        let index = self.share_index(&share).map_err(|_| not_found())?;
        let writable = match role {
            Role::Owner => share.brain_id == MAIN || owner_plus,
            Role::Edit => true,
            Role::Read => false,
        };
        let prefix = if share.path.ends_with(".md") {
            share
                .path
                .rsplit_once('/')
                .map(|(dir, _)| dir.to_string())
                .unwrap_or_default()
        } else {
            share.path.clone()
        };
        Ok(Access {
            index,
            reference: share.id.clone(),
            owner_id: owner,
            brain_id: share.brain_id.clone(),
            prefix,
            name: self.share_name(&share),
            role,
            share: Some(share),
            writable,
        })
    }

    fn extra_brain(&self, row: &BrainRow) -> anyhow::Result<Arc<Index>> {
        let root = self.brain_root(&row.owner_id, &row.id);
        let account = self.account(&row.owner_id);
        let daily = self.cfg.daily_dir.clone();
        let query = format!("?brain={}", row.id);
        self.cached_index(format!("b:{}", row.id), move || {
            let mut vault = Vault::new(root, daily, account)?;
            vault.files_query = query;
            Ok(vault)
        })
    }

    fn share_index(&self, share: &ShareRow) -> anyhow::Result<Arc<Index>> {
        let base = self.brain_root(&share.owner_id, &share.brain_id);
        let account = self.account(&share.owner_id);
        let daily = self.cfg.daily_dir.clone();
        let query = format!("?brain={}", share.id);
        let path = share.path.clone();
        self.cached_index(format!("s:{}:{}", share.id, share.path), move || {
            let (root, only) = if path.is_empty() {
                (base, None)
            } else if path.ends_with(".md") {
                let (dir, file) = path
                    .rsplit_once('/')
                    .map(|(d, f)| (base.join(d), f))
                    .unwrap_or((base.clone(), path.as_str()));
                if !dir.join(file).is_file() {
                    anyhow::bail!("la nota compartida ya no existe");
                }
                (dir, Some(file.to_string()))
            } else {
                let dir = base.join(&path);
                if !dir.is_dir() {
                    anyhow::bail!("la carpeta compartida ya no existe");
                }
                (dir, None)
            };
            let mut vault = Vault::open(root, daily, account)?;
            vault.only = only;
            vault.shared = true;
            vault.files_query = query;
            Ok(vault)
        })
    }

    /// Forget cached indexes for a brain (after deleting it) or a share.
    pub fn drop_indexes(&self, prefix: &str) {
        if let Ok(mut brains) = self.brains.lock() {
            brains.retain(|key, _| !key.starts_with(prefix));
        }
    }
}

/// Lowercase handle for `/:handle`: letters, digits, `_` and `.`, not only digits.
pub fn valid_handle(handle: &str) -> bool {
    const RESERVED: &[&str] = &[
        "api",
        "mcp",
        "c",
        "llms.txt",
        "agent.txt",
        "index.html",
        "app",
        "admin",
        "login",
        "logout",
        "serlink",
        "plus",
        "ayuda",
        "privacidad",
        "terminos",
        "legal",
        "help",
        "static",
        "fonts",
    ];
    (2..=32).contains(&handle.len())
        && handle
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
        && !handle.bytes().all(|b| b.is_ascii_digit())
        && !handle.starts_with('.')
        && !handle.ends_with('.')
        && !handle.contains("..")
        && !RESERVED.contains(&handle)
}

/// First handle for a display name: "Ether Ener" -> "etherener".
pub fn handle_from_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            other => other,
        };
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.' {
            out.push(c);
        }
    }
    let out = out.trim_matches('.').replace("..", ".");
    out.chars().take(24).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_respect_segments() {
        assert!(covers("", "x.md"));
        assert!(covers("Proyectos", "Proyectos/a.md"));
        assert!(covers("Proyectos/a.md", "Proyectos/a.md"));
        assert!(!covers("Proyectos", "Proyectos2/a.md"));
        assert!(!covers("Proyectos/a.md", "Proyectos/a.md.bak"));
    }

    #[test]
    fn references_and_handles() {
        assert!(valid_ref("main"));
        assert!(valid_ref("b0123456789abcdef"));
        assert!(!valid_ref("b0123"));
        assert!(!valid_ref("x0123456789abcdef"));
        assert!(!valid_ref("s0123456789abcdeg"));
        assert!(valid_handle("etherener"));
        assert!(!valid_handle("123"));
        assert!(!valid_handle("api"));
        assert!(!valid_handle("Ether"));
        assert_eq!(handle_from_name("Ëther Ñu.."), "ethernu");
    }
}
