import React, { useMemo } from "react";
import {
  type FrameMarker,
  type MarkerNote,
  type NoteFontFamily,
  MARKER_COLOR_HEX,
  hashUnit,
} from "../types";

interface FrameMarkerSvgProps {
  marker: FrameMarker;
}

type Vec2 = [number, number];

/**
 * Converts a sequence of control points into a C1-continuous Catmull-Rom -> Cubic Bezier SVG path.
 * Eliminates all polygonal kinks even at extreme magnification.
 */
function pointsToSmoothSvgPath(pts: Vec2[]): string {
  const n = pts.length;
  if (n < 2) return "";
  const segs: string[] = [`M${pts[0][0].toFixed(2)},${pts[0][1].toFixed(2)}`];
  for (let i = 0; i < n - 1; i++) {
    const p0 = pts[Math.max(0, i - 1)];
    const p1 = pts[i];
    const p2 = pts[i + 1];
    const p3 = pts[Math.min(n - 1, i + 2)];

    const cp1x = p1[0] + (p2[0] - p0[0]) / 6;
    const cp1y = p1[1] + (p2[1] - p0[1]) / 6;
    const cp2x = p2[0] - (p3[0] - p1[0]) / 6;
    const cp2y = p2[1] - (p3[1] - p1[1]) / 6;

    segs.push(
      `C${cp1x.toFixed(2)},${cp1y.toFixed(2)} ${cp2x.toFixed(2)},${cp2y.toFixed(2)} ${p2[0].toFixed(2)},${p2[1].toFixed(2)}`,
    );
  }
  return segs.join(" ");
}

/**
 * Generates an organic, hand-drawn grease-pencil circle using smooth low-frequency
 * wrist harmonics + natural start/end overshoot (no jagged per-vertex noise).
 */
function buildOrganicPickLoopPoints(
  cx: number,
  cy: number,
  rx: number,
  ry: number,
  seed: number,
  pass: number,
  uStart = 0,
  uEnd = 1,
): Vec2[] {
  const startAngle = -1.65 + (hashUnit(seed + 11) - 0.5) * 0.9;
  const totalSweep = Math.PI * 2 * (1.07 + hashUnit(seed + 23) * 0.08);
  const direction = hashUnit(seed + 37) > 0.18 ? 1 : -1;

  // Low-frequency wrist harmonics shared across passes with tiny wax-grain phase drift
  const passDrift = pass === 0 ? 0 : pass === 1 ? 0.012 : -0.008;
  const a2 = (0.022 + hashUnit(seed + 41) * 0.022) * (hashUnit(seed + 43) > 0.5 ? 1 : -1);
  const p2 = hashUnit(seed + 47) * Math.PI * 2 + passDrift * 2.2;
  const a3 = (0.014 + hashUnit(seed + 53) * 0.016) * (hashUnit(seed + 59) > 0.5 ? 1 : -1);
  const p3 = hashUnit(seed + 61) * Math.PI * 2 - passDrift * 1.8;
  const a4 = (0.006 + hashUnit(seed + 67) * 0.008) * (hashUnit(seed + 71) > 0.5 ? 1 : -1);
  const p4 = hashUnit(seed + 73) * Math.PI * 2;

  // Natural open-loop spiral drift so end flicks slightly outside/inside the entry stroke
  const radialDrift = (hashUnit(seed + 83) - 0.35) * 0.075;
  const offX = (hashUnit(seed + 97) - 0.5) * rx * 0.045 + (pass === 1 ? rx * 0.012 : 0);
  const offY = (hashUnit(seed + 103) - 0.5) * ry * 0.045 + (pass === 1 ? -ry * 0.01 : 0);
  const passRadiusScale = pass === 1 ? 1.008 : pass === 2 ? 0.996 : 1.0;

  const steps = 20;
  const pts: Vec2[] = [];
  for (let i = 0; i <= steps; i++) {
    const u = uStart + (uEnd - uStart) * (i / steps);
    const theta = startAngle + direction * u * totalSweep;

    // Smooth entry/exit wrist flick tapering gently at the very start & tail
    const tailLift = u > 0.88 ? Math.pow((u - 0.88) / 0.12, 2) * 0.035 : 0;
    const rMod =
      passRadiusScale *
      (1 +
        a2 * Math.cos(2 * theta + p2) +
        a3 * Math.cos(3 * theta + p3) +
        a4 * Math.cos(4 * theta + p4) +
        (u - 0.5) * radialDrift +
        tailLift);

    pts.push([cx + offX + Math.cos(theta) * rx * rMod, cy + offY + Math.sin(theta) * ry * rMod]);
  }
  return pts;
}

