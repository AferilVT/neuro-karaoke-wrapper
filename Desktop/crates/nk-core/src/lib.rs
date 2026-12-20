//! NeuroKaraoke core: API client, models and caches. No UI dependencies.
pub mod api;
pub mod artists;
pub mod auth;
pub mod cache;
pub mod catalog;
pub mod chat;
pub mod credits;
pub mod discord;
pub mod endpoints;
pub mod error;
pub mod images;
pub mod instance;
pub mod listen;
pub mod lyrics;
mod mirror;
pub mod models;
pub mod paths;
mod protect;
pub mod search;
pub mod settings;
pub mod singer;
pub mod theme;
pub mod update;
pub mod urls;

pub use error::NkError;
