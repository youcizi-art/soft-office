use crate::security::{
    clear_auth_token, load_auth_token, load_cloud_config, save_auth_token, save_cloud_config,
    CloudConfig,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use reqwest::{multipart, Client, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudStatus {
    pub connected: bool,
    pub server_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudQuery {
    pub page: Option<u32>,
    pub page_size: Option<u32>,
    pub search: Option<String>,
    pub doc_type: Option<String>,
    pub category_id: Option<String>,
    pub tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudDownloadResult {
    pub doc_id: String,
    pub base64_data: String,
    pub size: usize,
    pub updated_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSaveResult {
    pub conflict: bool,
    pub remote_updated_at: Option<u64>,
    pub document: Option<Value>,
}

fn normalize_url(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_string()
}

fn build_client() -> Result<Client, String> {
    Client::builder()
        .user_agent("DeskOffice/0.1.0")
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))
}

fn auth_header_value(token: &str) -> String {
    format!("Bearer {token}")
}

/// 获取当前云端连接状态
pub fn get_status() -> CloudStatus {
    let cfg = load_cloud_config();
    let token = load_auth_token();
    CloudStatus {
        connected: !cfg.server_url.is_empty() && token.is_some(),
        server_url: cfg.server_url,
    }
}

/// 登录至 office-website 并将 Token 持久化至 Windows 凭据管理器
pub async fn login(server_url: String, password: String) -> Result<CloudStatus, String> {
    let base = normalize_url(&server_url);
    if base.is_empty() {
        return Err("Server URL cannot be empty".to_string());
    }

    let client = build_client()?;
    let url = format!("{base}/api/auth/login");
    let res = client
        .post(&url)
        .json(&serde_json::json!({ "password": password }))
        .send()
        .await
        .map_err(|e| format!("Network error connecting to {url}: {e}"))?;

    let status = res.status();
    let body: Value = res
        .json()
        .await
        .map_err(|e| format!("Invalid JSON response from server: {e}"))?;

    if !status.is_success() {
        let msg = body
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Authentication failed");
        return Err(msg.to_string());
    }

    let token = body
        .get("token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Server did not return an auth token".to_string())?;

    save_cloud_config(&CloudConfig {
        server_url: base.clone(),
    })?;
    save_auth_token(token)?;

    Ok(CloudStatus {
        connected: true,
        server_url: base,
    })
}

/// 断开云端连接并清除 Windows 凭据库 Token
pub fn disconnect() -> Result<CloudStatus, String> {
    let cfg = load_cloud_config();
    clear_auth_token()?;
    Ok(CloudStatus {
        connected: false,
        server_url: cfg.server_url,
    })
}

fn require_credentials() -> Result<(String, String), String> {
    let cfg = load_cloud_config();
    let token = load_auth_token().ok_or_else(|| "Not connected to office-website".to_string())?;
    if cfg.server_url.is_empty() {
        return Err("Cloud server URL is not configured".to_string());
    }
    Ok((cfg.server_url, token))
}

/// 拉取线上文档列表与分类树
pub async fn list_documents(query: CloudQuery) -> Result<Value, String> {
    let (base, token) = require_credentials()?;
    let client = build_client()?;

    let mut params: Vec<(&str, String)> = Vec::new();
    if let Some(p) = query.page {
        params.push(("page", p.to_string()));
    }
    if let Some(ps) = query.page_size {
        params.push(("pageSize", ps.to_string()));
    }
    if let Some(s) = query.search.filter(|v| !v.trim().is_empty()) {
        params.push(("search", s));
    }
    if let Some(t) = query.doc_type.filter(|v| v != "All" && !v.trim().is_empty()) {
        params.push(("type", t));
    }
    if let Some(c) = query.category_id.filter(|v| !v.trim().is_empty()) {
        params.push(("categoryId", c));
    }
    if let Some(tag) = query.tag.filter(|v| !v.trim().is_empty()) {
        params.push(("tag", tag));
    }

    let res = client
        .get(format!("{base}/api/documents"))
        .header("Authorization", auth_header_value(&token))
        .query(&params)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch cloud documents: {e}"))?;

    if res.status() == StatusCode::UNAUTHORIZED {
        return Err("Unauthorized: session expired, please reconnect".to_string());
    }
    if !res.status().is_success() {
        let text = res.text().await.unwrap_or_default();
        return Err(format!("Server returned error: {text}"));
    }

    res.json::<Value>()
        .await
        .map_err(|e| format!("Failed to parse cloud document list: {e}"))
}

/// 拉取指定云端文档的最新 updatedAt 元数据，用于保存前防覆盖检测
async fn fetch_remote_updated_at(
    client: &Client,
    base: &str,
    token: &str,
    doc_id: &str,
) -> Option<u64> {
    let res = client
        .get(format!("{base}/api/documents"))
        .header("Authorization", auth_header_value(token))
        .send()
        .await
        .ok()?;
    let json = res.json::<Value>().await.ok()?;
    let docs = json.get("documents")?.as_array()?;
    docs.iter()
        .find(|d| d.get("id").and_then(|v| v.as_str()) == Some(doc_id))
        .and_then(|d| d.get("updatedAt").and_then(|v| v.as_u64()))
}

/// 下载云端文档二进制流（返回 Base64 供前端转换器处理）
pub async fn download_document(doc_id: String) -> Result<CloudDownloadResult, String> {
    let (base, token) = require_credentials()?;
    let client = build_client()?;

    let updated_at = fetch_remote_updated_at(&client, &base, &token, &doc_id).await;
    let url = format!("{base}/api/documents/{doc_id}/content");
    let res = client
        .get(&url)
        .header("Authorization", auth_header_value(&token))
        .send()
        .await
        .map_err(|e| format!("Failed to download document: {e}"))?;

    if !res.status().is_success() {
        return Err(format!(
            "Failed to download document (HTTP {})",
            res.status().as_u16()
        ));
    }

    let bytes = res
        .bytes()
        .await
        .map_err(|e| format!("Failed to read document stream: {e}"))?;
    let size = bytes.len();
    let base64_data = BASE64.encode(&bytes);

    Ok(CloudDownloadResult {
        doc_id,
        base64_data,
        size,
        updated_at,
    })
}

/// 覆盖保存已有云端文档，支持乐观锁 updatedAt 冲突检测
pub async fn update_document(
    doc_id: String,
    base64_data: String,
    expected_updated_at: Option<u64>,
    force_overwrite: bool,
    new_name: Option<String>,
) -> Result<CloudSaveResult, String> {
    let (base, token) = require_credentials()?;
    let client = build_client()?;

    if !force_overwrite {
        if let Some(expected) = expected_updated_at {
            if let Some(remote_ts) = fetch_remote_updated_at(&client, &base, &token, &doc_id).await {
                if remote_ts > expected {
                    return Ok(CloudSaveResult {
                        conflict: true,
                        remote_updated_at: Some(remote_ts),
                        document: None,
                    });
                }
            }
        }
    }

    let raw_bytes = BASE64
        .decode(base64_data)
        .map_err(|e| format!("Invalid base64 payload: {e}"))?;

    let mut url = format!("{base}/api/documents/{doc_id}");
    if let Some(name) = new_name.filter(|v| !v.trim().is_empty()) {
        url = format!("{url}?name={}", url_encode_simple(&name));
    }

    let res = client
        .put(&url)
        .header("Authorization", auth_header_value(&token))
        .header("Content-Type", "application/octet-stream")
        .body(raw_bytes)
        .send()
        .await
        .map_err(|e| format!("Failed to save document to cloud: {e}"))?;

    let status = res.status();
    let body: Value = res
        .json()
        .await
        .map_err(|e| format!("Invalid response while saving document: {e}"))?;

    if !status.is_success() {
        let msg = body
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Failed to save document");
        return Err(msg.to_string());
    }

    Ok(CloudSaveResult {
        conflict: false,
        remote_updated_at: body
            .get("document")
            .and_then(|d| d.get("updatedAt"))
            .and_then(|v| v.as_u64()),
        document: body.get("document").cloned(),
    })
}

/// 将新建或本地文档上传至 office-website 云端
pub async fn upload_new_document(
    name: String,
    doc_type: String,
    category_id: Option<String>,
    base64_data: String,
) -> Result<Value, String> {
    let (base, token) = require_credentials()?;
    let client = build_client()?;

    let raw_bytes = BASE64
        .decode(base64_data)
        .map_err(|e| format!("Invalid base64 file payload: {e}"))?;

    let file_part = multipart::Part::bytes(raw_bytes).file_name(name.clone());
    let mut form = multipart::Form::new()
        .part("file", file_part)
        .text("name", name)
        .text("type", doc_type);

    if let Some(cat) = category_id.filter(|v| !v.trim().is_empty()) {
        form = form.text("categoryId", cat);
    }

    let res = client
        .post(format!("{base}/api/documents"))
        .header("Authorization", auth_header_value(&token))
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("Failed to upload document: {e}"))?;

    let status = res.status();
    let body: Value = res
        .json()
        .await
        .map_err(|e| format!("Invalid server response on upload: {e}"))?;

    if !status.is_success() {
        let msg = body
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Upload failed");
        return Err(msg.to_string());
    }

    Ok(body.get("document").cloned().unwrap_or(body))
}

fn url_encode_simple(input: &str) -> String {
    let mut out = String::new();
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}
