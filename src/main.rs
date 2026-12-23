mod api;
mod auth;
mod config;
mod connect;
mod constellation;
mod db;
mod guide;
mod index;
mod login;
mod markdown;
mod mcp;
mod plus;
mod share_api;
mod spaces;
mod vault;

use anyhow::{Result, anyhow, bail};
use axum::{
    Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::{delete, get, patch, post, put},
};
use clap::{Parser, Subcommand};
use config::Config;
use db::Db;
use index::Index;
use login::LoginClient;
use plus::PlusClient;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tower_http::{compression::CompressionLayer, trace::TraceLayer};
use tracing_subscriber::EnvFilter;
use vault::{Account, Vault};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

struct BrainEntry {
    index: Arc<Index>,
    last_used: u64,
}

pub struct AppState {
    pub cfg: Config,
    pub db: Db,
    pub login: LoginClient,
    pub plus: PlusClient,
    pub(crate) brains: Mutex<HashMap<String, BrainEntry>>,
    accounts: Mutex<HashMap<String, Arc<Account>>>,
    /// Apps waiting for someone to allow them, by code.
    pub connects: Mutex<connect::Requests>,
    /// Rendered constellation images, by user.
    pub constellations: Mutex<HashMap<String, CachedImage>>,
}

/// A rendered PNG and when it was drawn.
pub type CachedImage = (std::time::Instant, Arc<Vec<u8>>);

impl AppState {
    /// Shared storage of an account, with the limit of its current plan.
    pub fn account(&self, user_id: &str) -> Arc<Account> {
        let limit = if self.plus.known(&self.db, user_id) {
            self.cfg.plus_limit
        } else {
            self.cfg.free_limit
        };
        let mut accounts = self.accounts.lock().unwrap_or_else(|e| e.into_inner());
        if accounts.len() > 4096 {
            accounts.retain(|_, account| Arc::strong_count(account) > 1);
        }
        let account = accounts
            .entry(user_id.to_string())
            .or_insert_with(|| Account::new(self.cfg.data_dir.join("users").join(user_id)))
            .clone();
        account.set_limit(limit);
        account
    }

    /// The main brain of an account, opened lazily and cached.
    pub fn brain(&self, user_id: &str) -> Result<Arc<Index>> {
        if !login::valid_user_id(user_id) {
            bail!("id de usuario no válido");
        }
        let root = self.brain_root(user_id, spaces::MAIN);
        let account = self.account(user_id);
        let daily = self.cfg.daily_dir.clone();
        self.cached_index(format!("u:{user_id}"), move || {
            Vault::new(root, daily, account)
        })
    }

