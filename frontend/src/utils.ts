import type { MouseEventItem, Segment, Zoom } from "./types";

export const ZOOM_MIN_SCALE = 1.0;
export const ZOOM_MANUAL_MIN_SCALE = 1.1;
export const ZOOM_MAX_SCALE = 4.0;
export const ZOOM_DEFAULT_SCALE = 1.6;
export const ZOOM_SCALE_STEP = 0.2;
export const ZOOM_SCALE_PRESETS = [1.2, 1.4, 1.6, 2.0, 2.4];

export const ZOOM_TRANSITION_US = 350_000;
export const SPRING_DAMPING_RATIO = 0.85;
export const SPRING_NATURAL_FREQUENCY = 8.0;

export function formatTimecode(us: number): string {
  const safe = Math.max(0, Math.floor(us));
  const totalSec = Math.floor(safe / 1_000_000);
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  const tenths = Math.floor((safe % 1_000_000) / 100_000);
  return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}.${tenths}`;
}

export function formatDurationShort(us: number): string {
  const safe = Math.max(0, Math.floor(us));
  const totalSec = Math.floor(safe / 1_000_000);
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}

export function stepZoomScale(current: number, delta: number): number | null {
  const next = Math.round((current + delta) * 10) / 10;
  if (next < ZOOM_MANUAL_MIN_SCALE) {
    return null; // Signal removal (back to 1.0x)
  }
  return Math.min(ZOOM_MAX_SCALE, next);
}

export function evaluateSpringProgress(
  progress: number,
  dampingRatio = SPRING_DAMPING_RATIO,
  naturalFrequency = SPRING_NATURAL_FREQUENCY,
): number {
  if (progress <= 0) return 0;
  if (progress >= 1) return 1;
  const omega = Math.max(0.1, naturalFrequency);
  const zeta = Math.max(0.1, dampingRatio);
  const raw = (t: number): number => {
    if (Math.abs(zeta - 1) < 1e-6) {
      return 1 - (1 + omega * t) * Math.exp(-omega * t);
    }
    if (zeta < 1) {
      const s = Math.sqrt(1 - zeta * zeta);
      const damped = omega * s;
      const decay = Math.exp(-zeta * omega * t);
      return 1 - decay * (Math.cos(damped * t) + (zeta / s) * Math.sin(damped * t));
    }
    const root = Math.sqrt(zeta * zeta - 1);
    const r1 = -omega * (zeta - root);
    const r2 = -omega * (zeta + root);
    const c1 = r2 / (r2 - r1);
    const c2 = -r1 / (r2 - r1);
    return 1 - c1 * Math.exp(r1 * t) - c2 * Math.exp(r2 * t);
  };
  const endVal = raw(1);
  return Math.abs(endVal) <= 1e-9 ? progress : raw(progress) / endVal;
}

export function evaluateSpringZoom(
  atUs: number,
  zooms: Zoom[],
): { scale: number; x: number; y: number } {
  const resting = { scale: ZOOM_MIN_SCALE, x: 0.5, y: 0.5 };
  const zoom = zooms.find((z) => atUs >= z.sourceStartUs && atUs < z.sourceEndUs);
  if (!zoom) return resting;
  const total = Math.max(1, zoom.sourceEndUs - zoom.sourceStartUs);
  const eff = Math.min(ZOOM_TRANSITION_US, Math.floor(total / 2));
  if (eff <= 0) return { scale: zoom.scale, x: zoom.targetPoint.x, y: zoom.targetPoint.y };
  const into = atUs - zoom.sourceStartUs;
  const outOf = zoom.sourceEndUs - atUs;
  const linear = Math.max(0, Math.min(1, Math.min(into, outOf) / eff));
  const factor = evaluateSpringProgress(linear);
  return {
    scale: ZOOM_MIN_SCALE + (zoom.scale - ZOOM_MIN_SCALE) * factor,
    x: 0.5 + (zoom.targetPoint.x - 0.5) * factor,
    y: 0.5 + (zoom.targetPoint.y - 0.5) * factor,
  };
}

/** O(log N) binary search for the last sorted event with `tUs <= us`. */
export function findEventIndexAtOrBefore(events: MouseEventItem[], us: number): number {
  let lo = 0;
  let hi = events.length - 1;
  let ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (events[mid].tUs <= us) {
      ans = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return ans;
}

/** Advances playhead forward while automatically skipping any `cut` segments. */
export function advancePlayheadSkippingCuts(
  prevUs: number,
  dtUs: number,
  segments: Segment[],
  sourceDurationUs: number,
): { nextUs: number; ended: boolean } {
  if (sourceDurationUs <= 0) return { nextUs: 0, ended: true };
  let next = prevUs + Math.max(0, dtUs);
  for (let hop = 0; hop < segments.length + 2; hop++) {
    const cut = segments.find(
      (s) => s.status === "cut" && next >= s.sourceStartUs && next < s.sourceEndUs,
    );
    if (!cut) break;
    next = cut.sourceEndUs;
  }
  if (next >= sourceDurationUs) {
    const firstKeep = segments.find((s) => s.status === "keep" && s.sourceEndUs > s.sourceStartUs);
    return { nextUs: firstKeep ? firstKeep.sourceStartUs : 0, ended: true };
  }
  return { nextUs: next, ended: false };
}

/** Finds a safe `[startUs, endUs)` inside a `keep` segment for adding a zoom at the playhead. */
export function findKeepRangeForZoom(
  playheadUs: number,
  defaultDurUs: number,
  segments: Segment[],
  sourceDurationUs: number,
): { startUs: number; endUs: number } | null {
  if (sourceDurationUs <= 0) return null;
  const keeps = segments
    .filter((s) => s.status === "keep" && s.sourceEndUs > s.sourceStartUs)
    .sort((a, b) => a.sourceStartUs - b.sourceStartUs);
  if (keeps.length === 0) return null;
  const target =
    keeps.find((s) => playheadUs >= s.sourceStartUs && playheadUs < s.sourceEndUs) ??
    keeps.find((s) => s.sourceEndUs > playheadUs) ??
    keeps[keeps.length - 1];
  const keepDur = target.sourceEndUs - target.sourceStartUs;
  const effDur = Math.max(1, Math.min(Math.max(100_000, defaultDurUs), keepDur));
  const maxStart = target.sourceEndUs - effDur;
  const startUs = Math.max(target.sourceStartUs, Math.min(maxStart, playheadUs));
  return { startUs, endUs: Math.min(target.sourceEndUs, startUs + effDur) };
}

export function trackRoleLabel(type: string): string {
  switch (type) {
    case "mac_screen":
      return "桌面屏幕";
    case "ios_screen":
      return "手机 / 平板";
    case "camera":
      return "摄像头";
    case "microphone":
      return "麦克风";
    case "system_audio":
      return "系统音频";
    default:
      return type;
  }
}

export function isValidSchemaV1Project(raw: unknown): raw is { schemaVersion: 1; sourceDurationUs: number } {
  if (!raw || typeof raw !== "object") return false;
  const obj = raw as Record<string, unknown>;
  return (
    obj.schemaVersion === 1 &&
    typeof obj.sourceDurationUs === "number" &&
    Number.isInteger(obj.sourceDurationUs) &&
    obj.sourceDurationUs >= 0
  );
}
