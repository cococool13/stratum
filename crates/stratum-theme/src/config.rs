//! `stratum-theme.toml`: the one skin file both front ends read and write.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

use crate::{COLOR_TOKENS, Rgb, ThemeId, ThemePalette};

pub const FILE_NAME: &str = "stratum-theme.toml";
/// Overrides the theme id for one process, below `--theme` and above the file.
pub const ENV_THEME: &str = "STRATUM_THEME";
/// Overrides where the skin file lives.
pub const ENV_THEME_FILE: &str = "STRATUM_THEME_FILE";

#[derive(Debug, Error)]
pub enum ThemeError {
    #[error("unknown theme '{0}' (expected oxide-haze, moon-haze or shrine-gate)")]
    UnknownTheme(String),
    #[error("unknown colour token '{0}' in [overrides]")]
    UnknownToken(String),
    #[error("could not read or write {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not valid: {message}")]
    Parse { path: PathBuf, message: String },
    #[error("no user config directory found; set {ENV_THEME_FILE}")]
    NoConfigDir,
}

/// Contents of the skin file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeConfig {
    #[serde(default)]
    pub theme: ThemeId,
    /// Per-token hex overrides layered on the named theme.
    #[serde(default)]
    pub overrides: BTreeMap<String, Rgb>,
}

impl ThemeConfig {
    pub fn named(theme: ThemeId) -> Self {
        Self {
            theme,
            overrides: BTreeMap::new(),
        }
    }

    /// The named theme with this file's overrides applied.
    pub fn palette(&self) -> Result<ThemePalette, ThemeError> {
        let mut palette = self.theme.palette();
        for (name, value) in &self.overrides {
            if !palette.set_token(name, *value) {
                return Err(ThemeError::UnknownToken(name.clone()));
            }
        }
        Ok(palette)
    }

    /// The file body, with the comments that make it editable by hand.
    pub fn to_toml(&self) -> String {
        let mut out = String::from(
            "# Stratum skin. Read by both `stratum` (CLI and watch TUI) and `stratum-gui`.\n\
             # theme: oxide-haze | moon-haze | shrine-gate\n",
        );
        out.push_str(&format!("theme = \"{}\"\n\n", self.theme.slug()));
        out.push_str(
            "# Optional hex overrides on top of the named theme. Tokens:\n\
             # background surface elevated hairline ink_primary ink_secondary ink_muted\n\
             # accent accent_hot on_accent safe caution warning danger\n\
             # `stratum theme show` reports the contrast of the result.\n\
             [overrides]\n",
        );
        if self.overrides.is_empty() {
            out.push_str("# accent = \"#7C2D32\"\n");
        }
        for (name, value) in &self.overrides {
            out.push_str(&format!("{name} = \"{value}\"\n"));
        }
        out
    }
}

/// Where the skin file lives: `$STRATUM_THEME_FILE`, else the per-user config directory.
pub fn config_path() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os(ENV_THEME_FILE).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(explicit));
    }
    let env_dir = |key: &str| {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let dir = if cfg!(windows) {
        env_dir("APPDATA").map(|d| d.join("Stratum"))
    } else if cfg!(target_os = "macos") {
        env_dir("HOME").map(|d| d.join("Library/Application Support/Stratum"))
    } else {
        env_dir("XDG_CONFIG_HOME")
            .or_else(|| env_dir("HOME").map(|d| d.join(".config")))
            .map(|d| d.join("stratum"))
    };
    dir.map(|d| d.join(FILE_NAME))
}

/// Reads a skin file. A missing file is the default theme, not an error.
pub fn load_from(path: &Path) -> Result<ThemeConfig, ThemeError> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(ThemeConfig::default()),
        Err(source) => {
            return Err(ThemeError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let config: ThemeConfig = toml::from_str(&raw).map_err(|e| ThemeError::Parse {
        path: path.to_path_buf(),
        message: e.message().to_string(),
    })?;
    if let Some(bad) = config
        .overrides
        .keys()
        .find(|k| !COLOR_TOKENS.contains(&k.as_str()))
    {
        return Err(ThemeError::UnknownToken(bad.clone()));
    }
    Ok(config)
}

/// Reads the skin file from its standard place.
pub fn load() -> Result<ThemeConfig, ThemeError> {
    match config_path() {
        Some(path) => load_from(&path),
        None => Ok(ThemeConfig::default()),
    }
}

pub fn save_to(path: &Path, config: &ThemeConfig) -> Result<(), ThemeError> {
    let io = |source| ThemeError::Io {
        path: path.to_path_buf(),
        source,
    };
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(io)?;
    }
    fs::write(path, config.to_toml()).map_err(io)
}

