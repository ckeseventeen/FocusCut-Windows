import { useCallback, useEffect, useRef, useState } from "react";
import { ArrowLeft, Download, FileText, Redo2, Settings, ShieldCheck, Undo2, X } from "lucide-react";
import { api } from "../api";
import type { EditorStatePayload, ProjectAuditReport, StyleConfig } from "../types";
import { advancePlayheadSkippingCuts } from "../utils";
import { ExportModal } from "./ExportModal";
import { PreviewCanvas } from "./PreviewCanvas";
import { ScriptEditorModal } from "./ScriptEditorModal";
import { StylePane } from "./StylePane";
import { TimelineBar } from "./TimelineBar";
import { TranscriptPane } from "./TranscriptPane";

interface Props {
  editor: EditorStatePayload;
  onChange: (next: EditorStatePayload) => void;
  onBack: () => void;
  onOpenSettings: () => void;
}

export function EditorView({ editor, onChange, onBack, onOpenSettings }: Props) {
  const [playheadUs, setPlayheadUs] = useState(0);
  const [isPlaying, setIsPlaying] = useState(false);
  const [selectedZoomId, setSelectedZoomId] = useState<string | null>(editor.timeline.zooms[0]?.id ?? null);
  const [busy, setBusy] = useState(false);
  const [toast, setToast] = useState<{ text: string; isError?: boolean } | null>(
    editor.message ? { text: editor.message } : null,
  );
  const [showExport, setShowExport] = useState(false);
  const [showScript, setShowScript] = useState(false);
  const [auditReport, setAuditReport] = useState<ProjectAuditReport | null>(null);

  const stateSeqRef = useRef(0);
  const segmentsRef = useRef(editor.timeline.segments);
  segmentsRef.current = editor.timeline.segments;

  const run = useCallback(
    async (fn: () => Promise<EditorStatePayload>) => {
      const seq = ++stateSeqRef.current;
      setBusy(true);
      try {
        const next = await fn();
        if (seq === stateSeqRef.current) {
          onChange(next);
          if (next.message) setToast({ text: next.message });
        }
      } catch (e) {
        if (seq === stateSeqRef.current) {
          setToast({ text: String(e), isError: true });
        }
      } finally {
        if (seq === stateSeqRef.current) {
          setBusy(false);
        }
      }
    },
    [onChange],
  );

  // Playback loop that automatically skips cut segments.
  useEffect(() => {
    if (!isPlaying) return;
    let last = performance.now();
    let raf = 0;
    const tick = (now: number) => {
      const dtUs = Math.round((now - last) * 1000);
      last = now;
      setPlayheadUs((prev) => {
        const { nextUs, ended } = advancePlayheadSkippingCuts(
          prev,
          dtUs,
          segmentsRef.current,
          editor.project.sourceDurationUs,
        );
        if (ended) setIsPlaying(false);
        return nextUs;
      });
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [isPlaying, editor.project.sourceDurationUs]);

  // Keep latest callbacks in refs so the global keydown listener binds only once.
  const keyCtxRef = useRef({
    busy,
    canUndo: editor.canUndo,
    canRedo: editor.canRedo,
    run,
    onOpenSettings,
  });
  keyCtxRef.current = { busy, canUndo: editor.canUndo, canRedo: editor.canRedo, run, onOpenSettings };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      const ctx = keyCtxRef.current;
      if (e.code === "Space") {
        e.preventDefault();
        setIsPlaying((p) => !p);
      } else if (e.ctrlKey && e.key.toLowerCase() === "z") {
        e.preventDefault();
        if (ctx.busy) return;
        if (e.shiftKey) {
          if (ctx.canRedo) void ctx.run(() => api.redoTimeline());
        } else if (ctx.canUndo) {
          void ctx.run(() => api.undoTimeline());
        }
      } else if (e.ctrlKey && e.key === ",") {
        e.preventDefault();
        ctx.onOpenSettings();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const handleSetZoomScale = (id: string, scale: number) => {
    const z = editor.timeline.zooms.find((item) => item.id === id);
    if (!z) return;
    void run(() =>
      api.addOrUpdateZoom({
        id: z.id,
        sourceStartUs: z.sourceStartUs,
        sourceEndUs: z.sourceEndUs,
        targetX: z.targetPoint.x,
        targetY: z.targetPoint.y,
        scale,
      }),
    );
  };

  const handleAudit = async () => {
    try {
      const report = await api.runAudit();
      setAuditReport(report);
    } catch (e) {
      setToast({ text: String(e), isError: true });
    }
  };

  return (
    <div className="app-shell">
      <div className="topbar">
        <div className="topbar-group">
          <button onClick={onBack}><ArrowLeft size={14} /> 工程库</button>
          <span className="project-title">{editor.projectTitle}</span>
          <span className="badge mono">
            {editor.project.canvas.width}×{editor.project.canvas.height}@{editor.project.canvas.fps}
          </span>
        </div>
        <div className="topbar-group">
          <button disabled={!editor.canUndo || busy} onClick={() => run(api.undoTimeline)} title="撤销 (Ctrl+Z)">
            <Undo2 size={13} />
          </button>
          <button disabled={!editor.canRedo || busy} onClick={() => run(api.redoTimeline)} title="重做 (Ctrl+Shift+Z)">
            <Redo2 size={13} />
          </button>
          <button onClick={() => setShowScript(true)}><FileText size={13} /> 脚本</button>
          <button onClick={handleAudit}><ShieldCheck size={13} /> 体检</button>
          <button onClick={onOpenSettings} title="设置 (Ctrl+,)"><Settings size={13} /></button>
          <button className="primary" onClick={() => setShowExport(true)}><Download size={13} /> 导出</button>
        </div>
      </div>

      {toast && (
        <div className={`status-banner${toast.isError ? " error" : ""}`}>
          <span>{toast.text}</span>
          <button onClick={() => setToast(null)} style={{ padding: "2px 6px" }}><X size={12} /></button>
        </div>
      )}

      <div className="editor-workspace">
        <TranscriptPane
          editor={editor}
          playheadUs={playheadUs}
          busy={busy}
          onToggleWord={(idx) => run(() => api.toggleWordCut(idx))}
          onSilenceCut={() => run(api.runSilenceCut)}
          onFillerCut={() => run(api.runFillerCut)}
          onScriptCut={() => run(api.runScriptRoughCut)}
          onIdleCut={() => run(api.runIdleGapCut)}
          onLlmCut={() => run(api.runLlmRoughCut)}
        />

        <main className="center-column">
          <PreviewCanvas
            editor={editor}
            playheadUs={playheadUs}
            isPlaying={isPlaying}
            onTogglePlay={() => setIsPlaying((p) => !p)}
            onSeek={setPlayheadUs}
            selectedZoomId={selectedZoomId}
            onAdjustZoom={(id, delta) => run(() => api.adjustZoomScale(id, delta))}
          />
          <TimelineBar
            editor={editor}
            playheadUs={playheadUs}
            selectedZoomId={selectedZoomId}
            onSelectZoom={setSelectedZoomId}
            onSeek={setPlayheadUs}
            onAdjustZoom={(id, delta) => run(() => api.adjustZoomScale(id, delta))}
            onWarn={(text) => setToast({ text, isError: true })}
            onAddZoomAtPlayhead={(startUs, endUs, scale) =>
              run(() =>
                api.addOrUpdateZoom({
                  sourceStartUs: startUs,
                  sourceEndUs: endUs,
                  targetX: 0.5,
                  targetY: 0.5,
                  scale,
                }),
              )
            }
          />
        </main>

        <StylePane
          editor={editor}
          playheadUs={playheadUs}
          selectedZoomId={selectedZoomId}
          onUpdateStyle={(st: StyleConfig) => run(() => api.updateStyle(st))}
          onAdjustZoom={(id, delta) => run(() => api.adjustZoomScale(id, delta))}
          onSetZoomScale={handleSetZoomScale}
          onDeleteZoom={(id) => run(() => api.deleteZoom(id))}
          onReclusterZooms={() => run(api.reclusterZooms)}
          onUpdateRedactions={(regions) => run(() => api.updateRedactions(regions))}
          onAttachTrack={(path, role) => run(() => api.attachTrack(path, role))}
        />
      </div>

      {showExport && <ExportModal editor={editor} onClose={() => setShowExport(false)} />}
      {showScript && (
        <ScriptEditorModal
          editor={editor}
          onSave={(md) => run(() => api.saveScript(md))}
          onClose={() => setShowScript(false)}
        />
      )}
      {auditReport && (
        <div className="modal-backdrop">
          <div className="modal-card">
            <div className="modal-header">
              <h3 style={{ margin: 0 }}>工程体检报告：{auditReport.status.toUpperCase()}</h3>
              <button onClick={() => setAuditReport(null)}><X size={14} /></button>
            </div>
            <div className="mono" style={{ fontSize: 11, color: "var(--text-secondary)" }}>
              错误：{auditReport.errorCount} · 警告：{auditReport.warningCount} · 指纹：{auditReport.projectFingerprint.slice(0, 16)}…
            </div>
            {auditReport.findings.length === 0 ? (
              <div className="badge ok">未发现问题</div>
            ) : (
              auditReport.findings.map((f, i) => (
                <div
                  key={i}
                  className={`badge ${f.severity === "error" ? "err" : f.severity === "warning" ? "warn" : ""}`}
                  style={{ borderRadius: 6, padding: "6px 8px", whiteSpace: "normal" }}
                >
                  [{f.code}] {f.message}
                </div>
              ))
            )}
            <div className="modal-footer">
              <button onClick={() => setAuditReport(null)}>关闭</button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
