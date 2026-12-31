use crate::cloud::{self, CloudQuery};
use crate::mcp::DaemonState;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

const PORTAL_HTML: &str = include_str!("../../../portal/index.html");

pub fn router() -> Router<DaemonState> {
    Router::new()
        .route("/portal", get(handle_portal_page))
        .route("/portal/", get(handle_portal_page))
        .route("/portal/status", get(handle_portal_status))
        .route("/api/cloud/status", get(handle_cloud_status))
        .route("/api/cloud/login", post(handle_cloud_login))
        .route("/api/cloud/disconnect", post(handle_cloud_disconnect))
        .route("/api/cloud/documents", get(handle_cloud_list))
        .route("/api/sessions", get(handle_list_sessions))
        .route("/api/sessions/open-cloud", post(handle_open_cloud))
        .route("/api/sessions/create", post(handle_create_doc))
        .route("/api/sessions/sync", post(handle_sync_now))
        .route("/api/sessions/upload", post(handle_upload_session))
        .route("/api/sessions/close", post(handle_close_session))
}

async fn handle_portal_page() -> impl IntoResponse {
    Html(PORTAL_HTML)
}

/// ONLYOFFICE DesktopEditors Cloud Provider 健康检查接口（需返回 200 OK JSON）
async fn handle_portal_status(State(state): State<DaemonState>) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "status": "ok",
            "provider": "cizhenyu-office",
            "name": "CIZHENYU Office Cloud",
            "mcp": state.status_json().await
        })),
    )
}

async fn handle_cloud_status() -> impl IntoResponse {
    (StatusCode::OK, Json(cloud::get_status()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginPayload {
    server_url: String,
    password: String,
}

async fn handle_cloud_login(Json(body): Json<LoginPayload>) -> impl IntoResponse {
    match cloud::login(body.server_url, body.password).await {
        Ok(status) => (StatusCode::OK, Json(json!({ "ok": true, "status": status }))),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        ),
    }
}

async fn handle_cloud_disconnect() -> impl IntoResponse {
    match cloud::disconnect() {
        Ok(status) => (StatusCode::OK, Json(json!({ "ok": true, "status": status }))),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": err })),
        ),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListParams {
    search: Option<String>,
    category_id: Option<String>,
    doc_type: Option<String>,
}

async fn handle_cloud_list(Query(q): Query<ListParams>) -> impl IntoResponse {
    let query = CloudQuery {
        page: Some(1),
        page_size: Some(200),
        search: q.search.filter(|s| !s.trim().is_empty()),
        doc_type: q.doc_type.filter(|s| !s.trim().is_empty()),
        category_id: q.category_id.filter(|s| !s.trim().is_empty()),
        tag: None,
    };
    match cloud::list_documents(query).await {
        Ok(data) => (StatusCode::OK, Json(json!({ "ok": true, "data": data }))),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        ),
    }
}

async fn handle_list_sessions(State(state): State<DaemonState>) -> impl IntoResponse {
    let sessions = state.sync.list_sessions().await;
    (StatusCode::OK, Json(json!({ "ok": true, "sessions": sessions })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenCloudPayload {
    doc_id: String,
    name: String,
    doc_type: String,
    category_id: Option<String>,
    updated_at: Option<u64>,
}

async fn handle_open_cloud(
    State(state): State<DaemonState>,
    Json(body): Json<OpenCloudPayload>,
) -> impl IntoResponse {
    match state
        .sync
        .open_cloud_document(
            body.doc_id,
            body.name,
            body.doc_type,
            body.category_id,
            body.updated_at,
        )
        .await
    {
        Ok(session) => (StatusCode::OK, Json(json!({ "ok": true, "session": session }))),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        ),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateDocPayload {
    doc_type: String,
    title: Option<String>,
}

async fn handle_create_doc(
    State(state): State<DaemonState>,
    Json(body): Json<CreateDocPayload>,
) -> impl IntoResponse {
    match state.sync.create_document(body.doc_type, body.title).await {
        Ok(session) => (StatusCode::OK, Json(json!({ "ok": true, "session": session }))),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        ),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncNowPayload {
    session_id: String,
    force_overwrite: Option<bool>,
}

async fn handle_sync_now(
    State(state): State<DaemonState>,
    Json(body): Json<SyncNowPayload>,
) -> impl IntoResponse {
    match state
        .sync
        .sync_session_now(&body.session_id, body.force_overwrite.unwrap_or(false))
        .await
    {
        Ok(session) => (StatusCode::OK, Json(json!({ "ok": true, "session": session }))),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        ),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UploadSessionPayload {
    session_id: String,
    name: String,
    category_id: Option<String>,
}

async fn handle_upload_session(
    State(state): State<DaemonState>,
    Json(body): Json<UploadSessionPayload>,
) -> impl IntoResponse {
    match state
        .sync
        .upload_session_to_cloud(&body.session_id, body.name, body.category_id)
        .await
    {
        Ok(session) => (StatusCode::OK, Json(json!({ "ok": true, "session": session }))),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        ),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CloseSessionPayload {
    session_id: String,
}

async fn handle_close_session(
    State(state): State<DaemonState>,
    Json(body): Json<CloseSessionPayload>,
) -> impl IntoResponse {
    state.sync.close_session(&body.session_id).await;
    let payload: Value = json!({ "ok": true });
    (StatusCode::OK, Json(payload))
}
