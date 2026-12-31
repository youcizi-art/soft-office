use directories::ProjectDirs;
use keyring::Entry;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

const SERVICE_NAME: &str = "me.ycz.deskoffice";
const TOKEN_ACCOUNT: &str = "office_website_auth_token";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CloudConfig {
    pub server_url: String,
}

fn config_file_path() -> Result<PathBuf, String> {
    let dirs = ProjectDirs::from("me", "ycz", "DeskOffice")
        .ok_or_else(|| "Failed to resolve application config directory".to_string())?;
    let cfg_dir = dirs.config_dir();
    fs::create_dir_all(cfg_dir).map_err(|e| format!("Failed to create config dir: {e}"))?;
    Ok(cfg_dir.join("cloud_config.json"))
}

pub fn load_cloud_config() -> CloudConfig {
    let Ok(path) = config_file_path() else {
        return CloudConfig::default();
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return CloudConfig::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_cloud_config(config: &CloudConfig) -> Result<(), String> {
    let path = config_file_path()?;
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| format!("Failed to serialize cloud config: {e}"))?;
    fs::write(path, json).map_err(|e| format!("Failed to write cloud config: {e}"))
}

/// 将 office-website 登录 Token 安全写入 Windows 凭据管理器
pub fn save_auth_token(token: &str) -> Result<(), String> {
    let entry = Entry::new(SERVICE_NAME, TOKEN_ACCOUNT)
        .map_err(|e| format!("Failed to open Windows Credential Manager: {e}"))?;
    entry
        .set_password(token)
        .map_err(|e| format!("Failed to save token in Windows Credential Manager: {e}"))
}

/// 从 Windows 凭据管理器读取已保存的 Token
pub fn load_auth_token() -> Option<String> {
    let entry = Entry::new(SERVICE_NAME, TOKEN_ACCOUNT).ok()?;
    entry.get_password().ok().filter(|t| !t.trim().is_empty())
}

/// 清除 Windows 凭据管理器中的 Token
pub fn clear_auth_token() -> Result<(), String> {
    let entry = Entry::new(SERVICE_NAME, TOKEN_ACCOUNT)
        .map_err(|e| format!("Failed to open Windows Credential Manager: {e}"))?;
    match entry.delete_credential() {
        Ok(_) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("Failed to delete credential: {e}")),
    }
}
