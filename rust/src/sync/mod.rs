pub mod templates;

use crate::cloud;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSession {
    pub session_id: String,
    pub title: String,
    pub doc_type: String,
    pub local_path: String,
    pub source: String,
    pub cloud_doc_id: Option<String>,
    pub cloud_updated_at: Option<u64>,
    pub category_id: Option<String>,
    /// synced | syncing | conflict | local_only | error
    pub sync_state: String,
    pub last_synced_at: Option<u64>,
    pub last_error: Option<String>,
    pub remote_conflict_updated_at: Option<u64>,
    #[serde(skip)]
    pub last_seen_mtime_ms: u64,
    #[serde(skip)]
    pub last_seen_size: u64,
}

#[derive(Clone)]
pub struct SyncManager {
    sessions: Arc<Mutex<HashMap<String, SyncSession>>>,
}

impl SyncManager {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn list_sessions(&self) -> Vec<SyncSession> {
        let guard = self.sessions.lock().await;
        let mut items: Vec<SyncSession> = guard.values().cloned().collect();
        items.sort_by(|a, b| b.last_synced_at.cmp(&a.last_synced_at));
        items
    }

    /// 查找随 DeskOffice 安装包内置的原生 C++ 引擎（engine/DesktopEditors.exe）
    pub fn resolve_bundled_engine() -> Result<PathBuf, String> {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Failed to locate DeskOffice executable directory: {e}"))?;
        let base_dir = exe
            .parent()
            .ok_or_else(|| "Unable to determine DeskOffice installation directory".to_string())?;

        let candidates = [
            base_dir.join("engine").join("DesktopEditors.exe"),
            base_dir.join("DesktopEditors.exe"),
            base_dir
                .parent()
                .map(|p| p.join("engine").join("DesktopEditors.exe"))
                .unwrap_or_default(),
        ];

        for candidate in candidates {
            if candidate.exists() {
                return Ok(candidate);
            }
        }

        Err(format!(
            "Bundled native DeskOffice engine not found under {}. Run scripts/build-deskoffice.ps1 to assemble the standalone package.",
            base_dir.display()
        ))
    }

    fn launch_in_engine(local_path: &Path) -> Result<(), String> {
        let engine = Self::resolve_bundled_engine()?;
        Command::new(&engine)
            .arg(local_path)
            .spawn()
            .map_err(|e| format!("Failed to open document in DeskOffice engine: {e}"))?;
        Ok(())
    }

    pub async fn open_cloud_document(
        &self,
        doc_id: String,
        name: String,
        doc_type: String,
        category_id: Option<String>,
        updated_at: Option<u64>,
    ) -> Result<SyncSession, String> {
        {
            let guard = self.sessions.lock().await;
            if let Some(existing) = guard
                .values()
                .find(|s| s.cloud_doc_id.as_deref() == Some(doc_id.as_str()))
            {
                let path = PathBuf::from(&existing.local_path);
                if path.exists() {
                    Self::launch_in_engine(&path)?;
                    return Ok(existing.clone());
                }
            }
        }

        let downloaded = cloud::download_document(doc_id.clone()).await?;
        let bytes = BASE64
            .decode(&downloaded.base64_data)
            .map_err(|e| format!("Failed to decode cloud document payload: {e}"))?;

        let safe_name = sanitize_filename(&name);
        let dir = get_workspace_dir().join("cloud").join(&doc_id);
        fs::create_dir_all(&dir).map_err(|e| format!("Failed to prepare workspace dir: {e}"))?;
        let local_path = dir.join(&safe_name);
        fs::write(&local_path, &bytes)
            .map_err(|e| format!("Failed to write local working copy: {e}"))?;

        Self::launch_in_engine(&local_path)?;
        let (mtime_ms, size) = file_fingerprint(&local_path);

        let session = SyncSession {
            session_id: format!("sync-{}", Uuid::new_v4()),
            title: name,
            doc_type,
            local_path: local_path.to_string_lossy().to_string(),
            source: "cloud".to_string(),
            cloud_doc_id: Some(doc_id),
            cloud_updated_at: downloaded.updated_at.or(updated_at),
            category_id,
            sync_state: "synced".to_string(),
            last_synced_at: Some(now_millis()),
            last_error: None,
            remote_conflict_updated_at: None,
            last_seen_mtime_ms: mtime_ms,
            last_seen_size: size,
        };

        {
            let mut guard = self.sessions.lock().await;
            guard.insert(session.session_id.clone(), session.clone());
        }
        Ok(session)
    }

