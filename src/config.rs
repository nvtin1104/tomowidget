//! Cấu hình lưu dạng JSON trong thư mục cấu hình của người dùng.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub widgets: BTreeMap<String, WidgetConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WidgetConfig {
    pub enabled: bool,
    /// Các màn hình được chọn; rỗng nghĩa là màn hình chính.
    pub monitors: Vec<String>,
    /// Vị trí theo pixel, tính từ góc trên trái của từng màn hình.
    pub positions: BTreeMap<String, (i32, i32)>,
    pub values: BTreeMap<String, Value>,
    /// Dữ liệu riêng của widget (báo thức đã đặt...).
    pub state: Value,
}

impl Default for WidgetConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            monitors: Vec::new(),
            positions: BTreeMap::new(),
            values: BTreeMap::new(),
            state: Value::Null,
        }
    }
}

/// `TOMOWIDGET_CONFIG_DIR` cho phép chạy với một bộ cấu hình riêng.
pub fn path() -> PathBuf {
    if let Some(dir) = std::env::var_os("TOMOWIDGET_CONFIG_DIR") {
        return PathBuf::from(dir).join("config.json");
    }
    directories::ProjectDirs::from("", "", "TomoWidget")
        .map_or_else(|| PathBuf::from("."), |d| d.config_dir().to_path_buf())
        .join("config.json")
}

pub fn load(path: &Path) -> Config {
    let Ok(text) = fs::read_to_string(path) else { return Config::default() };
    serde_json::from_str(&text).unwrap_or_else(|e| {
        let backup = path.with_extension("broken.json");
        eprintln!("config hỏng ({e}), giữ bản sao tại {}", backup.display());
        let _ = fs::copy(path, backup);
        Config::default()
    })
}

pub fn save(path: &Path, config: &Config) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(config)?)?;
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tomowidget-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("config.json")
    }

    #[test]
    fn round_trips() {
        let path = temp("round");
        let mut c = Config::default();
        let w = c.widgets.entry("clock".into()).or_default();
        w.positions.insert(r"\\.\DISPLAY2".into(), (12, 34));
        w.values.insert("scale".into(), 1.5.into());
        save(&path, &c).unwrap();
        assert_eq!(load(&path), c);
    }

    #[test]
    fn broken_file_is_backed_up() {
        let path = temp("broken");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ hỏng").unwrap();
        assert_eq!(load(&path), Config::default());
        assert_eq!(fs::read_to_string(path.with_extension("broken.json")).unwrap(), "{ hỏng");
    }
}
