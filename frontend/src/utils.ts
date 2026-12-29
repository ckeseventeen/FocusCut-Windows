export const ZOOM_MIN_SCALE = 1.0;
export const ZOOM_MANUAL_MIN_SCALE = 1.1;
export const ZOOM_MAX_SCALE = 4.0;
export const ZOOM_DEFAULT_SCALE = 1.6;
export const ZOOM_SCALE_STEP = 0.2;
export const ZOOM_SCALE_PRESETS = [1.2, 1.4, 1.6, 2.0, 2.4];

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