/**
 * Generates an organic hand-drawn diagonal brush stroke with natural wrist-arc bowing
 * and subtle S-curve inflection (zero jagged polygonal corners).
 */
function buildOrganicCrossStrokePoints(
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  seed: number,
  lineIdx: number,
  pass: number,
  tStart = 0,
  tEnd = 1,
): Vec2[] {
  const s = seed + lineIdx * 211;
  const dx = x1 - x0;
  const dy = y1 - y0;
  const len = Math.hypot(dx, dy) || 1;
  // Unit normal perpendicular to stroke direction
  const nx = -dy / len;
  const ny = dx / len;
  const ux = dx / len;
  const uy = dy / len;

  // Natural asymmetric endpoints per stroke
  const startShiftU = (hashUnit(s + 13) - 0.5) * len * 0.06;
  const endShiftU = (hashUnit(s + 19) - 0.5) * len * 0.06;
  const startShiftN = (hashUnit(s + 29) - 0.5) * len * 0.045;
  const endShiftN = (hashUnit(s + 31) - 0.5) * len * 0.045;

  const sx = x0 + ux * startShiftU + nx * startShiftN;
  const sy = y0 + uy * startShiftU + ny * startShiftN;
  const ex = x1 + ux * endShiftU + nx * endShiftN;
  const ey = y1 + uy * endShiftU + ny * endShiftN;

  // Smooth wrist-arc bowing + gentle S-curve harmonic
  const bowSign = lineIdx === 0 ? (hashUnit(s + 41) > 0.25 ? -1 : 1) : hashUnit(s + 43) > 0.25 ? 1 : -1;
  const bowAmp = len * (0.032 + hashUnit(s + 47) * 0.036) * bowSign;
  const sCurveAmp = len * (0.008 + hashUnit(s + 53) * 0.014) * (hashUnit(s + 59) > 0.5 ? 1 : -1);
  const passNormOff = pass === 1 ? len * 0.009 * (lineIdx === 0 ? 1 : -1) : pass === 2 ? -len * 0.004 : 0;

  const steps = 10;
  const pts: Vec2[] = [];
  for (let i = 0; i <= steps; i++) {
    const t = tStart + (tEnd - tStart) * (i / steps);
    const arc = Math.sin(Math.PI * t) * bowAmp;
    const sWave = Math.sin(Math.PI * 2 * t) * sCurveAmp;
    // Slight natural wrist follow-through curve near tail
    const flick = t > 0.8 ? Math.pow((t - 0.8) / 0.2, 2) * bowAmp * 0.22 : 0;
    const offsetN = arc + sWave + flick + passNormOff;

    pts.push([sx + (ex - sx) * t + nx * offsetN, sy + (ey - sy) * t + ny * offsetN]);
  }
  return pts;
}

/**
 * Hand-drawn grease-pencil cut markers (`○ PICK`, `✕ REJECT`) rendered as smooth C1 cubic Bezier wax strokes.
 */
