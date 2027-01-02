export type FilmCategory = "color_negative" | "color_positive" | "black_and_white";
export type PerfStyle = "ks" | "bh1866";
export type BarcodeStyle = "none" | "dx135" | "keykode_uss128";
export type ColorPatchStyle =
  | "none"
  | "kodak_rgb_dots"
  | "fuji_color_blocks"
  | "cinema_control_bars";
export type RebateFontStyle =
  | "kodak_gothic"
  | "fuji_slim_sans"
  | "ilford_bold_sans"
  | "cinema_keykode"
  | "clean_mono";

export interface FilmStockPreset {
  id: string;
  name: string;
  manufacturer: string;
  category: FilmCategory;
  rebate_label: string;
  secondary_code: string;
  fallback_label: string | null;
  blank_rebate: boolean;
  base_color: string;
  base_clear_pet: boolean;
  text_color: string;
  glow_color: string;
  glow_strength: number;
  perf_style: PerfStyle;
  barcode_style: BarcodeStyle;
  color_patch_style?: ColorPatchStyle;
  keykode_prefix: string | null;
  has_zero_frame_dots: boolean;
  has_half_frame_indices: boolean;
  bold_frame_indices: boolean;
  font_style: RebateFontStyle;
  is_custom: boolean;
}

export type FilmFormat =
  | "135"
  | "135_xpan"
  | "120_6x45"
  | "120_6x6"
  | "120_6x7"
  | "120_6x9"
  | "120_6x12"
  | "120_6x17"
  | "120_p27"
  | "120_p27_ccw";

export type StripCutAnchor = "start" | "end";

export type BurnBleedMode = "auto" | "off" | "manual";

export interface RollBurnDetection {
  leader_ratio: number;
  tail_ratio: number;
}

export interface SheetLayout {
  preset_id: string;
  cols: number;
  rows: number;
  target_frame_count?: number | null;
  cut_anchor?: StripCutAnchor;
}

export function effectiveSlotCount(layout: SheetLayout, actualFrames: number): number {
  const cols = Math.max(1, layout.cols);
  const rows = Math.max(1, layout.rows);
  const target = layout.target_frame_count;
  if (target == null) {
    return actualFrames > 0 ? actualFrames : cols * rows;
  }
  return Math.max(1, target, actualFrames);
}

export function totalRowsForLayout(layout: SheetLayout, actualFrames: number): number {
  const cols = Math.max(1, layout.cols);
  return Math.max(1, Math.ceil(effectiveSlotCount(layout, actualFrames) / cols));
}

export function rowRangeForLayout(
  layout: SheetLayout,
  row: number,
  actualFrames: number,
): [number, number] {
  const cols = Math.max(1, layout.cols);
  const totalSlots = effectiveSlotCount(layout, actualFrames);
  const totalRows = totalRowsForLayout(layout, actualFrames);
  const rem = totalSlots % cols;
  if ((layout.cut_anchor ?? "start") === "end" && rem > 0) {
    if (row === 0) return [0, rem];
    return [rem + (row - 1) * cols, cols];
  }
  const count = row + 1 < totalRows || rem === 0 ? cols : rem;
  return [row * cols, count];
}

export function rowAlignRightForLayout(
  layout: SheetLayout,
  row: number,
  actualFrames: number,
): boolean {
  const cols = Math.max(1, layout.cols);
  const rem = effectiveSlotCount(layout, actualFrames) % cols;
  return (layout.cut_anchor ?? "start") === "end" && row === 0 && rem > 0;
}

export function rowColsForLayout(
  layout: SheetLayout,
  row: number,
  actualFrames: number,
): number {
  return rowRangeForLayout(layout, row, actualFrames)[1];
}

