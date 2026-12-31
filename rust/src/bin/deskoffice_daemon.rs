#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use deskoffice_core::mcp::{run_daemon_server, DaemonState, DEFAULT_MCP_PORT};
use deskoffice_core::sync::SyncManager;

#[tokio::main]
async fn main() {
    let sync_manager = SyncManager::new();
    sync_manager.clone().spawn_watcher();

    let state = DaemonState::new(DEFAULT_MCP_PORT, sync_manager);
    if let Err(err) = run_daemon_server(state).await {
        eprintln!("DeskOffice daemon exited with error: {err}");
        std::process::exit(1);
    }
}
