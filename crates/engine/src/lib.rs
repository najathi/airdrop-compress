//! Desktop engine of Dropfold: watches a folder and converts what arrives.

pub mod cli;
pub mod engine;
pub mod paths;
pub mod platform;
mod sandbox;
pub mod settings_file;
pub mod worker;

pub const APP_NAME: &str = "Dropfold";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