export function formatCutDistribution(layout: SheetLayout, actualFrames: number): string {
  const cols = Math.max(1, layout.cols);
  const totalSlots = effectiveSlotCount(layout, actualFrames);
  const totalRows = totalRowsForLayout(layout, actualFrames);
  const rem = totalSlots % cols;
  const prefix = layout.target_frame_count == null ? "AUTO · " : "";

  if (totalRows <= 3) {
    const parts = Array.from({ length: totalRows }, (_, r) =>
      rowColsForLayout(layout, r, actualFrames),
    );
    return `${prefix}${totalSlots} CUTS (${parts.join(" + ")})`;
  }
  if (rem === 0) {
    return `${prefix}${totalSlots} CUTS (${totalRows}×${cols})`;
  }
  if ((layout.cut_anchor ?? "start") === "end") {
    return `${prefix}${totalSlots} CUTS (${rem} + ${totalRows - 1}×${cols})`;
  }
  return `${prefix}${totalSlots} CUTS (${totalRows - 1}×${cols} + ${rem})`;
}

export interface FrameCrop {
  zoom: number;
  dx: number;
  dy: number;
}

export type MarkerKind = "none" | "pick" | "reject";
export type MarkerColor = "red" | "amber" | "white" | "green";

export interface FrameMarker {
  kind: MarkerKind;
  color: MarkerColor;
  seed: number;
}

export interface FrameItem {
  id: string;
  index: number;
  frame_number: string;
  original_filename: string;
  source_rel_path: string | null;
  source_abs_path: string | null;
  cached_preview_path: string | null;
  cached_source_path: string | null;
  source_missing: boolean;
  is_live_ingested: boolean;
  width: number;
  height: number;
  crop: FrameCrop;
  marker: FrameMarker;
  shot_date?: string | null;
  camera?: string | null;
  lens?: string | null;
}

export type NoteAnchor =
  | { type: "sheet" }
  | { type: "frame"; frame_id: string };

export type NoteFontFamily = "hand" | "mono" | "sans";

export interface MarkerNote {
  id: string;
  text: string;
  x: number;
  y: number;
  anchor: NoteAnchor;
  color: MarkerColor;
  tilt_deg: number;
  font_size: number;
  seed: number;
  font_family?: NoteFontFamily;
}

export interface SplitMarker {
  id: string;
  before_frame_id: string;
  label: string;
  color: MarkerColor;
  seed: number;
}

export type OverrideScope = "single" | "from_here";

export type CutMarkingKind = "split" | "tick";

export interface ComputedCutMarking {
  frameId: string;
  frameIndex: number;
  kind: CutMarkingKind;
  label: string;
  color: MarkerColor;
  seed: number;
  isManual: boolean;
  manualMarkerId: string | null;
}

export type SheetSurface = "darkroom" | "matte_paper";
export type StripRenderMode = "contact_print" | "film_base";

export interface SheetOptions {
  analog_feel: boolean;
  paper_texture: boolean;
  plain_stamp: boolean;
  show_blank_rebate_numbers: boolean;
  show_header_metadata: boolean;
  show_split_and_cut_marks?: boolean;
  surface: SheetSurface;
  strip_render_mode?: StripRenderMode;
  burn_bleed_mode?: BurnBleedMode;
  leader_burn_width?: number | null;
  tail_burn_width?: number | null;
  burn_feather?: number;
  burn_halation?: number;
}

export interface DateSessionEntry {
  note: string;
  lat?: number | null;
  lng?: number | null;
}

export interface WsheetProject {
  id?: string;
  schema_version: number;
  roll_title: string;
  shot_date: string;
  shot_dates: string[];
  date_entries?: Record<string, DateSessionEntry>;
  film_stock_id: string;
  format: FilmFormat;
  layout: SheetLayout;
  camera_lens: string;
  cameras: string[];
  lenses: string[];
  development_process: string;
  developer_or_lab: string;
  scanner_model: string;
  negative_engine: string;
  lab_look: string;
  cut_count: number;
  picked_count: number;
  rejected_count: number;
  frames: FrameItem[];
  notes: MarkerNote[];
  split_markers?: SplitMarker[];
  options: SheetOptions;
  project_path: string | null;
}

