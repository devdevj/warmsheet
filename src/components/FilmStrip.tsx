import React, { useMemo, useRef, useState } from "react";
import { GripVertical, Link2Off } from "lucide-react";
import { toAssetUrl } from "../api";
import {
  FORMAT_META,
  MARKER_COLOR_HEX,
  MARKER_COLOR_HEX_LIGHT_SURFACE,
  type ColorPatchStyle,
  type ComputedCutMarking,
  type FilmFormat,
  type FilmStockPreset,
  type FrameCrop,
  type FrameItem,
  type SheetSurface,
  type StripRenderMode,
  type ToolMode,
  deterministicSeedFromString,
  hash32,
  hashUnit,
} from "../types";
import { FrameMarkerSvg } from "./GreasePencilOverlay";

// Authentic ISO 1007 / KS-1870 35mm (135) physical film dimensions in mm (matches exporter.rs 1:1)
const MM135_FRAME_W = 36.0;
const MM135_FRAME_H = 24.0;
const MM135_FRAME_GAP = 2.0;
const MM135_PITCH = 38.0;
const MM135_XPAN_FRAME_W = 65.0;
const MM135_XPAN_FRAME_GAP = 1.5;
const MM135_XPAN_PITCH = 66.5; // 14 * 4.75mm — exact 14 sprockets per XPan frame
const MM135_REBATE_H = 5.5;
const MM135_STRIP_H = 35.0;
const MM135_PERF_W = 1.98; // horizontal width along film travel (leaves 2.77mm web between holes)
const MM135_PERF_H = 2.8; // vertical height (slim ~1:1.41 vertical rectangle matching KS-1870)
const MM135_PERF_PITCH = 4.75; // 38.0 / 8 = 8 perfs (regular 135), 66.5 / 14 = 14 perfs (XPan)
const MM135_TOP_OUTER_H = 2.0; // y: 0.00 ~ 2.00mm (clean top markings only — no color patches)
const MM135_TOP_PERF_Y = MM135_TOP_OUTER_H; // y: 2.00 ~ 4.80mm (crisp 0.70mm inner rim before gate at 5.50mm)
const MM135_BOT_PERF_Y = MM135_STRIP_H - MM135_TOP_OUTER_H - MM135_PERF_H; // y: 30.20 ~ 33.00mm (crisp 0.70mm inner rim after gate at 29.50mm)
const MM135_BOT_OUTER_Y = MM135_STRIP_H - MM135_TOP_OUTER_H; // y: 33.00 ~ 35.00mm (bottom 5-slot layout)
const MM135_TOP_TEXT_Y = 1.46;
const MM135_BOT_TEXT_Y = MM135_BOT_OUTER_Y + 1.48; // 34.48mm
const MM135_TEXT_SIZE = 1.28;

// Authentic ISO 732 120 medium format slim physical dimensions in mm (matches exporter.rs 1:1)
const MM120_FRAME_H = 56.0;
const MM120_REBATE_H = 2.75; // top 2.75mm + 56.0mm frame + bottom 2.75mm = 61.5mm (~4.47% rebate)
const MM120_STRIP_H = MM120_FRAME_H + MM120_REBATE_H * 2; // 61.5mm
const MM120_FRAME_GAP = 3.8;
const MM120_SIDE_PAD = 2.6;
const MM120_TEXT_SIZE = 1.35; // ~rebateH * 0.49
const MM120_TOP_TEXT_Y = 1.88; // centered cleanly in 0.00..2.75mm
const MM120_BOT_TEXT_Y = 60.58; // centered cleanly in 58.75..61.50mm (mid 60.125mm)
const MM120_BOT_MID_Y = 60.1;

interface FilmStripProps {
  rowIndex: number;
  startSlotIndex: number;
  alignRight?: boolean;
  isVerticalStrips?: boolean;
  maxCols: number;
  rowCols: number;
  format: FilmFormat;
  preset: FilmStockPreset;
  frames: (FrameItem | undefined)[];
  cutMarkings?: ComputedCutMarking[];
  leaderBurnRatio?: number;
  tailBurnRatio?: number;
  tailBurnCol?: number;
  burnFeather?: number;
  burnHalation?: number;
  selectedFrameId: string | null;
  toolMode: ToolMode;
  loupeActive: boolean;
  analogFeel: boolean;
  showBlankRebateNumbers: boolean;
  surface: SheetSurface;
  stripRenderMode: StripRenderMode;
  magnified: boolean;
  onSelectFrame: (
    frame: FrameItem,
    gateRect: { left: number; top: number; width: number; height: number },
  ) => void;
  onFrameToolClick: (
    frame: FrameItem,
    relX: number,
    relY: number,
    clientX: number,
    clientY: number,
    gateRect: { left: number; top: number; width: number; height: number },
  ) => void;
  onUpdateFrameCrop: (frameId: string, crop: FrameCrop) => void;
  onReorderFrames: (sourceIndex: number, targetIndex: number) => void;
  onRelinkFrameClick: (frameId: string) => void;
  onFrameContextMenu?: (
    frame: FrameItem,
    clientX: number,
    clientY: number,
  ) => void;
}

const TAU = Math.PI * 2;

function clamp01(v: number): number {
  return v < 0 ? 0 : v > 1 ? 1 : v;
}

function burnWaveMm(yn: number, seed: number): number {
  return (
    0.36 * Math.sin(yn * TAU * 1.7 + seed) +
    0.22 * Math.sin(yn * TAU * 3.9 + seed * 1.7) +
    0.12 * Math.cos(yn * TAU * 7.3 + seed * 0.5)
  );
}

function evalBurnStrengthMm(
  xMm: number,
  yMm: number,
  stripW: number,
  stripH: number,
  frameW: number,
  sidePad: number,
  pitch: number,
  frameGap: number,
  rowCols: number,
  leaderRatio: number,
  tailRatio: number,
  tailCol: number | undefined,
  feather: number,
): number {
  const fwMm = Math.max(1.4, feather * frameW);
  const invSpan = 1 / (fwMm * 1.3);
  const halfSpan = fwMm * 0.65;
  const yn = yMm / Math.max(1e-4, stripH);

  let tL = 0;
  if (leaderRatio > 0.001) {
    const baseX = sidePad + leaderRatio * frameW;
    const u = clamp01((xMm - (baseX + burnWaveMm(yn, 1.37) - halfSpan)) * invSpan);
    tL = 1 - u * u * (3 - 2 * u);
  }

  let tR = 0;
  if (tailRatio > 0.001 && tailCol != null && tailCol >= 0 && tailCol < rowCols) {
    const fxLast = sidePad + tailCol * pitch;
    const maxTailX =
      tailCol === rowCols - 1 ? stripW : fxLast + frameW + frameGap * 0.5;
    if (xMm <= maxTailX) {
      const baseX = fxLast + (1 - tailRatio) * frameW;
      const u = clamp01((baseX + burnWaveMm(yn, 4.19) + halfSpan - xMm) * invSpan);
      tR = 1 - u * u * (3 - 2 * u);
    }
  }

  return tL > tR ? tL : tR;
}

function buildBh1866Path(x: number, y: number, w: number, h: number): string {
  const inset = w * 0.22;
  const bulge = w * 0.08;
  return [
    `M ${(x + inset).toFixed(3)} ${y.toFixed(3)}`,
    `L ${(x + w - inset).toFixed(3)} ${y.toFixed(3)}`,
    `C ${(x + w + bulge).toFixed(3)} ${(y + h * 0.22).toFixed(3)}, ${(x + w + bulge).toFixed(3)} ${(y + h * 0.78).toFixed(3)}, ${(x + w - inset).toFixed(3)} ${(y + h).toFixed(3)}`,
    `L ${(x + inset).toFixed(3)} ${(y + h).toFixed(3)}`,
    `C ${(x - bulge).toFixed(3)} ${(y + h * 0.78).toFixed(3)}, ${(x - bulge).toFixed(3)} ${(y + h * 0.22).toFixed(3)}, ${(x + inset).toFixed(3)} ${y.toFixed(3)}`,
    "Z",
  ].join(" ");
}

function estimateTextWidthMm(text: string, fontSize: number, spacingRatio: number): number {
  if (!text) return 0;
  const charW = fontSize * 0.62;
  const extra = Math.max(0, text.length - 1) * fontSize * spacingRatio;
  return text.length * charW + extra;
}

function estimateMarkingLabelWidthMm(text: string, fontSize: number, spacingRatio: number): number {
  if (!text) return 0;
  const chars = Array.from(text);
  let width = 0;
  for (const ch of chars) {
    const cp = ch.codePointAt(0) ?? 0;
    if (ch === " ") {
      width += fontSize * 0.34;
    } else if (
      (cp >= 0x1100 && cp <= 0x11ff) ||
      (cp >= 0x3000 && cp <= 0x9fff) ||
      (cp >= 0xac00 && cp <= 0xd7af) ||
      (cp >= 0xf900 && cp <= 0xfaff)
    ) {
      width += fontSize * 0.94;
    } else {
      width += fontSize * 0.58;
    }
  }
  return width + Math.max(0, chars.length - 1) * fontSize * spacingRatio;
}

