# DeskOffice（CIZHENYU 本地原生 Office 套件）

基于开源 **ONLYOFFICE DesktopEditors C++ 原生引擎（AGPL-3.0）** 与 **纯原生 Rust 后台守护进程** 构建的独立单窗口 Windows 桌面 Office 软件：

- **零 WebView2 / 零 Wasm / 零外部安装依赖**：单个自包含目录/安装包，双击 `DeskOffice.exe` 直接运行完整原生 C++ Word、Excel、PowerPoint 与 **原生 PDF 编辑器**（直接编辑 PDF 文本、表单、批注、脱敏）。
- **单窗口内置 `office-website` 云文档库**：通过原生 Cloud Provider（`CIZHENYU Office Cloud`）在软件左侧「连接到云端」直接登录、浏览、打开 Cloudflare R2 云端文档，按 `Ctrl+S` 自动增量同步回云端并支持版本冲突解决。
- **开箱直连 AI Agent（MCP）**：内置本地 MCP Server（`http://127.0.0.1:17890/mcp`）与 stdio CLI（`deskoffice-mcp.exe`），以及系统级后台桥接插件，支持 Claude Desktop、Antigravity、Cursor、DeepSeek Harness 实时操控正在打开的原生文档。

## 一键构建完整独立包（Windows）

```powershell
.\scripts\build-deskoffice.ps1 -CreateZip
```

构建产物位于：
- `release\DeskOffice\DeskOffice.exe`（完整自包含原生桌面软件，直接双击运行）
- `release\DeskOffice\deskoffice-daemon.exe`（本地 MCP + 云同步守护进程，由 `DeskOffice.exe` 自动静默拉起）
- `release\DeskOffice\deskoffice-mcp.exe`（stdio-to-HTTP MCP CLI，供外部 Agent 接入）
- `release\DeskOffice-win64.zip`（可直接分发的绿色便携包）

## AI Agent MCP 接入配置

### HTTP 方式
```json
{
  "mcpServers": {
    "deskoffice": {
      "url": "http://127.0.0.1:17890/mcp",
      "transport": "http"
    }
  }
}
```

### Stdio 方式
```json
{
  "mcpServers": {
    "deskoffice": {
      "command": "D:\\path\\to\\DeskOffice\\deskoffice-mcp.exe"
    }
  }
}
```