export const DEVELOPMENT_PROCESSES = [
  "C-41",
  "E-6",
  "ECN-2",
  "B&W",
  "Cross Process",
  "Other",
] as const;

export interface RollMetadataDefaults {
  shot_date: string | null;
  camera: string | null;
  lens: string | null;
}

export function getRollMetadataDefaults(
  project: Pick<WsheetProject, "shot_dates" | "cameras" | "lenses">,
): RollMetadataDefaults {
  return {
    shot_date: project.shot_dates?.[0]?.trim() || null,
    camera: project.cameras?.[0]?.trim() || null,
    lens: project.lenses?.[0]?.trim() || null,
  };
}

export function getEffectiveFrameMeta(
  frame: Pick<FrameItem, "shot_date" | "camera" | "lens">,
  defaults: RollMetadataDefaults,
): RollMetadataDefaults {
  return {
    shot_date: frame.shot_date?.trim() || defaults.shot_date,
    camera: frame.camera?.trim() || defaults.camera,
    lens: frame.lens?.trim() || defaults.lens,
  };
}

export function normalizeFrameMetaAgainstDefaults(
  patch: Partial<Pick<FrameItem, "shot_date" | "camera" | "lens">>,
  defaults: RollMetadataDefaults,
): Partial<Pick<FrameItem, "shot_date" | "camera" | "lens">> {
  const out: Partial<Pick<FrameItem, "shot_date" | "camera" | "lens">> = {};
  if ("shot_date" in patch) {
    const clean = patch.shot_date?.trim() || null;
    out.shot_date = clean && defaults.shot_date && clean === defaults.shot_date ? null : clean;
  }
  if ("camera" in patch) {
    const clean = patch.camera?.trim() || null;
    out.camera = clean && defaults.camera && clean === defaults.camera ? null : clean;
  }
  if ("lens" in patch) {
    const clean = patch.lens?.trim() || null;
    out.lens = clean && defaults.lens && clean === defaults.lens ? null : clean;
  }
  return out;
}

export function formatDatesSummary(dates: string[], fallback?: string): string {
  const clean = Array.from(
    new Set(dates.map((d) => d.trim()).filter(Boolean)),
  ).sort();
  if (clean.length === 0) return fallback?.trim() ?? "";
  if (clean.length === 1) return clean[0];
  if (clean.length === 2) return `${clean[0]}, ${clean[1]}`;
  return `${clean[0]} — ${clean[clean.length - 1]}`;
}

export function formatCameraLensSummary(
  cameras: string[],
  lenses: string[],
  fallback?: string,
): string {
  const cam = cameras.map((c) => c.trim()).filter(Boolean).join(", ");
  const lens = lenses.map((l) => l.trim()).filter(Boolean).join(", ");
  if (cam && lens) return `${cam} · ${lens}`;
  if (cam) return cam;
  if (lens) return lens;
  return fallback?.trim() ?? "";
}

export function formatDevelopmentSummary(process: string, developerOrLab: string): string {
  const p = process.trim();
  const d = developerOrLab.trim();
  if (p && d) return `${p} · ${d}`;
  return p || d;
}

export type ViewMode = "grid" | "strip";
export type ToolMode = "select" | "crop" | "pick" | "reject" | "note";
export type InspectorTab = "film" | "crop" | "mark" | "export";

export type ExportFormat = "png" | "jpeg" | "pdf";
export type ExportResolution = "web2400" | "print300" | "archival600";

export interface ExportRequest {
  output_path: string;
  format: ExportFormat;
  resolution: ExportResolution;
}

export interface ExportResult {
  output_path: string;
  width: number;
  height: number;
  bytes_written: number;
}

export type ExportProgressStage = "frames" | "compose" | "encode" | "done";

export interface ExportProgressEvent {
  stage: ExportProgressStage;
  completed: number;
  total: number;
  percent: number;
  message: string;
}

