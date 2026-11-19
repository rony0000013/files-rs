#[allow(clippy::module_inception)]
pub mod config;
pub mod settings_model;

// Explicit re-exports
pub use config::AppConfig;
pub use settings_model::SettingsModel;
