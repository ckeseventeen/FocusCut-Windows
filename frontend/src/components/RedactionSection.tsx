import { useState } from "react";
import { ShieldOff, Trash2 } from "lucide-react";
import type { RedactionRegion, RedactionStyle } from "../types";
import { formatTimecode } from "../utils";

interface Props {
  redactions: RedactionRegion[];
  playheadUs: number;
  sourceDurationUs: number;
  onUpdateRedactions: (next: RedactionRegion[]) => void;
}

export function RedactionSection({
  redactions,
  playheadUs,
  sourceDurationUs,
  onUpdateRedactions,
}: Props) {
  const [style, setStyle] = useState<RedactionStyle>("mosaic");

  const handleAdd = () => {
    if (sourceDurationUs <= 0) return;
    const startUs = Math.max(0, Math.min(sourceDurationUs - 100_000, Math.round(playheadUs)));
    const endUs = Math.min(sourceDurationUs, startUs + 2_000_000);
    const id = `redact_${Date.now().toString(36)}`;
    const next: RedactionRegion = {
      id,
      sourceStartUs: startUs,
      sourceEndUs: Math.max(startUs + 100_000, endUs),
      x: 0.3,
      y: 0.35,
      width: 0.4,
      height: 0.14,
      style,
      label: "敏感区域",
    };
    onUpdateRedactions([...redactions, next]);
  };

  const handleRemove = (id: string) => {
    onUpdateRedactions(redactions.filter((r) => r.id !== id));
  };

  return (
    <div className="section-card">
      <div className="pane-header-row">
        <span className="section-title">隐私打码（{redactions.length}）</span>
        <select
          value={style}
          onChange={(e) => setStyle(e.target.value as RedactionStyle)}
          style={{ width: "auto", fontSize: 11, padding: "2px 6px" }}
        >
          <option value="mosaic">马赛克</option>
          <option value="blur">模糊</option>
          <option value="solid">实心遮盖</option>
        </select>
      </div>
      <button onClick={handleAdd} title="在当前播放头添加 2 秒打码区域">
        <ShieldOff size={12} /> 在播放头添加打码
      </button>
      {redactions.map((r) => (
        <div className="toggle-row" key={r.id} style={{ fontSize: 11 }}>
          <span className="mono" style={{ color: "var(--text-secondary)" }}>
            {formatTimecode(r.sourceStartUs)}–{formatTimecode(r.sourceEndUs)} · {r.style}
          </span>
          <button
            onClick={() => handleRemove(r.id)}
            title="移除该打码区域"
            style={{ padding: "2px 6px" }}
          >
            <Trash2 size={11} />
          </button>
        </div>
      ))}
    </div>
  );
}
