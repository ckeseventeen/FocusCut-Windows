# FocusCut for Windows

基于 **Tauri 2 + Rust + React/TypeScript** 的 Windows 端多源录屏与 AI 文本驱动视频剪辑软件，与 macOS 版 [`ckeseventeen/FocusCut`](https://github.com/ckeseventeen/FocusCut) 完全兼容 `.focuscut` (`schemaVersion = 1`) 工程包格式。

## 阶段路线图

- **Phase 1（已完成）**：
  - `crates/focuscut-core`：纯 Rust 核心库（时间/模型/EDL 校验器/Windows 安全原子写入/SHA-256 只读保护/快照撤销/静音检测/刀位吸附/一键去静音/-14 LUFS 响度归一化/弹簧缩放与人像避让/光标平滑淡出/口头禅与字幕 `.srt`/章节/无操作空档/提词对齐引擎/脚本对齐粗剪/Agent 双指纹提案协议/只读体检/FCPXML 1.10）。
  - `crates/focuscut-media`：FFmpeg/ffprobe 探测与硬编自动检测（`h264_nvenc` / `h264_qsv` / `h264_amf` / `libx264`）、外部素材导入、RGBA 合成器、MP4/GIF/FCPXML/SRT 导出、审片帧/长图/接缝 WAV 试听、Windows Credential Manager 密钥存储、OpenAI 兼容 LLM 客户端。
  - `crates/focuscut-capture`：Phase 2 原生录制接口边界、磁盘预检、崩溃恢复，以及 Win32 `WDA_EXCLUDEFROMCAPTURE` / 点击穿透辅助函数。
  - `crates/focuscut-cli`：全部 18 个子命令（`make-sample`、`inspect`、`validate`、`measure-sync`、`measure-cuts`、`transcribe`、`rough-cut`、`export`、`context`、`plan`、`audit`、`subtitles`、`chapters`、`idle`、`frame`、`storyboard`、`cut-preview`、`declare-click`）。
  - `src-tauri/` + `frontend/`：三栏剪辑台（逐字稿、交互式实时预览与 `[- 1.6× +]` 缩放条、非重叠缩放时间轴、19 项样式面板、工程库、导出/设置/脚本弹窗）。
  - GitHub Actions `windows-latest` CI：自动编译测试并打包 `.exe` (NSIS) 与 `.msi` 安装包。
- **Phase 2（规划中）**：Windows Graphics Capture 多源桌面/窗口/区域录屏、WASAPI 麦克风/系统音、MediaFoundation 摄像头、`WH_MOUSE_LL`/`WH_KEYBOARD_LL` 事件流式落盘、`WDA_EXCLUDEFROMCAPTURE` 隐身提词器独立浮窗。
- **Phase 3（规划中）**：本地离线 `whisper.cpp` / ONNX 转写、人像分割抠图、Windows `Media.Ocr` 审片 OCR 与自动更新。

## 快速开始（Windows）

1. 前置依赖：Rust stable、Node.js 22、WebView2 Runtime（Win11 自带）、FFmpeg（加入 `PATH` 或在设置中指定路径）。
2. 从 GitHub Actions Artifacts 下载最新 `.exe` / `.msi` 安装包直接安装，或本地构建：
   ```powershell
   pwsh scripts/verify.ps1
   cd frontend
   npm ci
   npx tauri build
   ```
3. 命令行验证：
   ```powershell
   cargo run -p focuscut-cli -- make-sample --out "$env:TEMP\fc-sample"
   cargo run -p focuscut-cli -- inspect --project "$env:TEMP\fc-sample"
   cargo run -p focuscut-cli -- audit --project "$env:TEMP\fc-sample"
   ```
