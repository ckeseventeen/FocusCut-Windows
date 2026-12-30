import { Plus, Minus } from "lucide-react";
import type { EditorStatePayload } from "../types";
import { findKeepRangeForZoom, ZOOM_DEFAULT_SCALE, ZOOM_SCALE_STEP } from "../utils";

interface Props {
  editor: EditorStatePayload;
  playheadUs: number;
  selectedZoomId: string | null;
  onSelectZoom: (id: string | null) => void;
  onSeek: (us: number) => void;
  onAdjustZoom: (id: string, delta: number) => void;
  onAddZoomAtPlayhead: (startUs: number, endUs: number, scale: number) => void;
  onWarn?: (msg: string) => void;
}

export function TimelineBar({
  editor,
  playheadUs,
  selectedZoomId,
  onSelectZoom,
  onSeek,
  onAdjustZoom,
  onAddZoomAtPlayhead,
  onWarn,
}: Props) {
  const total = Math.max(1, editor.project.sourceDurationUs);
  const pct = (us: number) => Math.max(0, Math.min(100, (us / total) * 100));

  const handleTrackClick = (e: React.MouseEvent<HTMLDivElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / Math.max(1, rect.width)));
    onSeek(Math.round(ratio * total));
  };

  const handleAddZoom = () => {
    const range = findKeepRangeForZoom(playheadUs, 1_500_000, editor.timeline.segments, total);
    if (!range) {
      onWarn?.("当前时间线没有保留片段（keep），无法添加缩放");
      return;
    }
    onAddZoomAtPlayhead(range.startUs, range.endUs, ZOOM_DEFAULT_SCALE);
  };

  const zooms = [...editor.timeline.zooms].sort((a, b) => a.sourceStartUs - b.sourceStartUs);

  return (
    <section className="timeline-bar">
      <div className="pane-header-row">
        <span style={{ fontSize: 11, color: "var(--text-secondary)" }}>片段轨 & 自动缩放轨</span>
        <button onClick={handleAddZoom}>
          <Plus size={12} /> 在播放头添加缩放
        </button>
      </div>

      {/* Segments track */}
      <div className="timeline-track" onClick={handleTrackClick}>
        {editor.timeline.segments.map((seg) => {
          const left = pct(seg.sourceStartUs);
          const width = Math.max(0.4, pct(seg.sourceEndUs) - left);
          return (
            <div
              key={seg.id}
              className={`seg-block ${seg.status}`}
              style={{ left: `${left}%`, width: `${width}%` }}
              title={`${seg.status === "keep" ? "保留" : "剪除"} · ${seg.reason ?? ""}`}
            >
              {width > 8 ? seg.reason ?? seg.status : ""}
            </div>
          );
        })}
        <div className="playhead-line" style={{ left: `${pct(playheadUs)}%` }} />
      </div>

      {/* Zoom track with neighbor-bounded non-overlapping widths and (-)(+) controls */}
      <div className="timeline-track" onClick={handleTrackClick}>
        {zooms.map((z, idx) => {
          const left = pct(z.sourceStartUs);
          const nextLeft = idx + 1 < zooms.length ? pct(zooms[idx + 1].sourceStartUs) : 100;
          const naturalWidth = pct(z.sourceEndUs) - left;
          const boundedWidth = Math.max(0.8, Math.min(naturalWidth, nextLeft - left));
          return (
            <div
              key={z.id}
              className={`zoom-block${z.id === selectedZoomId ? " selected" : ""}`}
              style={{ left: `${left}%`, width: `${boundedWidth}%` }}
              onClick={(e) => {
                e.stopPropagation();
                onSelectZoom(z.id);
              }}
              title={`${z.scale.toFixed(1)}×`}
            >
              {boundedWidth > 6 && (
                <>
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      onAdjustZoom(z.id, -ZOOM_SCALE_STEP);
                    }}
                    title="缩小（降至 1.0× 移除）"
                  >
                    <Minus size={10} />
                  </button>
                  <span className="mono" style={{ fontSize: 10 }}>{z.scale.toFixed(1)}×</span>
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      onAdjustZoom(z.id, ZOOM_SCALE_STEP);
                    }}
                    title="放大"
                  >
                    <Plus size={10} />
                  </button>
                </>
              )}
            </div>
          );
        })}
        <div className="playhead-line" style={{ left: `${pct(playheadUs)}%` }} />
      </div>
    </section>
  );
}