    /// One index per brain or share view, cached with a size limit and expiry.
    pub fn cached_index(
        &self,
        key: String,
        make: impl FnOnce() -> Result<Vault>,
    ) -> Result<Arc<Index>> {
        let now = auth::now();
        let mut brains = self
            .brains
            .lock()
            .map_err(|_| anyhow!("cerebros bloqueados"))?;
        brains.retain(|_, entry| now.saturating_sub(entry.last_used) <= self.cfg.brain_ttl);
        if let Some(entry) = brains.get_mut(&key) {
            entry.last_used = now;
            return Ok(entry.index.clone());
        }
        while brains.len() >= self.cfg.max_brains {
            let oldest = brains
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(id, _)| id.clone());
            match oldest {
                Some(id) => {
                    brains.remove(&id);
                }
                None => break,
            }
        }
        // Opening scans the vault and starts the watcher; holding the lock here
        // avoids two concurrent requests creating two indexes for the same brain.
        let index = Index::open(make()?)?;
        brains.insert(
            key,
            BrainEntry {
                index: index.clone(),
                last_used: now,
            },
        );
        Ok(index)
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "serlink",
    version,
    about = "Un segundo cerebro Markdown, autohospedado, con API y MCP",
    propagate_version = true
)]
struct Cli {
    /// Carpeta con la base de datos y un vault por cuenta
    #[arg(
        long,
        env = "SERLINK_DATA_DIR",
        default_value = "./data",
        global = true
    )]
    data_dir: PathBuf,

    /// Dirección de escucha (ej. 127.0.0.1:8787)
    #[arg(
        long,
        env = "SERLINK_BIND",
        default_value = "127.0.0.1:8787",
        global = true
    )]
    bind: String,

    /// Carpeta de notas diarias dentro de cada cerebro
    #[arg(long, env = "SERLINK_DAILY_DIR", global = true)]
    daily_dir: Option<String>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Arranca el servidor web y la API
    Serve,
    /// Habla MCP por stdio (para conectar una IA)
    Mcp {
        /// Cuenta cuyo cerebro se expone (id de Discord). Si solo hay una, es opcional.
        #[arg(long, env = "SERLINK_USER")]
        user: Option<String>,
    },
    /// Prepara la base de datos y el directorio de datos
    Init,
    /// Muestra la configuración efectiva
    Info,
}

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();
    let mut cli = Cli::parse();
    let command = cli.command.take().unwrap_or(Command::Serve);
    let user = match &command {
        Command::Mcp { user } => user.clone(),
        _ => None,
    };
    let state = build_state(cli)?;

    match command {
        Command::Serve => serve(state).await,
        Command::Mcp { .. } => {
            let user_id = match user {
                Some(user) => user,
                None => {
                    let users = state.db.list_users()?;
                    match users.as_slice() {
                        [only] => only.0.clone(),
                        [] => bail!(
                            "no hay ninguna cuenta todavía: abre la web y entra con Discord una vez"
                        ),
                        _ => {
                            let list = users
                                .iter()
                                .map(|(id, name, _)| format!("  {id}  {name}"))
                                .collect::<Vec<_>>()
                                .join("\n");
                            bail!("hay varias cuentas; elige una con --user <id>:\n{list}")
                        }
                    }
                }
            };
            tracing::info!("MCP stdio sobre el cerebro de {user_id}");
            mcp::run_stdio(state, user_id).await
        }
        Command::Init => {
            let (users, tokens) = state.db.stats()?;
            println!("Datos listos en {}", state.cfg.data_dir.display());
            println!("Cuentas: {users} · tokens: {tokens}");
            println!("Arranca con: serlink serve");
            Ok(())
        }
        Command::Info => {
            let (users, tokens) = state.db.stats()?;
            println!("serlink {VERSION}");
            println!("datos:      {}", state.cfg.data_dir.display());
            println!("bind:       {}", state.cfg.bind);
            println!("login:      {}", state.cfg.login_url);
            println!(
                "público:    {}",
                state.cfg.public_url.as_deref().unwrap_or("(automático)")
            );
            println!("diario:     {}", state.cfg.daily_dir);
            println!("cuentas:    {users}");
            println!("tokens:     {tokens}");
            for (id, name, _) in state.db.list_users()? {
                println!("  - {id}  {name}");
            }
            Ok(())
        }
    }
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,tower_http=warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .try_init();
}

fn build_state(cli: Cli) -> Result<Arc<AppState>> {
    let cfg = Config::from_cli(cli.data_dir, cli.bind, cli.daily_dir)?;
    std::fs::create_dir_all(&cfg.data_dir)?;
    let db = Db::open(&cfg.data_dir.join("serlink.db"))?;
    let login = LoginClient::new(&cfg.login_url)?;
    let plus = PlusClient::new(&cfg.tbc_url, config::non_empty("SERLINK_TBC_KEY"))?;
    if !plus.enabled() {
        tracing::info!("sin SERLINK_TBC_KEY: todas las cuentas son gratuitas");
    }
    let (users, tokens) = db.stats()?;
    tracing::info!(
        "datos: {} · {} cuentas · {} tokens · login {}",
        cfg.data_dir.display(),
        users,
        tokens,
        cfg.login_url
    );
    if cfg.login_url.starts_with("http://")
        && !cfg.login_url.contains("127.0.0.1")
        && !cfg.login_url.contains("localhost")
    {
        tracing::warn!("SERLINK_LOGIN_URL usa HTTP sin cifrar");
    }
    Ok(Arc::new(AppState {
        cfg,
        db,
        login,
        plus,
        brains: Mutex::new(HashMap::new()),
        accounts: Mutex::new(HashMap::new()),
        connects: Mutex::new(HashMap::new()),
        constellations: Mutex::new(HashMap::new()),
    }))
}

