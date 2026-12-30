import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen, Film, FilePlus2, Settings, Sparkles, Trash2, ShieldAlert, CheckCircle2 } from "lucide-react";
import { api } from "../api";
import type { EditorStatePayload, ProjectSummary } from "../types";
import { formatDurationShort } from "../utils";

interface Props {
  refreshKey?: number;
  onOpened: (payload: EditorStatePayload) => void;
  onOpenSettings: () => void;
}

export function ProjectListView({ refreshKey = 0, onOpened, onOpenSettings }: Props) {
  const [projects, setProjects] = useState<ProjectSummary[]>([]);
  const [workspace, setWorkspace] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = async () => {
    try {
      const [settings, list] = await Promise.all([api.getSettings(), api.listProjects()]);
      setWorkspace(settings.workspaceDirectory);
      setProjects(list);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  };

  useEffect(() => {
    void reload();
  }, [refreshKey]);

  const handleCreateSample = async () => {
    setBusy(true);
    try {
      const created = await api.createSampleProject();
      const loaded = await api.openProject(created.path);
      onOpened(loaded);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleImport = async () => {
    try {
      const selected = await open({
        multiple: false,
        filters: [
          {
            name: "Media Files",
            extensions: ["mp4", "mov", "mkv", "webm", "m4v", "wav", "mp3", "m4a", "aac", "flac", "png", "jpg", "jpeg", "webp"],
          },
        ],
      });
      if (!selected || typeof selected !== "string") return;
      setBusy(true);
      const loaded = await api.importMediaProject(selected);
      onOpened(loaded);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleOpen = async (path: string) => {
    setBusy(true);
    try {
      const loaded = await api.openProject(path);
      onOpened(loaded);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async (p: ProjectSummary) => {
    if (!window.confirm(`确认删除工程「${p.name}」及其全部素材文件？`)) return;
    try {
      await api.deleteProject(p.path);
      await reload();
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <div className="app-shell">
      <div className="topbar">
        <div className="topbar-group">
          <Film size={18} color="#4c8dff" />
          <span className="project-title">FocusCut Windows</span>
          <span className="badge">Phase 1 · v0.1.0</span>
        </div>
        <div className="topbar-group">
          <button onClick={onOpenSettings} title="设置 (Ctrl+,)">
            <Settings size={14} /> 设置
          </button>
        </div>
      </div>

      {error && (
        <div className="status-banner error">
          <span>{error}</span>
          <button onClick={() => setError(null)}>关闭</button>
        </div>
      )}

      <div className="library-page">
        <div className="library-header">
          <div>
            <h2 style={{ margin: 0, fontSize: 20 }}>工程库</h2>
            <p style={{ margin: "4px 0 0", color: "var(--text-secondary)" }}>
              存储目录：<span className="mono">{workspace || "…"}</span>
            </p>
          </div>
          <div style={{ display: "flex", gap: 8 }}>
            <button disabled={busy} onClick={handleCreateSample}>
              <Sparkles size={14} /> 新建示例工程
            </button>
            <button className="primary" disabled={busy} onClick={handleImport}>
              <FilePlus2 size={14} /> 导入视频 / 音频 / 图片
            </button>
          </div>
        </div>

        <div className="roadmap-banner">
          <div>
            <strong>原生分轨录屏与隐身提词器（Phase 2 路线）</strong>
            <div style={{ color: "var(--text-secondary)", marginTop: 2, fontSize: 12 }}>
              Windows Graphics Capture 多源录制、WASAPI 麦克风/系统音、WDA_EXCLUDEFROMCAPTURE 隐身提词器已预留接口与脚本编辑器；当前 Phase 1 完整支持 .focuscut v1 导入、剪辑、缩放、脚本粗剪与 FFmpeg 导出。
            </div>
          </div>
          <span className="badge ok">兼容 macOS v1</span>
        </div>

        {projects.length === 0 ? (
          <div className="project-card" style={{ alignItems: "center", padding: 36, color: "var(--text-secondary)" }}>
            <p style={{ margin: 0 }}>当前工作区还没有 .focuscut 工程</p>
            <div style={{ display: "flex", gap: 8, marginTop: 8 }}>
              <button disabled={busy} onClick={handleCreateSample}>生成 20 秒合成示例工程</button>
              <button className="primary" disabled={busy} onClick={handleImport}>导入本地媒体新建</button>
            </div>
          </div>
        ) : (
          <div className="project-grid">
            {projects.map((p) => (
              <div className="project-card" key={p.path}>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                  <strong style={{ fontSize: 14, overflow: "hidden", textOverflow: "ellipsis" }}>{p.name}</strong>
                  {p.integrityOk ? (
                    <span className="badge ok"><CheckCircle2 size={11} /> 只读校验通过</span>
                  ) : (
                    <span className="badge err"><ShieldAlert size={11} /> 素材有改动</span>
                  )}
                </div>
                <div style={{ color: "var(--text-secondary)", fontSize: 12 }} className="mono">
                  {formatDurationShort(p.sourceDurationUs)} · {p.width}×{p.height}@{p.fps} · {p.trackCount} 轨
                </div>
                <div style={{ display: "flex", gap: 6, justifyContent: "space-between" }}>
                  <button className="primary" onClick={() => handleOpen(p.path)} disabled={busy}>
                    打开剪辑台
                  </button>
                  <div style={{ display: "flex", gap: 6 }}>
                    <button onClick={() => api.revealInExplorer(p.path)} title="在资源管理器中显示">
                      <FolderOpen size={13} />
                    </button>
                    <button className="danger" onClick={() => handleDelete(p)} title="删除工程">
                      <Trash2 size={13} />
                    </button>
                  </div>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
