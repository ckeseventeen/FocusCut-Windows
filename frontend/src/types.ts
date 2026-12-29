export type ProjectState = "recording" | "finalizing" | "ready";
export type TrackType = "mac_screen" | "ios_screen" | "camera" | "microphone" | "system_audio";
export type SegmentStatus = "keep" | "cut";
export type LayoutKind = "mac_with_pip" | "ios_showcase";
export type RedactionStyle = "mosaic" | "blur" | "solid";

export interface CanvasConfig {
  width: number;
  height: number;
  fps: number;
}

export interface StyleConfig {
  wallpaper: string;
  paddingPx: number;
  cornerRadiusPx: number;
  portraitMode: string;
  iosBezelEnabled: boolean;
  cursorEnabled: boolean;
  clickEffectEnabled: boolean;
  keystrokeOverlayEnabled: boolean;
  portraitCorner: string;
  portraitScale: number;
  portraitShape: string;
  portraitMirrored: boolean;
  micVolume: number;
  systemAudioVolume: number;
  micMuted: boolean;
  systemAudioMuted: boolean;
  subtitlesBurnEnabled: boolean;
  cursorIdleFadeEnabled: boolean;
  portraitShrinkOnZoom: boolean;
}

export interface Track {
  id: string;
  type: TrackType;
  device?: string | null;
  file: string;
  startOffsetUs: number;
}

export interface Project {
  schemaVersion: number;
  createdAt: string;
  state: ProjectState;
  canvas: CanvasConfig;
  style: StyleConfig;
  tracks: Track[];
  sourceDurationUs: number;
}

export interface Segment {
  id: string;
  sourceStartUs: number;
  sourceEndUs: number;
  status: SegmentStatus;
  reason?: string | null;
  layout?: LayoutKind | null;
  audioFadeUs?: number | null;
}

export interface TargetPoint {
  x: number;
  y: number;
}

export interface Zoom {
  id: string;
  sourceStartUs: number;
  sourceEndUs: number;
  targetPoint: TargetPoint;
  scale: number;
  easing: "spring";
}

export interface Timeline {
  schemaVersion: number;
  segments: Segment[];
  zooms: Zoom[];
}

export interface Word {
  text: string;
  startUs: number;
  endUs: number;
  confidence: number;
}

export interface Silence {
  startUs: number;
  endUs: number;
}

export interface Transcript {
  schemaVersion: number;
  language: string;
  model: string;
  words: Word[];
  silences: Silence[];
}

export interface MouseEventItem {
  tUs: number;
  type: "move" | "left_down" | "left_up" | "scroll" | "key_down" | "zoom_bookmark";
  x: number;
  y: number;
  deltaY?: number | null;
  keyCombo?: string | null;
}

export interface ScriptDocument {
  schemaVersion: number;
  title: string;
  mode: "script" | "cue_cards" | "auto_scroll";
  rawMarkdown: string;
  sentences: { id: string; index: number; chapterTitle?: string | null; text: string }[];
  chapters: string[];
}

export interface RedactionRegion {
  id: string;
  sourceStartUs: number;
  sourceEndUs: number;
  x: number;
  y: number;
  width: number;
  height: number;
  style: RedactionStyle;
  label?: string | null;
}

export interface SubtitleCue {
  id: string;
  index: number;
  sourceStartUs: number;
  sourceEndUs: number;
  outputStartUs: number;
  outputEndUs: number;
  text: string;
  warnings: string[];
}

export interface ProjectSummary {
  path: string;
  name: string;
  createdAt: string;
  state: ProjectState;
  sourceDurationUs: number;
  trackCount: number;
  width: number;
  height: number;
  fps: number;
  integrityOk: boolean;
}

export interface EditorStatePayload {
  projectPath: string;
  projectTitle: string;
  project: Project;
  timeline: Timeline;
  timelineDurationUs: number;
  transcript: Transcript | null;
  mouseEvents: MouseEventItem[];
  script: ScriptDocument | null;
  redactions: RedactionRegion[];
  subtitleCues: SubtitleCue[];
  canUndo: boolean;
  canRedo: boolean;
  message?: string | null;
}

export interface AuditFinding {
  code: string;
  severity: "info" | "warning" | "error";
  message: string;
  timeUs?: number | null;
}

export interface ProjectAuditReport {
  status: string;
  projectFingerprint: string;
  sourceDurationUs: number;
  timelineDurationUs: number;
  errorCount: number;
  warningCount: number;
  findings: AuditFinding[];
}

export interface ExportMeasurement {
  ok: boolean;
  format: string;
  outputPath: string;
  bytes: number;
  elapsedMs: number;
  frameCount: number;
  encoder?: string | null;
  lufsReport?: {
    inputIntegratedLufs: number;
    outputIntegratedLufs: number;
    appliedGainDb: number;
    outputPeakDbfs: number;
  } | null;
}

export interface AppSettings {
  workspaceDirectory: string;
  llmEndpoint: string;
  llmModel: string;
  transcriptionLanguage: string;
  ffmpegPath?: string | null;
  whisperBinaryPath?: string | null;
  whisperModelPath?: string | null;
}

export interface EnvironmentStatus {
  os: string;
  ffmpegAvailable: boolean;
  ffmpegVersion?: string | null;
  h264Encoder?: string | null;
  capturePhaseStatus: string;
}
