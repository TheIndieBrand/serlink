use anyhow::Result;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Config {
    /// Root of everything serlink owns: sqlite + one vault per user.
    pub data_dir: PathBuf,
    pub bind: String,
    pub daily_dir: String,
    pub site_name: String,
    pub login_url: String,
    /// Optional fixed public base URL (e.g. https://serlink.example.com).
    pub public_url: Option<String>,
    /// Storage per account in bytes; 0 means unlimited.
    pub free_limit: u64,
    pub plus_limit: u64,
    /// TBC API of The Indie Brand, which knows who pays for Plus.
    pub tbc_url: String,
    /// Plan id used to build the subscribe link.
    pub plus_plan: Option<String>,
    /// Maximum number of per-user indexes kept in memory.
    pub max_brains: usize,
    /// Idle seconds after which a per-user index is dropped.
    pub brain_ttl: u64,
}

impl Config {
    pub fn from_cli(data_dir: PathBuf, bind: String, daily_dir: Option<String>) -> Result<Self> {
        let daily_dir = daily_dir
            .or_else(|| std::env::var("SERLINK_DAILY_DIR").ok())
            .unwrap_or_else(|| "Diario".to_string());
        let site_name = std::env::var("SERLINK_NAME").unwrap_or_else(|_| "SerLink".to_string());
        let login_url = std::env::var("SERLINK_LOGIN_URL")
            .unwrap_or_else(|_| "https://login.theindiebrand.es".to_string())
            .trim()
            .trim_end_matches('/')
            .to_string();
        let public_url = std::env::var("SERLINK_PUBLIC_URL")
            .ok()
            .map(|v| v.trim().trim_end_matches('/').to_string())
            .filter(|v| v.starts_with("https://") || v.starts_with("http://"));
        let max_brains = std::env::var("SERLINK_MAX_BRAINS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(32);
        let brain_ttl = std::env::var("SERLINK_BRAIN_TTL")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|n| *n >= 60)
            .unwrap_or(60 * 60);

        let free_limit = megabytes("SERLINK_FREE_MB", 50);
        let plus_limit = megabytes("SERLINK_PLUS_MB", 1024);
        let tbc_url = std::env::var("SERLINK_TBC_URL")
            .unwrap_or_else(|_| "https://theindiebrand.es/api/tbc".to_string())
            .trim()
            .trim_end_matches('/')
            .to_string();
        let plus_plan = non_empty("SERLINK_PLUS_PLAN").filter(|plan| {
            plan.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        });

        Ok(Self {
            data_dir,
            bind,
            daily_dir,
            site_name,
            login_url,
            public_url,
            free_limit,
            plus_limit,
            tbc_url,
            plus_plan,
            max_brains,
            brain_ttl,
        })
    }
}

pub fn non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn megabytes(name: &str, default: u64) -> u64 {
    non_empty(name)
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(default)
        .saturating_mul(1024 * 1024)
}
