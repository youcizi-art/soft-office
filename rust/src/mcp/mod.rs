pub mod portal_routes;
pub mod tools;

use crate::cloud::{self, CloudQuery};
use crate::sync::SyncManager;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{oneshot, Mutex, Notify};
use tower_http::cors::{Any, CorsLayer};
use uuid::Uuid;

pub const DEFAULT_MCP_PORT: u16 = 17890;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCommand {
    pub request_id: String,
    pub tool_name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativePluginInfo {
    pub plugin_id: String,
    pub editor_type: String,
    pub document_title: String,
    pub last_seen_ms: u64,
}

struct NativePluginSlot {
    info: NativePluginInfo,
    queue: VecDeque<PluginCommand>,
    notify: Arc<Notify>,
}

#[derive(Clone)]
pub struct DaemonState {
    pub port: u16,
    pub sync: SyncManager,
    pending: Arc<Mutex<HashMap<String, oneshot::Sender<Value>>>>,
    plugins: Arc<Mutex<HashMap<String, NativePluginSlot>>>,
}

impl DaemonState {
    pub fn new(port: u16, sync: SyncManager) -> Self {
        Self {
            port,
            sync,
            pending: Arc::new(Mutex::new(HashMap::new())),
            plugins: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn status_json(&self) -> Value {
        let plugins = self.list_active_plugins().await;
        json!({
            "running": true,
            "port": self.port,
            "endpoint": format!("http://127.0.0.1:{}/mcp", self.port),
            "toolsCount": tools::get_tool_definitions().len(),
            "connectedNativePlugins": plugins.len(),
            "nativePlugins": plugins
        })
    }

    async fn resolve_callback(&self, request_id: &str, result: Value) {
        let tx = {
            let mut guard = self.pending.lock().await;
            guard.remove(request_id)
        };
        if let Some(sender) = tx {
            let _ = sender.send(result);
        }
    }

    async fn register_native_plugin(
        &self,
        plugin_id: String,
        editor_type: String,
        document_title: String,
    ) {
        let now = now_millis();
        let mut guard = self.plugins.lock().await;
        guard
            .entry(plugin_id.clone())
            .and_modify(|slot| {
                slot.info.editor_type = editor_type.clone();
                if !document_title.is_empty() {
                    slot.info.document_title = document_title.clone();
                }
                slot.info.last_seen_ms = now;
            })
            .or_insert_with(|| NativePluginSlot {
                info: NativePluginInfo {
                    plugin_id,
                    editor_type,
                    document_title,
                    last_seen_ms: now,
                },
                queue: VecDeque::new(),
                notify: Arc::new(Notify::new()),
            });
    }

    async fn list_active_plugins(&self) -> Vec<NativePluginInfo> {
        let now = now_millis();
        let mut guard = self.plugins.lock().await;
        guard.retain(|_, slot| now.saturating_sub(slot.info.last_seen_ms) < 45_000);
        let mut list: Vec<NativePluginInfo> = guard.values().map(|s| s.info.clone()).collect();
        list.sort_by(|a, b| b.last_seen_ms.cmp(&a.last_seen_ms));
        list
    }

    async fn poll_native_plugin(&self, plugin_id: &str) -> Option<PluginCommand> {
        let notify = {
            let mut guard = self.plugins.lock().await;
            let now = now_millis();
            let slot = guard
                .entry(plugin_id.to_string())
                .or_insert_with(|| NativePluginSlot {
                    info: NativePluginInfo {
                        plugin_id: plugin_id.to_string(),
                        editor_type: "word".to_string(),
                        document_title: String::new(),
                        last_seen_ms: now,
                    },
                    queue: VecDeque::new(),
                    notify: Arc::new(Notify::new()),
                });
            slot.info.last_seen_ms = now;
            if let Some(cmd) = slot.queue.pop_front() {
                return Some(cmd);
            }
            slot.notify.clone()
        };

        let _ = tokio::time::timeout(Duration::from_secs(20), notify.notified()).await;

        let mut guard = self.plugins.lock().await;
        if let Some(slot) = guard.get_mut(plugin_id) {
            slot.info.last_seen_ms = now_millis();
            return slot.queue.pop_front();
        }
        None
    }

    async fn dispatch_to_native_plugin(
        &self,
        tool_name: &str,
        arguments: Value,
    ) -> Result<Value, String> {
        let target_plugin_id = {
            let active = self.list_active_plugins().await;
            active.first().map(|p| p.plugin_id.clone())
        };

        let plugin_id = target_plugin_id.ok_or_else(|| {
            "No active document tab is connected in DeskOffice. Open a Word, Excel, PowerPoint, or PDF file first.".to_string()
        })?;

        let request_id = Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel::<Value>();
        {
            let mut guard = self.pending.lock().await;
            guard.insert(request_id.clone(), tx);
        }

        let payload = PluginCommand {
            request_id: request_id.clone(),
            tool_name: tool_name.to_string(),
            arguments,
        };

        {
            let mut guard = self.plugins.lock().await;
            if let Some(slot) = guard.get_mut(&plugin_id) {
                slot.queue.push_back(payload);
                slot.notify.notify_one();
            } else {
                drop(guard);
                let mut p_guard = self.pending.lock().await;
                p_guard.remove(&request_id);
                return Err("Active DeskOffice document disconnected".to_string());
            }
        }

        match tokio::time::timeout(Duration::from_secs(25), rx).await {
            Ok(Ok(val)) => Ok(val),
            Ok(Err(_)) => Err("DeskOffice plugin bridge closed before responding".to_string()),
            Err(_) => {
                let mut guard = self.pending.lock().await;
                guard.remove(&request_id);
                Err(format!(
                    "Timed out waiting for DeskOffice to execute '{tool_name}'"
                ))
            }
        }
    }
}

pub async fn run_daemon_server(state: DaemonState) -> Result<(), String> {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/health", get(handle_health))
        .route("/mcp", post(handle_mcp_rpc))
        .route("/internal/plugin/register", post(handle_plugin_register))
        .route("/internal/plugin/poll", get(handle_plugin_poll))
        .route("/internal/plugin/result", post(handle_plugin_result))
        .merge(portal_routes::router())
        .layer(cors)
        .with_state(state.clone());

    let addr = format!("127.0.0.1:{}", state.port);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("Failed to bind DeskOffice daemon at {addr}: {e}"))?;

    axum::serve(listener, app)
        .await
        .map_err(|e| format!("DeskOffice daemon server error: {e}"))
}

async fn handle_health(State(state): State<DaemonState>) -> impl IntoResponse {
    (StatusCode::OK, Json(state.status_json().await))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PluginRegisterPayload {
    plugin_id: String,
    editor_type: Option<String>,
    document_title: Option<String>,
}

async fn handle_plugin_register(
    State(state): State<DaemonState>,
    Json(payload): Json<PluginRegisterPayload>,
) -> impl IntoResponse {
    state
        .register_native_plugin(
            payload.plugin_id,
            payload.editor_type.unwrap_or_else(|| "word".to_string()),
            payload.document_title.unwrap_or_default(),
        )
        .await;
    (StatusCode::OK, Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PluginPollQuery {
    plugin_id: String,
}

async fn handle_plugin_poll(
    State(state): State<DaemonState>,
    Query(q): Query<PluginPollQuery>,
) -> impl IntoResponse {
    let command = state.poll_native_plugin(&q.plugin_id).await;
    (StatusCode::OK, Json(json!({ "command": command })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PluginResultPayload {
    request_id: String,
    ok: bool,
    data: Option<Value>,
    error: Option<String>,
}

async fn handle_plugin_result(
    State(state): State<DaemonState>,
    Json(payload): Json<PluginResultPayload>,
) -> impl IntoResponse {
    state
        .resolve_callback(
            &payload.request_id,
            json!({
                "ok": payload.ok,
                "data": payload.data,
                "error": payload.error,
            }),
        )
        .await;
    (StatusCode::OK, Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    params: Option<Value>,
}

async fn handle_mcp_rpc(
    State(state): State<DaemonState>,
    Json(req): Json<JsonRpcRequest>,
) -> impl IntoResponse {
    let id = req.id.clone().unwrap_or(Value::Null);

    match req.method.as_str() {
        "initialize" => (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "deskoffice-mcp", "version": "1.0.0" }
                }
            })),
        ),
        "notifications/initialized" | "ping" => (
            StatusCode::OK,
            Json(json!({ "jsonrpc": "2.0", "id": id, "result": {} })),
        ),
        "tools/list" => (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tools::get_tool_definitions() }
            })),
        ),
        "tools/call" => {
            let params = req.params.unwrap_or_else(|| json!({}));
            let tool_name = params
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));

            match execute_mcp_tool(&state, &tool_name, arguments).await {
                Ok(data) => {
                    let text_out =
                        serde_json::to_string_pretty(&data).unwrap_or_else(|_| data.to_string());
                    (
                        StatusCode::OK,
                        Json(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "content": [{ "type": "text", "text": text_out }],
                                "isError": false
                            }
                        })),
                    )
                }
                Err(err_msg) => (
                    StatusCode::OK,
                    Json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": err_msg }],
                            "isError": true
                        }
                    })),
                ),
            }
        }
        other => (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("Method not found: {other}") }
            })),
        ),
    }
}