    pub async fn open_local_document(&self, file_path: String) -> Result<SyncSession, String> {
        let path = PathBuf::from(&file_path);
        if !path.exists() {
            return Err(format!("Local file does not exist: {file_path}"));
        }

        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Untitled")
            .to_string();
        let doc_type = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("docx")
            .to_lowercase();

        Self::launch_in_engine(&path)?;
        let (mtime_ms, size) = file_fingerprint(&path);

        {
            let guard = self.sessions.lock().await;
            if let Some(existing) = guard.values().find(|s| s.local_path == file_path) {
                return Ok(existing.clone());
            }
        }

        let session = SyncSession {
            session_id: format!("sync-{}", Uuid::new_v4()),
            title,
            doc_type,
            local_path: file_path,
            source: "local".to_string(),
            cloud_doc_id: None,
            cloud_updated_at: None,
            category_id: None,
            sync_state: "local_only".to_string(),
            last_synced_at: Some(now_millis()),
            last_error: None,
            remote_conflict_updated_at: None,
            last_seen_mtime_ms: mtime_ms,
            last_seen_size: size,
        };

        {
            let mut guard = self.sessions.lock().await;
            guard.insert(session.session_id.clone(), session.clone());
        }
        Ok(session)
    }

    pub async fn create_document(
        &self,
        doc_type: String,
        title: Option<String>,
    ) -> Result<SyncSession, String> {
        let ext = doc_type.trim().to_lowercase();
        let bytes = templates::create_blank_document(&ext)?;

        let raw_title = title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| format!("Untitled.{ext}"));
        let final_name = if raw_title.to_lowercase().ends_with(&format!(".{ext}")) {
            raw_title
        } else {
            format!("{raw_title}.{ext}")
        };

        let dir = get_workspace_dir()
            .join("drafts")
            .join(Uuid::new_v4().to_string());
        fs::create_dir_all(&dir).map_err(|e| format!("Failed to create drafts directory: {e}"))?;
        let local_path = dir.join(sanitize_filename(&final_name));
        fs::write(&local_path, &bytes)
            .map_err(|e| format!("Failed to write new template document: {e}"))?;

        Self::launch_in_engine(&local_path)?;
        let (mtime_ms, size) = file_fingerprint(&local_path);

        let session = SyncSession {
            session_id: format!("sync-{}", Uuid::new_v4()),
            title: final_name,
            doc_type: ext,
            local_path: local_path.to_string_lossy().to_string(),
            source: "new".to_string(),
            cloud_doc_id: None,
            cloud_updated_at: None,
            category_id: None,
            sync_state: "local_only".to_string(),
            last_synced_at: Some(now_millis()),
            last_error: None,
            remote_conflict_updated_at: None,
            last_seen_mtime_ms: mtime_ms,
            last_seen_size: size,
        };

