use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

/// 轻量 Stdio -> Local HTTP MCP 桥接可执行文件
/// 供仅支持 stdio 传输的外部 Agent（如 Claude Desktop / Cursor）直连运行中的 DeskOffice
#[tokio::main]
async fn main() {
    let endpoint = std::env::var("DESKOFFICE_MCP_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:17890/mcp".to_string());
    let client = reqwest::Client::new();
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let req_json: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                });
                let _ = writeln!(stdout, "{err}");
                let _ = stdout.flush();
                continue;
            }
        };

        let is_notification = req_json.get("id").is_none();
        match client.post(&endpoint).json(&req_json).send().await {
            Ok(res) => {
                if !is_notification {
                    let body = res
                        .text()
                        .await
                        .unwrap_or_else(|_| r#"{"jsonrpc":"2.0","error":{"code":-32603,"message":"Empty response"}}"#.to_string());
                    let _ = writeln!(stdout, "{body}");
                    let _ = stdout.flush();
                }
            }
            Err(e) => {
                if !is_notification {
                    let id = req_json.get("id").cloned().unwrap_or(Value::Null);
                    let err = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32000,
                            "message": format!("Cannot reach running DeskOffice at {endpoint}: {e}")
                        }
                    });
                    let _ = writeln!(stdout, "{err}");
                    let _ = stdout.flush();
                }
            }
        }
    }
}
