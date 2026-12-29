# FocusCut-Windows 架构说明

## Workspace 结构

- `crates/focuscut-core`：零系统依赖的纯逻辑核心（完整对齐 macOS `FocusCutCore/`）。
- `crates/focuscut-media`：FFmpeg 媒体管线、合成器、导出器、Windows 凭据管理器、LLM 客户端。
- `crates/focuscut-capture`：Phase 2 录制后端 trait、磁盘预检、崩溃恢复与 Win32 `WDA_EXCLUDEFROMCAPTURE` 封装。
- `crates/focuscut-cli`：18 子命令无头验证与 Agent 协议入口。
- `src-tauri`：Tauri 2 桌面宿主与强类型 IPC 命令层。
- `frontend`：React 19 + TypeScript + Vite 桌面工作台。

## 跨平台 `.focuscut` v1 互操作策略

1. 所有时间字段保持 `i64` 微秒（`*Us`）。
2. 主桌面轨道在磁盘 JSON 中继续使用 `"mac_screen"`，避免破坏与 macOS v1 工程包的双向互通；界面统一显示为「桌面屏幕」。
3. 双指纹（`projectFingerprint` / `contextFingerprint`）严格复用与 macOS 相同的 SHA-256 拼接字节序（`\0` 分隔）。
4. `media/` 全程只读并记录 `derived/media_checksums.json` SHA-256 清单。