        {
            let mut guard = self.sessions.lock().await;
            guard.insert(session.session_id.clone(), session.clone());
        }
        Ok(session)
    }

    pub async fn sync_session_now(
        &self,
        session_id: &str,
        force_overwrite: bool,
    ) -> Result<SyncSession, String> {
        let snapshot = {
            let mut guard = self.sessions.lock().await;
            let s = guard
                .get_mut(session_id)
                .ok_or_else(|| format!("Sync session '{session_id}' not found"))?;
            s.sync_state = "syncing".to_string();
            s.last_error = None;
            s.clone()
        };

        let cloud_doc_id = snapshot
            .cloud_doc_id
            .clone()
            .ok_or_else(|| "This document is not linked to cloud yet".to_string())?;

        let path = PathBuf::from(&snapshot.local_path);
        let bytes = fs::read(&path)
            .map_err(|e| format!("Failed to read local file for cloud sync: {e}"))?;
        let (mtime_ms, size) = file_fingerprint(&path);

        let result = cloud::update_document(
            cloud_doc_id,
            BASE64.encode(&bytes),
            snapshot.cloud_updated_at,
            force_overwrite,
            None,
        )
        .await;

        let updated = {
            let mut guard = self.sessions.lock().await;
            let s = guard
                .get_mut(session_id)
                .ok_or_else(|| "Session removed during sync".to_string())?;
            s.last_seen_mtime_ms = mtime_ms;
            s.last_seen_size = size;

            match result {
                Ok(res) if res.conflict => {
                    s.sync_state = "conflict".to_string();
                    s.remote_conflict_updated_at = res.remote_updated_at;
                    s.last_error = Some("Cloud version conflict detected".to_string());
                }
                Ok(res) => {
                    s.sync_state = "synced".to_string();
                    s.cloud_updated_at = res.remote_updated_at.or(Some(now_millis()));
                    s.last_synced_at = Some(now_millis());
                    s.remote_conflict_updated_at = None;
                    s.last_error = None;
                }
                Err(err) => {
                    s.sync_state = "error".to_string();
                    s.last_error = Some(err);
                }
            }
            s.clone()
        };

        if let Some(ref err) = updated.last_error {
            if updated.sync_state == "error" {
                return Err(err.clone());
            }
        }
        Ok(updated)
    }

    pub async fn upload_session_to_cloud(
        &self,
        session_id: &str,
        name: String,
        category_id: Option<String>,
    ) -> Result<SyncSession, String> {
        let snapshot = {
            let guard = self.sessions.lock().await;
            guard
                .get(session_id)
                .cloned()
                .ok_or_else(|| format!("Sync session '{session_id}' not found"))?
        };

        let path = PathBuf::from(&snapshot.local_path);
        let bytes = fs::read(&path)
            .map_err(|e| format!("Failed to read local file for cloud upload: {e}"))?;
        let (mtime_ms, size) = file_fingerprint(&path);

        let uploaded: Value = cloud::upload_new_document(
            name.clone(),
            snapshot.doc_type.clone(),
            category_id.clone(),
            BASE64.encode(&bytes),
        )
        .await?;

        let new_id = uploaded.get("id").and_then(|v| v.as_str()).map(|s| s.to_string());
        let new_updated = uploaded.get("updatedAt").and_then(|v| v.as_u64());
        let new_name = uploaded
            .get("name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or(name);

        let mut guard = self.sessions.lock().await;
        let s = guard
            .get_mut(session_id)
            .ok_or_else(|| "Session removed during upload".to_string())?;
        s.source = "cloud".to_string();
        s.title = new_name;
        s.cloud_doc_id = new_id;
        s.cloud_updated_at = new_updated.or(Some(now_millis()));
        s.category_id = category_id;
        s.sync_state = "synced".to_string();
        s.last_synced_at = Some(now_millis());
        s.remote_conflict_updated_at = None;
        s.last_error = None;
        s.last_seen_mtime_ms = mtime_ms;
        s.last_seen_size = size;
        Ok(s.clone())
    }

    pub async fn close_session(&self, session_id: &str) {
        let mut guard = self.sessions.lock().await;
        guard.remove(session_id);
    }

    /// 后台监听活跃文档保存事件（Ctrl+S 后自动同步回 office-website Cloudflare R2）
    pub fn spawn_watcher(self) {
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(1200)).await;
                let candidates: Vec<(String, PathBuf, u64, u64, bool)> = {
                    let guard = self.sessions.lock().await;
                    guard
                        .values()
                        .filter(|s| s.sync_state != "syncing" && s.sync_state != "conflict")
                        .map(|s| {
                            (
                                s.session_id.clone(),
                                PathBuf::from(&s.local_path),
                                s.last_seen_mtime_ms,
                                s.last_seen_size,
                                s.cloud_doc_id.is_some(),
                            )
                        })
                        .collect()
                };

                for (session_id, path, prev_mtime, prev_size, is_cloud) in candidates {
                    if !path.exists() {
                        continue;
                    }
                    let (cur_mtime, cur_size) = file_fingerprint(&path);
                    if cur_mtime == 0 || (cur_mtime == prev_mtime && cur_size == prev_size) {
                        continue;
                    }
                    tokio::time::sleep(Duration::from_millis(850)).await;
                    if is_cloud {
                        let _ = self.sync_session_now(&session_id, false).await;
                    } else {
                        let (final_mtime, final_size) = file_fingerprint(&path);
                        let mut guard = self.sessions.lock().await;
                        if let Some(s) = guard.get_mut(&session_id) {
                            s.last_seen_mtime_ms = final_mtime;
                            s.last_seen_size = final_size;
                            s.last_synced_at = Some(now_millis());
                        }
                    }
                }
            }
        });
    }
}

fn get_workspace_dir() -> PathBuf {
    if let Some(dirs) = ProjectDirs::from("com", "cizhenyu", "DeskOffice") {
        let dir = dirs.data_local_dir().join("workspace");
        let _ = fs::create_dir_all(&dir);
        return dir;
    }
    let fallback = std::env::temp_dir().join("DeskOffice").join("workspace");
    let _ = fs::create_dir_all(&fallback);
    fallback
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn file_fingerprint(path: &Path) -> (u64, u64) {
    match fs::metadata(path) {
        Ok(meta) => {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            (mtime, meta.len())
        }
        Err(_) => (0, 0),
    }
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect();
    if cleaned.trim().is_empty() {
        "Untitled.docx".to_string()
    } else {
        cleaned
    }
}
