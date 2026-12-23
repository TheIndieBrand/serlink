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

-- Last answer of the TBC API, used when it cannot be reached.
CREATE TABLE IF NOT EXISTS plus (
    user_id     TEXT PRIMARY KEY,
    active      INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS tokens_user ON tokens(user_id);

-- Extra brains (Plus). The main brain of every account is implicit: id 'main'.
CREATE TABLE IF NOT EXISTS brains (
    id          TEXT PRIMARY KEY,
    owner_id    TEXT NOT NULL,
    name        TEXT NOT NULL,
    created_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS brains_owner ON brains(owner_id);

-- A brain, a folder or a note opened to other people: public, by invitation or both.
CREATE TABLE IF NOT EXISTS shares (
    id          TEXT PRIMARY KEY,
    owner_id    TEXT NOT NULL,
    brain_id    TEXT NOT NULL,
    path        TEXT NOT NULL,
    public      INTEGER NOT NULL DEFAULT 0,
    ai_write    INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL,
    UNIQUE(owner_id, brain_id, path)
);

CREATE TABLE IF NOT EXISTS members (
    share_id    TEXT NOT NULL REFERENCES shares(id) ON DELETE CASCADE,
    user_id     TEXT NOT NULL,
    role        TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    PRIMARY KEY (share_id, user_id)
);
CREATE INDEX IF NOT EXISTS members_user ON members(user_id);

-- Single-use invitation links; only a hash of the secret is kept.
CREATE TABLE IF NOT EXISTS invites (
    id          TEXT PRIMARY KEY,
    hash        TEXT NOT NULL UNIQUE,
    share_id    TEXT NOT NULL REFERENCES shares(id) ON DELETE CASCADE,
    role        TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    expires_at  INTEGER NOT NULL
);

-- A note that joins its brain with another one in the graph.
CREATE TABLE IF NOT EXISTS bridges (
    id          TEXT PRIMARY KEY,
    owner_id    TEXT NOT NULL,
    brain_id    TEXT NOT NULL,
    path        TEXT NOT NULL,
    target      TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    UNIQUE(owner_id, brain_id, path, target)
);

CREATE TABLE IF NOT EXISTS profiles (
    user_id             TEXT PRIMARY KEY,
    handle              TEXT UNIQUE,
    hide_constellation  INTEGER NOT NULL DEFAULT 0
);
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

    pub fn plus(&self, user_id: &str) -> Result<bool> {
        self.with(|conn| {
            Ok(conn
                .query_row(
                    "SELECT active FROM plus WHERE user_id = ?1",
                    params![user_id],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or(false))
        })
    }

    pub fn set_plus(&self, user_id: &str, active: bool) -> Result<()> {
        self.with(|conn| {
            conn.execute(
                "INSERT INTO plus (user_id, active) VALUES (?1, ?2)
                 ON CONFLICT(user_id) DO UPDATE SET active = excluded.active",
                params![user_id, active],
            )?;
            Ok(())
        })
    }

    pub fn brains(&self, owner: &str) -> Result<Vec<BrainRow>> {
        self.with(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, owner_id, name, created_at FROM brains WHERE owner_id = ?1 ORDER BY created_at",
            )?;
            let rows = stmt.query_map(params![owner], brain_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    pub fn brain(&self, id: &str) -> Result<Option<BrainRow>> {
        self.with(|conn| {
            Ok(conn
                .query_row(
                    "SELECT id, owner_id, name, created_at FROM brains WHERE id = ?1",
                    params![id],
                    brain_row,
                )
                .optional()?)
        })
    }

    pub fn create_brain(&self, id: &str, owner: &str, name: &str, now: i64) -> Result<()> {
        self.with(|conn| {
            conn.execute(
                "INSERT INTO brains (id, owner_id, name, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, owner, name, now],
            )?;
            Ok(())
        })
    }

    pub fn rename_brain(&self, id: &str, owner: &str, name: &str) -> Result<bool> {
        self.with(|conn| {
            Ok(conn.execute(
                "UPDATE brains SET name = ?3 WHERE id = ?1 AND owner_id = ?2",
                params![id, owner, name],
            )? == 1)
        })
    }

    /// Removes the brain row and everything that pointed at it.
    pub fn delete_brain(&self, id: &str, owner: &str) -> Result<bool> {
        self.with(|conn| {
            let deleted = conn.execute(
                "DELETE FROM brains WHERE id = ?1 AND owner_id = ?2",
                params![id, owner],
            )? == 1;
            if deleted {
                conn.execute(
                    "DELETE FROM shares WHERE owner_id = ?1 AND brain_id = ?2",
                    params![owner, id],
                )?;
                conn.execute(
                    "DELETE FROM bridges WHERE owner_id = ?1 AND (brain_id = ?2 OR target = ?2)",
                    params![owner, id],
                )?;
            }
            Ok(deleted)
        })
    }

    pub fn shares_of(&self, owner: &str) -> Result<Vec<ShareRow>> {
        self.query_shares("WHERE s.owner_id = ?1 ORDER BY s.created_at", owner)
    }

    pub fn share(&self, id: &str) -> Result<Option<ShareRow>> {
        Ok(self.query_shares("WHERE s.id = ?1", id)?.into_iter().next())
    }

    fn query_shares(&self, filter: &str, value: &str) -> Result<Vec<ShareRow>> {
        self.with(|conn| {
            let sql = format!(
                "SELECT s.id, s.owner_id, s.brain_id, s.path, s.public, s.ai_write, s.created_at,
                        (SELECT COUNT(*) FROM members m WHERE m.share_id = s.id)
                 FROM shares s {filter}"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![value], share_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    pub fn share_at(&self, owner: &str, brain: &str, path: &str) -> Result<Option<ShareRow>> {
        Ok(self
            .shares_of(owner)?
            .into_iter()
            .find(|s| s.brain_id == brain && s.path == path))
    }

    pub fn create_share(&self, row: &ShareRow) -> Result<()> {
        self.with(|conn| {
            conn.execute(
                "INSERT INTO shares (id, owner_id, brain_id, path, public, ai_write, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    row.id,
                    row.owner_id,
                    row.brain_id,
                    row.path,
                    row.public,
                    row.ai_write,
                    row.created_at
                ],
            )?;
            Ok(())
        })
    }

    pub fn update_share(&self, id: &str, public: bool, ai_write: bool) -> Result<()> {
        self.with(|conn| {
            conn.execute(
                "UPDATE shares SET public = ?2, ai_write = ?3 WHERE id = ?1",
                params![id, public, ai_write],
            )?;
            Ok(())
        })
    }

    pub fn delete_share(&self, id: &str) -> Result<()> {
        self.with(|conn| {
            conn.execute("DELETE FROM members WHERE share_id = ?1", params![id])?;
            conn.execute("DELETE FROM invites WHERE share_id = ?1", params![id])?;
            conn.execute("DELETE FROM shares WHERE id = ?1", params![id])?;
            Ok(())
        })
    }

    /// Keep shares and bridges pointing at a note or folder after it moves,
    /// and forget the ones on a note that was deleted.
    pub fn move_paths(&self, owner: &str, brain: &str, from: &str, to: Option<&str>) -> Result<()> {
        self.with(|conn| {
            match to {
                Some(to) => {
                    conn.execute(
                        "UPDATE OR IGNORE shares SET path = ?4 WHERE owner_id = ?1 AND brain_id = ?2 AND path = ?3",
                        params![owner, brain, from, to],
                    )?;
                    conn.execute(
                        "UPDATE OR IGNORE bridges SET path = ?4 WHERE owner_id = ?1 AND brain_id = ?2 AND path = ?3",
                        params![owner, brain, from, to],
                    )?;
                }
                None => {
                    conn.execute(
                        "DELETE FROM members WHERE share_id IN
                         (SELECT id FROM shares WHERE owner_id = ?1 AND brain_id = ?2 AND path = ?3)",
                        params![owner, brain, from],
                    )?;
                    conn.execute(
                        "DELETE FROM invites WHERE share_id IN
                         (SELECT id FROM shares WHERE owner_id = ?1 AND brain_id = ?2 AND path = ?3)",
                        params![owner, brain, from],
                    )?;
                    conn.execute(
                        "DELETE FROM shares WHERE owner_id = ?1 AND brain_id = ?2 AND path = ?3",
                        params![owner, brain, from],
                    )?;
                    conn.execute(
                        "DELETE FROM bridges WHERE owner_id = ?1 AND brain_id = ?2 AND path = ?3",
                        params![owner, brain, from],
                    )?;
                }
            }
            Ok(())
        })
    }

    pub fn members(&self, share: &str) -> Result<Vec<MemberRow>> {
        self.with(|conn| {
            let mut stmt = conn.prepare(
                "SELECT m.user_id, COALESCE(u.name, m.user_id), u.avatar, m.role, m.created_at
                 FROM members m LEFT JOIN users u ON u.id = m.user_id
                 WHERE m.share_id = ?1 ORDER BY m.created_at",
            )?;
            let rows = stmt.query_map(params![share], |row| {
                Ok(MemberRow {
                    user_id: row.get(0)?,
                    name: row.get(1)?,
                    avatar: row.get(2)?,
                    role: row.get(3)?,
                    created_at: row.get(4)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    pub fn role(&self, share: &str, user: &str) -> Result<Option<String>> {
        self.with(|conn| {
            Ok(conn
                .query_row(
                    "SELECT role FROM members WHERE share_id = ?1 AND user_id = ?2",
                    params![share, user],
                    |row| row.get(0),
                )
                .optional()?)
        })
    }

    pub fn remove_member(&self, share: &str, user: &str) -> Result<bool> {
        self.with(|conn| {
            Ok(conn.execute(
                "DELETE FROM members WHERE share_id = ?1 AND user_id = ?2",
                params![share, user],
            )? == 1)
        })
    }

    /// Shares other people opened to this user.
    pub fn joined(&self, user: &str) -> Result<Vec<(ShareRow, String)>> {
        let ids: Vec<(String, String)> = self.with(|conn| {
            let mut stmt = conn.prepare(
                "SELECT share_id, role FROM members WHERE user_id = ?1 ORDER BY created_at",
            )?;
            let rows = stmt.query_map(params![user], |row| Ok((row.get(0)?, row.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        let mut out = Vec::new();
        for (id, role) in ids {
            if let Some(share) = self.share(&id)? {
                out.push((share, role));
            }
        }
        Ok(out)
    }

    pub fn create_invite(
        &self,
        id: &str,
        hash: &str,
        share: &str,
        role: &str,
        now: i64,
        expires: i64,
    ) -> Result<()> {
        self.with(|conn| {
            conn.execute(
                "INSERT INTO invites (id, hash, share_id, role, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, hash, share, role, now, expires],
            )?;
            Ok(())
        })
    }

    pub fn invites(&self, share: &str, now: i64) -> Result<Vec<InviteRow>> {
        self.with(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, share_id, role, created_at, expires_at FROM invites
                 WHERE share_id = ?1 AND expires_at > ?2 ORDER BY created_at",
            )?;
            let rows = stmt.query_map(params![share, now], invite_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    pub fn invite_by_hash(&self, hash: &str, now: i64) -> Result<Option<InviteRow>> {
        self.with(|conn| {
            Ok(conn
                .query_row(
                    "SELECT id, share_id, role, created_at, expires_at FROM invites
                     WHERE hash = ?1 AND expires_at > ?2",
                    params![hash, now],
                    invite_row,
                )
                .optional()?)
        })
    }

    pub fn delete_invite(&self, id: &str, share: &str) -> Result<bool> {
        self.with(|conn| {
            Ok(conn.execute(
                "DELETE FROM invites WHERE id = ?1 AND share_id = ?2",
                params![id, share],
            )? == 1)
        })
    }

    /// Spend an invitation: one transaction, so a link cannot be used twice.
    pub fn accept_invite(&self, invite: &InviteRow, user: &str, now: i64) -> Result<bool> {
        self.with(|conn| {
            let tx = conn.unchecked_transaction()?;
            if tx.execute("DELETE FROM invites WHERE id = ?1", params![invite.id])? != 1 {
                return Ok(false);
            }
            tx.execute(
                "INSERT INTO members (share_id, user_id, role, created_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(share_id, user_id) DO UPDATE SET role = excluded.role",
                params![invite.share_id, user, invite.role, now],
            )?;
            tx.commit()?;
            Ok(true)
        })
    }

    pub fn bridges(&self, owner: &str) -> Result<Vec<BridgeRow>> {
        self.with(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, owner_id, brain_id, path, target, created_at FROM bridges
                 WHERE owner_id = ?1 ORDER BY created_at",
            )?;
            let rows = stmt.query_map(params![owner], |row| {
                Ok(BridgeRow {
                    id: row.get(0)?,
                    owner_id: row.get(1)?,
                    brain_id: row.get(2)?,
                    path: row.get(3)?,
                    target: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    pub fn create_bridge(&self, row: &BridgeRow) -> Result<()> {
        self.with(|conn| {
            conn.execute(
                "INSERT OR IGNORE INTO bridges (id, owner_id, brain_id, path, target, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    row.id,
                    row.owner_id,
                    row.brain_id,
                    row.path,
                    row.target,
                    row.created_at
                ],
            )?;
            Ok(())
        })
    }

    pub fn delete_bridge(&self, id: &str, owner: &str) -> Result<bool> {
        self.with(|conn| {
            Ok(conn.execute(
                "DELETE FROM bridges WHERE id = ?1 AND owner_id = ?2",
                params![id, owner],
            )? == 1)
        })
    }

    pub fn profile(&self, user: &str) -> Result<(Option<String>, bool)> {
        self.with(|conn| {
            Ok(conn
                .query_row(
                    "SELECT handle, hide_constellation FROM profiles WHERE user_id = ?1",
                    params![user],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?
                .unwrap_or((None, false)))
        })
    }

    pub fn user_by_handle(&self, handle: &str) -> Result<Option<String>> {
        self.with(|conn| {
            Ok(conn
                .query_row(
                    "SELECT user_id FROM profiles WHERE handle = ?1",
                    params![handle],
                    |row| row.get(0),
                )
                .optional()?)
        })
    }

    /// `Ok(false)` when someone else already has that handle.
    pub fn set_handle(&self, user: &str, handle: &str) -> Result<bool> {
        self.with(|conn| {
            let taken: Option<String> = conn
                .query_row(
                    "SELECT user_id FROM profiles WHERE handle = ?1",
                    params![handle],
                    |row| row.get(0),
                )
                .optional()?;
            if taken.is_some_and(|owner| owner != user) {
                return Ok(false);
            }
            conn.execute(
                "INSERT INTO profiles (user_id, handle) VALUES (?1, ?2)
                 ON CONFLICT(user_id) DO UPDATE SET handle = excluded.handle",
                params![user, handle],
            )?;
            Ok(true)
        })
    }

    pub fn set_hide_constellation(&self, user: &str, hide: bool) -> Result<()> {
        self.with(|conn| {
            conn.execute(
                "INSERT INTO profiles (user_id, hide_constellation) VALUES (?1, ?2)
                 ON CONFLICT(user_id) DO UPDATE SET hide_constellation = excluded.hide_constellation",
                params![user, hide],
            )?;
            Ok(())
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

        assert!(!db.plus("42").unwrap());
        db.set_plus("42", true).unwrap();
        assert!(db.plus("42").unwrap());
        db.set_plus("42", false).unwrap();
        assert!(!db.plus("42").unwrap());

        assert!(db.user_for_token("nope").unwrap().is_none());
        assert!(!db.delete_token("other", "t1").unwrap());
        assert!(db.delete_token("42", "t1").unwrap());
        assert!(db.list_tokens("42").unwrap().is_empty());

        std::fs::remove_dir_all(dir).ok();
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct BrainRow {
    pub id: String,
    pub owner_id: String,
    pub name: String,
    pub created_at: i64,
}

fn brain_row(row: &rusqlite::Row) -> rusqlite::Result<BrainRow> {
    Ok(BrainRow {
        id: row.get(0)?,
        owner_id: row.get(1)?,
        name: row.get(2)?,
        created_at: row.get(3)?,
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct ShareRow {
    pub id: String,
    pub owner_id: String,
    pub brain_id: String,
    pub path: String,
    pub public: bool,
    pub ai_write: bool,
    pub created_at: i64,
    pub members: i64,
}

fn share_row(row: &rusqlite::Row) -> rusqlite::Result<ShareRow> {
    Ok(ShareRow {
        id: row.get(0)?,
        owner_id: row.get(1)?,
        brain_id: row.get(2)?,
        path: row.get(3)?,
        public: row.get(4)?,
        ai_write: row.get(5)?,
        created_at: row.get(6)?,
        members: row.get(7)?,
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct MemberRow {
    pub user_id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub role: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct InviteRow {
    pub id: String,
    pub share_id: String,
    pub role: String,
    pub created_at: i64,
    pub expires_at: i64,
}

fn invite_row(row: &rusqlite::Row) -> rusqlite::Result<InviteRow> {
    Ok(InviteRow {
        id: row.get(0)?,
        share_id: row.get(1)?,
        role: row.get(2)?,
        created_at: row.get(3)?,
        expires_at: row.get(4)?,
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct BridgeRow {
    pub id: String,
    pub owner_id: String,
    pub brain_id: String,
    pub path: String,
    pub target: String,
    pub created_at: i64,
}
