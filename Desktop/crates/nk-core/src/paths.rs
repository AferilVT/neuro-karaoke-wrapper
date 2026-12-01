//! Where settings and caches live. `NK_DATA_DIR` overrides both (tests, manual checks).
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirKind {
    Config,
    Cache,
}

const APP_DIR: &str = "nk-desktop";

pub fn data_dir(kind: DirKind) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("NK_DATA_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let base = match kind {
        DirKind::Config => dirs::config_dir(),
        DirKind::Cache => dirs::cache_dir(),
    }?;
    Some(base.join(APP_DIR))
}

pub fn settings_file() -> Option<PathBuf> {
    data_dir(DirKind::Config).map(|d| d.join("settings.json"))
}

pub fn catalog_cache_file() -> Option<PathBuf> {
    data_dir(DirKind::Cache).map(|d| d.join("catalog.json"))
}

pub fn credits_cache_file() -> Option<PathBuf> {
    data_dir(DirKind::Cache).map(|d| d.join("credits.json"))
}

pub fn chat_emotes_cache_file() -> Option<PathBuf> {
    data_dir(DirKind::Cache).map(|d| d.join("chat-emotes.json"))
}

pub fn token_file() -> Option<PathBuf> {
    data_dir(DirKind::Config).map(|d| d.join("token.json"))
}

/// `{port, key}` of the running instance (single-instance hand-off).
pub fn instance_file() -> Option<PathBuf> {
    data_dir(DirKind::Config).map(|d| d.join("instance.json"))
}
