//! Bridge settings, saved as JSON in the app data folder (override the path with BRIDGE_CONFIG).
//! Edited from the settings window, which only exists in dev mode (BRIDGE_DEV=1).
use serde_json::{json, Value};
use std::{fs, path::{Path, PathBuf}};

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub url: String,            // page shown at start; empty = built-in test page
    pub origins: Vec<String>,   // extra origins allowed to use the bridge (the start page's origin is always allowed)
    pub files_root: String,     // folder for WebFS; empty = default
    pub printer: Value,         // default printer: {"type":"usb"|"bluetooth","address"} or {"type":"network","host","port"}; Null = none
}

pub fn path() -> PathBuf {
    std::env::var_os("BRIDGE_CONFIG").map(PathBuf::from).unwrap_or_else(|| bridge::files::app_data_dir().join("config.json"))
}

pub fn load() -> Config { load_from(&path()) }

pub fn save(c: &Config) -> Result<(), String> { save_to(&path(), c) }

fn load_from(p: &Path) -> Config {
    let Ok(text) = fs::read_to_string(p) else { return Config::default() };
    match serde_json::from_str::<Value>(&text) {
        Ok(v) => Config {
            url: v["url"].as_str().unwrap_or("").to_string(),
            origins: v["origins"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            files_root: v["filesRoot"].as_str().unwrap_or("").to_string(),
            printer: if v["printer"].is_object() { v["printer"].clone() } else { Value::Null },
        },
        Err(e) => {
            eprintln!("config {}: {e} (ignored)", p.display());
            Config::default()
        }
    }
}

fn save_to(p: &Path, c: &Config) -> Result<(), String> {
    if let Some(dir) = p.parent() { fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?; }
    let v = json!({"url": c.url, "origins": c.origins, "filesRoot": c.files_root, "printer": c.printer});
    fs::write(p, serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| format!("save {}: {e}", p.display()))
}

impl Default for Config {
    fn default() -> Self {
        Config { url: String::new(), origins: vec![], files_root: String::new(), printer: Value::Null }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_missing_file_is_default() {
        let dir = std::env::temp_dir().join(format!("bridge-config-{}", std::process::id()));
        let file = dir.join("config.json");
        assert_eq!(load_from(&file), Config::default());
        let c = Config {
            url: "https://example.com/app".into(), origins: vec!["https://cdn.example.com".into()], files_root: "/tmp/x".into(),
            printer: json!({"type": "network", "host": "192.168.1.50", "port": 9100}),
        };
        save_to(&file, &c).unwrap();
        assert_eq!(load_from(&file), c);
        fs::write(&file, "{ not json").unwrap();
        assert_eq!(load_from(&file), Config::default(), "broken file is ignored, not fatal");
        fs::remove_dir_all(dir).unwrap();
    }
}
