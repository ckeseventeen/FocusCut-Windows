import { describe, expect, it } from "vitest";
import {
  formatDurationShort,
  formatTimecode,
  isValidSchemaV1Project,
  stepZoomScale,
  trackRoleLabel,
} from "../utils";

describe("FocusCut Windows frontend utilities", () => {
  it("formats microsecond timecodes accurately", () => {
    expect(formatTimecode(0)).toBe("00:00.0");
    expect(formatTimecode(12_500_000)).toBe("00:12.5");
    expect(formatTimecode(65_900_000)).toBe("01:05.9");
    expect(formatDurationShort(125_000_000)).toBe("02:05");
  });

  it("steps zoom down to 1.0x removal cleanly", () => {
    expect(stepZoomScale(1.6, -0.2)).toBe(1.4);
    expect(stepZoomScale(1.2, -0.2)).toBeNull();
    expect(stepZoomScale(1.1, -0.2)).toBeNull();
    expect(stepZoomScale(3.9, 0.2)).toBe(4.0);
  });

  it("labels mac_screen as Windows desktop screen while preserving schema key", () => {
    expect(trackRoleLabel("mac_screen")).toBe("桌面屏幕");
    expect(trackRoleLabel("ios_screen")).toBe("手机 / 平板");
  });

  it("validates schemaVersion = 1 project objects", () => {
    expect(isValidSchemaV1Project({ schemaVersion: 1, sourceDurationUs: 20_000_000 })).toBe(true);
    expect(isValidSchemaV1Project({ schemaVersion: 2, sourceDurationUs: 20_000_000 })).toBe(false);
    expect(isValidSchemaV1Project({ schemaVersion: 1, sourceDurationUs: 12.5 })).toBe(false);
  });
});
