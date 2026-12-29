import { useState } from "react";
import { X } from "lucide-react";
import type { EditorStatePayload } from "../types";

interface Props {
  editor: EditorStatePayload;
  onSave: (markdown: string) => void;
  onClose: () => void;
}

export function ScriptEditorModal({ editor, onSave, onClose }: Props) {
  const [markdown, setMarkdown] = useState(
    editor.script?.rawMarkdown ??
      "# 开场\n今天我们演示 FocusCut Windows 端。\n\n# 核心功能\n支持时间轴微秒级剪辑、自动缩放与隐私打码。\n",
  );

  return (
    <div className="modal-backdrop">
      <div className="modal-card" style={{ maxWidth: 680 }}>
        <div className="modal-header">
          <div>
            <h3 style={{ margin: 0 }}>录制与提词脚本（Markdown）</h3>
            <span style={{ fontSize: 11, color: "var(--text-secondary)" }}>
              保存至 data/script.json，可供「脚本粗剪」对齐 NG 重录与术语，并用于 Phase 2 隐身提词器跟随。
            </span>
          </div>
          <button onClick={onClose}><X size={14} /></button>
        </div>

        <textarea
          rows={14}
          value={markdown}
          onChange={(e) => setMarkdown(e.target.value)}
          placeholder="# 章节标题&#10;在这里输入录制脚本……"
        />

        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
          <span className="badge mono">
            当前已保存：{editor.script ? `${editor.script.sentences.length} 句` : "尚未保存"}
          </span>
          <div style={{ display: "flex", gap: 8 }}>
            <button onClick={onClose}>取消</button>
            <button
              className="primary"
              onClick={() => {
                onSave(markdown);
                onClose();
              }}
            >
              保存脚本
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
