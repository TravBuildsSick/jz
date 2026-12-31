//! Which language server each language uses, and the on-disk cache of what a
//! server reported it can do.

use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub command: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedServer {
    pub command: String,
    pub args: Vec<String>,
    pub legend: Vec<String>,
    // Caches written before this field existed only recorded servers with tokens.
    #[serde(default = "default_semantic_tokens")]
    pub semantic_tokens: bool,
    // Server binary mtime, so an upgraded server is asked again.
    #[serde(default)]
    pub modified: Option<u64>,
}

fn default_semantic_tokens() -> bool {
    true
}

pub fn server_for(language: &str) -> Option<ServerConfig> {
    match language {
        "rust" => Some(ServerConfig {
            command: "rust-analyzer".into(),
            args: vec![],
        }),

        "python" => Some(ServerConfig {
            command: "pylsp".into(),
            args: vec![],
        }),

        "shell" => Some(ServerConfig {
            command: "bash-language-server".into(),
            args: vec!["start".into()],
        }),

        _ => None,
    }
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("jz")
}

pub fn cache_dir() -> PathBuf {
    config_dir().join("cache")
}

pub fn cache_file(language: &str) -> PathBuf {
    cache_dir().join(format!("{language}.toml"))
}

pub fn load_cache(language: &str) -> Option<CachedServer> {
    let path = cache_file(language);

    let contents = fs::read_to_string(path).ok()?;

    toml::from_str(&contents).ok()
}

pub fn save_cache(
    language: &str,
    server: &ServerConfig,
    legend: &[String],
    semantic_tokens: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(cache_dir())?;

    let cached = CachedServer {
        command: server.command.clone(),
        args: server.args.clone(),
        legend: legend.to_vec(),
        semantic_tokens,
        modified: server_modified(server),
    };

    let contents = toml::to_string_pretty(&cached)?;

    fs::write(cache_file(language), contents)?;

    Ok(())
}

// A cached answer only counts for the same command, args and server binary.
pub fn fresh_cache(language: &str, server: &ServerConfig) -> Option<CachedServer> {
    let cached = load_cache(language)?;

    let fresh = cached.command == server.command
        && cached.args == server.args
        && cached.modified.is_some()
        && cached.modified == server_modified(server);

    fresh.then_some(cached)
}

fn server_modified(server: &ServerConfig) -> Option<u64> {
    let path = if server.command.contains('/') {
        PathBuf::from(&server.command)
    } else {
        env::split_paths(&env::var_os("PATH")?)
            .map(|dir| dir.join(&server.command))
            .find(|path| path.is_file())?
    };

    let modified = fs::metadata(path).ok()?.modified().ok()?;

    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_secs())
}
