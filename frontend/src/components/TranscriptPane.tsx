import { Scissors, Sparkles, VolumeX, TimerReset } from "lucide-react";
import type { EditorStatePayload } from "../types";
import { formatDurationShort } from "../utils";

interface Props {
  editor: EditorStatePayload;
  playheadUs: number;
  busy: boolean;
  onToggleWord: (idx: number) => void;
  onSilenceCut: () => void;
  onFillerCut: () => void;
  onScriptCut: () => void;
  onIdleCut: () => void;
  onLlmCut: () => void;
}

export function TranscriptPane({
  editor,
  playheadUs,
  busy,
  onToggleWord,
  onSilenceCut,
  onFillerCut,
  onScriptCut,
  onIdleCut,
  onLlmCut,
}: Props) {
  const words = editor.transcript?.words ?? [];
  const cutRanges = editor.timeline.segments.filter((s) => s.status === "cut");

  const isCut = (startUs: number, endUs: number) => {
    const mid = startUs + (endUs - startUs) / 2;
    return cutRanges.some((s) => mid >= s.sourceStartUs && mid < s.sourceEndUs);
  };

  return (
    <aside className="pane pane-left">
      <div className="pane-header">
        <div className="pane-header-row">
          <strong>逐字稿</strong>
          <span className="badge mono">
            {words.length} 词 · {formatDurationShort(editor.timelineDurationUs)}
          </span>
        </div>
        <div className="toolbar-wrap">
          <button disabled={busy} onClick={onScriptCut} title="对照提词脚本识别 NG 重录与术语修正">
            <Scissors size={12} /> 脚本粗剪
          </button>
          <button disabled={busy} onClick={onFillerCut} title="按整词清理明确口头禅与口吃重复">
            <Sparkles size={12} /> 去口头禅
          </button>
          <button disabled={busy} onClick={onSilenceCut} title="离线检测并切除长静音停顿">
            <VolumeX size={12} /> 去静音
          </button>
          <button disabled={busy} onClick={onIdleCut} title="自动收紧既无操作又无口播的长空档">
            <TimerReset size={12} /> 去空档
          </button>
          <button disabled={busy} onClick={onLlmCut} title="调用已配置的云端 LLM 进行语义粗剪">
            AI 粗剪
          </button>
        </div>
      </div>

      <div className="pane-scroll">
        {words.length === 0 ? (
          <div style={{ color: "var(--text-secondary)", fontSize: 12, lineHeight: 1.6 }}>
            当前工程暂无词级逐字稿。你仍可使用「去静音」「去空档」以及时间轴与缩放编辑功能；离线 Whisper 转写将在 Phase 3 接入。
          </div>
        ) : (
          <div className="word-flow">
            {words.map((w, idx) => {
              const cut = isCut(w.startUs, w.endUs);
              const active = playheadUs >= w.startUs && playheadUs < w.endUs;
              return (
                <span
                  key={`${idx}-${w.startUs}`}
                  className={`word-chip${cut ? " cut" : ""}${active ? " active" : ""}`}
                  onClick={() => onToggleWord(idx)}
                  title={`${cut ? "点击恢复" : "点击删除"} · ${(w.startUs / 1_000_000).toFixed(2)}s`}
                >
                  {w.text}
                </span>
              );
            })}
          </div>
        )}
      </div>
    </aside>
  );
}
