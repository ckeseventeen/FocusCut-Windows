import { open } from "@tauri-apps/plugin-dialog";
import { Minus, Plus, RefreshCw, Image as ImageIcon } from "lucide-react";
import type { EditorStatePayload, StyleConfig } from "../types";
import { trackRoleLabel, ZOOM_SCALE_PRESETS, ZOOM_SCALE_STEP } from "../utils";

interface Props {
  editor: EditorStatePayload;
  selectedZoomId: string | null;
  onUpdateStyle: (next: StyleConfig) => void;
  onAdjustZoom: (id: string, delta: number) => void;
  onSetZoomScale: (id: string, scale: number) => void;
  onReclusterZooms: () => void;
  onAttachTrack: (path: string, role: string) => void;
}

const WALLPAPERS = [
  { id: "gradient_midnight", bg: "linear-gradient(135deg,#121830,#34245c)" },
  { id: "gradient_sunset", bg: "linear-gradient(135deg,#ff785a,#6e3082)" },
  { id: "gradient_ocean", bg: "linear-gradient(135deg,#145a96,#12b4a5)" },
  { id: "gradient_forest", bg: "linear-gradient(135deg,#163e30,#40825c)" },
  { id: "solid_dark", bg: "#181a20" },
  { id: "solid_light", bg: "linear-gradient(135deg,#ecf0f6,#d4dce8)" },
];

const CORNERS = ["top_left", "top_right", "center_left", "center_right", "bottom_left", "bottom_right"];

