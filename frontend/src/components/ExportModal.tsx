import { useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { X } from "lucide-react";
import { api } from "../api";
import type { EditorStatePayload, ExportMeasurement } from "../types";

interface Props {
  editor: EditorStatePayload;
  onClose: () => void;
}

export function ExportModal({ editor, onClose }: Props) {
  const [format, setFormat] = useState<"mp4" | "gif" | "fcpxml" | "srt">("mp4");
  const [preset, setPreset] = useState<"1080p" | "4k">("1080p");
  const [normalizeLoudness, setNormalizeLoudness] = useState(true);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<ExportMeasurement | null>(null);
  const [error, setError] = useState<string | null>(null);

  const handleExport = async () => {
    const ext = format;
    const picked = await save({
      defaultPath: `${editor.projectTitle}.${ext}`,
      filters: [{ name: format.toUpperCase(), extensions: [ext] }],
    });
    if (!picked) return;
    setBusy(true);
    setError(null);
    setResult(null);
    try {
      const meas = await api.exportProject({
        format,
        preset,
        outputPath: picked,
        normalizeLoudness,
      });
      setResult(meas);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="modal-backdrop">
      <div className="modal-card">
        <div className="modal-header">
          <h3 style={{ margin: 0 }}>导出成片</h3>
          <button onClick={onClose}><X size={14} /></button>
        </div>

        <div className="field-group">
          <span className="field-label">导出格式</span>
          <select value={format} onChange={(e) => setFormat(e.target.value as typeof format)}>
            <option value="mp4">MP4 视频 (H.264 / NVENC / QSV / AMF)</option>
            <option value="gif">GIF 动图 (15 fps)</option>
            <option value="fcpxml">FCPXML 1.10 时间线</option>
            <option value="srt">SRT 字幕</option>
          </select>
        </div>

        {format === "mp4" && (
          <>
            <div className="field-group">
              <span className="field-label">分辨率预设</span>
              <select value={preset} onChange={(e) => setPreset(e.target.value as typeof preset)}>
                <option value="1080p">1080p (1920×1080)</option>
                <option value="4k">4K (3840×2160)</option>
              </select>
            </div>
            <label className="toggle-row">
              <span>人声响度标准化 (-14 LUFS)</span>
              <input
                type="checkbox"
                checked={normalizeLoudness}
                onChange={(e) => setNormalizeLoudness(e.target.checked)}
              />
            </label>
          </>
        )}

        {error && <div className="status-banner error">{error}</div>}

        {result && (
          <div className="status-banner" style={{ flexDirection: "column", alignItems: "flex-start", gap: 4 }}>
            <strong>导出完成：{result.format.toUpperCase()}</strong>
            <span className="mono" style={{ fontSize: 11 }}>{result.outputPath}</span>
            <span className="mono" style={{ fontSize: 11 }}>
              {(result.bytes / 1024).toFixed(1)} KB · {result.elapsedMs} ms · 编码器：{result.encoder ?? "—"}
            </span>
            {result.lufsReport && (
              <span className="mono" style={{ fontSize: 11 }}>
                响度：{result.lufsReport.inputIntegratedLufs.toFixed(1)} → {result.lufsReport.outputIntegratedLufs.toFixed(1)} LUFS（真峰值 {result.lufsReport.outputPeakDbfs.toFixed(1)} dBFS）
              </span>
            )}
          </div>
        )}

        <div className="modal-footer">
          <button onClick={onClose}>关闭</button>
          <button className="primary" disabled={busy} onClick={handleExport}>
            {busy ? "正在导出…" : "选择位置并导出"}
          </button>
        </div>
      </div>
    </div>
  );
}
