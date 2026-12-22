use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use gtk::glib;
use serde::{Deserialize, Serialize};

use crate::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    WindowCropped,
    Window,
    Area,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClipboardMode {
    Path,
    Image,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub mode: Mode,
    pub save_dir: PathBuf,
    pub top_crop: u16,
    pub clipboard: ClipboardMode,
    pub sound: bool,
    pub notification: bool,
}

impl Default for Config {
    fn default() -> Self {
        let pictures = glib::user_special_dir(glib::UserDirectory::Pictures)
            .unwrap_or_else(|| glib::home_dir().join("Pictures"));
        Config {
            mode: Mode::WindowCropped,
            save_dir: pictures.join("snapcrop"),
            top_crop: 87,
            clipboard: ClipboardMode::Path,
            sound: true,
            notification: true,
        }
    }
}

impl Config {
    fn path() -> PathBuf {
        glib::user_config_dir().join("snapcrop").join("config.toml")
    }

    /// Loads the saved settings, or the defaults if none were saved yet.
    pub fn load() -> Result<Self> {
        let path = Self::path();
        match fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text)
                .map_err(|e| format!("Invalid settings in {}: {e}", path.display()).into()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("Cannot read {}: {e}", path.display()).into()),
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path();
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, toml::to_string(self)?)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let config = Config {
            mode: Mode::Area,
            save_dir: "/tmp/with space \"quoted\"".into(),
            top_crop: 120,
            clipboard: ClipboardMode::Image,
            sound: false,
            notification: false,
        };
        let text = toml::to_string(&config).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), config);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let config: Config = toml::from_str("top_crop = 5").unwrap();
        assert_eq!(
            config,
            Config {
                top_crop: 5,
                ..Config::default()
            }
        );
    }
}