export function StylePane({
  editor,
  selectedZoomId,
  onUpdateStyle,
  onAdjustZoom,
  onSetZoomScale,
  onReclusterZooms,
  onAttachTrack,
}: Props) {
  const st = editor.project.style;
  const setField = <K extends keyof StyleConfig>(key: K, val: StyleConfig[K]) => {
    onUpdateStyle({ ...st, [key]: val });
  };
  const selectedZoom =
    editor.timeline.zooms.find((z) => z.id === selectedZoomId) ?? editor.timeline.zooms[0] ?? null;

  const pickFileAndAttach = async (role: string, exts: string[]) => {
    const picked = await open({
      multiple: false,
      filters: [{ name: role, extensions: exts }],
    });
    if (picked && typeof picked === "string") {
      onAttachTrack(picked, role);
    }
  };

  return (
    <aside className="pane pane-right">
      <div className="section-card">
        <span className="section-title">壁纸</span>
        <div className="swatch-grid">
          {WALLPAPERS.map((w) => (
            <div
              key={w.id}
              className={`swatch${st.wallpaper === w.id ? " active" : ""}`}
              style={{ background: w.bg }}
              onClick={() => setField("wallpaper", w.id)}
              title={w.id}
            />
          ))}
        </div>
        <button onClick={() => pickFileAndAttach("wallpaper", ["png", "jpg", "jpeg", "webp"])}>
          <ImageIcon size={12} /> 选择自定义图片壁纸
        </button>
      </div>

      <div className="section-card">
        <div className="pane-header-row">
          <span className="section-title">自动缩放</span>
          <button onClick={onReclusterZooms} title="按点击与人像避让重新聚类">
            <RefreshCw size={11} /> 重聚类
          </button>
        </div>
        {selectedZoom ? (
          <>
            <div className="toggle-row">
              <span>当前倍率</span>
              <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                <button onClick={() => onAdjustZoom(selectedZoom.id, -ZOOM_SCALE_STEP)}>
                  <Minus size={11} />
                </button>
                <span className="mono">{selectedZoom.scale.toFixed(1)}×</span>
                <button onClick={() => onAdjustZoom(selectedZoom.id, ZOOM_SCALE_STEP)}>
                  <Plus size={11} />
                </button>
              </div>
            </div>
            <div className="preset-row">
              <button onClick={() => onSetZoomScale(selectedZoom.id, 1.0)}>1.0× 移除</button>
              {ZOOM_SCALE_PRESETS.map((p) => (
                <button
                  key={p}
                  className={Math.abs(selectedZoom.scale - p) < 0.05 ? "active" : ""}
                  onClick={() => onSetZoomScale(selectedZoom.id, p)}
                >
                  {p.toFixed(1)}×
                </button>
              ))}
            </div>
          </>
        ) : (
          <div style={{ color: "var(--text-secondary)", fontSize: 12 }}>当前无缩放区间，可在时间轴上添加。</div>
        )}
      </div>

      <div className="section-card">
        <span className="section-title">画面</span>
        <div className="field-group">
          <span className="field-label">内边距：{st.paddingPx} px</span>
          <input type="range" min={0} max={120} step={4} value={st.paddingPx} onChange={(e) => setField("paddingPx", Number(e.target.value))} />
        </div>
        <div className="field-group">
          <span className="field-label">圆角：{st.cornerRadiusPx} px</span>
          <input type="range" min={0} max={40} step={2} value={st.cornerRadiusPx} onChange={(e) => setField("cornerRadiusPx", Number(e.target.value))} />
        </div>
      </div>

      <div className="section-card">
        <span className="section-title">人像画中画</span>
        <select value={st.portraitMode} onChange={(e) => setField("portraitMode", e.target.value)}>
          <option value="off">关闭</option>
          <option value="original">原背景</option>
          <option value="blur_background">虚化背景</option>
          <option value="cutout">人像抠图</option>
        </select>
        <div className="preset-row">
          {(["circle", "rounded_rect", "rectangle"] as const).map((shape) => (
            <button
              key={shape}
              className={st.portraitShape === shape ? "active" : ""}
              onClick={() => setField("portraitShape", shape)}
            >
              {shape === "circle" ? "圆形" : shape === "rounded_rect" ? "圆角" : "矩形"}
            </button>
          ))}
        </div>
        <div className="pos-matrix">
          {CORNERS.map((c) => (
            <button
              key={c}
              className={st.portraitCorner === c ? "active" : ""}
              onClick={() => setField("portraitCorner", c)}
              style={{ justifyContent: "center", padding: "4px 2px", fontSize: 10 }}
            >
              {c.replace("_", " ")}
            </button>
          ))}
        </div>
        <div className="field-group">
          <span className="field-label">大小：{Math.round(st.portraitScale * 100)}%</span>
          <input type="range" min={0.15} max={0.6} step={0.02} value={st.portraitScale} onChange={(e) => setField("portraitScale", Number(e.target.value))} />
        </div>
        <label className="toggle-row">
          <span>水平镜像翻转</span>
          <input type="checkbox" checked={st.portraitMirrored} onChange={(e) => setField("portraitMirrored", e.target.checked)} />
        </label>
      </div>

      <div className="section-card">
        <span className="section-title">音频混音</span>
        <label className="toggle-row">
          <span>静音麦克风</span>
          <input type="checkbox" checked={st.micMuted} onChange={(e) => setField("micMuted", e.target.checked)} />
        </label>
        <input type="range" min={0} max={1.5} step={0.05} value={st.micVolume} disabled={st.micMuted} onChange={(e) => setField("micVolume", Number(e.target.value))} />
        <label className="toggle-row">
          <span>静音系统 / 原声</span>
          <input type="checkbox" checked={st.systemAudioMuted} onChange={(e) => setField("systemAudioMuted", e.target.checked)} />
        </label>
        <input type="range" min={0} max={1.5} step={0.05} value={st.systemAudioVolume} disabled={st.systemAudioMuted} onChange={(e) => setField("systemAudioVolume", Number(e.target.value))} />
      </div>

      <div className="section-card">
        <span className="section-title">交互增强</span>
        {(
          [
            ["iosBezelEnabled", "iOS 设备边框"],
            ["cursorEnabled", "平滑光标"],
            ["clickEffectEnabled", "点击波纹"],
            ["keystrokeOverlayEnabled", "快捷键角标"],
            ["subtitlesBurnEnabled", "烧录成片字幕"],
            ["cursorIdleFadeEnabled", "光标静止淡出"],
            ["portraitShrinkOnZoom", "缩放时人像缩小避让"],
          ] as const
        ).map(([k, label]) => (
          <label className="toggle-row" key={k}>
            <span>{label}</span>
            <input type="checkbox" checked={Boolean(st[k])} onChange={(e) => setField(k, e.target.checked)} />
          </label>
        ))}
      </div>

      <div className="section-card" style={{ borderBottom: "none" }}>
        <span className="section-title">工程素材（{editor.project.tracks.length} 轨）</span>
        {editor.project.tracks.map((t) => (
          <div className="toggle-row" key={t.id}>
            <span style={{ color: "var(--text-secondary)" }}>{trackRoleLabel(t.type)}</span>
            <span style={{ maxWidth: 150, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
              {t.device ?? t.file}
            </span>
          </div>
        ))}
        <div className="toolbar-wrap">
          <button onClick={() => pickFileAndAttach("camera", ["mp4", "mov", "mkv", "webm"])}>添摄像头</button>
          <button onClick={() => pickFileAndAttach("ios_screen", ["mp4", "mov", "png", "jpg"])}>添手机画面</button>
          <button onClick={() => pickFileAndAttach("microphone", ["wav", "mp3", "m4a", "aac"])}>添录音</button>
        </div>
      </div>
    </aside>
  );
}