async fn execute_mcp_tool(
    state: &DaemonState,
    tool_name: &str,
    arguments: Value,
) -> Result<Value, String> {
    if tool_name == "cloud_list_documents" {
        let query = CloudQuery {
            page: arguments.get("page").and_then(|v| v.as_u64()).map(|v| v as u32),
            page_size: arguments
                .get("pageSize")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32),
            search: arguments.get("search").and_then(|v| v.as_str()).map(|s| s.to_string()),
            doc_type: arguments.get("type").and_then(|v| v.as_str()).map(|s| s.to_string()),
            category_id: arguments
                .get("categoryId")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            tag: arguments.get("tag").and_then(|v| v.as_str()).map(|s| s.to_string()),
        };
        return cloud::list_documents(query).await;
    }

    if tool_name == "get_workspace_tabs" {
        let sessions = state.sync.list_sessions().await;
        let plugins = state.list_active_plugins().await;
        return Ok(json!({
            "sessions": sessions,
            "connectedEditors": plugins
        }));
    }

    if tool_name == "create_document" {
        let doc_type = arguments
            .get("docType")
            .and_then(|v| v.as_str())
            .unwrap_or("docx")
            .to_string();
        let title = arguments.get("title").and_then(|v| v.as_str()).map(|s| s.to_string());
        let session = state.sync.create_document(doc_type, title).await?;
        return Ok(serde_json::to_value(session).unwrap_or_else(|_| json!({ "ok": true })));
    }

    if tool_name == "open_document" {
        if let Some(cloud_doc_id) = arguments.get("cloudDocId").and_then(|v| v.as_str()) {
            let name = arguments
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(cloud_doc_id)
                .to_string();
            let doc_type = arguments
                .get("docType")
                .and_then(|v| v.as_str())
                .unwrap_or("docx")
                .to_string();
            let session = state
                .sync
                .open_cloud_document(cloud_doc_id.to_string(), name, doc_type, None, None)
                .await?;
            return Ok(serde_json::to_value(session).unwrap_or_else(|_| json!({ "ok": true })));
        }
        if let Some(file_path) = arguments.get("filePath").and_then(|v| v.as_str()) {
            let session = state.sync.open_local_document(file_path.to_string()).await?;
            return Ok(serde_json::to_value(session).unwrap_or_else(|_| json!({ "ok": true })));
        }
        return Err("Either cloudDocId or filePath must be provided".to_string());
    }

    let response = state.dispatch_to_native_plugin(tool_name, arguments).await?;
    if response.get("ok").and_then(|v| v.as_bool()).unwrap_or(true) {
        Ok(response.get("data").cloned().unwrap_or(response))
    } else {
        Err(response
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Tool execution failed in DeskOffice")
            .to_string())
    }
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
