//! Rollcall backend: filament inventory API and product-page metadata parser.

pub mod about;
pub mod auth;
pub mod backup;
pub mod catalog;
pub mod channel;
pub mod config;
pub mod connect;
pub mod db;
pub mod discover;
pub mod error;
pub mod etsy;
pub mod events;
pub mod gcode;
pub mod helpers;
pub mod jobs;
pub mod logging;
pub mod mail;
pub mod materials;
pub mod mcp;
pub mod metrics;
pub mod model_files;
pub mod model_size;
pub mod models;
pub mod net;
pub mod notify;
pub mod openapi;
pub mod ratelimit;
pub mod repo;
pub mod routes;
pub mod scraper;
pub mod secrets;
pub mod site;
pub mod spoolman;
pub mod stripe;
pub mod tax;
pub mod update;
pub mod web;
pub mod woo;

/// The tunnel between Rollcall and a home helper, from the `rollcall-link`
/// crate, which the helper program shares.
pub use rollcall_link::tunnel;

use db::Db;
use std::{path::PathBuf, sync::Arc};

/// Shared state handed to every axum handler.
#[derive(Clone)]
pub struct AppState {
    pub pool: Db,
    pub scraper: Arc<scraper::ScraperService>,
    /// Folder holding uploaded photos (`UPLOAD_DIR`).
    pub uploads: Arc<PathBuf>,
    /// Folder holding backups (`BACKUP_DIR`).
    pub backups: Arc<PathBuf>,
    /// The model library folder a scan reads (`LIBRARY_DIR`).
    pub library: Arc<PathBuf>,
    /// The community filament catalog.
    pub catalog: Arc<catalog::Catalog>,
    /// Live updates for open pages.
    pub events: events::Events,
    /// The printers Rollcall follows.
    pub printers: std::sync::Arc<connect::Connections>,
    /// Notifications and the Home Assistant sensors.
    pub notify: Arc<notify::Notifier>,
    /// The log's level and files, changeable from Settings › Logging.
    pub logging: Arc<logging::Logging>,
    /// The code that creating the first account asks for, made at start-up
    /// when there was no account and written to the log
    /// ([`auth::new_setup_code`]). `None` when there were accounts already,
    /// and in tests that don't set one.
    pub setup_code: Option<Arc<str>>,
    /// The daily exchange-rates fetch, which Settings › Exchange rates can
    /// run now or wake early.
    pub rates: Arc<repo::rates::Fetcher>,
    /// Finding printers on the local network, for a printer's connection.
    pub discovery: Arc<discover::Discovery>,
    /// The helpers that are connected right now.
    pub helpers: Arc<helpers::Tunnels>,
}