/// Writes the skin file to its standard place and returns that path.
pub fn save(config: &ThemeConfig) -> Result<PathBuf, ThemeError> {
    let path = config_path().ok_or(ThemeError::NoConfigDir)?;
    save_to(&path, config)?;
    Ok(path)
}

/// Makes `id` the saved theme for both front ends. Overrides belong to the theme they were
/// written for, so they are kept only when the theme does not change.
pub fn set_theme(id: ThemeId) -> Result<PathBuf, ThemeError> {
    let mut config = load().unwrap_or_default();
    if config.theme != id {
        config = ThemeConfig::named(id);
    }
    save(&config)
}

/// The palette to draw with: `--theme` flag, then `$STRATUM_THEME`, then the skin file.
/// A flag or environment theme still keeps the file's overrides only when it names the same theme.
pub fn resolve(flag: Option<&str>) -> Result<ThemePalette, ThemeError> {
    let file = load()?;
    let requested = match flag {
        Some(name) => Some(name.parse::<ThemeId>()?),
        None => match std::env::var(ENV_THEME) {
            Ok(name) if !name.trim().is_empty() => Some(name.parse::<ThemeId>()?),
            _ => None,
        },
    };
    match requested {
        Some(id) if id != file.theme => Ok(id.palette()),
        _ => file.palette(),
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("stratum-theme-test-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        dir.join(name)
    }

    #[test]
    fn missing_file_is_the_default_theme() {
        let cfg = load_from(Path::new("/nonexistent/stratum-theme.toml")).expect("default");
        assert_eq!(cfg.theme, ThemeId::OxideHaze);
        assert!(cfg.overrides.is_empty());
    }

    #[test]
    fn config_roundtrips_through_the_toml_file() {
        let path = temp_file("roundtrip.toml");
        let mut cfg = ThemeConfig::named(ThemeId::ShrineGate);
        cfg.overrides.insert("accent".into(), Rgb::hex(0x8A3338));
        save_to(&path, &cfg).expect("save");
        let back = load_from(&path).expect("load");
        assert_eq!(back, cfg);
        assert_eq!(back.palette().expect("palette").accent, Rgb::hex(0x8A3338));
        assert_eq!(
            back.palette().expect("palette").background,
            ThemeId::ShrineGate.palette().background
        );
    }

    #[test]
    fn written_file_without_overrides_parses_back() {
        let path = temp_file("plain.toml");
        save_to(&path, &ThemeConfig::named(ThemeId::MoonHaze)).expect("save");
        let raw = fs::read_to_string(&path).expect("read");
        assert!(raw.contains("theme = \"moon-haze\""));
        assert_eq!(load_from(&path).expect("load").theme, ThemeId::MoonHaze);
    }

    #[test]
    fn hand_edited_file_is_accepted() {
        let path = temp_file("hand.toml");
        fs::write(
            &path,
            "theme = 'moon-haze' # daylight\n[overrides]\ndanger = \"#7a1f23\"\n",
        )
        .expect("write");
        let cfg = load_from(&path).expect("load");
        assert_eq!(cfg.theme, ThemeId::MoonHaze);
        assert_eq!(cfg.overrides.get("danger"), Some(&Rgb::hex(0x7A1F23)));
    }

    #[test]
    fn bad_theme_token_and_hex_are_rejected() {
        let path = temp_file("bad.toml");
        fs::write(&path, "theme = \"dracula\"\n").expect("write");
        assert!(matches!(load_from(&path), Err(ThemeError::Parse { .. })));
        fs::write(&path, "[overrides]\nglow = \"#FFFFFF\"\n").expect("write");
        assert!(matches!(load_from(&path), Err(ThemeError::UnknownToken(_))));
        fs::write(&path, "[overrides]\naccent = \"red\"\n").expect("write");
        assert!(matches!(load_from(&path), Err(ThemeError::Parse { .. })));
    }
}
