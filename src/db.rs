use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;

/// A person authenticated through login.theindiebrand.es.
#[derive(Clone, Debug, Serialize)]
pub struct User {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TokenRow {
    pub id: String,
    pub name: String,
    pub prefix: String,
    pub created_at: i64,
    pub last_used: Option<i64>,
}

const SCHEMA: &str = r#"
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS users (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    avatar      TEXT,
    created_at  INTEGER NOT NULL,
    last_seen   INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS tokens (
    id          TEXT PRIMARY KEY,
    user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    hash        TEXT NOT NULL UNIQUE,
    prefix      TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    last_used   INTEGER
);

CREATE INDEX IF NOT EXISTS tokens_user ON tokens(user_id);
"#;

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("no se pudo crear {}", dir.display()))?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("no se pudo abrir la base de datos {}", path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn with<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let guard = self
            .conn
            .lock()
            .map_err(|_| anyhow::anyhow!("base de datos bloqueada"))?;
        f(&guard)
    }

    /// Insert or refresh a user after a successful login check.
    pub fn upsert_user(&self, id: &str, name: &str, avatar: Option<&str>, now: i64) -> Result<()> {
        self.with(|conn| {
            conn.execute(
                "INSERT INTO users (id, name, avatar, created_at, last_seen)
                 VALUES (?1, ?2, ?3, ?4, ?4)
                 ON CONFLICT(id) DO UPDATE SET
                     name = excluded.name,
                     avatar = excluded.avatar,
                     last_seen = excluded.last_seen
                 WHERE users.name <> excluded.name
                    OR users.avatar IS NOT excluded.avatar
                    OR users.last_seen < excluded.last_seen - 3600",
                params![id, name, avatar, now],
            )?;
            Ok(())
        })
    }

    pub fn user(&self, id: &str) -> Result<Option<User>> {
        self.with(|conn| {
            Ok(conn
                .query_row(
                    "SELECT id, name, avatar FROM users WHERE id = ?1",
                    params![id],
                    |row| {
                        Ok(User {
                            id: row.get(0)?,
                            name: row.get(1)?,
                            avatar: row.get(2)?,
                        })
                    },
                )
                .optional()?)
        })
    }

    pub fn list_users(&self) -> Result<Vec<(String, String, i64)>> {
        self.with(|conn| {
            let mut stmt =
                conn.prepare("SELECT id, name, created_at FROM users ORDER BY created_at")?;
            let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    pub fn create_token(
        &self,
        id: &str,
        user_id: &str,
        name: &str,
        hash: &str,
        prefix: &str,
        now: i64,
    ) -> Result<TokenRow> {
        self.with(|conn| {
            conn.execute(
                "INSERT INTO tokens (id, user_id, name, hash, prefix, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, user_id, name, hash, prefix, now],
            )?;
            Ok(TokenRow {
                id: id.to_string(),
                name: name.to_string(),
                prefix: prefix.to_string(),
                created_at: now,
                last_used: None,
            })
        })
    }

    pub fn list_tokens(&self, user_id: &str) -> Result<Vec<TokenRow>> {
        self.with(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, name, prefix, created_at, last_used
                 FROM tokens WHERE user_id = ?1 ORDER BY created_at DESC",
            )?;
            let rows = stmt.query_map(params![user_id], |row| {
                Ok(TokenRow {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    prefix: row.get(2)?,
                    created_at: row.get(3)?,
                    last_used: row.get(4)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    pub fn delete_token(&self, user_id: &str, id: &str) -> Result<bool> {
        self.with(|conn| {
            let changed = conn.execute(
                "DELETE FROM tokens WHERE id = ?1 AND user_id = ?2",
                params![id, user_id],
            )?;
            Ok(changed == 1)
        })
    }

    pub fn count_tokens(&self, user_id: &str) -> Result<i64> {
        self.with(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM tokens WHERE user_id = ?1",
                params![user_id],
                |row| row.get(0),
            )?)
        })
    }

    /// Resolve a token hash to its owner. Never stores or logs the plaintext token.
    pub fn user_for_token(&self, hash: &str) -> Result<Option<(User, String)>> {
        self.with(|conn| {
            Ok(conn
                .query_row(
                    "SELECT u.id, u.name, u.avatar, t.id
                     FROM tokens t JOIN users u ON u.id = t.user_id
                     WHERE t.hash = ?1",
                    params![hash],
                    |row| {
                        Ok((
                            User {
                                id: row.get(0)?,
                                name: row.get(1)?,
                                avatar: row.get(2)?,
                            },
                            row.get(3)?,
                        ))
                    },
                )
                .optional()?)
        })
    }

    /// Update last_used at most once per minute to avoid a write per request.
    pub fn touch_token(&self, hash: &str, now: i64) -> Result<()> {
        self.with(|conn| {
            conn.execute(
                "UPDATE tokens SET last_used = ?2
                 WHERE hash = ?1 AND (last_used IS NULL OR last_used < ?2 - 60)",
                params![hash, now],
            )?;
            Ok(())
        })
    }

    /// Smallest summary used by `serlink info` and the MCP stdio bootstrap.
    pub fn stats(&self) -> Result<(i64, i64)> {
        self.with(|conn| {
            let users = conn.query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))?;
            let tokens = conn.query_row("SELECT COUNT(*) FROM tokens", [], |row| row.get(0))?;
            Ok((users, tokens))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> (Db, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("serlink-db-{}", crate::auth::random_token()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.db");
        (Db::open(&path).unwrap(), dir)
    }

    #[test]
    fn stores_users_and_tokens() {
        let (db, dir) = temp_db();
        db.upsert_user("42", "ana", Some("https://x/a.png"), 100)
            .unwrap();
        db.upsert_user("42", "ana", Some("https://x/a.png"), 101)
            .unwrap();
        assert_eq!(db.user("42").unwrap().unwrap().name, "ana");

        let token = db
            .create_token("t1", "42", "IA", "hash-1", "slk_abcd1234", 200)
            .unwrap();
        assert_eq!(token.name, "IA");
        assert_eq!(db.list_tokens("42").unwrap().len(), 1);
        assert!(db.count_tokens("42").unwrap() == 1);

        let (user, token_id) = db.user_for_token("hash-1").unwrap().unwrap();
        assert_eq!(user.id, "42");
        assert_eq!(token_id, "t1");

        assert!(db.user_for_token("nope").unwrap().is_none());
        assert!(!db.delete_token("other", "t1").unwrap());
        assert!(db.delete_token("42", "t1").unwrap());
        assert!(db.list_tokens("42").unwrap().is_empty());

        std::fs::remove_dir_all(dir).ok();
    }
}
