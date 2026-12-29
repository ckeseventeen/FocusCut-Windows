# AGENTS.md — FocusCut-Windows

## 项目定位

Windows 端多源录屏与 AI 文本驱动视频剪辑软件（**Tauri 2 + Rust + React/TypeScript**）。
与 macOS 主仓 `ckeseventeen/FocusCut` 100% 共享 `.focuscut` `schemaVersion = 1` 工程包格式，可跨平台互开工程。

## 核心规则

1. **原始素材只读（D4）**：永不修改 `media/` 下的文件；派生数据一律写入 `derived/`；打开时校验 SHA-256。
2. **微秒整数时间（D2）**：所有时间点/时长一律使用 `i64` 微秒，JSON 字段名以 `Us` 结尾。
3. **单一参考系（D3）**：`timeline.json` 内所有时间都是源时间，时间线时长由 `keep` 段推导。
4. **Windows 安全原子写入（D5）**：先写同目录 `.tmp`、`sync_all()`、关闭句柄，再带重试执行 `rename`。
5. **EDL 校验前置（D8）**：任何修改 `timeline.json` 前必须通过 `EdlValidator` 并留存 `timeline.history/` 快照。
6. **密钥安全（D11）**：Windows 仅存 Windows Credential Manager，绝不写入仓库或 `.focuscut` 包。
7. **磁盘兼容键**：`project.json` 中主桌面轨道 `type` 保留 `"mac_screen"` 以保持与 macOS v1 兼容，界面展示为「桌面屏幕」。
8. **文件规模**：单个源码文件尽量保持 ≤ 400 行。

## 常用命令

| 用途 | 命令 |
|---|---|
| Rust 全部单元测试 | `cargo test` |
| CLI 运行 | `cargo run -p focuscut-cli -- <子命令>` |
| 前端类型检查/测试/构建 | `cd frontend && npm ci && npm run typecheck && npm test && npm run build` |
| Linux/macOS 一键验证 | `bash scripts/verify.sh` |
| Windows 一键验证 | `pwsh scripts/verify.ps1` |
| 打包 Windows 安装包 | `cd frontend && npx tauri build`（在 Windows 上产出 `.exe` / `.msi`） |
