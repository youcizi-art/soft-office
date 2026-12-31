#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::env;
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const DAEMON_ADDR: &str = "127.0.0.1:17890";

fn is_daemon_running() -> bool {
    TcpStream::connect_timeout(
        &DAEMON_ADDR.parse().unwrap(),
        Duration::from_millis(250),
    )
    .is_ok()
}

fn ensure_daemon_started(base_dir: &PathBuf) {
    if is_daemon_running() {
        return;
    }
    let daemon_exe = base_dir.join("deskoffice-daemon.exe");
    if !daemon_exe.exists() {
        return;
    }
    let mut cmd = Command::new(&daemon_exe);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = cmd.spawn();

    // 等待本地 MCP 与云同步守护进程就绪（最多 1.5 秒）
    for _ in 0..15 {
        if is_daemon_running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn main() {
    let current_exe = match env::current_exe() {
        Ok(p) => p,
        Err(_) => return,
    };
    let Some(base_dir) = current_exe.parent().map(|p| p.to_path_buf()) else {
        return;
    };

    // 1. 静默确保后台 MCP + 云同步服务运行
    ensure_daemon_started(&base_dir);

    // 2. 启动内置白标原生 C++ Office 引擎（单窗口体验，透传所有文件参数）
    let engine_exe = base_dir.join("engine").join("DesktopEditors.exe");
    if !engine_exe.exists() {
        eprintln!(
            "DeskOffice native engine missing at {}",
            engine_exe.display()
        );
        std::process::exit(1);
    }

    let user_args: Vec<String> = env::args().skip(1).collect();
    let _ = Command::new(&engine_exe).args(&user_args).spawn();
}
