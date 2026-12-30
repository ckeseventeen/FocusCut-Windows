import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { X } from "lucide-react";
import { api } from "../api";
import type { AppSettings, EnvironmentStatus } from "../types";

interface Props {
  onSaved?: () => void;
  onClose: () => void;
}

export function SettingsModal({ onSaved, onClose }: Props) {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [env, setEnv] = useState<EnvironmentStatus | null>(null);
  const [hasKey, setHasKey] = useState(false);
  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const [msg, setMsg] = useState<string | null>(null);

  useEffect(() => {
    void (async () => {
      const [s, e, k] = await Promise.all([api.getSettings(), api.checkEnvironment(), api.hasLlmApiKey()]);
      setSettings(s);
      setEnv(e);
      setHasKey(k);
    })();
  }, []);

  if (!settings) return null;

  const pickWorkspace = async () => {
    const dir = await open({ directory: true, multiple: false });
    if (dir && typeof dir === "string") {
      setSettings({ ...settings, workspaceDirectory: dir });
    }
  };

  const handleSave = async () => {
    try {
      await api.updateSettings(settings);
      if (apiKeyDraft.trim()) {
        await api.saveLlmApiKey(apiKeyDraft.trim());
        setHasKey(true);
        setApiKeyDraft("");
      }
      onSaved?.();
      setMsg("设置已保存");
    } catch (e) {
      setMsg(String(e));
    }
  };

  const handleDeleteKey = async () => {
    await api.deleteLlmApiKey();
    setHasKey(false);
    setMsg("已从系统凭据管理器清除 API Key");
  };

  return (
    <div className="modal-backdrop">
      <div className="modal-card">
        <div className="modal-header">
          <h3 style={{ margin: 0 }}>设置</h3>
          <button onClick={onClose}><X size={14} /></button>
        </div>

        <div className="field-group">
          <span className="field-label">工程存储位置</span>
          <div style={{ display: "flex", gap: 6 }}>
            <input
              type="text"
              value={settings.workspaceDirectory}
              onChange={(e) => setSettings({ ...settings, workspaceDirectory: e.target.value })}
            />
            <button onClick={pickWorkspace}>选择</button>
          </div>
        </div>

        <div className="field-group">
          <span className="field-label">LLM 接口地址（OpenAI 兼容）</span>
          <input
            type="text"
            value={settings.llmEndpoint}
            onChange={(e) => setSettings({ ...settings, llmEndpoint: e.target.value })}
          />
        </div>

        <div className="field-group">
          <span className="field-label">模型名称</span>
          <input
            type="text"
            value={settings.llmModel}
            onChange={(e) => setSettings({ ...settings, llmModel: e.target.value })}
          />
        </div>

        <div className="field-group">
          <span className="field-label">
            API Key（仅存 Windows 凭据管理器，绝不写入工程包）· 当前：{hasKey ? "已配置" : "未配置"}
          </span>
          <div style={{ display: "flex", gap: 6 }}>
            <input
              type="password"
              placeholder={hasKey ? "输入新 Key 以覆盖…" : "sk-..."}
              value={apiKeyDraft}
              onChange={(e) => setApiKeyDraft(e.target.value)}
            />
            {hasKey && (
              <button className="danger" onClick={handleDeleteKey}>清除</button>
            )}
          </div>
        </div>

        <div className="field-group">
          <span className="field-label">FFmpeg 路径（可选，留空自动从 PATH 查找）</span>
          <input
            type="text"
            value={settings.ffmpegPath ?? ""}
            placeholder="自动检测"
            onChange={(e) => setSettings({ ...settings, ffmpegPath: e.target.value || null })}
          />
        </div>

        {env && (
          <div className="badge" style={{ borderRadius: 8, padding: "8px 10px", whiteSpace: "normal", lineHeight: 1.5 }}>
            <div>系统：{env.os} · FFmpeg：{env.ffmpegAvailable ? env.ffmpegVersion : "未检测到"}</div>
            <div>H.264 编码器：{env.h264Encoder ?? "不可用"}</div>
            <div>原生录屏引擎：{env.capturePhaseStatus}</div>
          </div>
        )}

        {msg && <div className="status-banner">{msg}</div>}

        <div className="modal-footer">
          <button onClick={onClose}>关闭</button>
          <button className="primary" onClick={handleSave}>保存设置</button>
        </div>
      </div>
    </div>
  );
}
