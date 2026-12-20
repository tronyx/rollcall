//! Rollcall backend: filament inventory API and product-page metadata parser.

pub mod about;
pub mod auth;
pub mod backup;
pub mod catalog;
pub mod config;
pub mod connect;
pub mod db;
pub mod error;
pub mod etsy;
pub mod events;
pub mod gcode;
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
pub mod update;
pub mod web;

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
}
