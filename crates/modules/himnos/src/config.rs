use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};

const REDIRECT_URI: &str = "http://127.0.0.1:43821/callback";
const CONFIG_FILE: &str = "config.toml";
const DEFAULT_VOLUME: u8 = 60;
/// Carpetas usadas cuando Himnos era una aplicación aparte, de la más reciente a la más antigua.
const LEGACY_DIRS: [&str; 2] = ["himnos", "surco"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AppConfig {
    pub client_id: String,
    pub volume: u8,
    /// Spotify Soloist ya tiene guardada su clave.
    pub audio_configured: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            client_id: String::new(),
            volume: DEFAULT_VOLUME,
            audio_configured: false,
        }
    }
}

/// Carpeta donde viven el ejecutable, los datos y la caché de Spotify Soloist.
pub fn audio_dir() -> anyhow::Result<PathBuf> {
    Ok(data_dir(&app_data()?).join("soloist"))
}

pub fn redirect_uri() -> &'static str {
    REDIRECT_URI
}

fn app_data() -> anyhow::Result<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .context("no se encontró %APPDATA%")
}

fn data_dir(base: &Path) -> PathBuf {
    base.join(notch_storage::data_dir_name()).join("himnos")
}

pub fn load() -> anyhow::Result<AppConfig> {
    let override_id = std::env::var("HIMNOS_CLIENT_ID")
        .map(|id| id.trim().to_owned())
        .unwrap_or_default();
    let loaded = load_from(&app_data()?);
    let mut config = if override_id.is_empty() {
        loaded?
    } else {
        AppConfig {
            client_id: override_id,
            ..loaded.unwrap_or_default()
        }
    };
    config.client_id = config.client_id.trim().to_owned();
    config.volume = config.volume.min(100);
    Ok(config)
}

fn load_from(base: &Path) -> anyhow::Result<AppConfig> {
    migrate_legacy_config(base)?;

    let path = data_dir(base).join(CONFIG_FILE);
    if !path.exists() {
        return Ok(AppConfig::default());
    }

    let raw =
        fs::read_to_string(&path).with_context(|| format!("no se pudo leer {}", path.display()))?;
    toml::from_str(&raw).context("config.toml de Himnos no es válido")
}

pub fn update(change: impl FnOnce(&mut AppConfig)) -> anyhow::Result<()> {
    update_in(&app_data()?, change)
}

fn update_in(base: &Path, change: impl FnOnce(&mut AppConfig)) -> anyhow::Result<()> {
    let dir = data_dir(base);
    fs::create_dir_all(&dir).with_context(|| format!("no se pudo crear {}", dir.display()))?;
    let path = dir.join(CONFIG_FILE);
    // Un archivo dañado se reemplaza, como al volver a pegar el Client ID.
    let mut config = load_from(base).unwrap_or_default();
    change(&mut config);
    let raw = toml::to_string_pretty(&config).context("no se pudo serializar config.toml")?;
    fs::write(&path, raw).with_context(|| format!("no se pudo escribir {}", path.display()))?;
    Ok(())
}

fn migrate_legacy_config(base: &Path) -> anyhow::Result<()> {
    let dir = data_dir(base);
    let current = dir.join(CONFIG_FILE);
    if current.exists() {
        return Ok(());
    }

    let Some(legacy) = LEGACY_DIRS
        .iter()
        .map(|legacy| base.join(legacy).join(CONFIG_FILE))
        .find(|path| path.exists())
    else {
        return Ok(());
    };

    fs::create_dir_all(&dir).with_context(|| format!("no se pudo crear {}", dir.display()))?;
    fs::copy(&legacy, &current).with_context(|| {
        format!(
            "no se pudo migrar la configuración desde {}",
            legacy.display()
        )
    })?;
    tracing::info!("configuración de Himnos migrada a {}", dir.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempBase(PathBuf);

    impl TempBase {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("notch-himnos-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn legacy(&self, dir: &str, client_id: &str) {
            let dir = self.0.join(dir);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join(CONFIG_FILE),
                format!("client_id = \"{client_id}\""),
            )
            .unwrap();
        }
    }

    impl Drop for TempBase {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn migrates_most_recent_legacy_config() {
        let base = TempBase::new("migrate");
        base.legacy("surco", "old");
        base.legacy("himnos", "new");

        assert_eq!(load_from(&base.0).unwrap().client_id, "new");
        assert!(
            base.0
                .join("notch")
                .join("himnos")
                .join(CONFIG_FILE)
                .exists()
        );
    }

    #[test]
    fn keeps_current_config_over_legacy() {
        let base = TempBase::new("keep");
        base.legacy("himnos", "legacy");
        update_in(&base.0, |config| config.client_id = "current".into()).unwrap();

        assert_eq!(load_from(&base.0).unwrap().client_id, "current");
    }

    #[test]
    fn saving_volume_keeps_client_id() {
        let base = TempBase::new("volume");
        base.legacy("himnos", "abc");
        assert_eq!(load_from(&base.0).unwrap().volume, DEFAULT_VOLUME);

        update_in(&base.0, |config| config.volume = 25).unwrap();
        let config = load_from(&base.0).unwrap();
        assert_eq!((config.client_id.as_str(), config.volume), ("abc", 25));
    }

    #[test]
    fn missing_config_is_empty_and_invalid_config_fails() {
        let base = TempBase::new("invalid");
        assert_eq!(load_from(&base.0).unwrap(), AppConfig::default());

        fs::create_dir_all(data_dir(&base.0)).unwrap();
        fs::write(data_dir(&base.0).join(CONFIG_FILE), "client_id = [").unwrap();
        assert!(load_from(&base.0).is_err());
    }
}