export interface RelinkReport {
  relinked_count: number;
  still_missing_count: number;
  matched_frame_ids: string[];
}

export interface FolderRelinkResponse {
  project: WsheetProject;
  report: RelinkReport;
}

export interface ReceiverStatus {
  listening: boolean;
  endpoint: string;
  version: string;
}

export interface RecentCatalogEntry {
  path: string;
  name: string;
  exists: boolean;
  is_package: boolean;
}

export interface CatalogInfo {
  library_dir: string;
  catalog_name: string;
  total_sheets: number;
  years: number[];
  recent_catalogs: RecentCatalogEntry[];
}

export type StartupCatalogState = "ready" | "first_run" | "missing";

export interface StartupCatalogStatus {
  status: StartupCatalogState;
  expected_path: string;
  default_parent_dir: string;
  default_catalog_name: string;
  catalog_info: CatalogInfo | null;
  recent_catalogs: RecentCatalogEntry[];
}

export interface CatalogFilter {
  year?: number | null;
  month?: number | null;
  date?: string | null;
  camera?: string | null;
  lens?: string | null;
  film_stock_id?: string | null;
  development_process?: string | null;
  developer_or_lab?: string | null;
  search_query?: string | null;
}

export interface CatalogSheetEntry {
  id: string;
  roll_title: string;
  primary_date: string;
  dates_display: string;
  shot_dates: string[];
  date_entries?: Record<string, DateSessionEntry>;
  cameras: string[];
  lenses: string[];
  film_stock_id: string;
  format: string;
  development_process: string;
  developer_or_lab: string;
  cut_count: number;
  picked_count: number;
  rejected_count: number;
  wsheet_path: string;
  thumb_path: string | null;
  updated_at: string;
}

export interface CatalogFacets {
  years: number[];
  cameras: string[];
  lenses: string[];
  film_stock_ids: string[];
  development_processes: string[];
  developers_or_labs: string[];
  date_notes?: string[];
}

export interface RescanReport {
  indexed_count: number;
  removed_count: number;
}

export interface ExternalEditorApp {
  name: string;
  path: string;
  is_custom: boolean;
}

export const MARKER_COLOR_HEX: Record<MarkerColor, string> = {
  red: "#E5484D",
  amber: "#E09F3E",
  white: "#F2F2EE",
  green: "#46C37B",
};

export const MARKER_COLOR_HEX_LIGHT_SURFACE: Record<MarkerColor, string> = {
  red: "#B8242A",
  amber: "#9C5B08",
  white: "#2A2A32",
  green: "#1E7A48",
};

function formatShortIsoDate(iso: string, multiYear: boolean): string {
  const clean = iso.trim();
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(clean);
  if (!m) return clean;
  return multiYear ? `${m[1].slice(2)}/${m[2]}/${m[3]}` : `${m[2]}/${m[3]}`;
}

export function truncateDateNote(raw: string | null | undefined, maxChars = 18): string {
  const clean = raw?.trim() ?? "";
  if (!clean) return "";
  const chars = Array.from(clean);
  if (chars.length <= maxChars) return clean;
  return `${chars.slice(0, Math.max(0, maxChars - 1)).join("")}…`;
}

export function deterministicSeedFromString(s: string): number {
  let h = 2166136261 >>> 0;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619) >>> 0;
  }
  return h || 1337;
}

/**
 * Smart Diff engine for analog split lines and single-cut exception ticks.
 * Matches `src-tauri/src/exporter.rs::compute_cut_markings` 1:1.
 */
