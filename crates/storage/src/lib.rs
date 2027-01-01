#![forbid(unsafe_code)]

use std::path::PathBuf;

use anyhow::Context;

/// App SQLite access. Schema and connections land in later phases.
pub fn data_dir_name() -> &'static str {
    "notch"
}

/// Carpeta donde Notch guarda sus datos: `%APPDATA%\notch`.
pub fn data_dir() -> anyhow::Result<PathBuf> {
    let base = std::env::var_os("APPDATA").context("no se encontró %APPDATA%")?;
    Ok(PathBuf::from(base).join(data_dir_name()))
}

/// Archivo con las preferencias generales de Notch.
pub fn config_path() -> anyhow::Result<PathBuf> {
    Ok(data_dir()?.join("config.toml"))
}
