import { invoke } from "@tauri-apps/api/core";
import type {
  AppSettings,
  EditorStatePayload,
  EnvironmentStatus,
  ExportMeasurement,
  ProjectAuditReport,
  ProjectSummary,
  RedactionRegion,
  StyleConfig,
} from "./types";

export const api = {
  listProjects: () => invoke<ProjectSummary[]>("list_projects"),
  createSampleProject: () => invoke<ProjectSummary>("create_sample_project"),
  importMediaProject: (sourcePath: string) =>
    invoke<EditorStatePayload>("import_media_project", { sourcePath }),
  openProject: (projectPath: string) =>
    invoke<EditorStatePayload>("open_project", { projectPath }),
  deleteProject: (projectPath: string) =>
    invoke<void>("delete_project", { projectPath }),
  revealInExplorer: (path: string) =>
    invoke<void>("reveal_in_explorer", { path }),

  getEditorState: () => invoke<EditorStatePayload>("get_editor_state"),
  updateStyle: (style: StyleConfig) =>
    invoke<EditorStatePayload>("update_style", { style }),
  toggleWordCut: (wordIndex: number) =>
    invoke<EditorStatePayload>("toggle_word_cut", { wordIndex }),
  addOrUpdateZoom: (args: {
    id?: string;
    sourceStartUs: number;
    sourceEndUs: number;
    targetX: number;
    targetY: number;
    scale: number;
  }) => invoke<EditorStatePayload>("add_or_update_zoom", args),
  adjustZoomScale: (id: string, delta: number) =>
    invoke<EditorStatePayload>("adjust_zoom_scale", { id, delta }),
  deleteZoom: (id: string) =>
    invoke<EditorStatePayload>("delete_zoom", { id }),
  reclusterZooms: () => invoke<EditorStatePayload>("recluster_zooms"),
  updateRedactions: (regions: RedactionRegion[]) =>
    invoke<EditorStatePayload>("update_redactions", { regions }),
  saveScript: (markdown: string) =>
    invoke<EditorStatePayload>("save_script", { markdown }),
  undoTimeline: () => invoke<EditorStatePayload>("undo_timeline"),
  redoTimeline: () => invoke<EditorStatePayload>("redo_timeline"),
  attachTrack: (sourcePath: string, role: string) =>
    invoke<EditorStatePayload>("attach_track", { sourcePath, role }),
  renderPreviewFrame: (sourceUs: number) =>
    invoke<string>("render_preview_frame", { sourceUs }),

  runSilenceCut: () => invoke<EditorStatePayload>("run_silence_cut"),
  runFillerCut: () => invoke<EditorStatePayload>("run_filler_cut"),
  runScriptRoughCut: () => invoke<EditorStatePayload>("run_script_rough_cut"),
  runIdleGapCut: () => invoke<EditorStatePayload>("run_idle_gap_cut"),
  runLlmRoughCut: () => invoke<EditorStatePayload>("run_llm_rough_cut"),
  runAudit: () => invoke<ProjectAuditReport>("run_audit"),
  getSubtitles: (clean: boolean) =>
    invoke<import("./types").SubtitleCue[]>("get_subtitles", { clean }),
  getChapters: () =>
    invoke<{ id: string; title: string; outputStartUs: number }[]>("get_chapters"),
  exportProject: (args: {
    format: string;
    preset: string;
    outputPath: string;
    normalizeLoudness: boolean;
  }) => invoke<ExportMeasurement>("export_project", args),

  getSettings: () => invoke<AppSettings>("get_settings"),
  updateSettings: (settings: AppSettings) =>
    invoke<AppSettings>("update_settings", { settings }),
  saveLlmApiKey: (apiKey: string) => invoke<void>("save_llm_api_key", { apiKey }),
  hasLlmApiKey: () => invoke<boolean>("has_llm_api_key"),
  deleteLlmApiKey: () => invoke<void>("delete_llm_api_key"),
  checkEnvironment: () => invoke<EnvironmentStatus>("check_environment"),
  setExcludeFromCapture: (excluded: boolean) =>
    invoke<void>("set_exclude_from_capture", { excluded }),
};
