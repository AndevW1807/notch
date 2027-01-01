use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::ModuleId;

/// Preferencias generales de Notch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Se guardan las apps apagadas para que las nuevas empiecen activas.
    /// Se leen como texto para tolerar apps que ya no existen.
    disabled_modules: BTreeSet<String>,
}

impl Config {
    /// Un archivo que no existe equivale a la configuración por defecto.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let raw = match fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => {
                return Err(error).with_context(|| format!("no se pudo leer {}", path.display()));
            }
        };
        toml::from_str(&raw).with_context(|| format!("{} no es válido", path.display()))
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)
                .with_context(|| format!("no se pudo crear {}", dir.display()))?;
        }
        let raw = toml::to_string_pretty(self).context("no se pudo serializar la configuración")?;
        // Se escribe aparte para no dejar un archivo a medias.
        let temp = path.with_extension("toml.tmp");
        fs::write(&temp, raw).with_context(|| format!("no se pudo escribir {}", temp.display()))?;
        fs::rename(&temp, path).with_context(|| format!("no se pudo guardar {}", path.display()))
    }

    pub fn is_enabled(&self, module: ModuleId) -> bool {
        !self.disabled_modules.contains(module.key())
    }

    pub fn set_enabled(&mut self, module: ModuleId, enabled: bool) {
        if enabled {
            self.disabled_modules.remove(module.key());
        } else {
            self.disabled_modules.insert(module.key().to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_disabled_modules() {
        let dir = std::env::temp_dir().join(format!("notch-core-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");

        let mut config = Config::load(&path).unwrap();
        assert!(config.is_enabled(ModuleId::Himnos));

        config.set_enabled(ModuleId::Himnos, false);
        config.save(&path).unwrap();
        config.save(&path).unwrap();
        assert!(!Config::load(&path).unwrap().is_enabled(ModuleId::Himnos));

        config.set_enabled(ModuleId::Himnos, true);
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), Config::default());

        fs::write(&path, "disabled_modules = [\"retirada\", \"himnos\"]").unwrap();
        assert!(!Config::load(&path).unwrap().is_enabled(ModuleId::Himnos));

        fs::write(&path, "disabled_modules = [").unwrap();
        assert!(Config::load(&path).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