async fn serve(state: Arc<AppState>) -> Result<()> {
    let app = Router::new()
        .route("/api/me", get(api::me))
        .route("/api/logout", post(api::logout))
        .route("/agent.txt", get(api::agent_txt))
        .route("/llms.txt", get(api::agent_txt))
        .route(
            "/api/tokens",
            get(api::tokens_list).post(api::tokens_create),
        )
        .route("/api/tokens/{id}", delete(api::tokens_delete))
        .route("/api/connect", post(connect::start))
        .route("/api/connect/token", post(connect::claim))
        .route(
            "/api/connect/{code}",
            get(connect::show).post(connect::answer),
        )
        .route("/api/list", get(api::list))
        .route("/api/create", post(api::create_note))
        .route("/api/rename", post(api::rename_note))
        .route(
            "/api/notes/{*path}",
            get(api::get_note)
                .put(api::put_note)
                .delete(api::delete_note),
        )
        .route("/api/render", post(api::render))
        .route("/api/search", get(api::search))
        .route("/api/tags", get(api::tags))
        .route("/api/tag", get(api::tag_notes))
        .route("/api/graph", get(api::graph))
        .route("/api/stats", get(api::stats))
        .route("/api/recent", get(api::recent))
        .route("/api/daily", post(api::daily))
        .route(
            "/api/files/{*path}",
            get(api::file).put(api::put_file).delete(api::delete_file),
        )
        .route("/api/sync", get(api::sync_manifest))
        .route("/api/space", get(share_api::space))
        .route("/api/spaces", get(share_api::spaces))
        .route("/api/brains", post(share_api::create_brain))
        .route(
            "/api/brains/{id}",
            patch(share_api::rename_brain).delete(share_api::delete_brain),
        )
        .route("/api/shares", post(share_api::create_share))
        .route(
            "/api/shares/{id}",
            get(share_api::share_people)
                .patch(share_api::update_share)
                .delete(share_api::delete_share),
        )
        .route("/api/shares/{id}/invites", post(share_api::create_invite))
        .route(
            "/api/shares/{id}/invites/{invite}",
            delete(share_api::delete_invite),
        )
        .route(
            "/api/shares/{id}/members/{member}",
            delete(share_api::remove_member),
        )
        .route(
            "/api/invites/{code}",
            get(share_api::invite_preview).post(share_api::accept_invite),
        )
        .route("/api/bridges", post(share_api::create_bridge))
        .route("/api/bridges/{id}", delete(share_api::delete_bridge))
        .route("/api/profile", put(share_api::update_profile))
        .route("/c/{file}", get(api::constellation))
        .route("/mcp", post(mcp::http_handler).get(mcp::http_info))
        .fallback(api::static_files)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_auth,
        ))
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .layer(TraceLayer::new_for_http())
        .layer(CompressionLayer::new())
        .with_state(state.clone());

    let listener = tokio::net::TcpListener::bind(&state.cfg.bind).await?;
    let addr = listener.local_addr()?;
    tracing::info!(
        "serlink {VERSION} escuchando en http://{addr} — datos {}",
        state.cfg.data_dir.display()
    );
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
            tracing::info!("cerrando…");
        })
        .await?;
    Ok(())
}