export const FrameMarkerSvg: React.FC<FrameMarkerSvgProps> = ({ marker }) => {
  const paths = useMemo(() => {
    if (marker.kind === "none") return null;
    const seed = marker.seed || 42;

    if (marker.kind === "pick") {
      return {
        primary: pointsToSmoothSvgPath(buildOrganicPickLoopPoints(50, 50, 45.2, 45.2, seed, 0, 0, 1)),
        secondary: pointsToSmoothSvgPath(
          buildOrganicPickLoopPoints(50, 50, 45.2, 45.2, seed, 1, 0.04, 0.94),
        ),
        pressure: pointsToSmoothSvgPath(
          buildOrganicPickLoopPoints(50, 50, 45.2, 45.2, seed, 2, 0.08, 0.64),
        ),
      };
    }

    // Reject X: two smooth wrist-arc strokes with natural wax texture & mid-stroke pressure
    return {
      primary: `${pointsToSmoothSvgPath(
        buildOrganicCrossStrokePoints(14, 15, 86, 85, seed, 0, 0, 0, 1),
      )} ${pointsToSmoothSvgPath(
        buildOrganicCrossStrokePoints(85, 14, 15, 86, seed, 1, 0, 0, 1),
      )}`,
      secondary: `${pointsToSmoothSvgPath(
        buildOrganicCrossStrokePoints(14, 15, 86, 85, seed, 0, 1, 0.04, 0.94),
      )} ${pointsToSmoothSvgPath(
        buildOrganicCrossStrokePoints(85, 14, 15, 86, seed, 1, 1, 0.04, 0.94),
      )}`,
      pressure: `${pointsToSmoothSvgPath(
        buildOrganicCrossStrokePoints(14, 15, 86, 85, seed, 0, 2, 0.1, 0.72),
      )} ${pointsToSmoothSvgPath(
        buildOrganicCrossStrokePoints(85, 14, 15, 86, seed, 1, 2, 0.1, 0.72),
      )}`,
    };
  }, [marker]);

  if (!paths) return null;
  const stroke = MARKER_COLOR_HEX[marker.color];

  return (
    <svg className="marker-svg-overlay" viewBox="0 0 100 100" preserveAspectRatio="none">
      <g opacity={0.89}>
        <path
          d={paths.primary}
          fill="none"
          stroke={stroke}
          strokeWidth={3.5}
          strokeLinecap="round"
          strokeLinejoin="round"
          opacity={0.92}
        />
        <path
          d={paths.pressure}
          fill="none"
          stroke={stroke}
          strokeWidth={4.6}
          strokeLinecap="round"
          strokeLinejoin="round"
          opacity={0.24}
        />
        <path
          d={paths.secondary}
          fill="none"
          stroke={stroke}
          strokeWidth={1.85}
          strokeLinecap="round"
          strokeLinejoin="round"
          opacity={0.38}
        />
      </g>
    </svg>
  );
};

interface HandwrittenNoteProps {
  note: MarkerNote;
  selected: boolean;
  onSelect: (id: string) => void;
  onDragStart: (e: React.PointerEvent, note: MarkerNote) => void;
  styleOverride?: React.CSSProperties;
}

/**
 * Contact-sheet annotation note supporting handwriting (`hand`), monospace (`mono`), and sans (`sans`) styles.
 */
export const HandwrittenNote: React.FC<HandwrittenNoteProps> = ({
  note,
  selected,
  onSelect,
  onDragStart,
  styleOverride,
}) => {
  const color = MARKER_COLOR_HEX[note.color];
  const fontMode: NoteFontFamily = note.font_family ?? "hand";

  const typographyStyle: React.CSSProperties =
    fontMode === "mono"
      ? {
          fontFamily: "var(--font-mono)",
          fontWeight: 600,
          letterSpacing: "0.04em",
          transform: `translate(-4%, -50%) rotate(${note.tilt_deg}deg)`,
        }
      : fontMode === "sans"
        ? {
            fontFamily: "var(--font-ui)",
            fontWeight: 600,
            transform: `translate(-4%, -50%) rotate(${note.tilt_deg}deg)`,
          }
        : {
            fontFamily: "var(--font-hand)",
            fontWeight: 700,
            transform: `translate(-4%, -50%) rotate(${note.tilt_deg}deg) skewX(-4deg)`,
          };

  const basePosition: React.CSSProperties = {
    left: `${note.x * 100}%`,
    top: `${note.y * 100}%`,
    ...styleOverride,
  };

  return (
    <div
      className={`hand-note-item hand-note-${fontMode} ${selected ? "selected" : ""}`}
      style={{
        ...basePosition,
        color,
        opacity: 0.9,
        fontSize: `${note.font_size}px`,
        textShadow: `0 0 1px ${color}88`,
        ...typographyStyle,
      }}
      onClick={(e) => {
        e.stopPropagation();
        onSelect(note.id);
      }}
      onPointerDown={(e) => {
        e.stopPropagation();
        onSelect(note.id);
        onDragStart(e, note);
      }}
      title="Drag to move note · Click to edit in MARK inspector"
    >
      {fontMode === "hand"
        ? Array.from(note.text).map((ch, idx) => {
            const yOff = (hashUnit(note.seed + idx * 97) - 0.5) * 2.4;
            const rot = (hashUnit(note.seed + idx * 43) - 0.5) * 1.8;
            return (
              <span
                key={idx}
                className="hand-note-char"
                style={{
                  transform: `translateY(${yOff.toFixed(2)}px) rotate(${rot.toFixed(2)}deg)`,
                }}
              >
                {ch === " " ? "\u00A0" : ch}
              </span>
            );
          })
        : note.text}
    </div>
  );
};