export function computeCutMarkings(project: WsheetProject): ComputedCutMarking[] {
  if (project.options.show_split_and_cut_marks === false) return [];
  const frames = project.frames;
  if (frames.length === 0) return [];

  const rollDefaults = getRollMetadataDefaults(project);
  const effectiveDefaults: RollMetadataDefaults = {
    shot_date: rollDefaults.shot_date ?? (project.shot_date?.trim() || null),
    camera: rollDefaults.camera,
    lens: rollDefaults.lens,
  };

  type EffMeta = { date: string; camera: string; lens: string };
  const defaultMeta: EffMeta = {
    date: effectiveDefaults.shot_date ?? "",
    camera: effectiveDefaults.camera ?? "",
    lens: effectiveDefaults.lens ?? "",
  };

  const eff: EffMeta[] = frames.map((f) => {
    const resolved = getEffectiveFrameMeta(f, effectiveDefaults);
    return {
      date: resolved.shot_date ?? "",
      camera: resolved.camera ?? "",
      lens: resolved.lens ?? "",
    };
  });

  const yearSet = new Set<string>();
  for (const e of eff) {
    const m = /^(\d{4})-/.exec(e.date);
    if (m) yearSet.add(m[1]);
  }
  const multiYear = yearSet.size > 1;

  const dateNoteFor = (dateStr: string): string =>
    truncateDateNote(project.date_entries?.[dateStr]?.note, 18);

  const sameMeta = (a: EffMeta, b: EffMeta): boolean =>
    a.date === b.date && a.camera === b.camera && a.lens === b.lens;

  const diffFields = (prev: EffMeta, curr: EffMeta, includeDateNote: boolean): string[] => {
    const out: string[] = [];
    if (curr.date !== prev.date && curr.date) {
      out.push(formatShortIsoDate(curr.date, multiYear));
      if (includeDateNote) {
        const dn = dateNoteFor(curr.date);
        if (dn) out.push(dn);
      }
    }
    if (curr.camera !== prev.camera && curr.camera) {
      out.push(curr.camera);
    }
    if (curr.lens !== prev.lens && curr.lens) {
      out.push(curr.lens);
    }
    return out;
  };

  const manualByFrame = new Map<string, SplitMarker>();
  for (const sm of project.split_markers ?? []) {
    if (!manualByFrame.has(sm.before_frame_id)) {
      manualByFrame.set(sm.before_frame_id, sm);
    }
  }

  const results: ComputedCutMarking[] = [];
  let baseline: EffMeta = defaultMeta;

  for (let i = 0; i < frames.length; i++) {
    const frame = frames[i];
    const curr = eff[i];
    const manual = manualByFrame.get(frame.id) ?? null;
    const hasManualLabel = Boolean(manual && manual.label.trim().length > 0);
    const isRunStart = i + 1 < frames.length && sameMeta(curr, eff[i + 1]);

    if (i === 0) {
      const changedFromDefault = diffFields(defaultMeta, curr, !hasManualLabel);
      if (manual) {
        const parts: string[] = [];
        const cleanManual = manual.label.trim();
        if (cleanManual) parts.push(cleanManual);
        parts.push(...changedFromDefault);
        let label = parts.join(" · ");
        if (changedFromDefault.length > 0 && label && !label.includes("→")) {
          label = `${label} →`;
        }
        results.push({
          frameId: frame.id,
          frameIndex: i,
          kind: "split",
          label,
          color: manual.color,
          seed: manual.seed || deterministicSeedFromString(manual.id),
          isManual: true,
          manualMarkerId: manual.id,
        });
        baseline = curr;
      } else if (!sameMeta(curr, defaultMeta)) {
        if (isRunStart) {
          results.push({
            frameId: frame.id,
            frameIndex: i,
            kind: "split",
            label: changedFromDefault.length > 0 ? `${changedFromDefault.join(" · ")} →` : "",
            color: "amber",
            seed: deterministicSeedFromString(`auto-split-${frame.id}`),
            isManual: false,
            manualMarkerId: null,
          });
          baseline = curr;
        } else {
          results.push({
            frameId: frame.id,
            frameIndex: i,
            kind: "tick",
            label: changedFromDefault.join(" · "),
            color: "amber",
            seed: deterministicSeedFromString(`auto-tick-${frame.id}`),
            isManual: false,
            manualMarkerId: null,
          });
          baseline = defaultMeta;
        }
      } else {
        baseline = curr;
      }
      continue;
    }

    const changed = diffFields(baseline, curr, !hasManualLabel);

    if (manual) {
      const parts: string[] = [];
      const cleanManual = manual.label.trim();
      if (cleanManual) parts.push(cleanManual);
      parts.push(...changed);
      let label = parts.join(" · ");
      if (changed.length > 0 && label && !label.includes("→")) {
        label = `${label} →`;
      }
      results.push({
        frameId: frame.id,
        frameIndex: i,
        kind: "split",
        label,
        color: manual.color,
        seed: manual.seed || deterministicSeedFromString(manual.id),
        isManual: true,
        manualMarkerId: manual.id,
      });
      if (!sameMeta(curr, baseline)) {
        baseline = curr;
      }
      continue;
    }

    if (sameMeta(curr, baseline)) {
      continue;
    }

    if (isRunStart) {
      results.push({
        frameId: frame.id,
        frameIndex: i,
        kind: "split",
        label: changed.length > 0 ? `${changed.join(" · ")} →` : "",
        color: "amber",
        seed: deterministicSeedFromString(`auto-split-${frame.id}`),
        isManual: false,
        manualMarkerId: null,
      });
      baseline = curr;
    } else {
      // Single-cut isolated exception: draw mini tick and keep running baseline intact
      results.push({
        frameId: frame.id,
        frameIndex: i,
        kind: "tick",
        label: changed.join(" · "),
        color: "amber",
        seed: deterministicSeedFromString(`auto-tick-${frame.id}`),
        isManual: false,
        manualMarkerId: null,
      });
    }
  }

  return results;
}

