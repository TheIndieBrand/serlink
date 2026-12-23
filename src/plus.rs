use crate::db::Db;
use anyhow::{Result, anyhow, bail};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long an answer is trusted. People who just subscribed should not wait long.
const ACTIVE_TTL: Duration = Duration::from_secs(5 * 60);
const INACTIVE_TTL: Duration = Duration::from_secs(60);
const RETRY_AFTER: Duration = Duration::from_secs(60);
const MAX_CACHE: usize = 4096;

struct Entry {
    active: bool,
    next_check: Instant,
}

/// Asks the TBC API of The Indie Brand whether an account pays for Plus.
/// The last answer is kept in the database: if the API fails nobody loses Plus.
pub struct PlusClient {
    base: String,
    key: Option<String>,
    http: reqwest::Client,
    cache: Mutex<HashMap<String, Entry>>,
}

#[derive(Deserialize)]
struct Subscription {
    active: bool,
}

impl PlusClient {
    pub fn new(base: &str, key: Option<String>) -> Result<Self> {
        let local = ["http://127.0.0.1:", "http://localhost:"]
            .iter()
            .any(|prefix| base.starts_with(prefix));
        if !base.starts_with("https://") && !local {
            bail!("SERLINK_TBC_URL debe empezar por https:// (o http:// en local)");
        }
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .connect_timeout(Duration::from_secs(3))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(format!("serlink/{}", crate::VERSION))
            .build()?;
        Ok(Self {
            base: base.to_string(),
            key,
            http,
            cache: Mutex::new(HashMap::new()),
        })
    }

    pub fn enabled(&self) -> bool {
        self.key.is_some()
    }

    /// Last known answer, without touching the network.
    pub fn known(&self, db: &Db, user_id: &str) -> bool {
        if self.key.is_none() {
            return false;
        }
        if let Ok(cache) = self.cache.lock()
            && let Some(entry) = cache.get(user_id)
        {
            return entry.active;
        }
        let active = db.plus(user_id).unwrap_or(false);
        self.remember(user_id, active, Duration::ZERO);
        active
    }

    /// Current answer, asking the API when the last one is stale.
    pub async fn refresh(&self, db: &Db, user_id: &str) -> bool {
        let known = self.known(db, user_id);
        let Some(key) = &self.key else {
            return false;
        };
        {
            let Ok(mut cache) = self.cache.lock() else {
                return known;
            };
            if let Some(entry) = cache.get_mut(user_id) {
                if entry.next_check > Instant::now() {
                    return entry.active;
                }
                // Claimed before asking: parallel requests use the last answer.
                entry.next_check = Instant::now() + RETRY_AFTER;
            }
        }
        match self.fetch(key, user_id).await {
            Ok(active) => {
                let ttl = if active { ACTIVE_TTL } else { INACTIVE_TTL };
                self.remember(user_id, active, ttl);
                if active != known
                    && let Err(error) = db.set_plus(user_id, active)
                {
                    tracing::warn!("no se pudo guardar el plan: {error}");
                }
                active
            }
            Err(error) => {
                tracing::warn!("no se pudo comprobar Plus, se usa la última respuesta: {error}");
                known
            }
        }
    }

    async fn fetch(&self, key: &str, user_id: &str) -> Result<bool> {
        let response = self
            .http
            .get(format!("{}/users/{user_id}/subscription", self.base))
            .bearer_auth(key)
            .send()
            .await?;
        let status = response.status();
        if status != reqwest::StatusCode::OK {
            return Err(anyhow!("la API de TBC respondió {status}"));
        }
        Ok(response.json::<Subscription>().await?.active)
    }

    fn remember(&self, user_id: &str, active: bool, ttl: Duration) {
        let Ok(mut cache) = self.cache.lock() else {
            return;
        };
        if cache.len() >= MAX_CACHE {
            cache.clear();
        }
        cache.insert(
            user_id.to_string(),
            Entry {
                active,
                next_check: Instant::now() + ttl,
            },
        );
    }
}
