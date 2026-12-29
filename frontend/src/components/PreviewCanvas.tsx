import { useEffect, useRef } from "react";
import { Minus, Pause, Play, Plus } from "lucide-react";
import type { EditorStatePayload } from "../types";
import { formatTimecode, ZOOM_SCALE_STEP } from "../utils";

interface Props {
  editor: EditorStatePayload;
  playheadUs: number;
  isPlaying: boolean;
  onTogglePlay: () => void;
  onSeek: (us: number) => void;
  onAdjustZoom: (id: string, delta: number) => void;
  selectedZoomId: string | null;
}

const WALLPAPER_COLORS: Record<string, [string, string]> = {
  gradient_midnight: ["#121830", "#34245c"],
  gradient_sunset: ["#ff785a", "#6e3082"],
  gradient_ocean: ["#145a96", "#12b4a5"],
  gradient_forest: ["#163e30", "#40825c"],
  solid_dark: ["#181a20", "#181a20"],
  solid_light: ["#ecf0f6", "#e1e7f0"],
};

export function PreviewCanvas({
  editor,
  playheadUs,
  isPlaying,
  onTogglePlay,
  onSeek,
  onAdjustZoom,
  selectedZoomId,
}: Props) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const activeZoom =
    editor.timeline.zooms.find((z) => playheadUs >= z.sourceStartUs && playheadUs < z.sourceEndUs) ??
    editor.timeline.zooms.find((z) => z.id === selectedZoomId) ??
    null;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const w = canvas.width;
    const h = canvas.height;
    const st = editor.project.style;
    const [c0, c1] = WALLPAPER_COLORS[st.wallpaper] ?? WALLPAPER_COLORS.gradient_midnight;

    // 1. Wallpaper background
    const grad = ctx.createLinearGradient(0, 0, w, h);
    grad.addColorStop(0, c0);
    grad.addColorStop(1, c1);
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, w, h);

    // 2. Padded desktop screen frame
    const sf = h / 1080;
    const pad = Math.min(w / 4, st.paddingPx * sf);
    const iw = Math.max(40, w - pad * 2);
    const ih = Math.max(40, h - pad * 2);
    const ox = (w - iw) / 2;
    const oy = (h - ih) / 2;
    const rad = Math.max(0, st.cornerRadiusPx * sf);

    ctx.save();
    ctx.shadowColor = "rgba(0,0,0,0.45)";
    ctx.shadowBlur = 24 * sf;
    ctx.shadowOffsetY = 10 * sf;
    drawRoundedRect(ctx, ox, oy, iw, ih, rad);
    ctx.fillStyle = "#1c202a";
    ctx.fill();
    ctx.restore();

    ctx.save();
    drawRoundedRect(ctx, ox, oy, iw, ih, rad);
    ctx.clip();

    // Spring zoom transform inside frame
    const zScale = activeZoom && playheadUs >= activeZoom.sourceStartUs && playheadUs < activeZoom.sourceEndUs
      ? activeZoom.scale
      : 1.0;
    const tx = activeZoom ? activeZoom.targetPoint.x : 0.5;
    const ty = activeZoom ? activeZoom.targetPoint.y : 0.5;
    ctx.translate(ox + iw * tx, oy + ih * ty);
    ctx.scale(zScale, zScale);
    ctx.translate(-(ox + iw * tx), -(oy + ih * ty));

    // Mock desktop window chrome + code panel
    ctx.fillStyle = "#1c202a";
    ctx.fillRect(ox, oy, iw, ih);
    ctx.fillStyle = "#282e3c";
    ctx.fillRect(ox, oy, iw, Math.max(20, ih * 0.055));
    const px = ox + iw * 0.08;
    const py = oy + ih * 0.14;
    const pw = iw * 0.84;
    const ph = ih * 0.72;
    ctx.fillStyle = "#14171e";
    ctx.fillRect(px, py, pw, ph);
    for (let i = 0; i < 9; i++) {
      ctx.fillStyle = i % 3 === 0 ? "#58a6ff" : i % 3 === 1 ? "#8be9b4" : "#c6cee0";
      const lw = pw * (0.3 + ((i * 29) % 55) / 100);
      ctx.fillRect(px + 20, py + 24 + i * (ph / 10.5), lw, Math.max(4, ph * 0.032));
    }

    // Redaction regions
    for (const r of editor.redactions) {
      if (playheadUs >= r.sourceStartUs && playheadUs < r.sourceEndUs) {
        ctx.fillStyle = r.style === "solid" ? "#111318" : "rgba(40,48,66,0.92)";
        ctx.fillRect(ox + r.x * iw, oy + r.y * ih, r.width * iw, r.height * ih);
      }
    }

    // Cursor + click ripple + keystroke badge
    if (st.cursorEnabled || st.clickEffectEnabled || st.keystrokeOverlayEnabled) {
      const ev = findClosestEvent(editor.mouseEvents, playheadUs);
      if (ev) {
        const cx = ox + ev.x * iw;
        const cy = oy + ev.y * ih;
        if (st.clickEffectEnabled && editor.mouseEvents.some((e) => e.type === "left_down" && playheadUs >= e.tUs && playheadUs - e.tUs < 350_000)) {
          ctx.beginPath();
          ctx.arc(cx, cy, 24 * sf, 0, Math.PI * 2);
          ctx.strokeStyle = "rgba(96, 175, 255, 0.78)";
          ctx.lineWidth = 3 * sf;
          ctx.stroke();
        }
        if (st.cursorEnabled) {
          ctx.beginPath();
          ctx.moveTo(cx, cy);
          ctx.lineTo(cx, cy + 20 * sf);
          ctx.lineTo(cx + 14 * sf, cy + 14 * sf);
          ctx.closePath();
          ctx.fillStyle = "#fff";
          ctx.fill();
          ctx.strokeStyle = "#111";
          ctx.lineWidth = 1.5;
          ctx.stroke();
        }
      }
      if (st.keystrokeOverlayEnabled) {
        const keyEv = editor.mouseEvents.find(
          (e) => e.type === "key_down" && playheadUs >= e.tUs && playheadUs - e.tUs < 1_400_000,
        );
        if (keyEv?.keyCombo) {
          ctx.fillStyle = "rgba(18,22,32,0.85)";
          drawRoundedRect(ctx, ox + iw / 2 - 58 * sf, oy + ih - 52 * sf, 116 * sf, 32 * sf, 8 * sf);
          ctx.fill();
          ctx.fillStyle = "#fff";
          ctx.font = `600 ${Math.max(12, 16 * sf)}px Segoe UI, sans-serif`;
          ctx.textAlign = "center";
          ctx.fillText(keyEv.keyCombo, ox + iw / 2, oy + ih - 31 * sf);
        }
      }
    }
    ctx.restore();

    // 3. Portrait PiP with shrink-on-zoom
    if (st.portraitMode !== "off") {
      let ps = st.portraitScale;
      if (st.portraitShrinkOnZoom && zScale > 1.01) {
        ps *= 0.72;
      }
      const ph = h * ps;
      const pw = st.portraitShape === "circle" ? ph : ph * (4 / 3);
      const m = h * 0.055;
      let px = w - m - pw;
      let py = h - m - ph;
      if (st.portraitCorner === "top_left") { px = m; py = m; }
      else if (st.portraitCorner === "top_right") { px = w - m - pw; py = m; }
      else if (st.portraitCorner === "center_left") { px = m; py = (h - ph) / 2; }
      else if (st.portraitCorner === "center_right") { px = w - m - pw; py = (h - ph) / 2; }
      else if (st.portraitCorner === "bottom_left") { px = m; py = h - m - ph; }

      ctx.save();
      if (st.portraitShape === "circle") {
        ctx.beginPath();
        ctx.arc(px + pw / 2, py + ph / 2, Math.min(pw, ph) / 2, 0, Math.PI * 2);
        ctx.closePath();
      } else {
        drawRoundedRect(ctx, px, py, pw, ph, st.portraitShape === "rounded_rect" ? 16 * sf : 0);
      }
      ctx.fillStyle = "#3a4862";
      ctx.fill();
      ctx.strokeStyle = "rgba(255,255,255,0.28)";
      ctx.lineWidth = 2;
      ctx.stroke();
      ctx.restore();
    }

    // 4. Burned-in subtitle preview
    if (st.subtitlesBurnEnabled) {
      const cue = editor.subtitleCues.find((c) => playheadUs >= c.sourceStartUs && playheadUs < c.sourceEndUs);
      if (cue) {
        ctx.fillStyle = "rgba(10, 12, 16, 0.78)";
        drawRoundedRect(ctx, w * 0.18, h - 72 * sf, w * 0.64, 46 * sf, 10 * sf);
        ctx.fill();
        ctx.fillStyle = "#fff";
        ctx.font = `600 ${Math.max(14, 24 * sf)}px Segoe UI, Microsoft YaHei UI, sans-serif`;
        ctx.textAlign = "center";
        ctx.fillText(cue.text, w / 2, h - 42 * sf);
      }
    }
  }, [editor, playheadUs, activeZoom]);

  return (
    <div className="preview-area">
      <div className="preview-canvas-wrap">
        <canvas ref={canvasRef} className="preview-canvas" width={1280} height={720} />
        {activeZoom && (
          <div className="zoom-pill">
            <button onClick={() => onAdjustZoom(activeZoom.id, -ZOOM_SCALE_STEP)} title="缩小 0.2×（降至 1.0× 自动移除）">
              <Minus size={12} />
            </button>
            <span className="mono" style={{ minWidth: 42, textAlign: "center" }}>
              {activeZoom.scale.toFixed(1)}×
            </span>
            <button onClick={() => onAdjustZoom(activeZoom.id, ZOOM_SCALE_STEP)} title="放大 0.2×">
              <Plus size={12} />
            </button>
          </div>
        )}
      </div>

      <div className="transport-bar">
        <button onClick={onTogglePlay} title="播放 / 暂停 (Space)">
          {isPlaying ? <Pause size={14} /> : <Play size={14} />}
        </button>
        <span className="mono" style={{ width: 64 }}>{formatTimecode(playheadUs)}</span>
        <input
          type="range"
          min={0}
          max={Math.max(1, editor.project.sourceDurationUs)}
          value={playheadUs}
          onChange={(e) => onSeek(Number(e.target.value))}
        />
        <span className="mono" style={{ width: 64, textAlign: "right", color: "var(--text-secondary)" }}>
          {formatTimecode(editor.project.sourceDurationUs)}
        </span>
      </div>
    </div>
  );
}

function drawRoundedRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  const rad = Math.min(r, w / 2, h / 2);
  ctx.beginPath();
  ctx.moveTo(x + rad, y);
  ctx.arcTo(x + w, y, x + w, y + h, rad);
  ctx.arcTo(x + w, y + h, x, y + h, rad);
  ctx.arcTo(x, y + h, x, y, rad);
  ctx.arcTo(x, y, x + w, y, rad);
  ctx.closePath();
}

function findClosestEvent(events: EditorStatePayload["mouseEvents"], us: number) {
  if (events.length === 0) return null;
  let best = events[0];
  for (const e of events) {
    if (e.tUs <= us) best = e;
    else break;
  }
  return best;
}