export const FORMAT_META: Record<
  FilmFormat,
  {
    label: string;
    short: string;
    is120: boolean;
    isVerticalStrip?: boolean;
    aspect: number;
    layouts: SheetLayout[];
    cutPresets: number[];
  }
> = {
  "135": {
    label: "135 (35mm)",
    short: "135",
    is120: false,
    aspect: 36 / 24,
    layouts: [
      { preset_id: "6x6", cols: 6, rows: 6, target_frame_count: null },
      { preset_id: "5x7", cols: 5, rows: 7, target_frame_count: null },
      { preset_id: "6x4", cols: 6, rows: 4, target_frame_count: null },
    ],
    cutPresets: [12, 24, 27, 36, 38],
  },
  "135_xpan": {
    label: "135 · XPan (65×24)",
    short: "XPAN",
    is120: false,
    aspect: 65 / 24,
    layouts: [
      { preset_id: "3x7", cols: 3, rows: 7, target_frame_count: null },
      { preset_id: "3x4", cols: 3, rows: 4, target_frame_count: null },
    ],
    cutPresets: [12, 21],
  },
  "120_6x45": {
    label: "120 · 6×4.5",
    short: "6×4.5",
    is120: true,
    aspect: 41.5 / 56,
    layouts: [{ preset_id: "4x4", cols: 4, rows: 4, target_frame_count: null }],
    cutPresets: [15, 16],
  },
  "120_6x6": {
    label: "120 · 6×6",
    short: "6×6",
    is120: true,
    aspect: 1.0,
    layouts: [{ preset_id: "3x4", cols: 3, rows: 4, target_frame_count: null }],
    cutPresets: [12],
  },
  "120_6x7": {
    label: "120 · 6×7",
    short: "6×7",
    is120: true,
    aspect: 70 / 56,
    layouts: [{ preset_id: "2x5", cols: 2, rows: 5, target_frame_count: null }],
    cutPresets: [10],
  },
  "120_6x9": {
    label: "120 · 6×9",
    short: "6×9",
    is120: true,
    aspect: 84 / 56,
    layouts: [{ preset_id: "2x4", cols: 2, rows: 4, target_frame_count: null }],
    cutPresets: [8],
  },
  "120_6x12": {
    label: "120 · 6×12",
    short: "6×12",
    is120: true,
    aspect: 112 / 56,
    layouts: [{ preset_id: "1x6", cols: 1, rows: 6, target_frame_count: null }],
    cutPresets: [6],
  },
  "120_6x17": {
    label: "120 · 6×17",
    short: "6×17",
    is120: true,
    aspect: 168 / 56,
    layouts: [{ preset_id: "1x4", cols: 1, rows: 4, target_frame_count: null }],
    cutPresets: [4],
  },
  "120_p27": {
    label: "120 · P27 (22×56)",
    short: "P27",
    is120: true,
    aspect: 22 / 56,
    layouts: [{ preset_id: "7x4", cols: 7, rows: 4, target_frame_count: null }],
    cutPresets: [27, 28],
  },
  "120_p27_ccw": {
    label: "120 · P27 CCW (56×22)",
    short: "P27 CCW",
    is120: true,
    isVerticalStrip: true,
    aspect: 56 / 22,
    layouts: [{ preset_id: "7x4", cols: 7, rows: 4, target_frame_count: null }],
    cutPresets: [27, 28],
  },
};

