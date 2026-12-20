use crate::model::{AppConfig, AuthFile};
use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Store {
    pub data_dir: PathBuf,
}

impl Store {
    pub fn new(data_dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&data_dir)?;
        Ok(Self { data_dir })
    }

    pub fn config_path(&self) -> PathBuf {
        self.data_dir.join("config.toml")
    }

    pub fn auth_path(&self) -> PathBuf {
        self.data_dir.join("auth.toml")
    }

    pub fn load_config(&self) -> Result<AppConfig> {
        let path = self.config_path();
        if !path.exists() {
            let cfg = AppConfig::default();
            self.save_config(&cfg)?;
            return Ok(cfg);
        }
        let text = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        Ok(toml::from_str(&text)?)
    }

    pub fn save_config(&self, cfg: &AppConfig) -> Result<()> {
        write_toml(&self.config_path(), cfg)
    }

    pub fn load_auth(&self) -> Result<Option<AuthFile>> {
        let path = self.auth_path();
        if !path.exists() {
            return Ok(None);
        }
        let text = fs::read_to_string(&path)?;
        Ok(Some(toml::from_str(&text)?))
    }

    pub fn save_auth(&self, auth: &AuthFile) -> Result<()> {
        write_toml(&self.auth_path(), auth)
    }
}

fn write_toml<T: serde::Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = toml::to_string_pretty(value)?;
    fs::write(path, text)?;
    Ok(())
}
