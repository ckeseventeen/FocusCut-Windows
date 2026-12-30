import { describe, expect, it } from "vitest";
import {
  advancePlayheadSkippingCuts,
  evaluateSpringZoom,
  findEventIndexAtOrBefore,
  findKeepRangeForZoom,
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

  it("evaluates spring zoom smoothly across transition edges", () => {
    const zooms = [
      {
        id: "z1",
        sourceStartUs: 1_000_000,
        sourceEndUs: 3_000_000,
        targetPoint: { x: 0.2, y: 0.8 },
        scale: 2.0,
        easing: "spring" as const,
      },
    ];
    expect(evaluateSpringZoom(500_000, zooms).scale).toBe(1.0);
    const midIn = evaluateSpringZoom(1_150_000, zooms);
    expect(midIn.scale).toBeGreaterThan(1.0);
    expect(midIn.scale).toBeLessThan(2.2);
    const settled = evaluateSpringZoom(2_000_000, zooms);
    expect(settled.scale).toBeCloseTo(2.0, 5);
    expect(settled.x).toBeCloseTo(0.2, 5);
  });

  it("finds sorted mouse events via binary search", () => {
    const events = [
      { tUs: 100, type: "move" as const, x: 0.1, y: 0.1 },
      { tUs: 500, type: "left_down" as const, x: 0.2, y: 0.2 },
      { tUs: 900, type: "move" as const, x: 0.3, y: 0.3 },
    ];
    expect(findEventIndexAtOrBefore(events, 50)).toBe(-1);
    expect(findEventIndexAtOrBefore(events, 100)).toBe(0);
    expect(findEventIndexAtOrBefore(events, 750)).toBe(1);
    expect(findEventIndexAtOrBefore(events, 2000)).toBe(2);
  });

  it("skips cut segments during playback and clamps new zoom inside keep segment", () => {
    const segs = [
      { id: "s1", sourceStartUs: 0, sourceEndUs: 2_000_000, status: "keep" as const },
      { id: "s2", sourceStartUs: 2_000_000, sourceEndUs: 5_000_000, status: "cut" as const },
      { id: "s3", sourceStartUs: 5_000_000, sourceEndUs: 8_000_000, status: "keep" as const },
    ];
    expect(advancePlayheadSkippingCuts(1_900_000, 200_000, segs, 8_000_000)).toEqual({
      nextUs: 5_000_000,
      ended: false,
    });
    expect(advancePlayheadSkippingCuts(7_900_000, 200_000, segs, 8_000_000)).toEqual({
      nextUs: 0,
      ended: true,
    });
    const r = findKeepRangeForZoom(3_000_000, 1_500_000, segs, 8_000_000);
    expect(r).toEqual({ startUs: 5_000_000, endUs: 6_500_000 });
    const tail = findKeepRangeForZoom(8_000_000, 1_500_000, segs, 8_000_000);
    expect(tail).toEqual({ startUs: 6_500_000, endUs: 8_000_000 });
    expect(
      findKeepRangeForZoom(1_000_000, 1_500_000, [{ id: "c", sourceStartUs: 0, sourceEndUs: 5_000_000, status: "cut" }], 5_000_000),
    ).toBeNull();
  });
});