export function isVerticalStripFormat(format: FilmFormat): boolean {
  return Boolean(FORMAT_META[format]?.isVerticalStrip);
}

export function hash32(x: number): number {
  let n = x | 0;
  n = Math.imul(n ^ (n >>> 16), 0x7feb352d);
  n = Math.imul(n ^ (n >>> 15), 0x846ca68b);
  n = n ^ (n >>> 16);
  return n >>> 0;
}

export function hashUnit(seed: number): number {
  return (hash32(seed) & 0x00ffffff) / 16777215;
}

/** Formats a Date in the user's local timezone as YYYY-MM-DD (avoids UTC day-shift in KST mornings). */
export function formatLocalIsoDate(d: Date = new Date()): string {
  const year = d.getFullYear();
  const month = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

/** Returns true when a keyboard event is part of an active IME composition (including macOS WKWebView keyCode 229). */
export function isImeComposing(
  e: { isComposing?: boolean; keyCode?: number; nativeEvent?: { isComposing?: boolean; keyCode?: number } },
): boolean {
  const native = e.nativeEvent ?? e;
  return Boolean(native.isComposing || e.isComposing || native.keyCode === 229 || e.keyCode === 229);
}

/** Validates a user-entered .wcat catalog name across macOS & Windows filesystems. */
export function validateCatalogName(rawName: string): string | null {
  // eslint-disable-next-line no-control-regex
  if (/[/\\:<>?"|*\x00-\x1f]/.test(rawName)) {
    return '카탈로그 이름에 / \\ : < > ? " | * 문자는 사용할 수 없습니다.';
  }
  const trimmed = rawName.trim();
  if (!trimmed) return null;
  if (
    trimmed === "." ||
    trimmed === ".." ||
    trimmed.toLowerCase() === ".wcat" ||
    /[. ]$/.test(rawName)
  ) {
    return "유효한 카탈로그 이름을 입력하세요.";
  }
  return null;
}

/** Builds a preview path `<location>/<name>.wcat` for catalog creation UIs. */
export function formatCatalogPackagePreview(
  location: string,
  rawName: string,
  fallbackName = "WarmSheet Library",
): string {
  const trimmedName = rawName.trim();
  const baseName = trimmedName || fallbackName;
  const pkgName = baseName.toLowerCase().endsWith(".wcat") ? baseName : `${baseName}.wcat`;
  const cleanDir = location.trim();
  if (!cleanDir) return pkgName;
  const withoutTrailing = cleanDir.length > 1 ? cleanDir.replace(/[/\\]+$/, "") : cleanDir;
  if (withoutTrailing === "/") return `/${pkgName}`;
  return `${withoutTrailing}/${pkgName}`;
}
