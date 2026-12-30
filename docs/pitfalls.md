# 踩坑清单（Windows）

| 日期 | 现象 | 原因 | 正确做法 |
|---|---|---|---|
| 2026-12-28 | Windows 下对刚写入的目标 JSON 执行 `fs::rename` 偶发 `PermissionDenied` | Defender / 文件索引器 / 预览句柄短暂占用目标文件 | `write_bytes_atomically` 先 `sync_all()` 并 drop 句柄，再对 `PermissionDenied`/`AlreadyExists` 做最多 6 次 15ms 重试 |
| 2026-12-28 | 若将磁盘 `TrackType` 改为 `"windows_screen"` 会无法读取 macOS 录制的 `.focuscut` v1 包 | `schemaVersion = 1` 枚举是跨平台锁定契约 | 磁盘 JSON 保留 `"mac_screen"`，仅在 UI 层显示为「桌面屏幕」 |
| 2026-12-28 | 提词器悬浮窗被录屏软件或腾讯会议/Teams 拍进画面 | 普通顶置窗不排除捕获管线 | 调用 Win32 `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`（`0x11`，Win10 2004+ 支持） |
| 2026-12-28 | `src-tauri` 依赖 `webkit2gtk` 导致无桌面 Linux 开发机无法直接编 Tauri GUI crate | Tauri 2 在 Linux 上需要 GTK/WebKit2GTK 系统库 | Workspace `default-members` 设为纯 Rust/媒体/CLI 4 个 crate；Linux CI/本地跑 `verify.sh`，`windows-latest` CI 编译并打包真实 `.exe` / `.msi` |
| 2026-12-29 | `tauri build` 报 `ENOENT ... frontend\frontend\package.json` | Tauri 2 执行 `beforeBuildCommand` 时默认以 `@tauri-apps/cli` 所在 `frontend/` 作为 CWD | `tauri.conf.json` 中保持 `"beforeBuildCommand": "npm run build"` 与 `"beforeDevCommand": "npm run dev"` |
| 2026-12-30 | `write_bytes_atomically` 写入裸文件名（如 `out.srt`）报 `NotFound` | `Path::new("out.srt").parent()` 返回 `Some("")`，`fs::create_dir_all("")` 失败 | 空 `parent` 归一化为 `Path::new(".")`，且不对 `.` 调用 `create_dir_all` |
| 2026-12-30 | `CredReadW` 空凭据可能触发 `slice::from_raw_parts` UB；UI 保存的 Key 被环境变量遮蔽 | 未校验 `CredentialBlob.is_null()`，且环境变量判断写在 Windows 凭据读取前 | 先判空指针/长度；Windows 端优先读 Credential Manager，未命中再回退 `FOCUSCUT_LLM_API_KEY` |
| 2026-12-30 | 放大区间内导出光标偏移、1080p/4K 导出耗时高或被降采 | 光标画在 `apply_zoom` 之后，且逐帧重绘渐变壁纸与软阴影、克隆解码缓冲 | 先画光标/波纹再 `apply_zoom`；`CompositorResources` 缓存静态底图；`SequentialVideoDecoder` 复用 `RgbaImage` 缓冲 |
| 2026-12-30 | Tauri 2 同步命令阻塞 WebView2 主线程，列表全量 SHA-256 卡顿 | 同步 `#[tauri::command]` 在 UI 线程执行 FFmpeg/SHA-256 | 重型命令改为 `async fn` + `tauri::async_runtime::spawn_blocking`；工程库列表只做轻量清单存在性检查 |