function hexToRgba(hex: string, alpha: number): string {
  const clean = hex.trim().replace(/^#/, "");
  if (clean.length === 6) {
    const r = parseInt(clean.slice(0, 2), 16);
    const g = parseInt(clean.slice(2, 4), 16);
    const b = parseInt(clean.slice(4, 6), 16);
    if (!Number.isNaN(r) && !Number.isNaN(g) && !Number.isNaN(b)) {
      return `rgba(${r}, ${g}, ${b}, ${alpha.toFixed(3)})`;
    }
  }
  return hex;
}

/**
 * Deterministic hand-drawn organic grease-pencil vertical split polyline matching exporter.rs 1:1.
 */
function buildSplitVerticalPath(
  splitX: number,
  yTop: number,
  yBot: number,
  seed: number,
  u: number,
  dxOffset = 0,
  seedOffset = 0,
): string {
  const steps = 12;
  const pts: string[] = [];
  for (let step = 0; step <= steps; step++) {
    const t = step / steps;
    const y = yTop + (yBot - yTop) * t;
    const jitterX = (hashUnit(seed + seedOffset + step * 53) - 0.5) * 0.36 * u;
    const x = splitX + dxOffset + jitterX;
    pts.push(`${step === 0 ? "M" : "L"} ${x.toFixed(3)} ${y.toFixed(3)}`);
  }
  return pts.join(" ");
}

/**
 * Renders Option B handwritten marking text (Kalam Regular + subtle per-char baseline jitter,
 * with crisp monospace `·` and `→` symbols matching `exporter.rs` 1:1).
 */
function renderHandMarkingTspans(text: string, seed: number, u: number): React.ReactNode {
  const chars = Array.from(text);
  let prevOff = 0;
  return chars.map((ch, idx) => {
    const isSym = ch === "·" || ch === "→" || ch === "↑";
    const targetOff = (hashUnit(seed + idx * 97) - 0.5) * 0.2 * u;
    const dy = targetOff - prevOff;
    prevOff = targetOff;
    return (
      <tspan
        key={idx}
        dy={Math.abs(dy) > 0.001 ? dy.toFixed(3) : undefined}
        style={
          isSym
            ? { fontFamily: "var(--font-mono)", fontSize: "0.84em", fontWeight: 500 }
            : undefined
        }
      >
        {ch}
      </tspan>
    );
  });
}

/**
 * Short hand-drawn horizontal elbow (`↱`) in the top outer gutter of a split marker.
 */
function buildSplitElbowPath(
  startX: number,
  yTop: number,
  dir: 1 | -1,
  seed: number,
  u: number,
): string {
  const midX = startX + dir * 1.5 * u;
  const midY = yTop + (hashUnit(seed + 701) - 0.5) * 0.28 * u;
  const endX = startX + dir * 3.0 * u;
  const endY = yTop + (hashUnit(seed + 733) - 0.5) * 0.32 * u;
  return `M ${startX.toFixed(3)} ${yTop.toFixed(3)} Q ${midX.toFixed(3)} ${midY.toFixed(3)} ${endX.toFixed(3)} ${endY.toFixed(3)}`;
}

/**
 * Organic vertical single-cut exception tick descending from the top outer gutter
 * cleanly into the upper sprocket hole (35mm) or top slim rebate (120) without touching photo gates.
 */
function buildSingleCutTickPath(
  cx: number,
  y1: number,
  y2: number,
  seed: number,
  u: number,
  dxOffset = 0,
  seedOffset = 0,
): { d: string; tipX: number } {
  const steps = 7;
  const pts: string[] = [];
  let tipX = cx + dxOffset;
  for (let step = 0; step <= steps; step++) {
    const t = step / steps;
    const y = y1 + (y2 - y1) * t;
    const jitterX = (hashUnit(seed + seedOffset + step * 37) - 0.5) * 0.26 * u;
    const x = cx + dxOffset + jitterX;
    if (step === steps) tipX = x;
    pts.push(`${step === 0 ? "M" : "L"} ${x.toFixed(3)} ${y.toFixed(3)}`);
  }
  return { d: pts.join(" "), tipX };
}

/**
 * Organic hand-drawn downward V arrowhead (`∨`) at the lower tip of a single-cut tick.
 */
function buildTickArrowheadPath(
  tipX: number,
  tipY: number,
  seed: number,
  wingDx: number,
  wingDy: number,
  dxOffset = 0,
): string {
  const lx = tipX - wingDx + dxOffset + (hashUnit(seed + 409) - 0.5) * wingDx * 0.14;
  const ly = tipY - wingDy + (hashUnit(seed + 419) - 0.5) * wingDy * 0.12;
  const rx = tipX + wingDx + dxOffset + (hashUnit(seed + 431) - 0.5) * wingDx * 0.14;
  const ry = tipY - wingDy + (hashUnit(seed + 439) - 0.5) * wingDy * 0.12;
  const tx = tipX + dxOffset;
  const c1x = (lx + tx) * 0.5 + wingDx * 0.05;
  const c1y = (ly + tipY) * 0.5 + wingDy * 0.06;
  const c2x = (rx + tx) * 0.5 - wingDx * 0.05;
  const c2y = (ry + tipY) * 0.5 + wingDy * 0.06;
  return `M ${lx.toFixed(3)} ${ly.toFixed(3)} Q ${c1x.toFixed(3)} ${c1y.toFixed(3)} ${tx.toFixed(3)} ${tipY.toFixed(3)} Q ${c2x.toFixed(3)} ${c2y.toFixed(3)} ${rx.toFixed(3)} ${ry.toFixed(3)}`;
}

/**
 * Deterministic hand-drawn organic grease-pencil horizontal split polyline for vertical 120 strips.
 */
function buildSplitHorizontalPath(
  xLeft: number,
  xRight: number,
  splitY: number,
  seed: number,
  u: number,
  dyOffset = 0,
  seedOffset = 0,
): { d: string; startY: number } {
  const steps = 12;
  const pts: string[] = [];
  let startY = splitY + dyOffset;
  for (let step = 0; step <= steps; step++) {
    const t = step / steps;
    const x = xLeft + (xRight - xLeft) * t;
    const jitterY = (hashUnit(seed + seedOffset + step * 53) - 0.5) * 0.34 * u;
    const y = splitY + dyOffset + jitterY;
    if (step === 0) startY = y;
    pts.push(`${step === 0 ? "M" : "L"} ${x.toFixed(3)} ${y.toFixed(3)}`);
  }
  return { d: pts.join(" "), startY };
}

/**
 * Short organic upward hook on the left end of a vertical strip's horizontal split line,
 * pointing toward newer cuts above (CCW bottom-to-top progression).
 */
function buildSplitUpwardHookPath(
  xLeft: number,
  startY: number,
  seed: number,
  u: number,
): string {
  const midY = startY - 1.3;
  const midX = xLeft + (hashUnit(seed + 701) - 0.5) * 0.24 * u;
  const endY = startY - 2.6;
  const endX = xLeft + (hashUnit(seed + 733) - 0.5) * 0.28 * u;
  return `M ${xLeft.toFixed(3)} ${startY.toFixed(3)} Q ${midX.toFixed(3)} ${midY.toFixed(3)} ${endX.toFixed(3)} ${endY.toFixed(3)}`;
}

/**
 * Organic horizontal single-cut exception pointer arrow entering the left rebate
 * of a vertical 120 strip without crossing into the 56mm photo gate.
 */
function buildHorizontalTickPath(
  x1: number,
  x2: number,
  cy: number,
  seed: number,
  u: number,
  dyOffset = 0,
  seedOffset = 0,
): { d: string; tipY: number } {
  const steps = 7;
  const pts: string[] = [];
  let tipY = cy + dyOffset;
  for (let step = 0; step <= steps; step++) {
    const t = step / steps;
    const x = x1 + (x2 - x1) * t;
    const jitterY = (hashUnit(seed + seedOffset + step * 37) - 0.5) * 0.22 * u;
    const y = cy + dyOffset + jitterY;
    if (step === steps) tipY = y;
    pts.push(`${step === 0 ? "M" : "L"} ${x.toFixed(3)} ${y.toFixed(3)}`);
  }
  return { d: pts.join(" "), tipY };
}

/**
 * Organic hand-drawn rightward V arrowhead (`>`) at the tip of a vertical strip single-cut tick.
 */
function buildHorizontalTickArrowheadPath(
  tipX: number,
  tipY: number,
  seed: number,
  wingDx: number,
  wingDy: number,
  dyOffset = 0,
): string {
  const ux = tipX - wingDx + (hashUnit(seed + 409) - 0.5) * wingDx * 0.14;
  const uy = tipY - wingDy + dyOffset + (hashUnit(seed + 419) - 0.5) * wingDy * 0.12;
  const lx = tipX - wingDx + (hashUnit(seed + 431) - 0.5) * wingDx * 0.14;
  const ly = tipY + wingDy + dyOffset + (hashUnit(seed + 439) - 0.5) * wingDy * 0.12;
  const ty = tipY + dyOffset;
  const c1x = (ux + tipX) * 0.5 + wingDx * 0.06;
  const c1y = (uy + ty) * 0.5 + wingDy * 0.05;
  const c2x = (lx + tipX) * 0.5 + wingDx * 0.06;
  const c2y = (ly + ty) * 0.5 - wingDy * 0.05;
  return `M ${ux.toFixed(3)} ${uy.toFixed(3)} Q ${c1x.toFixed(3)} ${c1y.toFixed(3)} ${tipX.toFixed(3)} ${ty.toFixed(3)} Q ${c2x.toFixed(3)} ${c2y.toFixed(3)} ${lx.toFixed(3)} ${ly.toFixed(3)}`;
}

/**
 * Authentic unified comb-block ISO 1007 DX film edge barcode spanning y: 33.24..34.74mm.
 * Features M-shape 2-notch anchor blocks at start/end and rhythmic full/half comb teeth
 * linked occasionally by subtle top spine connectors.
 */
function computeDx135CombBlocks(
  x0: number,
  x1: number,
  seed: number,
): Array<{ x: number; y: number; w: number; h: number }> {
  const span = x1 - x0;
  if (span < 1.8) return [];

  const topY = 33.24;
  const fullH = 1.5;
  const headH = 0.52;
  const halfH = 0.72;
  const rects: Array<{ x: number; y: number; w: number; h: number }> = [];

  const pushAnchorM = (ax: number) => {
    // Top bridge bar
    rects.push({ x: ax, y: topY, w: 1.65, h: headH });
    // 3 vertical legs leaving 2 notches at bottom
    rects.push({ x: ax, y: topY, w: 0.35, h: fullH });
    rects.push({ x: ax + 0.65, y: topY, w: 0.35, h: fullH });
    rects.push({ x: ax + 1.3, y: topY, w: 0.35, h: fullH });
  };

  // Start M-shape 2-notch anchor block (x0 .. x0 + 1.65)
  pushAnchorM(x0);

  const hasEndAnchor = span >= 4.2;
  const innerStart = x0 + 1.65 + 0.38;
  const innerEnd = hasEndAnchor ? x1 - 1.65 - 0.36 : x1;

  // Middle rhythmic comb teeth
  const fullWidths = [0.36, 0.56, 0.82];
  const halfWidths = [0.34, 0.52];
  const gaps = [0.26, 0.36, 0.48];
  let cx = innerStart;
  let prevEnd: number | null = null;
  let idx = 0;

  while (cx + 0.34 <= innerEnd && idx < 128) {
    const bits = hash32((seed + idx * 73) | 0);
    const isFull = (bits & 1) === 1;
    const bw = isFull
      ? fullWidths[(bits >>> 1) % 3]
      : halfWidths[(bits >>> 1) & 1];
    const bh = isFull ? fullH : halfH;
    const gap = gaps[(bits >>> 3) % 3];

    if (cx + bw <= innerEnd) {
      if (prevEnd !== null && ((bits >>> 5) & 3) === 0) {
        const connW = cx - prevEnd;
        if (connW > 0.01) {
          rects.push({ x: prevEnd, y: topY, w: connW, h: 0.36 });
        }
      }
      rects.push({ x: cx, y: topY, w: bw, h: bh });
      prevEnd = cx + bw;
      cx += bw + gap;
    } else {
      break;
    }
    idx++;
  }

  // End M-shape 2-notch anchor block (x1 - 1.65 .. x1)
  if (hasEndAnchor) {
    pushAnchorM(x1 - 1.65);
  }

  return rects;
}

/**
 * Distinct uniform-height fine cinema USS-128 Keykode barcode.
 */
function computeKeykodeUss128Bars(
  x: number,
  width: number,
  seed: number,
): Array<{ x: number; w: number }> {
  if (width <= 2.0) return [];
  const bars: Array<{ x: number; w: number }> = [];
  const m = 0.19;
  const xEnd = x + width;
  let cx = x;

  // Start guard
  const startPattern: Array<[number, number]> = [
    [2 * m, 1 * m],
    [1 * m, 1 * m],
    [2 * m, 1.5 * m],
  ];
  for (const [bw, gap] of startPattern) {
    if (cx + bw > xEnd) break;
    bars.push({ x: cx, w: bw });
    cx += bw + gap;
  }

  // Deterministic fine body modules
  let i = 0;
  while (cx + 2 * m < xEnd - 6.5 * m && i < 128) {
    const bits = hash32((seed + i * 97) | 0);
    const barMult = (bits % 3) + 1; // 1x, 2x, 3x
    const gapMult = ((bits >>> 3) % 3) + 1;
    const bw = barMult * m;
    if (cx + bw <= xEnd - 6.0 * m) {
      bars.push({ x: cx, w: bw });
    }
    cx += bw + gapMult * m;
    i++;
  }

  // Stop guard
  const stopStart = Math.max(cx, xEnd - 5.5 * m);
  let sx = stopStart;
  const stopPattern: Array<[number, number]> = [
    [2 * m, 1 * m],
    [1 * m, 1 * m],
    [2 * m, 0],
  ];
  for (const [bw, gap] of stopPattern) {
    const clampedW = Math.min(bw, xEnd - sx);
    if (clampedW > 0.05) {
      bars.push({ x: sx, w: clampedW });
      sx += bw + gap;
    }
  }

  return bars;
}

function renderForwardTriangle(
  x: number,
  cy: number,
  w = 0.76,
  h = 0.76,
  opacity?: number,
): React.ReactNode {
  const halfH = h * 0.5;
  return (
    <polygon
      points={`${x.toFixed(3)},${(cy - halfH).toFixed(3)} ${(x + w).toFixed(3)},${cy.toFixed(3)} ${x.toFixed(3)},${(cy + halfH).toFixed(3)}`}
      fillOpacity={opacity}
    />
  );
}

/**
 * Hollow outline pen-nib arrow for E-6 slide half-frame indicators (Slot 3: x0..x0+2.30, cy=34.00).
 */
function renderSlideNibArrow(
  x0: number,
  color: string,
  opacity: number,
): React.ReactNode {
  const xBody = x0 + 1.25;
  const xTip = x0 + 2.3;
  const d = `M ${x0.toFixed(3)} 33.58 L ${xBody.toFixed(3)} 33.58 L ${xTip.toFixed(3)} 34.00 L ${xBody.toFixed(3)} 34.42 L ${x0.toFixed(3)} 34.42 Z`;
  return (
    <path
      d={d}
      fill="none"
      stroke={color}
      strokeWidth={0.16}
      strokeLinejoin="miter"
      strokeOpacity={opacity}
    />
  );
}

/**
 * Manufacturer color calibration patch in 135 Bottom Outer Margin Slot 5 (fx+32.6..fx+35.6, cy=34.00).
 * Rendered outside the monochrome glow filter so authentic chroma stays crisp.
 */
function renderColorPatch(
  style: ColorPatchStyle,
  fx: number,
  useContactPrint: boolean,
  isSlide: boolean,
): React.ReactNode {
  if (style === "none") return null;

  if (style === "kodak_rgb_dots") {
    const colors = useContactPrint
      ? ["#8C7C72", "#7B857D", "#78808C"]
      : ["#D94A38", "#4CAF62", "#4B8BE0"];
    const opacity = useContactPrint ? 0.66 : isSlide ? 0.82 : 0.86;
    const r = 0.36;
    const pitch = 1.04;
    const startX = fx + 32.7; // spans 32.70..35.50mm
    return (
      <g fillOpacity={opacity}>
        {colors.map((fill, i) => (
          <circle key={i} cx={startX + r + i * pitch} cy={34.0} r={r} fill={fill} />
        ))}
      </g>
    );
  }

  if (style === "fuji_color_blocks") {
    const colors = useContactPrint
      ? ["#758486", "#8A7A83", "#8C8877", "#79867D"]
      : ["#32B8C6", "#D45598", "#E0C341", "#48B86A"];
    const opacity = useContactPrint ? 0.66 : isSlide ? 0.82 : 0.86;
    const bw = 0.58;
    const bh = 0.8;
    const gap = 0.18;
    const startX = fx + 32.67; // spans 32.67..35.53mm
    return (
      <g fillOpacity={opacity}>
        {colors.map((fill, i) => (
          <rect
            key={i}
            x={startX + i * (bw + gap)}
            y={33.6}
            width={bw}
            height={bh}
            rx={0.07}
            ry={0.07}
            fill={fill}
          />
        ))}
      </g>
    );
  }

  // cinema_control_bars: 5 thin calibration bars (R / G / B / Amber / Cyan)
  const colors = useContactPrint
    ? ["#8C7C72", "#7B857D", "#78808C", "#8E8473", "#758486"]
    : ["#D94A38", "#4CAF62", "#4B8BE0", "#E5A83B", "#32B8C6"];
  const opacity = useContactPrint ? 0.64 : isSlide ? 0.82 : 0.84;
  const bw = 0.44;
  const bh = 0.96;
  const gap = 0.16;
  const startX = fx + 32.68; // spans 32.68..35.52mm
  return (
    <g fillOpacity={opacity}>
      {colors.map((fill, i) => (
        <rect
          key={i}
          x={startX + i * (bw + gap)}
          y={33.52}
          width={bw}
          height={bh}
          rx={0.05}
          ry={0.05}
          fill={fill}
        />
      ))}
    </g>
  );
}

/**
 * Exact 1:1 cover-fit + zoom + clamped pan calculation matching Rust `exporter::compute_crop_rect`.
 */
function computeFrameImageStyle(
  frame: FrameItem,
  gateAspect: number,
  naturalAspect?: number,
): {
  widthPct: number;
  heightPct: number;
  transform: string;
  maxShiftGateX: number;
  maxShiftGateY: number;
} {
  const srcAspect =
    naturalAspect && naturalAspect > 0
      ? naturalAspect
      : frame.width > 0 && frame.height > 0
        ? frame.width / frame.height
        : gateAspect;
  const coverRatioX = Math.max(1, srcAspect / gateAspect);
  const coverRatioY = Math.max(1, gateAspect / srcAspect);
  const z = Math.min(2.0, Math.max(1.0, frame.crop.zoom));

  const maxShiftGateX = (coverRatioX * z - 1) * 0.5;
  const maxShiftGateY = (coverRatioY * z - 1) * 0.5;

  const normDx = Math.max(-0.5, Math.min(0.5, frame.crop.dx)) * 2.0;
  const normDy = Math.max(-0.5, Math.min(0.5, frame.crop.dy)) * 2.0;

  const txPct = coverRatioX > 0 ? ((normDx * maxShiftGateX) / coverRatioX) * 100 : 0;
  const tyPct = coverRatioY > 0 ? ((normDy * maxShiftGateY) / coverRatioY) * 100 : 0;

  return {
    widthPct: coverRatioX * 100,
    heightPct: coverRatioY * 100,
    transform: `translate(${(-50 + txPct).toFixed(4)}%, ${(-50 + tyPct).toFixed(4)}%) scale(${z.toFixed(4)})`,
    maxShiftGateX,
    maxShiftGateY,
  };
}

export const FilmStrip: React.FC<FilmStripProps> = ({
  rowIndex,
  startSlotIndex,
  alignRight = false,
  isVerticalStrips,
  maxCols,
  rowCols,
  format,
  preset,
  frames,
  cutMarkings,
  leaderBurnRatio = 0,
  tailBurnRatio = 0,
  tailBurnCol,
  burnFeather = 0.09,
  burnHalation = 0.6,
  selectedFrameId,
  toolMode,
  loupeActive,
  analogFeel,
  showBlankRebateNumbers,
  surface,
  stripRenderMode,
  magnified,
  onSelectFrame,
  onFrameToolClick,
  onUpdateFrameCrop,
  onReorderFrames,
  onRelinkFrameClick,
  onFrameContextMenu,
}) => {
  const fmtMeta = FORMAT_META[format];
  const is120 = fmtMeta.is120;
  const isVertical = isVerticalStrips ?? Boolean(fmtMeta.isVerticalStrip);
  const isXpan = format === "135_xpan";
  const isSlide = preset.category === "color_positive";
  const isLightSurface = isSlide || surface === "matte_paper";
  const useContactPrint = !isSlide && stripRenderMode === "contact_print";

  const [dragOverIdx, setDragOverIdx] = useState<number | null>(null);
  const [naturalAspects, setNaturalAspects] = useState<Record<string, number>>({});
  const panStateRef = useRef<{
    frameId: string;
    startX: number;
    startY: number;
    origDx: number;
    origDy: number;
    zoom: number;
    rectW: number;
    rectH: number;
    maxShiftGateX: number;
    maxShiftGateY: number;
    moved: boolean;
  } | null>(null);

  const isTruncated = rowCols < maxCols;

  // Strip physical coordinate space in exact mm for 135 (ISO 1007 / XPan) and 120 (horizontal & vertical ISO 732)
  const geom = useMemo(() => {
    if (!is120) {
      const frameW = isXpan ? MM135_XPAN_FRAME_W : MM135_FRAME_W;
      const frameGap = isXpan ? MM135_XPAN_FRAME_GAP : MM135_FRAME_GAP;
      const pitch = isXpan ? MM135_XPAN_PITCH : MM135_PITCH;
      const fullStripW = maxCols * pitch;
      const stripW = rowCols * pitch;
      const stripH = MM135_STRIP_H;
      return {
        isVertical: false,
        fullStripW,
        fullStripH: stripH,
        stripW,
        stripH,
        rebateH: MM135_REBATE_H,
        rebateW: 0,
        frameW,
        frameH: MM135_FRAME_H,
        frameGap,
        sidePad: frameGap * 0.5,
        pitch,
        textSize: MM135_TEXT_SIZE,
        topTextY: MM135_TOP_TEXT_Y,
        botTextY: MM135_BOT_TEXT_Y,
      };
    }
    if (isVertical) {
      const stripW = MM120_STRIP_H; // 61.5mm across vertical strip
      const rebateW = MM120_REBATE_H; // 2.75mm left & right rebates
      const frameW = MM120_FRAME_H; // 56.0mm upright landscape frame width
      const frameH = MM120_FRAME_H / fmtMeta.aspect; // 22.0mm for 56:22 P27 CCW
      const frameGap = MM120_FRAME_GAP; // 3.8mm vertical gap between stacked cuts
      const sidePad = MM120_SIDE_PAD; // 2.6mm top & bottom strip end padding
      const pitch = frameH + frameGap; // 25.8mm along vertical strip travel
      const stripH = sidePad * 2 + rowCols * frameH + Math.max(0, rowCols - 1) * frameGap;
      const fullStripH = sidePad * 2 + maxCols * frameH + Math.max(0, maxCols - 1) * frameGap;
      return {
        isVertical: true,
        fullStripW: stripW,
        fullStripH,
        stripW,
        stripH,
        rebateH: 0,
        rebateW,
        frameW,
        frameH,
        frameGap,
        sidePad,
        pitch,
        textSize: MM120_TEXT_SIZE,
        topTextY: MM120_TOP_TEXT_Y,
        botTextY: MM120_BOT_TEXT_Y,
      };
    }
    const frameH = MM120_FRAME_H;
    const frameW = MM120_FRAME_H * fmtMeta.aspect;
    const rebateH = MM120_REBATE_H;
    const stripH = MM120_STRIP_H;
    const frameGap = MM120_FRAME_GAP;
    const sidePad = MM120_SIDE_PAD;
    const stripW = sidePad * 2 + rowCols * frameW + Math.max(0, rowCols - 1) * frameGap;
    const fullStripW =
      maxCols === 1
        ? Math.max(stripW, 173.2)
        : sidePad * 2 + maxCols * frameW + Math.max(0, maxCols - 1) * frameGap;
    return {
      isVertical: false,
      fullStripW,
      fullStripH: stripH,
      stripW,
      stripH,
      rebateH,
      rebateW: 0,
      frameW,
      frameH,
      frameGap,
      sidePad,
      pitch: frameW + frameGap,
      textSize: MM120_TEXT_SIZE,
      topTextY: MM120_TOP_TEXT_Y,
      botTextY: MM120_BOT_TEXT_Y,
    };
  }, [fmtMeta.aspect, is120, isVertical, isXpan, maxCols, rowCols]);

  // Deterministic subtle analog strip tilt (0.10°..0.28°) matching exporter.rs
  const stripTiltDeg = useMemo(() => {
    if (!analogFeel) return 0;
    const mag = 0.1 + hashUnit(1009 + rowIndex * 37) * 0.18;
    return rowIndex % 2 === 0 ? mag : -mag;
  }, [analogFeel, rowIndex]);

  // Palette matching Rust exporter 1:1
  const palette = useMemo(() => {
    const cutoutColor = isSlide
      ? "#F4F2EC"
      : surface === "matte_paper"
        ? "#ECE8DE"
        : "#09090B";

    const perfRimColor = isSlide
      ? "rgba(0, 0, 0, 0.22)"
      : "rgba(255, 255, 255, 0.14)";

    if (isSlide) {
      return {
        baseColor: "#08080A",
        baseOpacity: 1,
        textColor: preset.text_color,
        glowColor: preset.glow_color,
        glowStrength: preset.glow_strength,
        textOpacity: 0.92,
        barcodeOpacity: 0.78,
        cutoutColor,
        perfRimColor,
        topEdge: "rgba(255, 255, 255, 0.08)",
        botEdge: "rgba(255, 255, 255, 0.05)",
      };
    }

    if (useContactPrint) {
      const isColorNeg = preset.category === "color_negative";
      return {
        baseColor: "#111114",
        baseOpacity: 1,
        textColor: isColorNeg ? "#BAB0A2" : "#B8BCC4",
        glowColor: isColorNeg ? "#CCBA9E" : "#D4D8E0",
        glowStrength: isColorNeg ? 0.24 : 0.2,
        textOpacity: 0.78,
        barcodeOpacity: 0.58,
        cutoutColor,
        perfRimColor,
        topEdge: "rgba(255, 255, 255, 0.10)",
        botEdge: "rgba(255, 255, 255, 0.06)",
      };
    }

    return {
      baseColor: preset.base_color,
      baseOpacity: preset.base_clear_pet ? 0.9 : 1,
      textColor: preset.text_color,
      glowColor: preset.glow_color,
      glowStrength: preset.glow_strength,
      textOpacity: 0.91,
      barcodeOpacity: 0.75,
      cutoutColor,
      perfRimColor,
      topEdge: "rgba(255, 255, 255, 0.08)",
      botEdge: "rgba(0, 0, 0, 0.5)",
    };
  }, [isSlide, preset, surface, useContactPrint]);

  const showMarkings = !preset.blank_rebate || showBlankRebateNumbers;
  const effectiveLabel = (
    preset.blank_rebate ? preset.fallback_label ?? "" : preset.rebate_label
  ).toUpperCase();
  const effectiveSecondaryCode = preset.secondary_code.toUpperCase();
  const effectiveKeykodePrefix = preset.keykode_prefix?.toUpperCase() ?? null;
  const colorPatchStyle: ColorPatchStyle = preset.color_patch_style ?? "none";
  const presetSeedBase = useMemo(
    () => deterministicSeedFromString(preset.id),
    [preset.id],
  );

  // Sprocket coordinates for 135 (exact 8 perfs/frame for regular 135, 14 perfs/frame for XPan)
  const sprockets = useMemo(() => {
    if (is120) return [];
    const total = rowCols * (isXpan ? 14 : 8);
    const list: Array<{ x: number; idx: number }> = [];
    for (let i = 0; i < total; i++) {
      const cx = (i + 0.5) * MM135_PERF_PITCH;
      list.push({ x: cx - MM135_PERF_W * 0.5, idx: i });
    }
    return list;
  }, [is120, isXpan, rowCols]);

  const rebateTypography = useMemo(() => {
    switch (preset.font_style) {
      case "fuji_slim_sans":
        return {
          fontFamily: "var(--font-ui)",
          fontWeight: 500,
          letterSpacing: "0.14em",
          spacingRatio: 0.14,
        };
      case "ilford_bold_sans":
        return {
          fontFamily: "var(--font-ui)",
          fontWeight: 800,
          letterSpacing: "0.06em",
          spacingRatio: 0.06,
        };
      case "cinema_keykode":
        return {
          fontFamily: "var(--font-mono)",
          fontWeight: 600,
          letterSpacing: "0.05em",
          spacingRatio: 0.05,
        };
      case "clean_mono":
        return {
          fontFamily: "var(--font-mono)",
          fontWeight: 500,
          letterSpacing: "0.08em",
          spacingRatio: 0.08,
        };
      case "kodak_gothic":
      default:
        return {
          fontFamily: "var(--font-ui)",
          fontWeight: 700,
          letterSpacing: "0.09em",
          spacingRatio: 0.09,
        };
    }
  }, [preset.font_style]);

  const rebateFontFamily = rebateTypography.fontFamily;
  const rebateFontWeight = rebateTypography.fontWeight;
  const rebateLetterSpacing = rebateTypography.letterSpacing;
  const frameIndexFontWeight = preset.bold_frame_indices ? 800 : rebateFontWeight;

  // Use CSS drop-shadow instead of an SVG <filter><feGaussianBlur> because macOS WKWebView
  // drops bottom-edge <rect>/<line>/<polygon>/<text> inside objectBoundingBox/userSpace SVG filters.
  const rebateGlowCss = useMemo(() => {
    if (palette.glowStrength <= 0.05) return undefined;
    const blurPx = (palette.glowStrength * (is120 ? 1.85 : 1.45)).toFixed(2);
    const alpha = Math.min(0.65, palette.glowStrength * 0.78);
    return `drop-shadow(0 0 ${blurPx}px ${hexToRgba(palette.glowColor, alpha)})`;
  }, [is120, palette.glowColor, palette.glowStrength]);

  const grainFilterId = `ws-strip-grain-${rowIndex}`;

  const stripWidthPct = (geom.stripW / Math.max(1, geom.fullStripW)) * 100;

  const effLeaderBurn = Math.max(0, Math.min(0.85, leaderBurnRatio));
  const validTailCol =
    tailBurnCol != null && tailBurnCol >= 0 && tailBurnCol < rowCols
      ? tailBurnCol
      : undefined;
  const effTailBurn =
    validTailCol !== undefined ? Math.max(0, Math.min(0.85, tailBurnRatio)) : 0;
  const effBurnFeather = Math.max(0.02, Math.min(0.35, burnFeather));
  const effBurnHalation = Math.max(0, Math.min(1, burnHalation));
  const hasOpticalBurn = effLeaderBurn > 0.001 || effTailBurn > 0.001;

  // Optical Contact Print Leader / Tail Burn Bleed overlay PNG (matches Rust exporter.rs 1:1)
  const burnOverlayUrl = useMemo(() => {
    if (!hasOpticalBurn || typeof document === "undefined") return null;

    const w = Math.max(1, Math.round(geom.stripW * 2.2));
    const h = Math.max(1, Math.round(geom.stripH * 2.2));
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d");
    if (!ctx) return null;

    const imgData = ctx.createImageData(w, h);
    const data = imgData.data;

    const isMatteNeg = surface === "matte_paper" && !isSlide;
    const outerR = isMatteNeg ? 231 : 245;
    const outerG = isMatteNeg ? 228 : 242;
    const outerB = isMatteNeg ? 223 : 237;
    const innerR = 253;
    const innerG = 251;
    const innerB = 248;

    const mmToPxX = w / geom.stripW;
    const mmToPxY = h / geom.stripH;

    if (geom.isVertical) {
      const rebateW = geom.rebateW * mmToPxX;
      const frameW = geom.frameW * mmToPxX;
      const frameH = geom.frameH * mmToPxY;
      const sidePad = geom.sidePad * mmToPxY;
      const pitch = geom.pitch * mmToPxY;
      const fw = Math.max(1.4 * mmToPxY, effBurnFeather * frameH);
      const invSpan = 1 / (fw * 1.3);
      const halfSpan = fw * 0.65;

      // Leader burn: bleeds upward from bottom edge (y = h) across Cut #1 (col = 0)
      const leaderBaseY = h - (sidePad + effLeaderBurn * frameH);
      // Tail burn: bleeds downward from top edge of validTailCol across the last cut
      const fyTopLast =
        validTailCol !== undefined ? h - sidePad - frameH - validTailCol * pitch : 0;
      const tailBaseY = fyTopLast + effTailBurn * frameH;
      const minTailY =
        validTailCol === undefined
          ? h + 1
          : validTailCol === rowCols - 1
            ? 0
            : fyTopLast - geom.frameGap * 0.5 * mmToPxY;

      const rightGateEnd = rebateW + frameW;
      const leftRebateSpan = Math.max(1, rebateW);
      const rightRebateSpan = Math.max(1, w - rightGateEnd);

      const colTargetR = new Float32Array(w);
      const colTargetG = new Float32Array(w);
      const colTargetB = new Float32Array(w);
      const colLeaderEdge = new Float32Array(w);
      const colTailEdge = new Float32Array(w);

      for (let x = 0; x < w; x++) {
        const xn = x / w;
        let dOut: number;
        if (x < rebateW) {
          dOut = clamp01((rebateW - x) / leftRebateSpan);
        } else if (x >= rightGateEnd) {
          dOut = clamp01((x - rightGateEnd) / rightRebateSpan);
        } else {
          dOut = 0.35;
        }
        const dCurve = Math.pow(dOut, 0.85);
        colTargetR[x] = innerR + (outerR - innerR) * dCurve;
        colTargetG[x] = innerG + (outerG - innerG) * dCurve;
        colTargetB[x] = innerB + (outerB - innerB) * dCurve;

        colLeaderEdge[x] =
          effLeaderBurn > 0.001
            ? leaderBaseY + burnWaveMm(xn, 1.37) * mmToPxY + halfSpan
            : 1e9;
        colTailEdge[x] =
          effTailBurn > 0.001
            ? tailBaseY + burnWaveMm(xn, 4.19) * mmToPxY - halfSpan
            : -1e9;
      }

      for (let y = 0; y < h; y++) {
        const rowOff = y * w * 4;
        const allowTail = effTailBurn > 0.001 && y >= minTailY;
        for (let x = 0; x < w; x++) {
          let tL = 0;
          if (effLeaderBurn > 0.001) {
            const uL = clamp01((colLeaderEdge[x] - y) * invSpan);
            tL = 1 - uL * uL * (3 - 2 * uL);
          }
          let tR = 0;
          if (allowTail) {
            const uR = clamp01((y - colTailEdge[x]) * invSpan);
            tR = 1 - uR * uR * (3 - 2 * uR);
          }
          const t = tL > tR ? tL : tR;
          if (t <= 0.0005) continue;

          const edgeGate = t >= 0.15 ? 1 : t / 0.15;
          const dt = (t - 0.45) / 0.24;
          const hal = Math.exp(-(dt * dt)) * effBurnHalation * edgeGate;
          const blendAlpha = Math.min(0.96, Math.max(0, t * 0.96));
          const outAlpha = Math.min(0.96, Math.max(blendAlpha, hal * 0.55));
          const halDiv = Math.max(0.35, outAlpha);

          const r = Math.min(255, Math.max(0, Math.round(colTargetR[x] + (34 * hal) / halDiv)));
          const g = Math.min(255, Math.max(0, Math.round(colTargetG[x] - (18 * hal) / halDiv)));
          const b = Math.min(255, Math.max(0, Math.round(colTargetB[x] - (42 * hal) / halDiv)));
          const a = Math.min(255, Math.max(0, Math.round(outAlpha * 255)));

          const p = rowOff + x * 4;
          data[p] = r;
          data[p + 1] = g;
          data[p + 2] = b;
          data[p + 3] = a;
        }
      }

      ctx.putImageData(imgData, 0, 0);
      return canvas.toDataURL("image/png");
    }

    const mmToPx = mmToPxX;
    const frameW = geom.frameW * mmToPx;
    const rebateH = geom.rebateH * mmToPxY;
    const frameH = geom.frameH * mmToPxY;
    const sidePad = geom.sidePad * mmToPx;
    const pitch = geom.pitch * mmToPx;
    const fw = Math.max(1.4 * mmToPx, effBurnFeather * frameW);
    const invSpan = 1 / (fw * 1.3);
    const halfSpan = fw * 0.65;

    const leaderBaseX = sidePad + effLeaderBurn * frameW;
    const fxLast = validTailCol !== undefined ? sidePad + validTailCol * pitch : 0;
    const tailBaseX = fxLast + (1 - effTailBurn) * frameW;
    const maxTailX =
      validTailCol === undefined
        ? -1
        : validTailCol === rowCols - 1
          ? w
          : fxLast + frameW + geom.frameGap * 0.5 * mmToPx;

    const botGateEnd = rebateH + frameH;
    const botRebateSpan = Math.max(1, h - botGateEnd);
    const topRebateSpan = Math.max(1, rebateH);

    for (let y = 0; y < h; y++) {
      const yn = y / h;
      let dOut: number;
      if (y < rebateH) {
        dOut = clamp01((rebateH - y) / topRebateSpan);
      } else if (y >= botGateEnd) {
        dOut = clamp01((y - botGateEnd) / botRebateSpan);
      } else {
        dOut = 0.35;
      }
      const dCurve = Math.pow(dOut, 0.85);
      const targetR = innerR + (outerR - innerR) * dCurve;
      const targetG = innerG + (outerG - innerG) * dCurve;
      const targetB = innerB + (outerB - innerB) * dCurve;

      const leaderEdge =
        effLeaderBurn > 0.001
          ? leaderBaseX + burnWaveMm(yn, 1.37) * mmToPx - halfSpan
          : -1e9;
      const tailEdge =
        effTailBurn > 0.001
          ? tailBaseX + burnWaveMm(yn, 4.19) * mmToPx + halfSpan
          : 1e9;

      const rowOff = y * w * 4;
      for (let x = 0; x < w; x++) {
        let tL = 0;
        if (effLeaderBurn > 0.001) {
          const uL = clamp01((x - leaderEdge) * invSpan);
          tL = 1 - uL * uL * (3 - 2 * uL);
        }
        let tR = 0;
        if (effTailBurn > 0.001 && x <= maxTailX) {
          const uR = clamp01((tailEdge - x) * invSpan);
          tR = 1 - uR * uR * (3 - 2 * uR);
        }
        const t = tL > tR ? tL : tR;
        if (t <= 0.0005) continue;

        const edgeGate = t >= 0.15 ? 1 : t / 0.15;
        const dt = (t - 0.45) / 0.24;
        const hal = Math.exp(-(dt * dt)) * effBurnHalation * edgeGate;
        const blendAlpha = Math.min(0.96, Math.max(0, t * 0.96));
        const outAlpha = Math.min(0.96, Math.max(blendAlpha, hal * 0.55));
        const halDiv = Math.max(0.35, outAlpha);

        const r = Math.min(255, Math.max(0, Math.round(targetR + (34 * hal) / halDiv)));
        const g = Math.min(255, Math.max(0, Math.round(targetG - (18 * hal) / halDiv)));
        const b = Math.min(255, Math.max(0, Math.round(targetB - (42 * hal) / halDiv)));
        const a = Math.min(255, Math.max(0, Math.round(outAlpha * 255)));

        const p = rowOff + x * 4;
        data[p] = r;
        data[p + 1] = g;
        data[p + 2] = b;
        data[p + 3] = a;
      }
    }

    ctx.putImageData(imgData, 0, 0);
    return canvas.toDataURL("image/png");
  }, [
    effBurnFeather,
    effBurnHalation,
    effLeaderBurn,
    effTailBurn,
    geom.frameGap,
    geom.frameH,
    geom.frameW,
    geom.isVertical,
    geom.pitch,
    geom.rebateH,
    geom.rebateW,
    geom.sidePad,
    geom.stripH,
    geom.stripW,
    hasOpticalBurn,
    isSlide,
    rowCols,
    surface,
    validTailCol,
  ]);

  // Match ComputedCutMarkings belonging to frames in this row (resilient to row-sliced or full-roll arrays)
  const rowCutMarkings = useMemo(() => {
    if (!cutMarkings || cutMarkings.length === 0) return [];
    const byFrameId = new Map<string, ComputedCutMarking>();
    for (const m of cutMarkings) {
      if (!byFrameId.has(m.frameId)) {
        byFrameId.set(m.frameId, m);
      }
    }
    const matched: Array<{ col: number; marking: ComputedCutMarking }> = [];
    for (let col = 0; col < rowCols; col++) {
      const frame = frames[col];
      if (!frame) continue;
      const m = byFrameId.get(frame.id);
      if (m) {
        matched.push({ col, marking: m });
      }
    }
    return matched;
  }, [cutMarkings, frames, rowCols]);

  // Normalized scale factor (`u = 1.0` for 135 35mm, `u ≈ 1.757` for horizontal 120, `u = 1.15` for vertical 120)
  const splitUnit = geom.isVertical ? 1.15 : geom.stripH / 35.0;
  const isCentered = magnified || maxCols === 1;
  const sheetOffsetX = isCentered
    ? (geom.fullStripW - geom.stripW) * 0.5
    : alignRight
      ? geom.fullStripW - geom.stripW
      : 0;
  const maxSheetRightMm = geom.fullStripW * 1.012;
  const labelOutlineColor = isSlide
    ? "#F4F2EC"
    : surface === "matte_paper"
      ? "#ECE8DE"
      : "#09090B";

  // Shared 120 ISO 732 slim top/bottom rebates (wrapped in `translate(0 stripH) rotate(-90)` for vertical strips)
  const alongFrame120 = geom.isVertical ? geom.frameH : geom.frameW;
  const render120RebateMarkings = () => (
    <>
      <g
        fill={palette.textColor}
        fillOpacity={palette.textOpacity}
        style={{
          fontFamily: rebateFontFamily,
          fontWeight: rebateFontWeight,
          letterSpacing: rebateLetterSpacing,
          filter: rebateGlowCss,
        }}
      >
        {Array.from({ length: rowCols }, (_, col) => {
          const frameIdx = startSlotIndex + col;
          const fx = geom.sidePad + col * geom.pitch;

          // Narrow 120 panoramic frames (e.g. P27 22×56mm or P27 CCW 56×22mm, alongFrame < 34mm):
          // span top rebate markings across 2-cut pairs so film name & batch number never collide.
          if (alongFrame120 < 34.0) {
            if (col % 2 !== 0) return null;
            const pairIdx = Math.floor(frameIdx / 2);
            const batchNum = String(41 + pairIdx);

            if (col + 1 < rowCols) {
              const spanW = alongFrame120 * 2 + geom.frameGap;
              const batchRightX = fx + spanW - 2.2;
              const batchW = estimateTextWidthMm(
                batchNum,
                1.18,
                rebateTypography.spacingRatio,
              );
              const labelX = fx + alongFrame120 * 0.14;
              const maxLabelW = Math.max(8.0, batchRightX - batchW - 3.0 - labelX);

              let topLabel = effectiveLabel;
              if (
                topLabel &&
                pairIdx % 2 === 1 &&
                effectiveSecondaryCode &&
                !topLabel.includes(effectiveSecondaryCode)
              ) {
                const candidate = `${topLabel}  ${effectiveSecondaryCode}`;
                const candidateW = estimateTextWidthMm(
                  candidate,
                  MM120_TEXT_SIZE,
                  rebateTypography.spacingRatio,
                );
                if (candidateW <= maxLabelW) {
                  topLabel = candidate;
                }
              }

              const estLabelW = estimateTextWidthMm(
                topLabel,
                MM120_TEXT_SIZE,
                rebateTypography.spacingRatio,
              );
              const labelFontSize =
                estLabelW > maxLabelW && estLabelW > 0
                  ? Math.max(0.95, MM120_TEXT_SIZE * (maxLabelW / estLabelW))
                  : MM120_TEXT_SIZE;

              return (
                <g key={`top120-${col}`}>
                  {topLabel && (
                    <text
                      x={labelX}
                      y={MM120_TOP_TEXT_Y}
                      fontSize={labelFontSize}
                      textAnchor="start"
                    >
                      {topLabel}
                    </text>
                  )}
                  <text
                    x={batchRightX}
                    y={MM120_TOP_TEXT_Y}
                    fontSize={1.18}
                    fillOpacity={palette.textOpacity * 0.78}
                    textAnchor="end"
                  >
                    {batchNum}
                  </text>
                </g>
              );
            }

            // Odd trailing single cut (col === rowCols - 1 && col % 2 === 0)
            if (rowCols === 1) {
              const labelX = fx + alongFrame120 * 0.10;
              const maxLabelW = Math.max(6.0, alongFrame120 * 0.80);
              const estLabelW = estimateTextWidthMm(
                effectiveLabel,
                MM120_TEXT_SIZE,
                rebateTypography.spacingRatio,
              );
              const labelFontSize =
                estLabelW > maxLabelW && estLabelW > 0
                  ? Math.max(0.85, MM120_TEXT_SIZE * (maxLabelW / estLabelW))
                  : MM120_TEXT_SIZE;
              return (
                <g key={`top120-${col}`}>
                  {effectiveLabel && (
                    <text
                      x={labelX}
                      y={MM120_TOP_TEXT_Y}
                      fontSize={labelFontSize}
                      textAnchor="start"
                    >
                      {effectiveLabel}
                    </text>
                  )}
                </g>
              );
            }

            const batchRightX = fx + alongFrame120 - 2.2;
            return (
              <g key={`top120-${col}`}>
                <text
                  x={batchRightX}
                  y={MM120_TOP_TEXT_Y}
                  fontSize={1.18}
                  fillOpacity={palette.textOpacity * 0.78}
                  textAnchor="end"
                >
                  {batchNum}
                </text>
              </g>
            );
          }

          const batchNum = String(41 + frameIdx);
          const batchRightX = fx + alongFrame120 - 2.2;
          const batchW = estimateTextWidthMm(
            batchNum,
            1.18,
            rebateTypography.spacingRatio,
          );
          const labelX = fx + alongFrame120 * 0.14;
          const maxLabelW = Math.max(8.0, batchRightX - batchW - 3.0 - labelX);

          let topLabel = effectiveLabel;
          if (
            topLabel &&
            frameIdx % 2 === 1 &&
            effectiveSecondaryCode &&
            !topLabel.includes(effectiveSecondaryCode)
          ) {
            const candidate = `${topLabel}  ${effectiveSecondaryCode}`;
            const candidateW = estimateTextWidthMm(
              candidate,
              MM120_TEXT_SIZE,
              rebateTypography.spacingRatio,
            );
            if (candidateW <= maxLabelW) {
              topLabel = candidate;
            }
          }

          const estLabelW = estimateTextWidthMm(
            topLabel,
            MM120_TEXT_SIZE,
            rebateTypography.spacingRatio,
          );
          const labelFontSize =
            estLabelW > maxLabelW && estLabelW > 0
              ? Math.max(0.95, MM120_TEXT_SIZE * (maxLabelW / estLabelW))
              : MM120_TEXT_SIZE;

          return (
            <g key={`top120-${col}`}>
              {topLabel && (
                <text
                  x={labelX}
                  y={MM120_TOP_TEXT_Y}
                  fontSize={labelFontSize}
                  textAnchor="start"
                >
                  {topLabel}
                </text>
              )}
              <text
                x={batchRightX}
                y={MM120_TOP_TEXT_Y}
                fontSize={1.18}
                fillOpacity={palette.textOpacity * 0.78}
                textAnchor="end"
              >
                {batchNum}
              </text>
            </g>
          );
        })}
      </g>

      <g
        fill={palette.textColor}
        fillOpacity={palette.textOpacity}
        style={{
          fontFamily: rebateFontFamily,
          fontWeight: frameIndexFontWeight,
          letterSpacing: rebateLetterSpacing,
          filter: rebateGlowCss,
        }}
      >
        {Array.from({ length: rowCols }, (_, col) => {
          const globalIdx = startSlotIndex + col;
          const frame = frames[col];
          const frameNum = frame?.frame_number || String(globalIdx + 1);
          const fx = geom.sidePad + col * geom.pitch;
          const cx = fx + alongFrame120 * 0.5;
          const numW = estimateTextWidthMm(
            frameNum,
            MM120_TEXT_SIZE,
            rebateTypography.spacingRatio,
          );
          const triW = 0.92;
          const triH = 0.74;
          const gap = 0.68;
          const totalW = triW + gap + numW;
          const gx = cx - totalW * 0.5;
          const gapCx = fx + alongFrame120 + MM120_FRAME_GAP * 0.5;

          return (
            <g key={`bot120-${col}`}>
              {/* Centered ▸ + frame number under frame (becomes ▴ + # reading bottom→top on vertical strips) */}
              {renderForwardTriangle(gx, MM120_BOT_MID_Y, triW, triH)}
              <text
                x={gx + 1.6}
                y={MM120_BOT_TEXT_Y}
                fontSize={MM120_TEXT_SIZE}
                textAnchor="start"
              >
                {frameNum}
              </text>

              {/* Inter-frame boundary registration mark (tiny ▸ centered in gap) */}
              {col < rowCols - 1 &&
                renderForwardTriangle(
                  gapCx - 0.31,
                  MM120_BOT_MID_Y,
                  0.62,
                  0.5,
                  palette.textOpacity * 0.68,
                )}
            </g>
          );
        })}
      </g>
    </>
  );

  // Shared camera frame gate renderer (upright screen coordinates for both horizontal & vertical strips)
  const verticalInnerH = geom.isVertical ? Math.max(1e-3, geom.stripH - geom.sidePad * 2) : 1;
  const renderGateSlot = (col: number) => {
    const globalIdx = startSlotIndex + col;
    const frame = frames[col];
    const microShift =
      analogFeel && col > 0
        ? (hashUnit(8800 + rowIndex * 41 + col * 13) - 0.5) * 1.8
        : 0;

    const gatePositionStyle: React.CSSProperties = geom.isVertical
      ? {
          height: `${(geom.frameH / verticalInnerH) * 100}%`,
          transform: microShift !== 0 ? `translateY(${microShift.toFixed(2)}px)` : undefined,
        }
      : {
          left: `${((geom.sidePad + col * (geom.frameW + geom.frameGap)) / geom.stripW) * 100}%`,
          width: `${(geom.frameW / geom.stripW) * 100}%`,
          transform: microShift !== 0 ? `translateX(${microShift.toFixed(2)}px)` : undefined,
        };

    const verticalGateClass = geom.isVertical ? "vertical-gate" : "";

    if (!frame) {
      return (
        <div
          key={col}
          className={`frame-gate ${verticalGateClass} empty-slot ${dragOverIdx === globalIdx ? "drag-over" : ""}`}
          style={gatePositionStyle}
          onDragOver={(e) => {
            e.preventDefault();
            setDragOverIdx(globalIdx);
          }}
          onDragLeave={(e) => {
            if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
              setDragOverIdx((curr) => (curr === globalIdx ? null : curr));
            }
          }}
          onDrop={(e) => {
            e.preventDefault();
            setDragOverIdx(null);
            const srcRaw = e.dataTransfer.getData("application/x-warmsheet-frame-index");
            if (srcRaw !== "") {
              onReorderFrames(Number(srcRaw), globalIdx);
            }
          }}
        >
          <div className="frame-img-viewport empty-slot-inner">
            <span className="empty-slot-num">{String(globalIdx + 1).padStart(2, "0")}</span>
          </div>
        </div>
      );
    }

    const isSelected = selectedFrameId === frame.id;
    const previewUrl = toAssetUrl(
      frame.cached_preview_path ?? frame.cached_source_path ?? frame.source_abs_path,
    );
    const naturalAspectKey = previewUrl ? `${frame.id}:${previewUrl}` : "";
    const imgLayout = computeFrameImageStyle(
      frame,
      fmtMeta.aspect,
      naturalAspectKey ? naturalAspects[naturalAspectKey] : undefined,
    );

    return (
      <div
        key={frame.id}
        data-frame-id={frame.id}
        className={`frame-gate ${verticalGateClass} ${isSelected ? "selected" : ""} ${dragOverIdx === globalIdx ? "drag-over" : ""}`}
        style={{
          ...gatePositionStyle,
          cursor: loupeActive
            ? "none"
            : toolMode === "note"
              ? "crosshair"
              : toolMode === "crop"
                ? isSelected
                  ? "grab"
                  : "pointer"
                : "pointer",
        }}
        onDragOver={(e) => {
          e.preventDefault();
          setDragOverIdx(globalIdx);
        }}
        onDragLeave={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
            setDragOverIdx((curr) => (curr === globalIdx ? null : curr));
          }
        }}
        onDrop={(e) => {
          e.preventDefault();
          setDragOverIdx(null);
          const srcRaw = e.dataTransfer.getData("application/x-warmsheet-frame-index");
          if (srcRaw !== "") {
            onReorderFrames(Number(srcRaw), globalIdx);
          }
        }}
        onWheel={(e) => {
          // Only zoom frame on wheel when CROP tool is explicitly active (allows free scroll in SELECT mode)
          if (loupeActive || toolMode !== "crop") return;
          e.preventDefault();
          e.stopPropagation();
          const rect = e.currentTarget.getBoundingClientRect();
          if (!isSelected) {
            onSelectFrame(frame, {
              left: rect.left,
              top: rect.top,
              width: rect.width,
              height: rect.height,
            });
          }
          const step = e.deltaY < 0 ? 0.04 : -0.04;
          const nextZoom = Math.min(
            2.0,
            Math.max(1.0, Number((frame.crop.zoom + step).toFixed(3))),
          );
          onUpdateFrameCrop(frame.id, { ...frame.crop, zoom: nextZoom });
        }}
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          // Drag-pan strictly active ONLY in CROP mode; SELECT mode stays clean for free scrolling & clicking
          if (toolMode !== "crop") return;
          const rect = e.currentTarget.getBoundingClientRect();
          panStateRef.current = {
            frameId: frame.id,
            startX: e.clientX,
            startY: e.clientY,
            origDx: frame.crop.dx,
            origDy: frame.crop.dy,
            zoom: frame.crop.zoom,
            rectW: rect.width,
            rectH: rect.height,
            maxShiftGateX: imgLayout.maxShiftGateX,
            maxShiftGateY: imgLayout.maxShiftGateY,
            moved: false,
          };
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={(e) => {
          const ps = panStateRef.current;
          if (!ps || ps.frameId !== frame.id) return;
          if ((e.buttons & 1) === 0) {
            panStateRef.current = null;
            try {
              if (e.currentTarget.hasPointerCapture(e.pointerId)) {
                e.currentTarget.releasePointerCapture(e.pointerId);
              }
            } catch {
              // ignore
            }
            return;
          }
          const deltaX = e.clientX - ps.startX;
          const deltaY = e.clientY - ps.startY;
          if (Math.abs(deltaX) > 2 || Math.abs(deltaY) > 2) {
            ps.moved = true;
          }
          if (!ps.moved) return;

          // 1:1 cursor-locked pan clamped strictly to allowable cover-fit travel (zero black borders!)
          const nextDx =
            ps.maxShiftGateX > 0.0005
              ? Math.max(
                  -0.5,
                  Math.min(
                    0.5,
                    ps.origDx + ((deltaX / Math.max(1, ps.rectW)) / ps.maxShiftGateX) * 0.5,
                  ),
                )
              : ps.origDx;
          const nextDy =
            ps.maxShiftGateY > 0.0005
              ? Math.max(
                  -0.5,
                  Math.min(
                    0.5,
                    ps.origDy + ((deltaY / Math.max(1, ps.rectH)) / ps.maxShiftGateY) * 0.5,
                  ),
                )
              : ps.origDy;

          onUpdateFrameCrop(frame.id, {
            zoom: ps.zoom,
            dx: Number(nextDx.toFixed(4)),
            dy: Number(nextDy.toFixed(4)),
          });
        }}
        onPointerUp={(e) => {
          const ps = panStateRef.current;
          if (ps && ps.frameId === frame.id) {
            panStateRef.current = null;
            try {
              e.currentTarget.releasePointerCapture(e.pointerId);
            } catch {
              // ignore
            }
            if (!ps.moved) {
              const rect = e.currentTarget.getBoundingClientRect();
              onSelectFrame(frame, {
                left: rect.left,
                top: rect.top,
                width: rect.width,
                height: rect.height,
              });
            }
          }
        }}
        onPointerCancel={(e) => {
          const ps = panStateRef.current;
          if (ps && ps.frameId === frame.id) {
            panStateRef.current = null;
            try {
              if (e.currentTarget.hasPointerCapture(e.pointerId)) {
                e.currentTarget.releasePointerCapture(e.pointerId);
              }
            } catch {
              // ignore
            }
          }
        }}
        onLostPointerCapture={() => {
          const ps = panStateRef.current;
          if (ps && ps.frameId === frame.id) {
            panStateRef.current = null;
          }
        }}
        onClick={(e) => {
          e.stopPropagation();
          const rect = e.currentTarget.getBoundingClientRect();
          const gateRect = {
            left: rect.left,
            top: rect.top,
            width: rect.width,
            height: rect.height,
          };
          if (toolMode === "select" || toolMode === "crop") {
            onSelectFrame(frame, gateRect);
            return;
          }
          const relX = (e.clientX - rect.left) / Math.max(1, rect.width);
          const relY = (e.clientY - rect.top) / Math.max(1, rect.height);
          onFrameToolClick(frame, relX, relY, e.clientX, e.clientY, gateRect);
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          const rect = e.currentTarget.getBoundingClientRect();
          const gateRect = {
            left: rect.left,
            top: rect.top,
            width: rect.width,
            height: rect.height,
          };
          onSelectFrame(frame, gateRect);
          onFrameContextMenu?.(frame, e.clientX, e.clientY);
        }}
      >
        {/* Clipped image viewport only — markers & notes stay outside clipping */}
        <div className="frame-img-viewport">
          {previewUrl ? (
            <img
              src={previewUrl}
              alt={frame.original_filename}
              className="frame-img"
              decoding="async"
              loading="lazy"
              draggable={false}
              onLoad={(e) => {
                const nw = e.currentTarget.naturalWidth;
                const nh = e.currentTarget.naturalHeight;
                if (nw > 0 && nh > 0 && naturalAspectKey) {
                  const ratio = nw / nh;
                  setNaturalAspects((prev) =>
                    prev[naturalAspectKey] &&
                    Math.abs(prev[naturalAspectKey] - ratio) < 0.0005
                      ? prev
                      : { ...prev, [naturalAspectKey]: ratio },
                  );
                }
              }}
              style={{
                width: `${imgLayout.widthPct.toFixed(4)}%`,
                height: `${imgLayout.heightPct.toFixed(4)}%`,
                transform: imgLayout.transform,
              }}
            />
          ) : (
            <div className="empty-slot-inner">
              <span className="empty-slot-num">NO PREVIEW</span>
            </div>
          )}
        </div>

        {/* Drag-to-reorder handle */}
        <div
          className="frame-drag-grip"
          draggable
          title="Drag to reorder frame"
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => e.stopPropagation()}
          onDragStart={(e) => {
            e.stopPropagation();
            e.dataTransfer.setData(
              "application/x-warmsheet-frame-index",
              String(frame.index),
            );
            e.dataTransfer.effectAllowed = "move";
          }}
          onDragEnd={() => setDragOverIdx(null)}
        >
          <GripVertical size={11} />
        </div>

        {/* Zoom badge when cropped > 1.00x */}
        {frame.crop.zoom > 1.005 && (
          <div className="frame-zoom-pill">{frame.crop.zoom.toFixed(2)}×</div>
        )}

        {/* Broken-link badge (cached preview remains visible) */}
        {frame.source_missing && (
          <button
            type="button"
            className="frame-missing-badge"
            title="Original file missing — click to relink (cached preview active)"
            onPointerDown={(e) => e.stopPropagation()}
            onClick={(e) => {
              e.stopPropagation();
              onRelinkFrameClick(frame.id);
            }}
          >
            <Link2Off size={9} />
            <span>RELINK</span>
          </button>
        )}

        {/* Cut-level grease pencil marker (unclipped over frame edge!) */}
        <FrameMarkerSvg marker={frame.marker} />
      </div>
    );
  };

  return (
    <div
      className={`film-strip-outer ${
        geom.isVertical ? `vertical-strip ${alignRight ? "align-top" : "align-bottom"}` : ""
      } ${magnified ? "strip-magnified" : ""} ${isTruncated ? "truncated" : ""}`}
      style={
        geom.isVertical
          ? {
              transform: stripTiltDeg !== 0 ? `rotate(${stripTiltDeg.toFixed(3)}deg)` : undefined,
            }
          : {
              width: `${stripWidthPct.toFixed(4)}%`,
              alignSelf: isCentered ? "center" : alignRight ? "flex-end" : undefined,
              transform: stripTiltDeg !== 0 ? `rotate(${stripTiltDeg.toFixed(3)}deg)` : undefined,
            }
      }
    >
      <div
        className={`film-strip-body ${geom.isVertical ? "vertical-strip-body" : ""}`}
        style={
          geom.isVertical
            ? {
                aspectRatio: `${geom.stripW} / ${geom.stripH}`,
                backgroundColor: palette.baseColor,
                opacity: palette.baseOpacity,
                borderLeft: `1px solid ${palette.topEdge}`,
                borderRight: `1px solid ${palette.botEdge}`,
                borderTop:
                  isTruncated && !alignRight
                    ? `1px solid ${isSlide ? "rgba(255, 255, 255, 0.24)" : "rgba(255, 255, 255, 0.16)"}`
                    : undefined,
                borderBottom:
                  isTruncated && alignRight
                    ? `1px solid ${isSlide ? "rgba(255, 255, 255, 0.24)" : "rgba(255, 255, 255, 0.16)"}`
                    : undefined,
              }
            : {
                aspectRatio: `${geom.stripW} / ${geom.stripH}`,
                backgroundColor: palette.baseColor,
                opacity: palette.baseOpacity,
                borderTop: `1px solid ${palette.topEdge}`,
                borderBottom: `1px solid ${palette.botEdge}`,
                borderLeft:
                  isTruncated && alignRight
                    ? `1px solid ${isSlide ? "rgba(255, 255, 255, 0.24)" : "rgba(255, 255, 255, 0.16)"}`
                    : undefined,
                borderRight:
                  isTruncated && !alignRight
                    ? `1px solid ${isSlide ? "rgba(255, 255, 255, 0.24)" : "rgba(255, 255, 255, 0.16)"}`
                    : undefined,
              }
        }
      >
        {/* Physical film strip vector layer: subtle grain, edge markings, optical burn bleed, punched sprockets */}
        <svg
          className="film-strip-vector-layer"
          viewBox={`0 0 ${geom.stripW} ${geom.stripH}`}
          preserveAspectRatio="none"
          aria-hidden="true"
        >
          <defs>
            <filter id={grainFilterId}>
              <feTurbulence
                type="fractalNoise"
                baseFrequency="0.85"
                numOctaves="2"
                seed={rowIndex * 17 + 5}
                stitchTiles="stitch"
              />
              <feColorMatrix type="saturate" values="0" />
            </filter>
          </defs>

          {/* 1. Procedural subtle film base grain */}
          <rect
            x={0}
            y={0}
            width={geom.stripW}
            height={geom.stripH}
            filter={`url(#${grainFilterId})`}
            opacity={isSlide ? 0.08 : useContactPrint ? 0.12 : 0.14}
            style={{ mixBlendMode: "overlay" }}
          />

          {/* Subtle left/right glass-contact highlights & truncated top/bottom cut-edge highlight for vertical strips */}
          {geom.isVertical && (
            <>
              <rect x={0} y={0} width={0.28} height={geom.stripH} fill={palette.topEdge} />
              <rect
                x={geom.stripW - 0.28}
                y={0}
                width={0.28}
                height={geom.stripH}
                fill={palette.botEdge}
              />
              {isTruncated && (
                <rect
                  x={0}
                  y={alignRight ? geom.stripH - 0.35 : 0}
                  width={geom.stripW}
                  height={0.35}
                  fill={isSlide ? "rgba(255, 255, 255, 0.26)" : "rgba(255, 255, 255, 0.18)"}
                />
              )}
            </>
          )}

          {/* 2. Rebate text, DX barcodes & color patches */}
          {/* ================================================================= */}
          {/* 35mm (135) ISO 1007 TOP OUTER MARGIN (y: 0.00 ~ 2.00mm)           */}
          {/* Clean frame index + film label/code only (NO color patches here). */}
          {/* Inner margin (y: 4.80 ~ 5.50mm) stays strictly clean film base!   */}
          {/* ================================================================= */}
          {!is120 && showMarkings && (
            <g
              fill={palette.textColor}
              fillOpacity={palette.textOpacity}
              style={{
                fontFamily: rebateFontFamily,
                fontWeight: rebateFontWeight,
                letterSpacing: rebateLetterSpacing,
                filter: rebateGlowCss,
              }}
            >
              {Array.from({ length: rowCols }, (_, col) => {
                const globalIdx = startSlotIndex + col;
                const frame = frames[col];
                const frameNum = frame?.frame_number || String(globalIdx + 1);
                const fx = geom.sidePad + col * (geom.frameW + geom.frameGap);
                const isPrimarySlot = rowCols === 1 || col % 2 === 0;
                const showPrimary = isXpan || isPrimarySlot;
                const showSecondary = isXpan || !isPrimarySlot;

                // Keep film label cleanly inside fx + 6.0 .. fx + 35.4mm
                const baseLabelSize = effectiveLabel.length > 20 ? 1.18 : 1.24;
                const labelStartX = fx + 6.0;
                const maxPrimaryW = fx + 35.4 - labelStartX;
                const estPrimaryW = estimateTextWidthMm(
                  effectiveLabel,
                  baseLabelSize,
                  rebateTypography.spacingRatio,
                );
                const labelSize =
                  estPrimaryW > maxPrimaryW && estPrimaryW > 0
                    ? Math.max(0.88, baseLabelSize * (maxPrimaryW / estPrimaryW))
                    : baseLabelSize;

                // Secondary code: right half of XPan frame (fx + 37.5..) or odd col on regular 135 (fx + 8.6..)
                const secTriX = isXpan ? fx + 37.5 : fx + 8.6;
                const secTextX = isXpan ? fx + 38.9 : fx + 10.0;
                const zeroDotX = isXpan ? fx + 57.5 : fx + 28.5;
                const secMaxX = isXpan
                  ? preset.has_zero_frame_dots
                    ? fx + 56.2
                    : fx + 64.4
                  : preset.has_zero_frame_dots
                    ? fx + 27.2
                    : fx + 35.4;
                const secMaxW = Math.max(4.0, secMaxX - secTextX);
                const baseSecSize = 1.16;
                const estSecW = estimateTextWidthMm(
                  effectiveSecondaryCode,
                  baseSecSize,
                  rebateTypography.spacingRatio,
                );
                const secSize =
                  estSecW > secMaxW && estSecW > 0
                    ? Math.max(0.86, baseSecSize * (secMaxW / estSecW))
                    : baseSecSize;

                return (
                  <g key={`top135-${col}`}>
                    {/* Clean left-aligned frame number in top outer margin */}
                    <text
                      x={fx + 0.6}
                      y={MM135_TOP_TEXT_Y}
                      fontSize={MM135_TEXT_SIZE}
                      fontWeight={frameIndexFontWeight}
                      textAnchor="start"
                    >
                      {frameNum}
                    </text>

                    {/* Primary slot (every XPan frame, or even col / 1-col truncated regular 135): film stock label */}
                    {showPrimary && effectiveLabel && (
                      <text
                        x={labelStartX}
                        y={MM135_TOP_TEXT_Y}
                        fontSize={labelSize}
                        textAnchor="start"
                      >
                        {effectiveLabel}
                      </text>
                    )}

                    {/* Secondary slot (right half on XPan, or odd col on regular 135): small ▸ + secondary code */}
                    {showSecondary && effectiveSecondaryCode && (
                      <g fillOpacity={palette.textOpacity * 0.9}>
                        {renderForwardTriangle(secTriX, 1.0, 0.72, 0.72)}
                        <text
                          x={secTextX}
                          y={MM135_TOP_TEXT_Y}
                          fontSize={secSize}
                          fontWeight={Math.min(700, rebateFontWeight)}
                          textAnchor="start"
                        >
                          {effectiveSecondaryCode}
                        </text>
                      </g>
                    )}

                    {showSecondary && preset.has_zero_frame_dots && (
                      <circle cx={zeroDotX} cy={1.0} r={0.28} />
                    )}
                  </g>
                );
              })}
            </g>
          )}

          {/* ================================================================= */}
          {/* 35mm (135) ISO 1007 BOTTOM OUTER MARGIN (y: 33.00 ~ 35.00mm)      */}
          {/* Strict Non-Overlapping 5-Slot Layout (Slots 1-4 mono, Slot 5 RGB) */}
          {/* Inner margin (y: 29.50 ~ 30.20mm) stays strictly clean film base! */}
          {/* ================================================================= */}
          {!is120 && showMarkings && (
            <>
              <g
                fill={palette.textColor}
                fillOpacity={palette.textOpacity}
                style={{
                  fontFamily: rebateFontFamily,
                  fontWeight: frameIndexFontWeight,
                  letterSpacing: rebateLetterSpacing,
                  filter: rebateGlowCss,
                }}
              >
                {Array.from({ length: rowCols }, (_, col) => {
                  const globalIdx = startSlotIndex + col;
                  const frame = frames[col];
                  const frameNum = frame?.frame_number || String(globalIdx + 1);
                  const fx = geom.sidePad + col * (geom.frameW + geom.frameGap);
                  const halfLabel = `${frameNum}A`;

                  const frameSeed = hash32(
                    presetSeedBase ^
                      deterministicSeedFromString(frameNum) ^
                      Math.imul(globalIdx + 1, 2654435761),
                  );

                  const isKeykode = preset.barcode_style === "keykode_uss128";

                  // Cinema Keykode:
                  //   Regular 135: USS-128 (fx+5.0..17.8), dot (fx+19.0), Keykode (fx+18.8/19.9..32.0)
                  //   XPan 65mm:   USS-128 (fx+5.0..24.0), dot (fx+25.2), Keykode (fx+25.0/26.2..58.0)
                  if (isKeykode) {
                    const kkBars = computeKeykodeUss128Bars(
                      fx + 5.0,
                      isXpan ? 19.0 : 12.8,
                      frameSeed,
                    );
                    const footage = 4200 + globalIdx;
                    const keykodeLabel = effectiveKeykodePrefix
                      ? `${effectiveKeykodePrefix} ${footage}+00`
                      : `${effectiveSecondaryCode || effectiveLabel} ${footage}+00`;
                    const kkDotX = isXpan ? fx + 25.2 : fx + 19.0;
                    const kkTextX = isXpan
                      ? preset.has_zero_frame_dots
                        ? fx + 26.2
                        : fx + 25.0
                      : preset.has_zero_frame_dots
                        ? fx + 19.9
                        : fx + 18.8;
                    const kkMaxW = (isXpan ? fx + 58.0 : fx + 32.0) - kkTextX;
                    const estKkW =
                      keykodeLabel.length * 1.04 * 0.62 +
                      Math.max(0, keykodeLabel.length - 1) * 1.04 * 0.02;
                    const kkFontSize =
                      estKkW > kkMaxW && estKkW > 0
                        ? Math.max(0.8, 1.04 * (kkMaxW / estKkW))
                        : 1.04;

                    return (
                      <g key={`bot135-${col}`}>
                        {/* Slot 1 (fx+0.6 ~ fx+4.4): main frame number, NO blunt triangle */}
                        <text
                          x={fx + 0.6}
                          y={MM135_BOT_TEXT_Y}
                          fontSize={MM135_TEXT_SIZE}
                          textAnchor="start"
                        >
                          {frameNum}
                        </text>

                        {/* Barcode span (regular fx+5.0..17.8, XPan fx+5.0..24.0, y: 33.24..34.76) */}
                        {kkBars.length > 0 && (
                          <g fillOpacity={1} opacity={palette.barcodeOpacity}>
                            {kkBars.map((b, bi) => (
                              <rect
                                key={`kk-${bi}`}
                                x={b.x}
                                y={33.24}
                                width={b.w}
                                height={1.52}
                              />
                            ))}
                          </g>
                        )}

                        {/* Keykode span: optional zero-frame dot + Keykode string */}
                        {preset.has_zero_frame_dots && (
                          <circle cx={kkDotX} cy={34.0} r={0.28} />
                        )}
                        <text
                          x={kkTextX}
                          y={34.46}
                          fontSize={kkFontSize}
                          fontWeight={600}
                          style={{
                            fontFamily: "var(--font-mono)",
                            letterSpacing: "0.02em",
                          }}
                          textAnchor="start"
                        >
                          {keykodeLabel}
                        </text>
                      </g>
                    );
                  }

                  // Non-Cinema 135 (Dx135 & None): strict 5-slot non-overlapping layout
                  const dxCombSpans: Array<{
                    rects: Array<{ x: number; y: number; w: number; h: number }>;
                    opacity: number;
                  }> = [];

                  if (preset.barcode_style === "dx135") {
                    if (isSlide) {
                      // Slide Slot 2: restrained, clean single comb DX block; Slot 4 stays empty
                      dxCombSpans.push({
                        rects: computeDx135CombBlocks(
                          isXpan ? fx + 10.0 : fx + 6.4,
                          isXpan ? fx + 24.0 : fx + 14.4,
                          frameSeed,
                        ),
                        opacity: palette.barcodeOpacity * 0.68,
                      });
                    } else if (preset.has_half_frame_indices) {
                      // Negative / B&W Slot 2: 1st comb DX block
                      dxCombSpans.push({
                        rects: computeDx135CombBlocks(
                          fx + 5.0,
                          isXpan ? fx + 29.5 : fx + 16.0,
                          frameSeed,
                        ),
                        opacity: palette.barcodeOpacity,
                      });
                      // Negative / B&W Slot 4: 2nd comb DX block with distinct seed
                      dxCombSpans.push({
                        rects: computeDx135CombBlocks(
                          isXpan ? fx + 37.5 : fx + 23.6,
                          isXpan ? fx + 60.5 : fx + 32.0,
                          hash32((frameSeed + 0x9e3779b9) >>> 0),
                        ),
                        opacity: palette.barcodeOpacity,
                      });
                    } else {
                      // Negative / B&W without half-frame indices: extended comb DX block
                      dxCombSpans.push({
                        rects: computeDx135CombBlocks(
                          fx + 5.0,
                          isXpan ? fx + 60.5 : fx + 31.8,
                          frameSeed,
                        ),
                        opacity: palette.barcodeOpacity,
                      });
                    }
                  }

                  // Slot 3 shift: regular 135 (16.8..22.8, center 19.8) vs XPan (30.5..36.5, center 33.5)
                  const slot3Dx = isXpan ? 13.7 : 0;

                  return (
                    <g key={`bot135-${col}`}>
                      {/* Slot 1 (fx+0.6 ~ fx+4.4): main frame number, NO triangle */}
                      <text
                        x={fx + 0.6}
                        y={MM135_BOT_TEXT_Y}
                        fontSize={MM135_TEXT_SIZE}
                        textAnchor="start"
                      >
                        {frameNum}
                      </text>

                      {/* Slot 2 & Slot 4: unified comb-block DX edge barcodes */}
                      {dxCombSpans.map((span, si) => (
                        <g key={`dx-${si}`} fillOpacity={1} opacity={span.opacity}>
                          {span.rects.map((r, ri) => (
                            <rect
                              key={ri}
                              x={r.x}
                              y={r.y}
                              width={r.w}
                              height={r.h}
                            />
                          ))}
                        </g>
                      ))}

                      {/* Slot 3 (regular fx+16.8..22.8, XPan fx+30.5..36.5): half-frame + category-specific arrow */}
                      {preset.has_half_frame_indices && isSlide && (
                        <g>
                          {renderSlideNibArrow(
                            fx + 16.9 + slot3Dx,
                            palette.textColor,
                            palette.textOpacity,
                          )}
                          <text
                            x={fx + 19.65 + slot3Dx}
                            y={MM135_BOT_TEXT_Y}
                            fontSize={1.2}
                            textAnchor="start"
                          >
                            {halfLabel}
                          </text>
                        </g>
                      )}

                      {preset.has_half_frame_indices && !isSlide && (
                        <g>
                          <text
                            x={fx + 19.8 + slot3Dx}
                            y={33.92}
                            fontSize={1.04}
                            textAnchor="middle"
                          >
                            {halfLabel}
                          </text>
                          <line
                            x1={fx + 17.05 + slot3Dx}
                            x2={fx + 21.55 + slot3Dx}
                            y1={34.48}
                            y2={34.48}
                            stroke={palette.textColor}
                            strokeWidth={0.15}
                            strokeOpacity={palette.textOpacity * 0.92}
                          />
                          <polygon
                            points={`${(fx + 21.35 + slot3Dx).toFixed(3)},34.20 ${(fx + 22.55 + slot3Dx).toFixed(3)},34.48 ${(fx + 21.35 + slot3Dx).toFixed(3)},34.76`}
                            fill={palette.textColor}
                            fillOpacity={palette.textOpacity * 0.92}
                          />
                        </g>
                      )}
                    </g>
                  );
                })}
              </g>

              {/* Slot 5 (regular fx+32.6..35.6, XPan fx+61.6..64.6, cy=34.00): Color patches OUTSIDE glow filter */}
              {colorPatchStyle !== "none" && (
                <g>
                  {Array.from({ length: rowCols }, (_, col) => {
                    const fx = geom.sidePad + col * (geom.frameW + geom.frameGap);
                    const patchFx = fx + (geom.frameW - 36.0);
                    return (
                      <g key={`patch135-${col}`}>
                        {renderColorPatch(colorPatchStyle, patchFx, useContactPrint, isSlide)}
                      </g>
                    );
                  })}
                </g>
              )}
            </>
          )}

          {/* ================================================================= */}
          {/* 120 MEDIUM FORMAT (ISO 732) SLIM REBATES                          */}
          {/* Horizontal: top (0..2.75mm) + bottom (58.75..61.50mm)             */}
          {/* Vertical CCW: rotated -90deg -> left & right rebates (bottom→top) */}
          {/* ================================================================= */}
          {is120 &&
            showMarkings &&
            (geom.isVertical ? (
              <g transform={`translate(0 ${geom.stripH}) rotate(-90)`}>
                {render120RebateMarkings()}
              </g>
            ) : (
              render120RebateMarkings()
            ))}

          {/* 3. Optical Contact Print Leader / Tail Burn Bleed (naturally washes over rebate markings) */}
          {burnOverlayUrl && (
            <image
              x={0}
              y={0}
              width={geom.stripW}
              height={geom.stripH}
              href={burnOverlayUrl}
              preserveAspectRatio="none"
            />
          )}

          {/* 4. 35mm Physical Sprocket Cutouts (KS-1870: 1.98mm × 2.80mm, 4.75mm pitch = 8 / 14 per frame) */}
          {!is120 &&
            sprockets.map((sp) =>
              [MM135_TOP_PERF_Y, MM135_BOT_PERF_Y].map((py, trackIdx) => {
                const localT = hasOpticalBurn
                  ? evalBurnStrengthMm(
                      sp.x + MM135_PERF_W * 0.5,
                      py + MM135_PERF_H * 0.5,
                      geom.stripW,
                      geom.stripH,
                      geom.frameW,
                      geom.sidePad,
                      geom.pitch,
                      geom.frameGap,
                      rowCols,
                      effLeaderBurn,
                      effTailBurn,
                      validTailCol,
                      effBurnFeather,
                    )
                  : 0;

                let perfFillOpacity = 1;
                let perfStroke = palette.perfRimColor;
                if (!isSlide) {
                  if (surface === "matte_paper") {
                    if (localT > 0.05) {
                      perfStroke = `rgba(105, 98, 90, ${(0.12 + localT * 0.14).toFixed(3)})`;
                    }
                  } else {
                    perfFillOpacity = 1 - localT * 0.2;
                    if (localT > 0.15) {
                      perfStroke = `rgba(38, 34, 30, ${(localT * 0.28).toFixed(3)})`;
                    }
                  }
                }

                return preset.perf_style === "bh1866" ? (
                  <path
                    key={`${sp.idx}-${trackIdx}`}
                    d={buildBh1866Path(sp.x, py, MM135_PERF_W, MM135_PERF_H)}
                    fill={palette.cutoutColor}
                    fillOpacity={perfFillOpacity}
                    stroke={perfStroke}
                    strokeWidth={0.14}
                  />
                ) : (
                  <rect
                    key={`${sp.idx}-${trackIdx}`}
                    x={sp.x}
                    y={py}
                    width={MM135_PERF_W}
                    height={MM135_PERF_H}
                    rx={0.48}
                    ry={0.48}
                    fill={palette.cutoutColor}
                    fillOpacity={perfFillOpacity}
                    stroke={perfStroke}
                    strokeWidth={0.14}
                  />
                );
              }),
            )}
        </svg>

        {/* 5. CAMERA FRAME GATES (exact physical mm coordinates inside strip — always upright!) */}
        {geom.isVertical ? (
          <div className="film-strip-vertical-grid">
            <div
              className="film-strip-v-rebate-spacer"
              style={{ flex: `0 0 ${(geom.rebateW / geom.stripW) * 100}%` }}
            />
            <div
              className="film-strip-v-frames"
              style={{ flex: `0 0 ${(geom.frameW / geom.stripW) * 100}%` }}
            >
              <div
                className="film-strip-v-frames-inner"
                style={{
                  top: `${(geom.sidePad / geom.stripH) * 100}%`,
                  bottom: `${(geom.sidePad / geom.stripH) * 100}%`,
                }}
              >
                {Array.from({ length: rowCols }, (_, col) => renderGateSlot(col))}
              </div>
            </div>
            <div
              className="film-strip-v-rebate-spacer"
              style={{ flex: `0 0 ${(geom.rebateW / geom.stripW) * 100}%` }}
            />
          </div>
        ) : (
          <div
            className="frames-layer"
            style={{
              top: `${(geom.rebateH / geom.stripH) * 100}%`,
              height: `${(geom.frameH / geom.stripH) * 100}%`,
            }}
          >
            {Array.from({ length: rowCols }, (_, col) => renderGateSlot(col))}
          </div>
        )}

        {/* Dedicated overflow-visible analog wax-pencil split lines & single-cut exception ticks */}
        {rowCutMarkings.length > 0 && (
          <svg
            className="film-strip-split-layer"
            viewBox={`0 0 ${geom.stripW} ${geom.stripH}`}
            preserveAspectRatio="none"
            aria-hidden="true"
          >
            <g opacity={0.89}>
              {rowCutMarkings.map(({ col, marking: m }) => {
                const u = splitUnit;
                const seed = m.seed || 1337;
                const color = isLightSurface
                  ? MARKER_COLOR_HEX_LIGHT_SURFACE[m.color]
                  : MARKER_COLOR_HEX[m.color];
                const label = m.label.trim();

                if (geom.isVertical) {
                  const fyTop = geom.stripH - geom.sidePad - geom.frameH - col * geom.pitch;

                  if (m.kind === "split") {
                    const splitY =
                      col === 0
                        ? geom.stripH - geom.sidePad * 0.45
                        : fyTop + geom.frameH + geom.frameGap * 0.5;
                    const xLeft = -2.0;
                    const xRight = geom.stripW + 2.0;
                    const main = buildSplitHorizontalPath(xLeft, xRight, splitY, seed, u);
                    const grain = buildSplitHorizontalPath(
                      xLeft,
                      xRight,
                      splitY,
                      seed,
                      u,
                      0.16 * u,
                      131,
                    );
                    const hookPath = buildSplitUpwardHookPath(xLeft, main.startY, seed, u);

                    const maxLabelW = geom.frameW - 2.8;
                    const baseSplitFontSize = 2.85;
                    const estLabelW = label
                      ? estimateMarkingLabelWidthMm(label, baseSplitFontSize * 0.86, 0.015)
                      : 0;
                    const splitFontSize =
                      estLabelW > maxLabelW && estLabelW > 0
                        ? Math.max(1.65, baseSplitFontSize * (maxLabelW / estLabelW))
                        : baseSplitFontSize;
                    const labelX = geom.rebateW + 1.4;
                    const labelY = splitY - 0.55;

                    return (
                      <g key={`split-${m.frameId}`}>
                        <path
                          d={main.d}
                          fill="none"
                          stroke={color}
                          strokeWidth={0.72 * u}
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          strokeOpacity={isLightSurface ? 0.94 : 0.92}
                        />
                        <path
                          d={grain.d}
                          fill="none"
                          stroke={color}
                          strokeWidth={0.38 * u}
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          strokeOpacity={0.44}
                        />
                        <path
                          d={hookPath}
                          fill="none"
                          stroke={color}
                          strokeWidth={0.58 * u}
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          strokeOpacity={isLightSurface ? 0.94 : 0.92}
                        />
                        {label && (
                          <text
                            x={labelX}
                            y={labelY}
                            fontSize={splitFontSize}
                            fontWeight={400}
                            textAnchor="start"
                            fill={color}
                            fillOpacity={isLightSurface ? 0.96 : 0.94}
                            stroke={labelOutlineColor}
                            strokeWidth={0.78}
                            strokeLinejoin="round"
                            strokeOpacity={0.9}
                            paintOrder="stroke"
                            style={{
                              fontFamily: "var(--font-hand)",
                              letterSpacing: "0.01em",
                            }}
                          >
                            {renderHandMarkingTspans(label, seed + 501, u)}
                          </text>
                        )}
                      </g>
                    );
                  }

                  // Vertical strip single-cut exception pointer arrow from left gutter into left rebate
                  const cy = fyTop + geom.frameH * 0.5;
                  const tickX1 = -2.8;
                  const tickX2 = geom.rebateW - 0.45;
                  const tickMain = buildHorizontalTickPath(tickX1, tickX2, cy, seed, u);
                  const tickGrain = buildHorizontalTickPath(
                    tickX1,
                    tickX2,
                    cy,
                    seed,
                    u,
                    0.13 * u,
                    149,
                  );
                  const arrowWingDx = 1.25;
                  const arrowWingDy = 1.05;
                  const arrowMainPath = buildHorizontalTickArrowheadPath(
                    tickX2,
                    tickMain.tipY,
                    seed,
                    arrowWingDx,
                    arrowWingDy,
                  );
                  const arrowGrainPath = buildHorizontalTickArrowheadPath(
                    tickX2,
                    tickMain.tipY,
                    seed + 71,
                    arrowWingDx * 0.92,
                    arrowWingDy * 0.92,
                    0.11 * u,
                  );

                  const maxTickLabelLen = geom.frameH + geom.frameGap * 0.75;
                  const baseTickFontSize = 2.45;
                  const estTickLen = label
                    ? estimateMarkingLabelWidthMm(label, baseTickFontSize * 0.86, 0.015)
                    : 0;
                  const tickFontSize =
                    estTickLen > maxTickLabelLen && estTickLen > 0
                      ? Math.max(1.55, baseTickFontSize * (maxTickLabelLen / estTickLen))
                      : baseTickFontSize;

                  return (
                    <g key={`tick-${m.frameId}`}>
                      <path
                        d={tickMain.d}
                        fill="none"
                        stroke={color}
                        strokeWidth={0.68 * u}
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        strokeOpacity={isLightSurface ? 0.94 : 0.92}
                      />
                      <path
                        d={tickGrain.d}
                        fill="none"
                        stroke={color}
                        strokeWidth={0.36 * u}
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        strokeOpacity={0.44}
                      />
                      <path
                        d={arrowMainPath}
                        fill="none"
                        stroke={color}
                        strokeWidth={0.64 * u}
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        strokeOpacity={isLightSurface ? 0.94 : 0.92}
                      />
                      <path
                        d={arrowGrainPath}
                        fill="none"
                        stroke={color}
                        strokeWidth={0.34 * u}
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        strokeOpacity={0.42}
                      />
                      {label && (
                        <text
                          x={0}
                          y={0}
                          transform={`translate(-3.6 ${cy.toFixed(2)}) rotate(-90)`}
                          fontSize={tickFontSize}
                          fontWeight={400}
                          textAnchor="middle"
                          fill={color}
                          fillOpacity={isLightSurface ? 0.95 : 0.92}
                          style={{
                            fontFamily: "var(--font-hand)",
                            letterSpacing: "0.01em",
                          }}
                        >
                          {renderHandMarkingTspans(label, seed + 909, u)}
                        </text>
                      )}
                    </g>
                  );
                }

                const fx = geom.sidePad + col * geom.pitch;

                if (m.kind === "split") {
                  const splitX =
                    col === 0
                      ? Math.max(0.3 * u, geom.sidePad * 0.45)
                      : fx - geom.frameGap * 0.5;
                  const yTop = -5.6 * u;
                  const yBot = geom.stripH + 2.8 * u;
                  const topStartX = splitX + (hashUnit(seed) - 0.5) * 0.36 * u;
                  const mainPath = buildSplitVerticalPath(splitX, yTop, yBot, seed, u);
                  const grainPath = buildSplitVerticalPath(
                    splitX,
                    yTop,
                    yBot,
                    seed,
                    u,
                    0.16 * u,
                    131,
                  );

                  const splitFontSize = 2.65 * u;
                  const estLabelW = label
                    ? estimateMarkingLabelWidthMm(label, splitFontSize * 0.86, 0.015)
                    : 0;
                  const sheetSplitX = sheetOffsetX + splitX;
                  const flipLeft =
                    label.length > 0 &&
                    sheetSplitX > geom.fullStripW * 0.5 &&
                    sheetSplitX + 3.6 * u + estLabelW > maxSheetRightMm;
                  // Keep top hook ALWAYS pointing right (`↱`) to indicate "FROM HERE ->" cleanly
                  const elbowPath = buildSplitElbowPath(topStartX, yTop, 1, seed, u);
                  const labelX = flipLeft ? splitX - 2.0 * u : splitX + 3.6 * u;
                  const labelY = flipLeft ? yTop + 0.95 * u : yTop + 1.35 * u;

                  return (
                    <g key={`split-${m.frameId}`}>
                      <path
                        d={mainPath}
                        fill="none"
                        stroke={color}
                        strokeWidth={0.72 * u}
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        strokeOpacity={isLightSurface ? 0.94 : 0.92}
                      />
                      <path
                        d={grainPath}
                        fill="none"
                        stroke={color}
                        strokeWidth={0.38 * u}
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        strokeOpacity={0.44}
                      />
                      <path
                        d={elbowPath}
                        fill="none"
                        stroke={color}
                        strokeWidth={0.58 * u}
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        strokeOpacity={isLightSurface ? 0.94 : 0.92}
                      />
                      {label && (
                        <text
                          x={labelX}
                          y={labelY}
                          fontSize={splitFontSize}
                          fontWeight={400}
                          textAnchor={flipLeft ? "end" : "start"}
                          fill={color}
                          fillOpacity={isLightSurface ? 0.96 : 0.94}
                          transform={`rotate(-1.6 ${labelX.toFixed(2)} ${labelY.toFixed(2)})`}
                          style={{
                            fontFamily: "var(--font-hand)",
                            letterSpacing: "0.01em",
                          }}
                        >
                          {renderHandMarkingTspans(label, seed + 501, u)}
                        </text>
                      )}
                    </g>
                  );
                }

                // Single-cut exception arrow descending from the top outer gutter into the upper sprocket/rebate
                const cx = fx + geom.frameW * 0.5;
                const tickTopY = -4.6 * u;
                const tickEndY = is120
                  ? MM120_REBATE_H * 0.82
                  : MM135_TOP_PERF_Y + MM135_PERF_H * 0.72;
                const tickMain = buildSingleCutTickPath(cx, tickTopY, tickEndY, seed, u);
                const tickGrain = buildSingleCutTickPath(
                  cx,
                  tickTopY,
                  tickEndY,
                  seed,
                  u,
                  0.14 * u,
                  149,
                );
                const arrowWingDx = is120 ? 1.45 : 1.25;
                const arrowWingDy = is120 ? 1.75 : 1.65;
                const arrowMainPath = buildTickArrowheadPath(
                  tickMain.tipX,
                  tickEndY,
                  seed,
                  arrowWingDx,
                  arrowWingDy,
                );
                const arrowGrainPath = buildTickArrowheadPath(
                  tickMain.tipX,
                  tickEndY,
                  seed + 71,
                  arrowWingDx * 0.92,
                  arrowWingDy * 0.92,
                  0.12 * u,
                );

                const tickFontSize = 2.45 * u;
                const estTickLabelW = label
                  ? estimateMarkingLabelWidthMm(label, tickFontSize * 0.86, 0.015)
                  : 0;
                const sheetCx = sheetOffsetX + cx;
                const tickFlipLeft =
                  label.length > 0 &&
                  sheetCx > geom.fullStripW * 0.5 &&
                  sheetCx + 1.85 * u + estTickLabelW > maxSheetRightMm;
                const tickLabelX = tickFlipLeft ? cx - 1.85 * u : cx + 1.85 * u;
                const tickLabelY = -1.35 * u;

                return (
                  <g key={`tick-${m.frameId}`}>
                    <path
                      d={tickMain.d}
                      fill="none"
                      stroke={color}
                      strokeWidth={0.68 * u}
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      strokeOpacity={isLightSurface ? 0.94 : 0.92}
                    />
                    <path
                      d={tickGrain.d}
                      fill="none"
                      stroke={color}
                      strokeWidth={0.36 * u}
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      strokeOpacity={0.44}
                    />
                    <path
                      d={arrowMainPath}
                      fill="none"
                      stroke={color}
                      strokeWidth={0.64 * u}
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      strokeOpacity={isLightSurface ? 0.94 : 0.92}
                    />
                    <path
                      d={arrowGrainPath}
                      fill="none"
                      stroke={color}
                      strokeWidth={0.34 * u}
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      strokeOpacity={0.42}
                    />
                    {label && (
                      <text
                        x={tickLabelX}
                        y={tickLabelY}
                        fontSize={tickFontSize}
                        fontWeight={400}
                        textAnchor={tickFlipLeft ? "end" : "start"}
                        fill={color}
                        fillOpacity={isLightSurface ? 0.95 : 0.92}
                        transform={`rotate(-1.6 ${tickLabelX.toFixed(2)} ${tickLabelY.toFixed(2)})`}
                        style={{
                          fontFamily: "var(--font-hand)",
                          letterSpacing: "0.01em",
                        }}
                      >
                        {renderHandMarkingTspans(label, seed + 909, u)}
                      </text>
                    )}
                  </g>
                );
              })}
            </g>
          </svg>
        )}
      </div>
    </div>
  );
};
