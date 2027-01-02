import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ChevronLeft, ChevronRight, ImagePlus } from "lucide-react";
import {
  createCatalogPackage,
  deleteCustomFilmPreset,
  detectRollBurnBleed,
  exportContactSheet,
  getCatalogFacets,
  getCatalogInfo,
  getFilmPresets,
  getProject,
  getReceiverStatus,
  getStartupCatalogStatus,
  importImages,
  isTauriRuntime,
  listInstalledImageEditors,
  newProject,
  openCatalogPackage,
  openCatalogPackageDialog,
  openFileWithApp,
  openLegacyCatalogFolderDialog,
  openWsheetDialog,
  openWsheetProject,
  pickApplicationDialog,
  pickFolderDialog,
  pickImageFilesDialog,
  pickSingleImageDialog,
  relinkFolderBatch,
  relinkSingleFrame,
  removeRecentCatalog,
  revealCatalogInFinder,
  revealFileInFinder,
  saveCustomFilmPreset,
  saveExportDialog,
  saveSheetToCatalog,
  saveWsheetDialog,
  saveWsheetProject,
  subscribeCatalogSwitched,
  subscribeExportProgress,
  subscribeFileDrop,
  subscribeImportProgress,
  subscribeOpenAbout,
  subscribeOpenManual,
  subscribeWarmscanEvents,
  updateProject,
  type ImportProgressEvent,
} from "./api";
import { CatalogView } from "./components/CatalogView";
import { CutFloatingRibbon, type RibbonAnchor } from "./components/CutFloatingRibbon";
import { FilmStrip } from "./components/FilmStrip";
import { FrameContextMenu } from "./components/FrameContextMenu";
import { HandwrittenNote } from "./components/GreasePencilOverlay";
import { Inspector } from "./components/Inspector";
import {
  LoupeOverlay,
  type LoupeCursorState,
  type LoupeMagnification,
} from "./components/LoupeOverlay";
import { ManualModal } from "./components/ManualModal";
import { SplashScreen, type SplashPhase } from "./components/SplashScreen";
import { TopBar, type AppMode } from "./components/TopBar";
import {
  FORMAT_META,
  computeCutMarkings,
  deterministicSeedFromString,
  formatCameraLensSummary,
  formatDatesSummary,
  formatDevelopmentSummary,
  formatLocalIsoDate,
  getRollMetadataDefaults,
  isImeComposing,
  isVerticalStripFormat,
  normalizeFrameMetaAgainstDefaults,
  rowAlignRightForLayout,
  rowRangeForLayout,
  totalRowsForLayout,
  type CatalogFacets,
  type CatalogInfo,
  type CatalogSheetEntry,
  type DateSessionEntry,
  type ExportFormat,
  type ExportProgressEvent,
  type ExportResolution,
  type ExportResult,
  type ExternalEditorApp,
  type FilmFormat,
  type FilmStockPreset,
  type FrameCrop,
  type FrameItem,
  type InspectorTab,
  type MarkerColor,
  type MarkerKind,
  type MarkerNote,
  type NoteAnchor,
  type NoteFontFamily,
  type OverrideScope,
  type ReceiverStatus,
  type RollBurnDetection,
  type SheetLayout,
  type SplitMarker,
  type StartupCatalogStatus,
  type ToolMode,
  type ViewMode,
  type WsheetProject,
} from "./types";

const FALLBACK_PRESET: FilmStockPreset = {
  id: "kodak-portra-400",
  name: "Kodak Portra 400",
  manufacturer: "Kodak",
  category: "color_negative",
  rebate_label: "KODAK PORTRA 400",
  secondary_code: "5056 · 6056",
  fallback_label: null,
  blank_rebate: false,
  base_color: "#29180E",
  base_clear_pet: false,
  text_color: "#EBA84A",
  glow_color: "#FF9F2E",
  glow_strength: 0.55,
  perf_style: "ks",
  barcode_style: "dx135",
  color_patch_style: "kodak_rgb_dots",
  keykode_prefix: null,
  has_zero_frame_dots: false,
  has_half_frame_indices: true,
  bold_frame_indices: false,
  font_style: "kodak_gothic",
  is_custom: false,
};

function createEmptyProject(): WsheetProject {
  const today = formatLocalIsoDate();
  const id =
    typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
      ? crypto.randomUUID()
      : `ws-${Date.now()}`;
  return {
    id,
    schema_version: 1,
    roll_title: "ROLL 001 — UNTITLED",
    shot_date: today,
    shot_dates: [today],
    date_entries: {},
    film_stock_id: "kodak-portra-400",
    format: "135",
    layout: {
      preset_id: "6x6",
      cols: 6,
      rows: 6,
      target_frame_count: null,
      cut_anchor: "start",
    },
    camera_lens: "Leica M6 · 35mm f/2 Summicron",
    cameras: ["Leica M6"],
    lenses: ["35mm f/2 Summicron"],
    development_process: "C-41",
    developer_or_lab: "",
    scanner_model: "Nikon Coolscan 5000 ED",
    negative_engine: "Warmscan Engine v2",
    lab_look: "Frontier Neutral",
    cut_count: 0,
    picked_count: 0,
    rejected_count: 0,
    frames: [],
    notes: [],
    split_markers: [],
    options: {
      analog_feel: true,
      paper_texture: false,
      plain_stamp: true,
      show_blank_rebate_numbers: false,
      show_header_metadata: true,
      show_split_and_cut_marks: true,
      surface: "darkroom",
      strip_render_mode: "contact_print",
      burn_bleed_mode: "auto",
      leader_burn_width: null,
      tail_burn_width: null,
      burn_feather: 0.09,
      burn_halation: 0.6,
    },
    project_path: null,
  };
}

function pushUniqueTrimmed(arr: string[], raw: string | null | undefined) {
  const clean = raw?.trim() ?? "";
  if (!clean) return;
  if (!arr.includes(clean)) arr.push(clean);
}

function recomputeStats(proj: WsheetProject): WsheetProject {
  const shotDates: string[] = [];
  for (const d of proj.shot_dates ?? []) pushUniqueTrimmed(shotDates, d);
  if (shotDates.length === 0 && proj.shot_date?.trim()) {
    for (const part of proj.shot_date.replace(/[—–]/g, ",").split(",")) {
      pushUniqueTrimmed(shotDates, part);
    }
  }

  const cameras: string[] = [];
  for (const c of proj.cameras ?? []) pushUniqueTrimmed(cameras, c);
  const lenses: string[] = [];
  for (const l of proj.lenses ?? []) pushUniqueTrimmed(lenses, l);
  if (cameras.length === 0 && lenses.length === 0 && proj.camera_lens?.trim()) {
    const parts = proj.camera_lens.split("·");
    if (parts[0]) {
      for (const c of parts[0].split(",")) pushUniqueTrimmed(cameras, c);
    }
    if (parts.length > 1) {
      for (const seg of parts.slice(1)) {
        for (const l of seg.split(",")) pushUniqueTrimmed(lenses, l);
      }
    }
  }

  const rawFrames = proj.frames.map((f, i) => {
    const sd = f.shot_date?.trim() || null;
    const cam = f.camera?.trim() || null;
    const lens = f.lens?.trim() || null;
    if (sd) pushUniqueTrimmed(shotDates, sd);
    if (cam) pushUniqueTrimmed(cameras, cam);
    if (lens) pushUniqueTrimmed(lenses, lens);
    return {
      ...f,
      index: i,
      frame_number: f.frame_number || String(i + 1),
      shot_date: sd,
      camera: cam,
      lens,
    };
  });

  // Preserve shotDates[0] / cameras[0] / lenses[0] as roll defaults and normalize
  // frame fields matching roll defaults back to null (inherited default).
  const defaultDate = shotDates[0] ?? null;
  const defaultCamera = cameras[0] ?? null;
  const defaultLens = lenses[0] ?? null;
  const frames = rawFrames.map((f) => ({
    ...f,
    shot_date: f.shot_date && defaultDate && f.shot_date === defaultDate ? null : f.shot_date,
    camera: f.camera && defaultCamera && f.camera === defaultCamera ? null : f.camera,
    lens: f.lens && defaultLens && f.lens === defaultLens ? null : f.lens,
  }));

  const dateEntries: Record<string, DateSessionEntry> = {};
  for (const [rawKey, entry] of Object.entries(proj.date_entries ?? {})) {
    const key = rawKey.trim();
    if (!key || !entry) continue;
    const note = entry.note ?? "";
    const hasLat = typeof entry.lat === "number" && Number.isFinite(entry.lat);
    const hasLng = typeof entry.lng === "number" && Number.isFinite(entry.lng);
    const hasValue = note.trim().length > 0 || hasLat || hasLng;
    if (!hasValue) continue;
    dateEntries[key] = {
      note,
      ...(hasLat ? { lat: entry.lat } : {}),
      ...(hasLng ? { lng: entry.lng } : {}),
    };
  }

  const picked = frames.filter((f) => f.marker.kind === "pick").length;
  const rejected = frames.filter((f) => f.marker.kind === "reject").length;
  return {
    ...proj,
    shot_dates: shotDates,
    shot_date: formatDatesSummary(shotDates),
    date_entries: dateEntries,
    cameras,
    lenses,
    camera_lens: formatCameraLensSummary(cameras, lenses),
    development_process: proj.development_process ?? "C-41",
    developer_or_lab: proj.developer_or_lab ?? "",
    frames,
    split_markers: proj.split_markers ?? [],
    cut_count: frames.length,
    picked_count: picked,
    rejected_count: rejected,
  };
}

const EMPTY_FACETS: CatalogFacets = {
  years: [],
  cameras: [],
  lenses: [],
  film_stock_ids: [],
  development_processes: [],
  developers_or_labs: [],
  date_notes: [],
};

const LOUPE_SHORTCUT_STORAGE_KEY = "warmsheet.loupeShortcut";
const RESERVED_STUDIO_SHORTCUT_KEYS = new Set(["v", "c", "p", "x", "t", "f", "o", "1", "2"]);
const LOUPE_BLOCKING_OVERLAY_SELECTOR =
  '.loupe-mini-bar, .cut-floating-ribbon, .inline-note-editor, .frame-context-menu, .modal-backdrop, .manual-modal-backdrop, .splash-backdrop, [role="dialog"]';

function loadSavedLoupeShortcut(): string {
  try {
    const saved = window.localStorage.getItem(LOUPE_SHORTCUT_STORAGE_KEY);
    if (saved && saved.trim().length === 1) {
      const normalized = saved.trim().toLowerCase();
      if (!RESERVED_STUDIO_SHORTCUT_KEYS.has(normalized)) {
        return normalized;
      }
    }
  } catch {
    // ignore storage errors
  }
  return "l";
}

function buildRollFilenameSlug(rollTitle: string, fallback: string): string {
  const slug = rollTitle
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}_-]+/gu, "_")
    .replace(/^[_-]+|[_-]+$/g, "");
  return slug || fallback;
}

function mergeSavedPathsIntoCurrent(
  current: WsheetProject,
  saved: WsheetProject,
): WsheetProject {
  const savedById = new Map<string, FrameItem>();
  for (const sf of saved.frames) {
    savedById.set(sf.id, sf);
  }
  return recomputeStats({
    ...current,
    id: current.id || saved.id,
    project_path: saved.project_path,
    frames: current.frames.map((f) => {
      const sf = savedById.get(f.id);
      if (!sf || sf.source_abs_path !== f.source_abs_path) return f;
      return {
        ...f,
        source_rel_path: sf.source_rel_path,
        cached_preview_path: sf.cached_preview_path ?? f.cached_preview_path,
        cached_source_path: sf.cached_source_path ?? f.cached_source_path,
      };
    }),
  });
}

function isGateVisibleInStage(
  gateRect: { left: number; top: number; width: number; height: number },
  stageEl: HTMLElement | null,
): boolean {
  if (gateRect.width <= 0 || gateRect.height <= 0) return false;
  if (!stageEl) return true;
  const sr = stageEl.getBoundingClientRect();
  const right = gateRect.left + gateRect.width;
  const bottom = gateRect.top + gateRect.height;
  return (
    bottom > sr.top + 8 &&
    gateRect.top < sr.bottom - 8 &&
    right > sr.left + 8 &&
    gateRect.left < sr.right - 8
  );
}

type PendingUnsavedAction =
  | { kind: "new" }
  | { kind: "close" }
  | { kind: "catalog"; label: string; run: () => Promise<void> };

export function App() {
  const [appMode, setAppMode] = useState<AppMode>("studio");
  const [project, setProject] = useState<WsheetProject>(createEmptyProject);
  const [presets, setPresets] = useState<FilmStockPreset[]>([FALLBACK_PRESET]);
  const [catalogInfo, setCatalogInfo] = useState<CatalogInfo | null>(null);
  const [catalogFacets, setCatalogFacets] = useState<CatalogFacets>(EMPTY_FACETS);
  const [catalogRefreshTick, setCatalogRefreshTick] = useState(0);
  const [splashVisible, setSplashVisible] = useState(true);
  const [splashFadingOut, setSplashFadingOut] = useState(false);
  const [splashPhase, setSplashPhase] = useState<SplashPhase>("booting");
  const [splashProgress, setSplashProgress] = useState(12);
  const [splashMessage, setSplashMessage] = useState("INITIALIZING WORKSTATION...");
  const [startupStatus, setStartupStatus] = useState<StartupCatalogStatus | null>(null);
  const [splashBusy, setSplashBusy] = useState(false);
  const [splashError, setSplashError] = useState<string | null>(null);
  const [aboutOpen, setAboutOpen] = useState(false);
  const [manualOpen, setManualOpen] = useState(false);
  const splashMountTimeRef = useRef<number>(
    typeof performance !== "undefined" ? performance.now() : Date.now(),
  );
  const splashDismissedRef = useRef<boolean>(false);
  const splashVisibleRef = useRef<boolean>(true);
  splashVisibleRef.current = splashVisible;
  const appModeRef = useRef<AppMode>(appMode);
  appModeRef.current = appMode;
  const [saving, setSaving] = useState(false);
  const [isDirty, setIsDirty] = useState(false);
  const [unsavedModalAction, setUnsavedModalAction] = useState<PendingUnsavedAction | null>(null);
  const [viewMode, setViewMode] = useState<ViewMode>("grid");
  const [activeStripIndex, setActiveStripIndex] = useState<number>(0);
  const [toolMode, setToolMode] = useState<ToolMode>("select");
  const [loupeActive, setLoupeActive] = useState(false);
  const [loupeMag, setLoupeMag] = useState<LoupeMagnification>(4);
  const [loupeOptical, setLoupeOptical] = useState(true);
  const [loupeShortcut, setLoupeShortcut] = useState<string>(loadSavedLoupeShortcut);
  const [recordingLoupeKey, setRecordingLoupeKey] = useState(false);
  const [loupeHoveredFrameId, setLoupeHoveredFrameId] = useState<string | null>(null);
  const loupeCursorRef = useRef<LoupeCursorState>({
    clientX: 0,
    clientY: 0,
    inStage: false,
    hoveredFrameId: null,
  });
  const [activePenColor, setActivePenColor] = useState<MarkerColor>("red");
  const [activeNoteFont, setActiveNoteFont] = useState<NoteFontFamily>("hand");
  const [overrideScope, setOverrideScope] = useState<OverrideScope>("single");
  const [inspectorTab, setInspectorTab] = useState<InspectorTab>("film");
  const [selectedFrameId, setSelectedFrameId] = useState<string | null>(null);
  const [selectedNoteId, setSelectedNoteId] = useState<string | null>(null);
  const [ribbonFrameId, setRibbonFrameId] = useState<string | null>(null);
  const [ribbonAnchor, setRibbonAnchor] = useState<RibbonAnchor | null>(null);
  const [frameContextMenu, setFrameContextMenu] = useState<{
    frameId: string;
    x: number;
    y: number;
  } | null>(null);
  const [installedEditors, setInstalledEditors] = useState<ExternalEditorApp[]>([]);
  const [noteOverlayTick, setNoteOverlayTick] = useState(0);
  const [isDraggingFiles, setIsDraggingFiles] = useState(false);
  const [importProgress, setImportProgress] = useState<{
    completed: number;
    total: number;
    filename: string;
    failedCount?: number;
  } | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const [receiverStatus, setReceiverStatus] = useState<ReceiverStatus>({
    listening: false,
    endpoint: "http://127.0.0.1:47891",
    version: "0.2.3",
  });
  const [exporting, setExporting] = useState(false);
  const [exportProgress, setExportProgress] = useState<ExportProgressEvent | null>(null);
  const [lastExport, setLastExport] = useState<ExportResult | null>(null);
  const [exportError, setExportError] = useState<string | null>(null);
  const [detectedBurn, setDetectedBurn] = useState<RollBurnDetection>({
    leader_ratio: 0,
    tail_ratio: 0,
  });
  const latestProjectRef = useRef<WsheetProject>(project);
  latestProjectRef.current = project;

  // Inline note creation state
  const [pendingNote, setPendingNote] = useState<{
    x: number;
    y: number;
    screenX: number;
    screenY: number;
    anchor: NoteAnchor;
    text: string;
  } | null>(null);

  const lightboxStageRef = useRef<HTMLElement | null>(null);
  const sheetPlateRef = useRef<HTMLDivElement | null>(null);
  const syncTimerRef = useRef<number | null>(null);
  const editRevisionRef = useRef<number>(0);
  const syncedRevisionRef = useRef<number>(0);
  const pendingSyncProjectRef = useRef<WsheetProject | null>(null);
  const inflightSyncPromiseRef = useRef<Promise<void> | null>(null);
  const toastTimerRef = useRef<number | null>(null);
  const activeNoteDragCleanupRef = useRef<(() => void) | null>(null);
  const importBatchStatsRef = useRef<{ added: number; failed: number; lastError: string }>({
    added: 0,
    failed: 0,
    lastError: "",
  });
  const frameCountRef = useRef<number>(project.frames.length);
  frameCountRef.current = project.frames.length;
  const hasUnsaved = isDirty || (project.frames.length > 0 && !project.project_path);
  const hasUnsavedRef = useRef<boolean>(hasUnsaved);
  hasUnsavedRef.current = hasUnsaved;
  const allowCloseRef = useRef<boolean>(false);

  const closeRibbon = useCallback(() => {
    setRibbonFrameId(null);
    setRibbonAnchor(null);
  }, []);

  const openRibbon = useCallback(
    (
      frameId: string,
      rect: { left: number; top: number; width: number; height: number },
    ) => {
      setRibbonFrameId(frameId);
      setRibbonAnchor(
        isGateVisibleInStage(rect, lightboxStageRef.current) ? { frameId, rect } : null,
      );
    },
    [],
  );

  const toggleToolMode = useCallback((tool: ToolMode) => {
    setToolMode((prev) => (tool === "select" ? "select" : prev === tool ? "select" : tool));
  }, []);

  const showToast = useCallback((msg: string) => {
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    setToast(msg);
    toastTimerRef.current = window.setTimeout(() => {
      toastTimerRef.current = null;
      setToast((curr) => (curr === msg ? null : curr));
    }, 3200);
  }, []);

  const cancelPendingSync = useCallback(() => {
    if (syncTimerRef.current !== null) {
      window.clearTimeout(syncTimerRef.current);
      syncTimerRef.current = null;
    }
    pendingSyncProjectRef.current = null;
  }, []);

  const scheduleProjectSync = useCallback((snapshot: WsheetProject, targetRev: number) => {
    if (!isTauriRuntime()) return;
    pendingSyncProjectRef.current = snapshot;
    if (syncTimerRef.current !== null) {
      window.clearTimeout(syncTimerRef.current);
    }
    syncTimerRef.current = window.setTimeout(() => {
      syncTimerRef.current = null;
      const toSend = pendingSyncProjectRef.current;
      pendingSyncProjectRef.current = null;
      if (!toSend) return;
      const p = updateProject(toSend)
        .then(() => {
          if (syncedRevisionRef.current < targetRev) {
            syncedRevisionRef.current = targetRev;
          }
        })
        .catch(() => {})
        .finally(() => {
          if (inflightSyncPromiseRef.current === p) {
            inflightSyncPromiseRef.current = null;
          }
        });
      inflightSyncPromiseRef.current = p;
    }, 120);
  }, []);

  const flushPendingSync = useCallback(async (): Promise<void> => {
    if (!isTauriRuntime()) {
      cancelPendingSync();
      return;
    }
    if (syncTimerRef.current !== null) {
      window.clearTimeout(syncTimerRef.current);
      syncTimerRef.current = null;
    }
    const snapshot = pendingSyncProjectRef.current;
    pendingSyncProjectRef.current = null;
    const prevInflight = inflightSyncPromiseRef.current;
    if (prevInflight) {
      await prevInflight.catch(() => {});
    }
    if (snapshot) {
      const targetRev = editRevisionRef.current;
      const p = updateProject(snapshot)
        .then(() => {
          if (syncedRevisionRef.current < targetRev) {
            syncedRevisionRef.current = targetRev;
          }
        })
        .catch(() => {})
        .finally(() => {
          if (inflightSyncPromiseRef.current === p) {
            inflightSyncPromiseRef.current = null;
          }
        });
      inflightSyncPromiseRef.current = p;
      await p;
    }
  }, [cancelPendingSync]);

  const hasUnsyncedFrontendEdits = useCallback((): boolean => {
    return (
      syncTimerRef.current !== null ||
      pendingSyncProjectRef.current !== null ||
      inflightSyncPromiseRef.current !== null ||
      editRevisionRef.current !== syncedRevisionRef.current
    );
  }, []);

  useEffect(() => {
    return () => {
      if (syncTimerRef.current !== null) {
        window.clearTimeout(syncTimerRef.current);
        syncTimerRef.current = null;
      }
      pendingSyncProjectRef.current = null;
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
        toastTimerRef.current = null;
      }
      activeNoteDragCleanupRef.current?.();
    };
  }, []);

  const refreshCatalogMeta = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      const [info, facets] = await Promise.all([getCatalogInfo(), getCatalogFacets()]);
      setCatalogInfo(info);
      setCatalogFacets(facets);
      setCatalogRefreshTick((t) => t + 1);
    } catch (err) {
      console.error("Catalog metadata refresh error:", err);
    }
  }, []);

  const dismissSplashSmoothly = useCallback((respectMinDuration: boolean) => {
    if (splashDismissedRef.current) return;
    splashDismissedRef.current = true;
    const now = typeof performance !== "undefined" ? performance.now() : Date.now();
    const elapsed = now - splashMountTimeRef.current;
    const waitMs = respectMinDuration ? Math.max(0, 900 - elapsed) : 0;
    window.setTimeout(() => {
      setSplashFadingOut(true);
      window.setTimeout(() => {
        setSplashVisible(false);
      }, 280);
    }, waitMs);
  }, []);

  const applyCatalogSwitchResult = useCallback(
    async (info: CatalogInfo, customToast?: string) => {
      cancelPendingSync();
      setCatalogInfo(info);
      if (isTauriRuntime()) {
        try {
          const [freshProj, freshFacets] = await Promise.all([
            getProject(),
            getCatalogFacets().catch(() => EMPTY_FACETS),
          ]);
          cancelPendingSync();
          const normalized = recomputeStats(freshProj);
          latestProjectRef.current = normalized;
          syncedRevisionRef.current = editRevisionRef.current;
          setProject(normalized);
          setCatalogFacets(freshFacets);
        } catch (err) {
          console.error("Catalog switch sync error:", err);
        }
      }
      setIsDirty(false);
      setUnsavedModalAction(null);
      setSelectedFrameId(null);
      setSelectedNoteId(null);
      closeRibbon();
      setFrameContextMenu(null);
      setPendingNote(null);
      setLastExport(null);
      setExportError(null);
      setExportProgress(null);
      setActiveStripIndex(0);
      setCatalogRefreshTick((t) => t + 1);
      if (!splashDismissedRef.current) {
        setSplashPhase("ready");
        setSplashProgress(100);
        setSplashMessage(`CATALOG READY · ${info.catalog_name}`);
        setSplashError(null);
        dismissSplashSmoothly(false);
      }
      showToast(customToast ?? `카탈로그 전환됨: ${info.catalog_name} (${info.total_sheets}개 롤)`);
    },
    [cancelPendingSync, closeRibbon, dismissSplashSmoothly, showToast],
  );

  const commitProject = useCallback(
    (updater: (prev: WsheetProject) => WsheetProject) => {
      const next = recomputeStats(updater(latestProjectRef.current));
      latestProjectRef.current = next;
      editRevisionRef.current += 1;
      const rev = editRevisionRef.current;
      setIsDirty(true);
      setProject(next);
      scheduleProjectSync(next, rev);
    },
    [scheduleProjectSync],
  );

  const runImportPaths = useCallback(
    async (paths: string[], initialLabel = "준비 중...") => {
      if (paths.length === 0) return;
      await flushPendingSync();
      const beforeCount = frameCountRef.current;
      importBatchStatsRef.current = { added: 0, failed: 0, lastError: "" };
      setImportProgress({
        completed: 0,
        total: paths.length,
        filename: initialLabel,
        failedCount: 0,
      });
      try {
        const updated = await importImages(paths);
        const normalized = recomputeStats(updated);
        latestProjectRef.current = normalized;
        syncedRevisionRef.current = editRevisionRef.current;
        setProject(normalized);
        const actualAdded = Math.max(
          importBatchStatsRef.current.added,
          normalized.frames.length - beforeCount,
        );
        const failedCount = importBatchStatsRef.current.failed;
        if (actualAdded > 0) {
          setIsDirty(true);
          showToast(
            failedCount > 0
              ? `${actualAdded}컷 임포트 완료 (${failedCount}건 실패)`
              : `${actualAdded}컷 임포트 완료`,
          );
        } else {
          showToast(
            importBatchStatsRef.current.lastError
              ? `임포트 실패: ${importBatchStatsRef.current.lastError}`
              : "임포트된 이미지가 없습니다.",
          );
        }
      } catch (err) {
        showToast(`임포트 실패: ${String(err)}`);
      } finally {
        setImportProgress(null);
      }
    },
    [flushPendingSync, showToast],
  );

  // Initial load & Tauri listeners (staged splash boot + startup catalog check)
  useEffect(() => {
    if (!isTauriRuntime()) {
      setSplashPhase("ready");
      setSplashProgress(100);
      setSplashMessage("PREVIEW RUNTIME READY");
      dismissSplashSmoothly(true);
      return;
    }

    let cancelled = false;
    void (async () => {
      try {
        setSplashProgress(20);
        setSplashMessage("LOADING 43 FILM STOCK PRESETS...");
        const [loadedPresets, loadedProj, editors] = await Promise.all([
          getFilmPresets(),
          getProject(),
          listInstalledImageEditors().catch(() => []),
        ]);
        if (cancelled) return;
        if (loadedPresets.length > 0) setPresets(loadedPresets);
        const initialProj = recomputeStats(loadedProj);
        latestProjectRef.current = initialProj;
        syncedRevisionRef.current = editRevisionRef.current;
        setProject(initialProj);
        setInstalledEditors(editors);

        setSplashProgress(55);
        setSplashMessage("CHECKING CATALOG ARCHIVE...");
        const startup = await getStartupCatalogStatus();
        if (cancelled) return;
        setStartupStatus(startup);

        const status = await getReceiverStatus().catch(() => ({
          listening: false,
          endpoint: "http://127.0.0.1:47891",
          version: "0.2.3",
        }));
        if (cancelled) return;
        setReceiverStatus(status);

        if (startup.status === "first_run") {
          setSplashPhase("first_run");
          setSplashProgress(100);
          setSplashMessage("SELECT OR CREATE A CATALOG");
          return;
        }
        if (startup.status === "missing") {
          setSplashPhase("missing");
          setSplashProgress(100);
          setSplashMessage("CATALOG NOT FOUND");
          return;
        }

        // Ready state: hydrate catalog info & facets then fade out smoothly
        setSplashProgress(82);
        setSplashMessage("INDEXING CATALOG FACETS...");
        const [info, facets] = await Promise.all([
          startup.catalog_info ? Promise.resolve(startup.catalog_info) : getCatalogInfo().catch(() => null),
          getCatalogFacets().catch(() => EMPTY_FACETS),
        ]);
        if (cancelled) return;
        setCatalogInfo(info);
        setCatalogFacets(facets);
        setSplashPhase("ready");
        setSplashProgress(100);
        setSplashMessage(
          status.listening ? "WARMSCAN RECEIVER READY" : "WORKSTATION READY",
        );
        dismissSplashSmoothly(true);
      } catch (err) {
        console.error("WarmSheet init error:", err);
        if (!cancelled) {
          setSplashPhase("ready");
          setSplashProgress(100);
          setSplashMessage("WORKSTATION READY");
          dismissSplashSmoothly(true);
        }
      }
    })();

    // Poll receiver readiness once shortly after startup
    const statusTimer = window.setTimeout(() => {
      void getReceiverStatus()
        .then((s) => {
          if (!cancelled) setReceiverStatus(s);
        })
        .catch(() => {});
    }, 900);

    let unlisteners: Array<() => void> = [];
    void subscribeWarmscanEvents({
      onProjectUpdated: (updated) => {
        if (cancelled) return;
        const prev = latestProjectRef.current;
        const isFullReplacement =
          updated.frames.length === 0 ||
          Boolean(updated.id && prev.id && updated.id !== prev.id);

        if (isFullReplacement) {
          cancelPendingSync();
          const normalized = recomputeStats(updated);
          latestProjectRef.current = normalized;
          syncedRevisionRef.current = editRevisionRef.current;
          setProject(normalized);
          setSelectedFrameId(null);
          setSelectedNoteId(null);
          closeRibbon();
          setFrameContextMenu(null);
          setPendingNote(null);
          setActiveStripIndex(0);
          if (normalized.frames.length > 0) {
            setIsDirty(true);
          }
          return;
        }

        if (!hasUnsyncedFrontendEdits() && prev.frames.length === 0) {
          const normalized = recomputeStats(updated);
          latestProjectRef.current = normalized;
          setProject(normalized);
          return;
        }

        // Preserve frontend roll metadata, options, notes, split_markers, and existing frame edits;
        // only append any newly ingested frames not yet present in frontend state.
        const existingIds = new Set(prev.frames.map((f) => f.id));
        const newFrames = updated.frames.filter((f) => !existingIds.has(f.id));
        if (newFrames.length > 0) {
          const next = recomputeStats({
            ...prev,
            frames: [...prev.frames, ...newFrames],
          });
          latestProjectRef.current = next;
          setProject(next);
          if (hasUnsyncedFrontendEdits()) {
            scheduleProjectSync(next, editRevisionRef.current);
          }
        }
      },
      onFrameIngested: (frame) => {
        if (cancelled) return;
        const prev = latestProjectRef.current;
        if (!prev.frames.some((f) => f.id === frame.id)) {
          const next = recomputeStats({
            ...prev,
            frames: [...prev.frames, frame],
          });
          latestProjectRef.current = next;
          setProject(next);
          if (hasUnsyncedFrontendEdits()) {
            scheduleProjectSync(next, editRevisionRef.current);
          }
        }
        setIsDirty(true);
        showToast(`Warmscan live ingest: #${frame.frame_number} (${frame.original_filename})`);
      },
      onSessionStarted: (proj) => {
        if (cancelled) return;
        const prev = latestProjectRef.current;
        if (proj.frames.length === 0 || !hasUnsyncedFrontendEdits()) {
          cancelPendingSync();
          const normalized = recomputeStats(proj);
          latestProjectRef.current = normalized;
          syncedRevisionRef.current = editRevisionRef.current;
          setProject(normalized);
          if (proj.frames.length === 0) {
            setSelectedFrameId(null);
            setSelectedNoteId(null);
            closeRibbon();
            setFrameContextMenu(null);
            setPendingNote(null);
            setActiveStripIndex(0);
          }
        } else {
          const existingIds = new Set(prev.frames.map((f) => f.id));
          const extraFrames = proj.frames.filter((f) => !existingIds.has(f.id));
          if (extraFrames.length > 0) {
            const merged = recomputeStats({
              ...prev,
              frames: [...prev.frames, ...extraFrames],
            });
            latestProjectRef.current = merged;
            setProject(merged);
            scheduleProjectSync(merged, editRevisionRef.current);
          }
        }
        setIsDirty(true);
        showToast(`Warmscan session started: ${proj.roll_title}`);
      },
    }).then((fns) => {
      if (cancelled) {
        fns.forEach((f) => f());
        return;
      }
      unlisteners = fns;
    });

    let unlistenExportProgress: (() => void) | null = null;
    void subscribeExportProgress((ev) => {
      if (!cancelled) setExportProgress(ev);
    }).then((fn) => {
      if (cancelled) {
        fn?.();
        return;
      }
      unlistenExportProgress = fn;
    });

    let unlistenCatalogSwitched: (() => void) | null = null;
    void subscribeCatalogSwitched((info) => {
      if (!cancelled) void applyCatalogSwitchResult(info);
    }).then((fn) => {
      if (cancelled) {
        fn?.();
        return;
      }
      unlistenCatalogSwitched = fn;
    });

    let unlistenOpenAbout: (() => void) | null = null;
    void subscribeOpenAbout(() => {
      if (!cancelled && !splashVisibleRef.current) {
        setManualOpen(false);
        setAboutOpen(true);
        void getReceiverStatus()
          .then((s) => {
            if (!cancelled) setReceiverStatus(s);
          })
          .catch(() => {});
      }
    }).then((fn) => {
      if (cancelled) {
        fn?.();
        return;
      }
      unlistenOpenAbout = fn;
    });

    let unlistenOpenManual: (() => void) | null = null;
    void subscribeOpenManual(() => {
      if (!cancelled && !splashVisibleRef.current) {
        setAboutOpen(false);
        setManualOpen(true);
      }
    }).then((fn) => {
      if (cancelled) {
        fn?.();
        return;
      }
      unlistenOpenManual = fn;
    });

    let unlistenImportProgress: (() => void) | null = null;
    void subscribeImportProgress((ev: ImportProgressEvent) => {
      if (cancelled) return;
      if (ev.error) {
        importBatchStatsRef.current.failed += 1;
        importBatchStatsRef.current.lastError = ev.error;
        console.error(`[WarmSheet] Import failed (${ev.filename}):`, ev.error);
      }
      if (ev.frame) {
        importBatchStatsRef.current.added += 1;
        const incoming = ev.frame;
        const prev = latestProjectRef.current;
        if (!prev.frames.some((f) => f.id === incoming.id)) {
          const merged = [...prev.frames, incoming].sort((a, b) => a.index - b.index);
          const next = recomputeStats({ ...prev, frames: merged });
          latestProjectRef.current = next;
          setProject(next);
        }
      }
      setImportProgress({
        completed: ev.completed,
        total: ev.total,
        filename: ev.error ? `실패: ${ev.filename}` : ev.filename,
        failedCount: importBatchStatsRef.current.failed,
      });
    }).then((fn) => {
      if (cancelled) {
        fn?.();
        return;
      }
      unlistenImportProgress = fn;
    });

    let unlistenDrop: (() => void) | null = null;
    void subscribeFileDrop(
      (hovering) => {
        if (cancelled || splashVisibleRef.current || appModeRef.current === "catalog") {
          setIsDraggingFiles(false);
          return;
        }
        setIsDraggingFiles(hovering);
      },
      async (paths) => {
        setIsDraggingFiles(false);
        if (cancelled || splashVisibleRef.current || appModeRef.current === "catalog") {
          return;
        }
        await runImportPaths(paths, "준비 중...");
      },
    ).then((fn) => {
      if (cancelled) {
        fn?.();
        return;
      }
      unlistenDrop = fn;
    });

    return () => {
      cancelled = true;
      window.clearTimeout(statusTimer);
      unlisteners.forEach((fn) => fn());
      unlistenExportProgress?.();
      unlistenCatalogSwitched?.();
      unlistenOpenAbout?.();
      unlistenOpenManual?.();
      unlistenImportProgress?.();
      unlistenDrop?.();
    };
  }, [
    applyCatalogSwitchResult,
    cancelPendingSync,
    closeRibbon,
    dismissSplashSmoothly,
    hasUnsyncedFrontendEdits,
    runImportPaths,
    scheduleProjectSync,
    showToast,
  ]);

  // Block default WebView right-click menu globally, while preserving copy/paste inside text inputs
  useEffect(() => {
    const onGlobalContextMenu = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.isContentEditable ||
          Boolean(target.closest('input, textarea, [contenteditable="true"]')))
      ) {
        return;
      }
      e.preventDefault();
    };
    window.addEventListener("contextmenu", onGlobalContextMenu);
    return () => window.removeEventListener("contextmenu", onGlobalContextMenu);
  }, []);

  // Intercept window close (Tauri v2 red X / ⌘Q + browser dev beforeunload) when unsaved changes exist
  useEffect(() => {
    if (isTauriRuntime()) {
      let disposed = false;
      let unlisten: (() => void) | null = null;
      void getCurrentWindow()
        .onCloseRequested((event) => {
          if (allowCloseRef.current || !hasUnsavedRef.current) {
            return;
          }
          event.preventDefault();
          setUnsavedModalAction({ kind: "close" });
        })
        .then((fn) => {
          if (disposed) {
            fn();
          } else {
            unlisten = fn;
          }
        })
        .catch((err) => {
          console.error("Failed to attach window close guard:", err);
        });
      return () => {
        disposed = true;
        unlisten?.();
      };
    }

    const onBeforeUnload = (e: BeforeUnloadEvent) => {
      if (allowCloseRef.current || !hasUnsavedRef.current) return;
      e.preventDefault();
      e.returnValue = "";
    };
    window.addEventListener("beforeunload", onBeforeUnload);
    return () => window.removeEventListener("beforeunload", onBeforeUnload);
  }, []);

  const activePreset = useMemo(
    () => presets.find((p) => p.id === project.film_stock_id) ?? presets[0] ?? FALLBACK_PRESET,
    [presets, project.film_stock_id],
  );

  const selectedFrame = useMemo(
    () => project.frames.find((f) => f.id === selectedFrameId) ?? null,
    [project.frames, selectedFrameId],
  );

  const selectedNote = useMemo(
    () => project.notes.find((n) => n.id === selectedNoteId) ?? null,
    [project.notes, selectedNoteId],
  );

  const missingCount = useMemo(
    () => project.frames.filter((f) => f.source_missing).length,
    [project.frames],
  );

  const totalStrips = totalRowsForLayout(project.layout, project.frames.length);
  const isVerticalStrips = isVerticalStripFormat(project.format);
  const computedCutMarkings = useMemo(() => computeCutMarkings(project), [project]);
  const hasSplitMarkings = computedCutMarkings.length > 0;
  const loupeLayoutKey = `${viewMode}:${activeStripIndex}:${project.layout.cut_anchor ?? "start"}:${project.layout.target_frame_count ?? "auto"}:${project.options.analog_feel}:${project.options.show_header_metadata}:${hasSplitMarkings}`;

  // Auto-detect optical contact print leader / tail burn width on first & last frame
  const burnBleedMode = project.options.burn_bleed_mode ?? "auto";
  const firstFrame = project.frames[0];
  const lastFrame = project.frames[project.frames.length - 1];
  const burnDetectKey = useMemo(() => {
    if (burnBleedMode !== "auto" || project.frames.length === 0) return "";
    const sig = (f: FrameItem | undefined) =>
      f
        ? [
            f.id,
            f.cached_preview_path ?? "",
            f.source_abs_path ?? "",
            f.crop.zoom,
            f.crop.dx,
            f.crop.dy,
          ].join("|")
        : "";
    return `${project.format}::${sig(firstFrame)}::${sig(lastFrame)}`;
  }, [
    burnBleedMode,
    project.format,
    project.frames.length,
    firstFrame?.id,
    firstFrame?.cached_preview_path,
    firstFrame?.source_abs_path,
    firstFrame?.crop.zoom,
    firstFrame?.crop.dx,
    firstFrame?.crop.dy,
    lastFrame?.id,
    lastFrame?.cached_preview_path,
    lastFrame?.source_abs_path,
    lastFrame?.crop.zoom,
    lastFrame?.crop.dx,
    lastFrame?.crop.dy,
  ]);

  useEffect(() => {
    if (project.frames.length === 0) {
      setDetectedBurn({ leader_ratio: 0, tail_ratio: 0 });
      return;
    }
    if (burnBleedMode !== "auto" || !burnDetectKey) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void detectRollBurnBleed(latestProjectRef.current)
        .then((res) => {
          if (!cancelled && res) {
            setDetectedBurn({
              leader_ratio: Number.isFinite(res.leader_ratio) ? res.leader_ratio : 0,
              tail_ratio: Number.isFinite(res.tail_ratio) ? res.tail_ratio : 0,
            });
          }
        })
        .catch((err) => {
          console.error("Roll burn bleed detection error:", err);
        });
    }, 80);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [burnBleedMode, burnDetectKey, project.frames.length]);

  const effectiveLeaderBurn =
    burnBleedMode === "off"
      ? 0
      : burnBleedMode === "manual"
        ? Math.max(0, Math.min(0.85, project.options.leader_burn_width ?? 0))
        : detectedBurn.leader_ratio;

  const effectiveTailBurn =
    burnBleedMode === "off"
      ? 0
      : burnBleedMode === "manual"
        ? Math.max(0, Math.min(0.85, project.options.tail_burn_width ?? 0))
        : detectedBurn.tail_ratio;

  const effectiveBurnFeather = project.options.burn_feather ?? 0.09;
  const effectiveBurnHalation = project.options.burn_halation ?? 0.6;

  useEffect(() => {
    if (activeStripIndex >= totalStrips) {
      setActiveStripIndex(Math.max(0, totalStrips - 1));
    }
  }, [activeStripIndex, totalStrips]);

  // Keep top-level note overlay coordinates synced on resize/layout/strip/option change
  useEffect(() => {
    if (appMode !== "studio") return;
    const bump = () => setNoteOverlayTick((t) => t + 1);
    const raf = window.requestAnimationFrame(bump);
    const plate = sheetPlateRef.current;
    const stage = lightboxStageRef.current;
    let ro: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined") {
      ro = new ResizeObserver(bump);
      if (plate) ro.observe(plate);
      if (stage) ro.observe(stage);
    }
    window.addEventListener("resize", bump);
    return () => {
      window.cancelAnimationFrame(raf);
      ro?.disconnect();
      window.removeEventListener("resize", bump);
    };
  }, [
    appMode,
    viewMode,
    activeStripIndex,
    loupeActive,
    project.format,
    project.layout.cols,
    project.layout.rows,
    project.layout.target_frame_count,
    project.layout.cut_anchor,
    project.options.analog_feel,
    project.options.show_header_metadata,
    hasSplitMarkings,
    project.frames,
    project.notes.length,
  ]);

  // Reposition floating ribbon when stage scrolls, viewport/plate resizes, or layout changes;
  // hide ribbonAnchor when the selected cut scrolls out of .lightbox-stage so it never covers TopBar
  useEffect(() => {
    if (!ribbonFrameId || appMode !== "studio") return;
    const syncRibbonRect = () => {
      const gate = sheetPlateRef.current?.querySelector(
        `.frame-gate[data-frame-id="${CSS.escape(ribbonFrameId)}"]`,
      ) as HTMLElement | null;
      if (!gate) {
        setRibbonFrameId(null);
        setRibbonAnchor(null);
        return;
      }
      const r = gate.getBoundingClientRect();
      const rect = { left: r.left, top: r.top, width: r.width, height: r.height };
      if (!isGateVisibleInStage(rect, lightboxStageRef.current)) {
        setRibbonAnchor((prev) => (prev === null ? prev : null));
        return;
      }
      setRibbonAnchor((prev) => {
        if (
          prev &&
          prev.frameId === ribbonFrameId &&
          Math.abs(prev.rect.left - rect.left) < 0.5 &&
          Math.abs(prev.rect.top - rect.top) < 0.5 &&
          Math.abs(prev.rect.width - rect.width) < 0.5 &&
          Math.abs(prev.rect.height - rect.height) < 0.5
        ) {
          return prev;
        }
        return { frameId: ribbonFrameId, rect };
      });
    };
    const raf = window.requestAnimationFrame(syncRibbonRect);
    const stage = lightboxStageRef.current;
    const plate = sheetPlateRef.current;
    let ro: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined") {
      ro = new ResizeObserver(syncRibbonRect);
      if (plate) ro.observe(plate);
      if (stage) ro.observe(stage);
    }
    stage?.addEventListener("scroll", syncRibbonRect, { passive: true });
    window.addEventListener("resize", syncRibbonRect);
    return () => {
      window.cancelAnimationFrame(raf);
      ro?.disconnect();
      stage?.removeEventListener("scroll", syncRibbonRect);
      window.removeEventListener("resize", syncRibbonRect);
    };
  }, [
    appMode,
    ribbonFrameId,
    viewMode,
    activeStripIndex,
    loupeActive,
    project.format,
    project.layout.cols,
    project.layout.rows,
    project.layout.target_frame_count,
    project.layout.cut_anchor,
    project.options.analog_feel,
    project.options.show_header_metadata,
    hasSplitMarkings,
    project.frames,
  ]);

  // 60fps stage-wide pointer & wheel tracking for the seamless WebGL optical loupe
  useEffect(() => {
    if (!loupeActive || appMode !== "studio") {
      loupeCursorRef.current = {
        clientX: 0,
        clientY: 0,
        inStage: false,
        hoveredFrameId: null,
      };
      setLoupeHoveredFrameId(null);
      return;
    }

    const MAG_STEPS: LoupeMagnification[] = [2, 4, 6, 8];

    const onPointerMove = (e: PointerEvent) => {
      const stage = lightboxStageRef.current;
      if (!stage) {
        loupeCursorRef.current = {
          clientX: e.clientX,
          clientY: e.clientY,
          inStage: false,
          hoveredFrameId: null,
        };
        setLoupeHoveredFrameId((prev) => (prev !== null ? null : prev));
        return;
      }
      const stageRect = stage.getBoundingClientRect();
      const inside =
        e.clientX >= stageRect.left &&
        e.clientX <= stageRect.right &&
        e.clientY >= stageRect.top &&
        e.clientY <= stageRect.bottom;

      if (!inside) {
        loupeCursorRef.current = {
          clientX: e.clientX,
          clientY: e.clientY,
          inStage: false,
          hoveredFrameId: null,
        };
        setLoupeHoveredFrameId((prev) => (prev !== null ? null : prev));
        return;
      }

      const el = document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null;
      if (el?.closest(LOUPE_BLOCKING_OVERLAY_SELECTOR)) {
        loupeCursorRef.current = {
          clientX: e.clientX,
          clientY: e.clientY,
          inStage: false,
          hoveredFrameId: null,
        };
        setLoupeHoveredFrameId((prev) => (prev !== null ? null : prev));
        return;
      }
      const gate = el?.closest(".frame-gate[data-frame-id]") as HTMLElement | null;
      const fid = gate?.dataset.frameId ?? null;
      loupeCursorRef.current = {
        clientX: e.clientX,
        clientY: e.clientY,
        inStage: true,
        hoveredFrameId: fid,
      };
      setLoupeHoveredFrameId((prev) => (prev !== fid ? fid : prev));
    };

    const onWheel = (e: WheelEvent) => {
      if (
        !loupeCursorRef.current.inStage ||
        document.querySelector(
          '.frame-context-menu, .modal-backdrop, .manual-modal-backdrop, .splash-backdrop, [role="dialog"]',
        )
      ) {
        return;
      }
      const target = e.target as HTMLElement | null;
      if (target?.closest(LOUPE_BLOCKING_OVERLAY_SELECTOR)) {
        return;
      }
      e.preventDefault();
      e.stopPropagation();
      setLoupeMag((curr) => {
        const idx = MAG_STEPS.indexOf(curr);
        const nextIdx =
          e.deltaY < 0
            ? Math.min(MAG_STEPS.length - 1, idx + 1)
            : Math.max(0, idx - 1);
        return MAG_STEPS[nextIdx];
      });
    };

    window.addEventListener("pointermove", onPointerMove, { passive: true });
    window.addEventListener("wheel", onWheel, { capture: true, passive: false });
    return () => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("wheel", onWheel, { capture: true });
    };
  }, [appMode, loupeActive]);

  // Actions
  const handleImportDialog = useCallback(async () => {
    if (!isTauriRuntime()) {
      showToast("Import requires desktop Tauri runtime");
      return;
    }
    const paths = await pickImageFilesDialog();
    if (paths.length === 0) return;
    await runImportPaths(paths, "디코딩 중...");
  }, [runImportPaths, showToast]);

  const performNewProject = useCallback(async () => {
    cancelPendingSync();
    try {
      const fresh = isTauriRuntime() ? await newProject() : createEmptyProject();
      cancelPendingSync();
      const normalized = recomputeStats(fresh);
      latestProjectRef.current = normalized;
      syncedRevisionRef.current = editRevisionRef.current;
      setProject(normalized);
      setIsDirty(false);
      setUnsavedModalAction(null);
      setSelectedFrameId(null);
      setSelectedNoteId(null);
      closeRibbon();
      setFrameContextMenu(null);
      setPendingNote(null);
      setLastExport(null);
      setExportError(null);
      setExportProgress(null);
      setActiveStripIndex(0);
      setAppMode("studio");
      showToast("새 롤 프로젝트를 시작했습니다.");
    } catch (err) {
      showToast(`New project failed: ${String(err)}`);
    }
  }, [cancelPendingSync, closeRibbon, showToast]);

  const requestNewProject = useCallback(() => {
    if (hasUnsavedRef.current) {
      setUnsavedModalAction({ kind: "new" });
      return;
    }
    void performNewProject();
  }, [performNewProject]);

  const guardUnsavedThen = useCallback((label: string, run: () => Promise<void>) => {
    if (hasUnsavedRef.current) {
      setUnsavedModalAction({ kind: "catalog", label, run });
      return;
    }
    void run();
  }, []);

  const handleRequestCreateCatalog = useCallback(
    (parentDir: string, name: string) => {
      guardUnsavedThen("새 카탈로그 생성 및 전환", async () => {
        if (!isTauriRuntime()) return;
        try {
          const info = await createCatalogPackage(parentDir, name);
          await applyCatalogSwitchResult(
            info,
            `새 카탈로그 생성됨: ${info.catalog_name}`,
          );
        } catch (err) {
          showToast(`카탈로그 생성 실패: ${String(err)}`);
        }
      });
    },
    [applyCatalogSwitchResult, guardUnsavedThen, showToast],
  );

  const handleRequestOpenCatalog = useCallback(
    (path: string) => {
      guardUnsavedThen("카탈로그 전환", async () => {
        if (!isTauriRuntime()) return;
        try {
          const info = await openCatalogPackage(path);
          await applyCatalogSwitchResult(info);
        } catch (err) {
          showToast(`카탈로그 열기 실패: ${String(err)}`);
        }
      });
    },
    [applyCatalogSwitchResult, guardUnsavedThen, showToast],
  );

  const handleRemoveRecentCatalog = useCallback(
    async (path: string) => {
      if (!isTauriRuntime()) return;
      try {
        const info = await removeRecentCatalog(path);
        setCatalogInfo(info);
      } catch (err) {
        showToast(`최근 목록 제거 실패: ${String(err)}`);
      }
    },
    [showToast],
  );

  const handleRevealCatalog = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      await revealCatalogInFinder();
    } catch (err) {
      showToast(`위치 열기 실패: ${String(err)}`);
    }
  }, [showToast]);

  // Splash launcher handlers (first_run / missing recovery)
  const handleSplashCreateCatalog = useCallback(
    async (parentDir: string, name: string) => {
      if (!isTauriRuntime()) return;
      setSplashBusy(true);
      setSplashError(null);
      try {
        const info = await createCatalogPackage(parentDir, name);
        await applyCatalogSwitchResult(info, `새 카탈로그 생성됨: ${info.catalog_name}`);
      } catch (err) {
        setSplashError(String(err));
      } finally {
        setSplashBusy(false);
      }
    },
    [applyCatalogSwitchResult],
  );

  const handleSplashOpenPath = useCallback(
    async (path: string) => {
      if (!isTauriRuntime()) return;
      setSplashBusy(true);
      setSplashError(null);
      try {
        const info = await openCatalogPackage(path);
        await applyCatalogSwitchResult(info);
      } catch (err) {
        setSplashError(String(err));
      } finally {
        setSplashBusy(false);
      }
    },
    [applyCatalogSwitchResult],
  );

  const handleSplashOpenCatalogFile = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const picked = await openCatalogPackageDialog();
    if (!picked) return;
    await handleSplashOpenPath(picked);
  }, [handleSplashOpenPath]);

  const handleSplashOpenLegacyFolder = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const picked = await openLegacyCatalogFolderDialog();
    if (!picked) return;
    await handleSplashOpenPath(picked);
  }, [handleSplashOpenPath]);

  const performOpenProject = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const path = await openWsheetDialog();
    if (!path) return;
    cancelPendingSync();
    try {
      const loaded = await openWsheetProject(path);
      cancelPendingSync();
      const normalized = recomputeStats(loaded);
      latestProjectRef.current = normalized;
      syncedRevisionRef.current = editRevisionRef.current;
      setProject(normalized);
      setIsDirty(false);
      setSelectedFrameId(null);
      setSelectedNoteId(null);
      closeRibbon();
      setFrameContextMenu(null);
      setPendingNote(null);
      setLastExport(null);
      setExportError(null);
      setExportProgress(null);
      setActiveStripIndex(0);
      setAppMode("studio");
      showToast(`Opened ${path.split(/[\\/]/).pop()}`);
    } catch (err) {
      showToast(`Open failed: ${String(err)}`);
    }
  }, [cancelPendingSync, closeRibbon, showToast]);

  const handleOpenProject = useCallback(() => {
    if (!isTauriRuntime()) return;
    guardUnsavedThen("다른 시트(.wsheet) 열기", performOpenProject);
  }, [guardUnsavedThen, performOpenProject]);

  const handleOpenCatalogSheet = useCallback(
    (entry: CatalogSheetEntry) => {
      if (!isTauriRuntime()) return;
      guardUnsavedThen(`'${entry.roll_title || "UNTITLED"}' 시트 열기`, async () => {
        cancelPendingSync();
        try {
          const loaded = await openWsheetProject(entry.wsheet_path);
          cancelPendingSync();
          const normalized = recomputeStats(loaded);
          latestProjectRef.current = normalized;
          syncedRevisionRef.current = editRevisionRef.current;
          setProject(normalized);
          setIsDirty(false);
          setSelectedFrameId(null);
          setSelectedNoteId(null);
          closeRibbon();
          setFrameContextMenu(null);
          setPendingNote(null);
          setLastExport(null);
          setExportError(null);
          setExportProgress(null);
          setActiveStripIndex(0);
          setAppMode("studio");
          showToast(`열림: ${loaded.roll_title}`);
        } catch (err) {
          showToast(`시트 열기 실패: ${String(err)}`);
        }
      });
    },
    [cancelPendingSync, closeRibbon, guardUnsavedThen, showToast],
  );

  // Default SAVE (⌘S) saves directly into managed WarmSheet Library + thumbnail + SQLite catalog
  const handleSaveProject = useCallback(async (): Promise<boolean> => {
    if (!isTauriRuntime()) return false;
    await flushPendingSync();
    const revBefore = editRevisionRef.current;
    const snapshot = latestProjectRef.current;
    setSaving(true);
    try {
      const saved = await saveSheetToCatalog(snapshot);
      if (editRevisionRef.current === revBefore) {
        const normalized = recomputeStats(saved);
        latestProjectRef.current = normalized;
        syncedRevisionRef.current = revBefore;
        setProject(normalized);
        setIsDirty(false);
      } else {
        const merged = mergeSavedPathsIntoCurrent(latestProjectRef.current, saved);
        latestProjectRef.current = merged;
        setProject(merged);
        setIsDirty(true);
        scheduleProjectSync(merged, editRevisionRef.current);
      }
      await refreshCatalogMeta();
      showToast(`카탈로그 라이브러리에 저장됨: ${saved.roll_title}`);
      return true;
    } catch (err) {
      showToast(`Save failed: ${String(err)}`);
      return false;
    } finally {
      setSaving(false);
    }
  }, [flushPendingSync, refreshCatalogMeta, scheduleProjectSync, showToast]);

  const handleSaveAndNew = useCallback(async () => {
    const ok = await handleSaveProject();
    if (ok || !isTauriRuntime()) {
      await performNewProject();
    }
  }, [handleSaveProject, performNewProject]);

  const handleDiscardAndQuit = useCallback(async () => {
    allowCloseRef.current = true;
    setUnsavedModalAction(null);
    if (isTauriRuntime()) {
      try {
        await getCurrentWindow().destroy();
      } catch (err) {
        allowCloseRef.current = false;
        showToast(`창 닫기 실패: ${String(err)}`);
      }
    } else {
      window.close();
    }
  }, [showToast]);

  const handleSaveAndQuit = useCallback(async () => {
    const ok = await handleSaveProject();
    if (!ok) {
      return;
    }
    allowCloseRef.current = true;
    setUnsavedModalAction(null);
    if (isTauriRuntime()) {
      try {
        await getCurrentWindow().destroy();
      } catch (err) {
        allowCloseRef.current = false;
        showToast(`창 닫기 실패: ${String(err)}`);
      }
    } else {
      window.close();
    }
  }, [handleSaveProject, showToast]);

  const handleSaveAndProceedUnsaved = useCallback(async () => {
    if (!unsavedModalAction) return;
    if (unsavedModalAction.kind === "new") {
      await handleSaveAndNew();
    } else if (unsavedModalAction.kind === "close") {
      await handleSaveAndQuit();
    } else {
      const action = unsavedModalAction;
      const ok = await handleSaveProject();
      if (!ok && isTauriRuntime()) return;
      setUnsavedModalAction(null);
      await action.run();
    }
  }, [handleSaveAndNew, handleSaveAndQuit, handleSaveProject, unsavedModalAction]);

  const handleDiscardAndProceedUnsaved = useCallback(async () => {
    if (!unsavedModalAction) return;
    if (unsavedModalAction.kind === "new") {
      await performNewProject();
    } else if (unsavedModalAction.kind === "close") {
      await handleDiscardAndQuit();
    } else {
      const action = unsavedModalAction;
      setUnsavedModalAction(null);
      await action.run();
    }
  }, [handleDiscardAndQuit, performNewProject, unsavedModalAction]);

  // External SAVE AS (.wsheet) dialog for exporting a standalone project file anywhere
  const handleSaveAsProject = useCallback(async () => {
    if (!isTauriRuntime()) return;
    await flushPendingSync();
    const defaultSlug = buildRollFilenameSlug(latestProjectRef.current.roll_title, "warmsheet_roll");
    const targetPath = await saveWsheetDialog(defaultSlug);
    if (!targetPath) return;
    await flushPendingSync();
    const revBefore = editRevisionRef.current;
    const snapshot = latestProjectRef.current;
    setSaving(true);
    try {
      const saved = await saveWsheetProject(targetPath, snapshot);
      if (editRevisionRef.current === revBefore) {
        const normalized = recomputeStats(saved);
        latestProjectRef.current = normalized;
        syncedRevisionRef.current = revBefore;
        setProject(normalized);
        setIsDirty(false);
      } else {
        const merged = mergeSavedPathsIntoCurrent(latestProjectRef.current, saved);
        latestProjectRef.current = merged;
        setProject(merged);
        setIsDirty(true);
        scheduleProjectSync(merged, editRevisionRef.current);
      }
      await refreshCatalogMeta();
      showToast(`외부 .wsheet 저장 및 카탈로그 등록 완료`);
    } catch (err) {
      showToast(`Save As failed: ${String(err)}`);
    } finally {
      setSaving(false);
    }
  }, [flushPendingSync, refreshCatalogMeta, scheduleProjectSync, showToast]);

  const handleRelinkSingle = useCallback(
    async (frameId: string) => {
      if (!isTauriRuntime()) return;
      const newPath = await pickSingleImageDialog();
      if (!newPath) return;
      await flushPendingSync();
      try {
        const updated = await relinkSingleFrame(frameId, newPath);
        const normalized = recomputeStats(updated);
        latestProjectRef.current = normalized;
        syncedRevisionRef.current = editRevisionRef.current;
        setProject(normalized);
        setIsDirty(true);
        showToast("원본 파일이 다시 연결되었습니다.");
      } catch (err) {
        showToast(`Relink failed: ${String(err)}`);
      }
    },
    [flushPendingSync, showToast],
  );

  const handleRelinkFolder = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const folder = await pickFolderDialog();
    if (!folder) return;
    await flushPendingSync();
    try {
      const res = await relinkFolderBatch(folder);
      const normalized = recomputeStats(res.project);
      latestProjectRef.current = normalized;
      syncedRevisionRef.current = editRevisionRef.current;
      setProject(normalized);
      if (res.report.relinked_count > 0) setIsDirty(true);
      showToast(
        `폴더 일괄 연결: ${res.report.relinked_count}개 연결됨 (미연결 ${res.report.still_missing_count}개)`,
      );
    } catch (err) {
      showToast(`Folder relink failed: ${String(err)}`);
    }
  }, [flushPendingSync, showToast]);

  const handleExport = useCallback(
    async (format: ExportFormat, resolution: ExportResolution) => {
      if (!isTauriRuntime() || exporting) return;
      await flushPendingSync();
      const ext = format === "jpeg" ? "jpg" : format;
      const slug = buildRollFilenameSlug(
        latestProjectRef.current.roll_title,
        "warmsheet_contact_sheet",
      );
      const outPath = await saveExportDialog(slug, ext);
      if (!outPath) return;

      await flushPendingSync();
      const snapshot = latestProjectRef.current;
      setExporting(true);
      setExportError(null);
      setExportProgress({
        stage: "frames",
        completed: 0,
        total: snapshot.frames.length,
        percent: 2,
        message: `RENDERING FRAMES 0/${snapshot.frames.length}`,
      });
      try {
        const result = await exportContactSheet(snapshot, {
          output_path: outPath,
          format,
          resolution,
        });
        setLastExport(result);
        showToast(`Exported ${format.toUpperCase()} (${result.width}×${result.height}px)`);
      } catch (err) {
        setExportError(String(err));
        showToast(`Export failed: ${String(err)}`);
      } finally {
        setExporting(false);
        window.setTimeout(() => {
          setExportProgress((curr) => (curr?.stage === "done" ? null : curr));
        }, 1200);
      }
    },
    [exporting, flushPendingSync, showToast],
  );

  // Keyboard shortcuts (Custom Loupe key, C/P/X/T toggle-OFF tools, Esc)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229) return;

      const target = e.target as HTMLElement | null;
      const isEditableTarget = Boolean(
        target &&
          (target.tagName === "INPUT" ||
            target.tagName === "TEXTAREA" ||
            target.tagName === "SELECT" ||
            target.isContentEditable ||
            Boolean(target.closest('input, textarea, select, [contenteditable="true"]'))),
      );
      const noMod = !e.metaKey && !e.ctrlKey && !e.altKey;

      if (splashVisible) {
        return;
      }

      if (manualOpen) {
        if (e.key === "Escape") {
          e.preventDefault();
          setManualOpen(false);
          return;
        }
        if (!isEditableTarget && noMod && (e.key === "F1" || e.key === "?")) {
          e.preventDefault();
          setManualOpen(false);
        }
        return;
      }

      if (aboutOpen) {
        if (e.key === "Escape") {
          e.preventDefault();
          setAboutOpen(false);
          return;
        }
        if (!isEditableTarget && noMod && (e.key === "F1" || e.key === "?")) {
          e.preventDefault();
          setAboutOpen(false);
          setManualOpen(true);
        }
        return;
      }

      if (unsavedModalAction !== null) {
        if (e.key === "Escape" && !saving) {
          e.preventDefault();
          setUnsavedModalAction(null);
        }
        return;
      }

      if (document.querySelector('[role="dialog"], .modal-backdrop')) {
        return;
      }

      if (frameContextMenu) {
        if (e.key === "Escape") {
          e.preventDefault();
          setFrameContextMenu(null);
        }
        return;
      }

      // Interactive shortcut capture for the Loupe hotkey
      if (recordingLoupeKey) {
        e.preventDefault();
        e.stopPropagation();
        if (e.key === "Escape") {
          setRecordingLoupeKey(false);
          return;
        }
        if (!noMod) return;
        const raw = e.key.trim().toLowerCase();
        if (raw.length === 1 && /^[a-z0-9`\-=[\]\\;',./]$/.test(raw)) {
          if (RESERVED_STUDIO_SHORTCUT_KEYS.has(raw)) {
            showToast(`[${raw.toUpperCase()}] 키는 이미 예약된 스튜디오 단축키입니다. 다른 키를 선택하세요.`);
            return;
          }
          setLoupeShortcut(raw);
          try {
            window.localStorage.setItem(LOUPE_SHORTCUT_STORAGE_KEY, raw);
          } catch {
            // ignore storage errors
          }
          setRecordingLoupeKey(false);
          showToast(`루뻬 단축키가 [${raw.toUpperCase()}]로 설정되었습니다.`);
        }
        return;
      }

      if (isEditableTarget) {
        return;
      }

      if (noMod && (e.key === "F1" || e.key === "?")) {
        e.preventDefault();
        setAboutOpen(false);
        setManualOpen((prev) => !prev);
        return;
      }

      const key = e.key.toLowerCase();
      if ((e.metaKey || e.ctrlKey) && !e.altKey && key === "s") {
        if (appMode === "studio") {
          e.preventDefault();
          void handleSaveProject();
        }
      } else if ((e.metaKey || e.ctrlKey) && !e.altKey && key === "o") {
        e.preventDefault();
        handleOpenProject();
      } else if (appMode === "studio" && noMod && key === loupeShortcut) {
        e.preventDefault();
        setLoupeActive((prev) => !prev);
      } else if (appMode === "studio" && noMod && loupeActive && key === "f") {
        e.preventDefault();
        setLoupeOptical((prev) => {
          const next = !prev;
          showToast(next ? "LOUPE: OPTICAL (광학 렌즈)" : "LOUPE: FLAT (무왜곡)");
          return next;
        });
      } else if (
        appMode === "studio" &&
        noMod &&
        loupeActive &&
        (key === "p" || key === "o") &&
        loupeCursorRef.current.hoveredFrameId
      ) {
        const fid = loupeCursorRef.current.hoveredFrameId;
        e.preventDefault();
        commitProject((prev) => ({
          ...prev,
          frames: prev.frames.map((f) => {
            if (f.id !== fid) return f;
            const nextKind: MarkerKind =
              f.marker.kind === "pick" && f.marker.color === activePenColor ? "none" : "pick";
            return { ...f, marker: { ...f.marker, kind: nextKind, color: activePenColor } };
          }),
        }));
      } else if (
        appMode === "studio" &&
        noMod &&
        loupeActive &&
        key === "x" &&
        loupeCursorRef.current.hoveredFrameId
      ) {
        const fid = loupeCursorRef.current.hoveredFrameId;
        e.preventDefault();
        commitProject((prev) => ({
          ...prev,
          frames: prev.frames.map((f) => {
            if (f.id !== fid) return f;
            const nextKind: MarkerKind =
              f.marker.kind === "reject" && f.marker.color === activePenColor ? "none" : "reject";
            return { ...f, marker: { ...f.marker, kind: nextKind, color: activePenColor } };
          }),
        }));
      } else if (appMode === "studio" && noMod && e.key === "1") {
        e.preventDefault();
        setViewMode("grid");
      } else if (appMode === "studio" && noMod && e.key === "2") {
        e.preventDefault();
        setViewMode("strip");
      } else if (appMode === "studio" && noMod && key === "v") {
        e.preventDefault();
        setToolMode("select");
      } else if (appMode === "studio" && noMod && key === "c") {
        e.preventDefault();
        toggleToolMode("crop");
      } else if (appMode === "studio" && noMod && key === "p") {
        e.preventDefault();
        toggleToolMode("pick");
      } else if (appMode === "studio" && noMod && key === "x") {
        e.preventDefault();
        toggleToolMode("reject");
      } else if (appMode === "studio" && noMod && key === "t") {
        e.preventDefault();
        toggleToolMode("note");
      } else if (e.key === "Escape") {
        if (loupeActive || pendingNote) {
          setLoupeActive(false);
          setPendingNote(null);
          if (toolMode !== "select") {
            setToolMode("select");
          }
        } else if (toolMode !== "select") {
          setToolMode("select");
        } else {
          closeRibbon();
          setSelectedFrameId(null);
          setSelectedNoteId(null);
        }
      } else if (appMode === "studio" && noMod && viewMode === "strip" && e.key === "ArrowLeft") {
        setActiveStripIndex((i) => Math.max(0, i - 1));
      } else if (appMode === "studio" && noMod && viewMode === "strip" && e.key === "ArrowRight") {
        setActiveStripIndex((i) => Math.min(totalStrips - 1, i + 1));
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    aboutOpen,
    activePenColor,
    appMode,
    closeRibbon,
    commitProject,
    frameContextMenu,
    handleOpenProject,
    handleSaveProject,
    loupeActive,
    loupeShortcut,
    manualOpen,
    pendingNote,
    recordingLoupeKey,
    saving,
    showToast,
    splashVisible,
    toggleToolMode,
    toolMode,
    totalStrips,
    unsavedModalAction,
    viewMode,
  ]);

  // Frame manipulation handlers
  const handleUpdateFrameCrop = useCallback(
    (frameId: string, crop: FrameCrop) => {
      commitProject((prev) => ({
        ...prev,
        frames: prev.frames.map((f) => (f.id === frameId ? { ...f, crop } : f)),
      }));
    },
    [commitProject],
  );

  const handleUpdateFrameMeta = useCallback(
    (
      frameId: string,
      patch: Partial<Pick<FrameItem, "shot_date" | "camera" | "lens">>,
      scope: OverrideScope = "single",
    ) => {
      const defaults = getRollMetadataDefaults(project);
      const normalizedPatch = normalizeFrameMetaAgainstDefaults(patch, defaults);
      const targetIdx = project.frames.findIndex((f) => f.id === frameId);
      if (targetIdx < 0) return;

      const matchesIndex = (idx: number) =>
        scope === "from_here" ? idx >= targetIdx : idx === targetIdx;
      const hasAnyDiff = project.frames.some((f, idx) => {
        if (!matchesIndex(idx)) return false;
        if ("shot_date" in normalizedPatch && (f.shot_date ?? null) !== (normalizedPatch.shot_date ?? null)) {
          return true;
        }
        if ("camera" in normalizedPatch && (f.camera ?? null) !== (normalizedPatch.camera ?? null)) {
          return true;
        }
        if ("lens" in normalizedPatch && (f.lens ?? null) !== (normalizedPatch.lens ?? null)) {
          return true;
        }
        return false;
      });
      if (!hasAnyDiff) return;

      commitProject((prev) => {
        const prevDefaults = getRollMetadataDefaults(prev);
        const normPatch = normalizeFrameMetaAgainstDefaults(patch, prevDefaults);
        const prevTargetIdx = prev.frames.findIndex((f) => f.id === frameId);
        if (prevTargetIdx < 0) return prev;
        if (scope === "from_here") {
          return {
            ...prev,
            frames: prev.frames.map((f, idx) => (idx >= prevTargetIdx ? { ...f, ...normPatch } : f)),
          };
        }
        return {
          ...prev,
          frames: prev.frames.map((f) => (f.id === frameId ? { ...f, ...normPatch } : f)),
        };
      });
    },
    [commitProject, project],
  );

  const handleUpsertSplitMarker = useCallback(
    (frameId: string, label: string, color: MarkerColor) => {
      commitProject((prev) => {
        const list = prev.split_markers ?? [];
        const existing = list.find((m) => m.before_frame_id === frameId);
        if (existing) {
          return {
            ...prev,
            split_markers: list.map((m) =>
              m.before_frame_id === frameId ? { ...m, label, color } : m,
            ),
          };
        }
        const id = `split-${Date.now()}-${Math.floor(Math.random() * 9999)}`;
        const seed = deterministicSeedFromString(id);
        const created: SplitMarker = {
          id,
          before_frame_id: frameId,
          label,
          color,
          seed,
        };
        return {
          ...prev,
          split_markers: [...list, created],
        };
      });
    },
    [commitProject],
  );

  const handleDeleteSplitMarker = useCallback(
    (frameId: string) => {
      commitProject((prev) => ({
        ...prev,
        split_markers: (prev.split_markers ?? []).filter((m) => m.before_frame_id !== frameId),
      }));
    },
    [commitProject],
  );

  const handleResetFrameCrop = useCallback(
    (frameId: string) => {
      handleUpdateFrameCrop(frameId, { zoom: 1.0, dx: 0.0, dy: 0.0 });
    },
    [handleUpdateFrameCrop],
  );

  const handleApplyCropToAll = useCallback(
    (crop: FrameCrop) => {
      commitProject((prev) => ({
        ...prev,
        frames: prev.frames.map((f) => ({ ...f, crop: { ...crop } })),
      }));
      showToast(`전체 ${project.frames.length}컷에 크롭(${crop.zoom.toFixed(2)}×) 적용됨`);
    },
    [commitProject, project.frames.length, showToast],
  );

  const handleReorderFrames = useCallback(
    (sourceIndex: number, targetIndex: number) => {
      if (sourceIndex === targetIndex) return;
      commitProject((prev) => {
        if (sourceIndex < 0 || sourceIndex >= prev.frames.length) return prev;
        const clampedTarget = Math.max(0, Math.min(prev.frames.length - 1, targetIndex));
        const nextFrames = [...prev.frames];
        const [moved] = nextFrames.splice(sourceIndex, 1);
        nextFrames.splice(clampedTarget, 0, moved);
        // Preserve each frame's custom / Warmscan frame_number; only update slot index
        return {
          ...prev,
          frames: nextFrames.map((f, idx) => ({
            ...f,
            index: idx,
          })),
        };
      });
    },
    [commitProject],
  );

  const handleSetFrameMarker = useCallback(
    (frameId: string, kind: MarkerKind, color: MarkerColor) => {
      commitProject((prev) => ({
        ...prev,
        frames: prev.frames.map((f) =>
          f.id === frameId
            ? {
                ...f,
                marker: {
                  ...f.marker,
                  kind,
                  color,
                },
              }
            : f,
        ),
      }));
    },
    [commitProject],
  );

  const handleRestrokeMarker = useCallback(
    (frameId: string) => {
      const nextSeed = Math.floor(Math.random() * 0x7fffffff) || 1;
      commitProject((prev) => ({
        ...prev,
        frames: prev.frames.map((f) =>
          f.id === frameId
            ? {
                ...f,
                marker: {
                  ...f.marker,
                  seed: nextSeed,
                },
              }
            : f,
        ),
      }));
    },
    [commitProject],
  );

  const openNoteComposerForFrame = useCallback(
    (frameId: string, relX: number, relY: number, clientX: number, clientY: number) => {
      const plate = sheetPlateRef.current;
      if (!plate) return;
      const plateRect = plate.getBoundingClientRect();
      const rawScreenX = clientX - plateRect.left;
      const rawScreenY = clientY - plateRect.top;
      const clampedX = Math.max(12, Math.min(plateRect.width - 300, rawScreenX + 8));
      const clampedY = Math.max(12, Math.min(plateRect.height - 54, rawScreenY - 18));
      setPendingNote({
        x: Math.max(0.04, Math.min(0.92, relX)),
        y: Math.max(0.08, Math.min(0.94, relY)),
        screenX: clampedX,
        screenY: clampedY,
        anchor: { type: "frame", frame_id: frameId },
        text: "",
      });
      setInspectorTab("mark");
    },
    [],
  );

  const handleSelectFrame = useCallback(
    (frame: FrameItem, gateRect: { left: number; top: number; width: number; height: number }) => {
      setSelectedFrameId(frame.id);
      openRibbon(frame.id, gateRect);
      if (toolMode === "crop" && inspectorTab === "film") {
        setInspectorTab("crop");
      }
    },
    [inspectorTab, openRibbon, toolMode],
  );

  const handleFrameToolClick = useCallback(
    (
      frame: FrameItem,
      relX: number,
      relY: number,
      clientX: number,
      clientY: number,
      gateRect: { left: number; top: number; width: number; height: number },
    ) => {
      setSelectedFrameId(frame.id);
      openRibbon(frame.id, gateRect);
      if (toolMode === "pick") {
        const nextKind: MarkerKind =
          frame.marker.kind === "pick" && frame.marker.color === activePenColor ? "none" : "pick";
        handleSetFrameMarker(frame.id, nextKind, activePenColor);
      } else if (toolMode === "reject") {
        const nextKind: MarkerKind =
          frame.marker.kind === "reject" && frame.marker.color === activePenColor
            ? "none"
            : "reject";
        handleSetFrameMarker(frame.id, nextKind, activePenColor);
      } else if (toolMode === "note") {
        openNoteComposerForFrame(frame.id, relX, relY, clientX, clientY);
      }
    },
    [activePenColor, handleSetFrameMarker, openNoteComposerForFrame, openRibbon, toolMode],
  );

  const handleSelectToolForCut = useCallback(
    (tool: Exclude<ToolMode, "select">) => {
      setToolMode(tool);
      const targetFrame =
        project.frames.find((f) => f.id === (ribbonAnchor?.frameId ?? ribbonFrameId ?? selectedFrameId)) ?? null;
      if (!targetFrame) return;
      if (tool === "crop") {
        if (inspectorTab === "film") setInspectorTab("crop");
      } else if (tool === "pick") {
        const nextKind: MarkerKind =
          targetFrame.marker.kind === "pick" && targetFrame.marker.color === activePenColor
            ? "none"
            : "pick";
        handleSetFrameMarker(targetFrame.id, nextKind, activePenColor);
      } else if (tool === "reject") {
        const nextKind: MarkerKind =
          targetFrame.marker.kind === "reject" && targetFrame.marker.color === activePenColor
            ? "none"
            : "reject";
        handleSetFrameMarker(targetFrame.id, nextKind, activePenColor);
      } else if (tool === "note") {
        const r = ribbonAnchor?.rect;
        const cx = r ? r.left + r.width * 0.5 : window.innerWidth * 0.45;
        const cy = r ? r.top + r.height * 0.5 : window.innerHeight * 0.45;
        openNoteComposerForFrame(targetFrame.id, 0.5, 0.5, cx, cy);
      }
    },
    [
      activePenColor,
      handleSetFrameMarker,
      inspectorTab,
      openNoteComposerForFrame,
      project.frames,
      ribbonAnchor,
      ribbonFrameId,
      selectedFrameId,
    ],
  );

  const handleEditRollMetadata = useCallback(() => {
    setInspectorTab("film");
    window.requestAnimationFrame(() => {
      document.getElementById("ws-archive-metadata")?.scrollIntoView({
        behavior: "smooth",
        block: "start",
      });
    });
  }, []);

  const handleFrameContextMenu = useCallback(
    (frame: FrameItem, clientX: number, clientY: number) => {
      setSelectedFrameId(frame.id);
      closeRibbon();
      setFrameContextMenu({ frameId: frame.id, x: clientX, y: clientY });
      if (isTauriRuntime()) {
        void listInstalledImageEditors()
          .then((list) => setInstalledEditors(list))
          .catch(() => {});
      }
    },
    [closeRibbon],
  );

  const handleRevealFileInFinder = useCallback(
    async (filePath: string) => {
      if (!isTauriRuntime()) return;
      try {
        await revealFileInFinder(filePath);
      } catch (err) {
        showToast(String(err));
      }
    },
    [showToast],
  );

  const handleOpenFileDefault = useCallback(
    async (filePath: string) => {
      if (!isTauriRuntime()) return;
      try {
        await openFileWithApp(filePath, null, false);
      } catch (err) {
        showToast(String(err));
      }
    },
    [showToast],
  );

  const handleOpenFileWithEditor = useCallback(
    async (filePath: string, appPath: string) => {
      if (!isTauriRuntime()) return;
      try {
        await openFileWithApp(filePath, appPath, false);
      } catch (err) {
        showToast(String(err));
      }
    },
    [showToast],
  );

  const handlePickOtherAppAndOpen = useCallback(
    async (filePath: string) => {
      if (!isTauriRuntime()) return;
      try {
        const pickedApp = await pickApplicationDialog();
        if (!pickedApp) return;
        await openFileWithApp(filePath, pickedApp, true);
        const refreshed = await listInstalledImageEditors().catch(() => null);
        if (refreshed) setInstalledEditors(refreshed);
      } catch (err) {
        showToast(String(err));
      }
    },
    [showToast],
  );

  const handleEditCutOverrideFromMenu = useCallback((frameId: string) => {
    setSelectedFrameId(frameId);
    setInspectorTab("film");
    window.requestAnimationFrame(() => {
      window.requestAnimationFrame(() => {
        const el =
          document.getElementById("ws-cut-override") ??
          document.getElementById("ws-archive-metadata");
        el?.scrollIntoView({ behavior: "smooth", block: "start" });
      });
    });
  }, []);

  const handleToggleSplitFromMenu = useCallback(
    (frameId: string) => {
      const exists = (project.split_markers ?? []).some((m) => m.before_frame_id === frameId);
      if (exists) {
        handleDeleteSplitMarker(frameId);
      } else {
        handleUpsertSplitMarker(frameId, "", "amber");
      }
    },
    [handleDeleteSplitMarker, handleUpsertSplitMarker, project.split_markers],
  );

  const handleRemoveFrame = useCallback(
    (fid: string) => {
      commitProject((p) => ({
        ...p,
        frames: p.frames.filter((f) => f.id !== fid),
        notes: p.notes.filter(
          (n) => !(n.anchor.type === "frame" && n.anchor.frame_id === fid),
        ),
        split_markers: (p.split_markers ?? []).filter((m) => m.before_frame_id !== fid),
      }));
      if (selectedFrameId === fid) setSelectedFrameId(null);
      if (ribbonFrameId === fid || ribbonAnchor?.frameId === fid) closeRibbon();
      if (frameContextMenu?.frameId === fid) setFrameContextMenu(null);
    },
    [
      closeRibbon,
      commitProject,
      frameContextMenu?.frameId,
      ribbonAnchor?.frameId,
      ribbonFrameId,
      selectedFrameId,
    ],
  );

  const handleSheetPlateClick = (e: React.MouseEvent<HTMLDivElement>) => {
    closeRibbon();
    if (toolMode !== "note") {
      setSelectedNoteId(null);
      return;
    }
    const rect = e.currentTarget.getBoundingClientRect();
    const relX = Math.max(0.02, Math.min(0.92, (e.clientX - rect.left) / Math.max(1, rect.width)));
    const relY = Math.max(0.02, Math.min(0.96, (e.clientY - rect.top) / Math.max(1, rect.height)));
    const clampedX = Math.max(12, Math.min(rect.width - 300, e.clientX - rect.left + 8));
    const clampedY = Math.max(12, Math.min(rect.height - 54, e.clientY - rect.top - 18));
    setPendingNote({
      x: relX,
      y: relY,
      screenX: clampedX,
      screenY: clampedY,
      anchor: { type: "sheet" },
      text: "",
    });
    setInspectorTab("mark");
  };

  const handleCommitPendingNote = () => {
    if (!pendingNote) return;
    const text = pendingNote.text.trim();
    if (!text) {
      setPendingNote(null);
      return;
    }
    const id = `note-${Date.now()}-${Math.floor(Math.random() * 9999)}`;
    const seed = deterministicSeedFromString(id);
    const note: MarkerNote = {
      id,
      text,
      x: pendingNote.x,
      y: pendingNote.y,
      anchor: pendingNote.anchor,
      color: activePenColor,
      tilt_deg: -2.5,
      font_size: 20,
      font_family: activeNoteFont,
      seed,
    };
    commitProject((prev) => ({
      ...prev,
      notes: [...prev.notes, note],
    }));
    setSelectedNoteId(id);
    setPendingNote(null);
  };

  const handleStartDragNote = useCallback(
    (e: React.PointerEvent, note: MarkerNote, containerEl: HTMLElement) => {
      activeNoteDragCleanupRef.current?.();
      const rect = containerEl.getBoundingClientRect();
      const startX = e.clientX;
      const startY = e.clientY;
      const origX = note.x;
      const origY = note.y;

      const onMove = (ev: PointerEvent) => {
        const nx = Math.max(0.01, Math.min(0.95, origX + (ev.clientX - startX) / Math.max(1, rect.width)));
        const ny = Math.max(0.02, Math.min(0.97, origY + (ev.clientY - startY) / Math.max(1, rect.height)));
        commitProject((prev) => ({
          ...prev,
          notes: prev.notes.map((n) => (n.id === note.id ? { ...n, x: nx, y: ny } : n)),
        }));
      };
      const cleanup = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", cleanup);
        window.removeEventListener("pointercancel", cleanup);
        window.removeEventListener("blur", cleanup);
        if (activeNoteDragCleanupRef.current === cleanup) {
          activeNoteDragCleanupRef.current = null;
        }
      };
      activeNoteDragCleanupRef.current = cleanup;
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", cleanup);
      window.addEventListener("pointercancel", cleanup);
      window.addEventListener("blur", cleanup);
    },
    [commitProject],
  );

  const visibleStripIndices =
    viewMode === "grid"
      ? Array.from({ length: totalStrips }, (_, i) => i)
      : [Math.min(activeStripIndex, totalStrips - 1)];

  // Compute sheet-level overlay coordinates for ALL notes (sheet + frame anchored) so
  // frame-anchored notes render above neighboring cuts/strips and never clip behind them.
  const overlayNotes = useMemo(() => {
    void noteOverlayTick;
    const plate = sheetPlateRef.current;
    const plateRect = plate?.getBoundingClientRect() ?? null;
    const result: Array<{
      note: MarkerNote;
      styleOverride?: React.CSSProperties;
      dragContainer: HTMLElement | null;
    }> = [];

    for (const note of project.notes) {
      if (note.anchor.type === "sheet") {
        result.push({ note, dragContainer: plate });
      } else if (plate && plateRect) {
        const gate = plate.querySelector(
          `.frame-gate[data-frame-id="${CSS.escape(note.anchor.frame_id)}"]`,
        ) as HTMLElement | null;
        if (!gate) continue;
        const gateRect = gate.getBoundingClientRect();
        const leftPx = gateRect.left - plateRect.left + note.x * gateRect.width;
        const topPx = gateRect.top - plateRect.top + note.y * gateRect.height;
        result.push({
          note,
          styleOverride: { left: `${leftPx}px`, top: `${topPx}px` },
          dragContainer: gate,
        });
      }
    }
    return result;
  }, [noteOverlayTick, project.notes]);

  const ribbonFrame = useMemo(
    () => (ribbonAnchor ? project.frames.find((f) => f.id === ribbonAnchor.frameId) ?? null : null),
    [project.frames, ribbonAnchor],
  );

  const contextMenuFrame = useMemo(
    () =>
      frameContextMenu
        ? project.frames.find((f) => f.id === frameContextMenu.frameId) ?? null
        : null,
    [frameContextMenu, project.frames],
  );

  const contextMenuHasManualSplit = useMemo(
    () =>
      contextMenuFrame
        ? (project.split_markers ?? []).some((m) => m.before_frame_id === contextMenuFrame.id)
        : false,
    [contextMenuFrame, project.split_markers],
  );

  const ribbonManualSplitMarker = useMemo(
    () =>
      ribbonFrame
        ? (project.split_markers ?? []).find((m) => m.before_frame_id === ribbonFrame.id) ?? null
        : null,
    [project.split_markers, ribbonFrame],
  );

  const isSlideStock = activePreset.category === "color_positive";
  const effectiveStripRenderMode = project.options.strip_render_mode ?? "contact_print";
  const plateSurfaceClass = isSlideStock
    ? "surface-slide_lightbox"
    : `surface-${project.options.surface}`;
  const datesDisplay = formatDatesSummary(project.shot_dates ?? [], project.shot_date);
  const cameraLensDisplay = formatCameraLensSummary(
    project.cameras ?? [],
    project.lenses ?? [],
    project.camera_lens,
  );
  const devDisplay = formatDevelopmentSummary(
    project.development_process ?? "",
    project.developer_or_lab ?? "",
  );

  return (
    <div className="studio-shell">
      <TopBar
        appMode={appMode}
        project={project}
        catalogInfo={catalogInfo}
        viewMode={viewMode}
        toolMode={toolMode}
        loupeActive={loupeActive}
        loupeShortcut={loupeShortcut}
        receiverStatus={receiverStatus}
        missingCount={missingCount}
        saving={saving}
        isDirty={isDirty}
        onChangeAppMode={(mode) => {
          setAppMode(mode);
          if (mode === "catalog") {
            setLoupeActive(false);
            closeRibbon();
            setFrameContextMenu(null);
            setIsDraggingFiles(false);
            void refreshCatalogMeta();
          }
        }}
        onChangeRollTitle={(roll_title) => commitProject((p) => ({ ...p, roll_title }))}
        onChangeViewMode={setViewMode}
        onToggleToolMode={toggleToolMode}
        onToggleLoupe={() => setLoupeActive((prev) => !prev)}
        onToggleAnalogFeel={() =>
          commitProject((p) => ({
            ...p,
            options: { ...p.options, analog_feel: !p.options.analog_feel },
          }))
        }
        onTogglePlainStamp={() =>
          commitProject((p) => ({
            ...p,
            options: { ...p.options, plain_stamp: !p.options.plain_stamp },
          }))
        }
        onNewProject={requestNewProject}
        onOpenProject={handleOpenProject}
        onSaveProject={() => void handleSaveProject()}
        onSaveAsProject={() => void handleSaveAsProject()}
        onImportImages={() => void handleImportDialog()}
        onBatchRelink={() => void handleRelinkFolder()}
        onOpenExportTab={() => setInspectorTab("export")}
      />

      {appMode === "catalog" ? (
        <div className="workspace-body">
          <CatalogView
            presets={presets}
            catalogInfo={catalogInfo}
            facets={catalogFacets}
            refreshTick={catalogRefreshTick}
            onOpenSheet={handleOpenCatalogSheet}
            onNewRoll={requestNewProject}
            onCatalogMutated={refreshCatalogMeta}
            onRequestCreateCatalog={handleRequestCreateCatalog}
            onRequestOpenCatalog={handleRequestOpenCatalog}
            onRemoveRecentCatalog={handleRemoveRecentCatalog}
            onRevealCatalog={handleRevealCatalog}
            onToast={showToast}
          />
        </div>
      ) : (
        <div className="workspace-body">
        {/* GRAPH-PAPER LIGHTBOX CANVAS */}
        <main
          ref={lightboxStageRef}
          className={`lightbox-stage ${toolMode === "note" ? "tool-note" : ""}`}
          onClick={(e) => {
            if (e.target === e.currentTarget) {
              closeRibbon();
              setSelectedNoteId(null);
            }
          }}
        >
          {loupeActive && (
            <div
              className="loupe-mini-bar"
              onClick={(e) => e.stopPropagation()}
            >
              <span className="loupe-mini-label">LOUPE</span>
              <div className="seg-group" role="group" aria-label="Loupe Magnification">
                {([2, 4, 6, 8] as LoupeMagnification[]).map((m) => (
                  <button
                    key={m}
                    type="button"
                    className={`seg-btn ${loupeMag === m ? "active" : ""}`}
                    onClick={() => setLoupeMag(m)}
                  >
                    {m}×
                  </button>
                ))}
              </div>
              <button
                type="button"
                className={`lab-btn ${loupeOptical ? "active" : ""}`}
                onClick={() => setLoupeOptical((prev) => !prev)}
                title="Toggle optical barrel distortion & chromatic aberration (F)"
              >
                {loupeOptical ? "OPTICAL" : "FLAT"}
              </button>
              <button
                type="button"
                className={`lab-btn ${recordingLoupeKey ? "primary" : ""}`}
                onClick={() => setRecordingLoupeKey((prev) => !prev)}
                title="Click then press a single key to customize Loupe toggle shortcut"
              >
                {recordingLoupeKey ? "PRESS KEY..." : `KEY: ${loupeShortcut.toUpperCase()}`}
              </button>
            </div>
          )}

          {isDraggingFiles && (
            <div className="drop-overlay">
              <div className="drop-overlay-title">DROP FILM SCANS TO IMPORT</div>
              <div className="drop-overlay-sub">JPEG · PNG · 8-BIT / 16-BIT TIFF</div>
            </div>
          )}

          {viewMode === "strip" && (
            <div className="strip-nav-bar">
              <div className="strip-tabs">
                {Array.from({ length: totalStrips }, (_, idx) => (
                  <button
                    key={idx}
                    type="button"
                    className={`lab-btn ${activeStripIndex === idx ? "active" : ""}`}
                    onClick={() => setActiveStripIndex(idx)}
                  >
                    STRIP {String(idx + 1).padStart(2, "0")}
                  </button>
                ))}
              </div>
              <div className="topbar-group">
                <button
                  type="button"
                  className="lab-btn"
                  disabled={activeStripIndex <= 0}
                  onClick={() => setActiveStripIndex((i) => Math.max(0, i - 1))}
                >
                  <ChevronLeft size={12} />
                </button>
                <button
                  type="button"
                  className="lab-btn"
                  disabled={activeStripIndex >= totalStrips - 1}
                  onClick={() => setActiveStripIndex((i) => Math.min(totalStrips - 1, i + 1))}
                >
                  <ChevronRight size={12} />
                </button>
              </div>
            </div>
          )}

          {/* CONTACT SHEET PLATE */}
          <div
            ref={sheetPlateRef}
            className={`sheet-plate ${plateSurfaceClass} ${project.options.paper_texture ? "paper-textured" : ""}`}
            onClick={handleSheetPlateClick}
          >
            {project.options.show_header_metadata && (
              <div className="sheet-header">
                <div>
                  <div className="sheet-header-title">{project.roll_title || "UNTITLED ROLL"}</div>
                  <div className="sheet-header-sub">
                    {[
                      cameraLensDisplay,
                      project.scanner_model,
                      `${project.negative_engine}${project.lab_look ? ` (${project.lab_look})` : ""}`,
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </div>
                </div>
                <div className="sheet-header-stats">
                  <div>
                    {[
                      datesDisplay,
                      activePreset.name.toUpperCase(),
                      FORMAT_META[project.format].short,
                      devDisplay,
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </div>
                  <div>
                    {project.cut_count} CUTS · {project.picked_count} PICK · {project.rejected_count}{" "}
                    REJECT
                  </div>
                </div>
              </div>
            )}

            <div
              className={`sheet-strips-stack ${hasSplitMarkings ? "has-split-markings" : ""} ${
                isVerticalStrips ? "is-vertical-strips" : ""
              } ${isVerticalStrips && viewMode === "strip" ? "is-single-strip" : ""}`}
            >
              {visibleStripIndices.map((rowIdx) => {
                const maxCols = project.layout.cols;
                const [startSlotIndex, rowCols] = rowRangeForLayout(
                  project.layout,
                  rowIdx,
                  project.frames.length,
                );
                const alignRight = rowAlignRightForLayout(
                  project.layout,
                  rowIdx,
                  project.frames.length,
                );
                const stripFrames = Array.from(
                  { length: rowCols },
                  (_, c) => project.frames[startSlotIndex + c],
                );
                const hasFirstCut = startSlotIndex === 0 && project.frames.length > 0;
                const lastIdx = project.frames.length - 1;
                const hasLastCut =
                  project.frames.length > 0 &&
                  lastIdx >= startSlotIndex &&
                  lastIdx < startSlotIndex + rowCols;

                return (
                  <FilmStrip
                    key={rowIdx}
                    rowIndex={rowIdx}
                    startSlotIndex={startSlotIndex}
                    alignRight={alignRight}
                    isVerticalStrips={isVerticalStrips}
                    maxCols={maxCols}
                    rowCols={rowCols}
                    format={project.format}
                    preset={activePreset}
                    frames={stripFrames}
                    cutMarkings={computedCutMarkings}
                    leaderBurnRatio={hasFirstCut ? effectiveLeaderBurn : 0}
                    tailBurnRatio={hasLastCut ? effectiveTailBurn : 0}
                    tailBurnCol={hasLastCut ? lastIdx - startSlotIndex : undefined}
                    burnFeather={effectiveBurnFeather}
                    burnHalation={effectiveBurnHalation}
                    selectedFrameId={selectedFrameId}
                    toolMode={toolMode}
                    loupeActive={loupeActive}
                    analogFeel={project.options.analog_feel}
                    showBlankRebateNumbers={project.options.show_blank_rebate_numbers}
                    surface={project.options.surface}
                    stripRenderMode={effectiveStripRenderMode}
                    magnified={viewMode === "strip"}
                    onSelectFrame={handleSelectFrame}
                    onFrameToolClick={handleFrameToolClick}
                    onFrameContextMenu={handleFrameContextMenu}
                    onUpdateFrameCrop={handleUpdateFrameCrop}
                    onReorderFrames={handleReorderFrames}
                    onRelinkFrameClick={(fid) => void handleRelinkSingle(fid)}
                  />
                );
              })}
            </div>

            {/* Top-level sheet notes overlay (z-index: 35) — prevents frame notes from clipping behind neighbor cuts */}
            <div className="sheet-notes-overlay">
              {overlayNotes.map(({ note, styleOverride, dragContainer }) => (
                <HandwrittenNote
                  key={note.id}
                  note={note}
                  selected={selectedNoteId === note.id}
                  styleOverride={styleOverride}
                  onSelect={(nid) => {
                    setSelectedNoteId(nid);
                    setInspectorTab("mark");
                  }}
                  onDragStart={(ev, n) => {
                    const container = dragContainer ?? sheetPlateRef.current;
                    if (container) {
                      handleStartDragNote(ev, n, container);
                    }
                  }}
                />
              ))}
            </div>

            {/* Inline Marker Note Composer (positioned right at clicked coordinates) */}
            {pendingNote && (
              <div
                className="inline-note-editor"
                style={{
                  left: `${pendingNote.screenX}px`,
                  top: `${pendingNote.screenY}px`,
                }}
                onClick={(e) => e.stopPropagation()}
              >
                <input
                  autoFocus
                  className="inline-note-input"
                  placeholder={
                    pendingNote.anchor.type === "frame"
                      ? "Frame note (e.g. Print 8x10 +0.5)"
                      : "Sheet margin note..."
                  }
                  value={pendingNote.text}
                  onChange={(e) => setPendingNote({ ...pendingNote, text: e.target.value })}
                  onKeyDown={(e) => {
                    e.stopPropagation();
                    if (isImeComposing(e)) return;
                    if (e.key === "Enter") handleCommitPendingNote();
                    if (e.key === "Escape") setPendingNote(null);
                  }}
                />
                <button type="button" className="lab-btn primary" onClick={handleCommitPendingNote}>
                  ADD
                </button>
                <button type="button" className="lab-btn" onClick={() => setPendingNote(null)}>
                  ESC
                </button>
              </div>
            )}

            {/* Minimal Bottom-Right Archival Corner Stamp */}
            {project.options.plain_stamp && <div className="sheet-corner-stamp">WARMSHEET</div>}
          </div>

          {project.frames.length === 0 && (
            <div className="empty-sheet-callout">
              <div>
                <div
                  style={{
                    fontFamily: "var(--font-mono)",
                    fontSize: "11px",
                    letterSpacing: "0.09em",
                  }}
                >
                  EMPTY CONTACT SHEET — DRAG &amp; DROP SCANS OR IMPORT FROM DISK
                </div>
                <div
                  style={{
                    fontFamily: "var(--font-mono)",
                    fontSize: "9.5px",
                    color: "var(--text-muted)",
                    marginTop: "3px",
                  }}
                >
                  Supports JPEG, PNG, 8/16-bit TIFF · Warmscan live ingest on 127.0.0.1:47891
                </div>
              </div>
              <button
                type="button"
                className="lab-btn primary"
                onClick={() => void handleImportDialog()}
              >
                <ImagePlus size={12} />
                <span>IMPORT SCANS</span>
              </button>
            </div>
          )}
        </main>

        {/* RIGHT INSPECTOR */}
        <Inspector
          activeTab={inspectorTab}
          onChangeTab={setInspectorTab}
          project={project}
          presets={presets}
          catalogFacets={catalogFacets}
          selectedFrame={selectedFrame}
          selectedNote={selectedNote}
          toolMode={toolMode}
          activePenColor={activePenColor}
          overrideScope={overrideScope}
          onChangeOverrideScope={setOverrideScope}
          detectedBurn={detectedBurn}
          receiverStatus={receiverStatus}
          exporting={exporting}
          exportProgress={exportProgress}
          lastExport={lastExport}
          exportError={exportError}
          onSelectStock={(film_stock_id) => commitProject((p) => ({ ...p, film_stock_id }))}
          onSaveCustomPreset={async (preset) => {
            if (isTauriRuntime()) {
              const all = await saveCustomFilmPreset(preset);
              setPresets(all);
            } else {
              setPresets((prev) => [...prev, preset]);
            }
            showToast(`Saved custom preset: ${preset.name}`);
          }}
          onDeleteCustomPreset={async (presetId) => {
            if (isTauriRuntime()) {
              const all = await deleteCustomFilmPreset(presetId);
              setPresets(all);
            } else {
              setPresets((prev) => prev.filter((p) => p.id !== presetId));
            }
          }}
          onChangeFormat={(format: FilmFormat) => {
            const defaultLayout = FORMAT_META[format].layouts[0];
            commitProject((p) => ({
              ...p,
              format,
              layout: {
                ...defaultLayout,
                cut_anchor: p.layout.cut_anchor ?? "start",
              },
            }));
          }}
          onChangeLayout={(layout: SheetLayout) => commitProject((p) => ({ ...p, layout }))}
          onUpdateProjectMeta={(patch) => commitProject((p) => ({ ...p, ...patch }))}
          onUpdateOptions={(patch) =>
            commitProject((p) => ({ ...p, options: { ...p.options, ...patch } }))
          }
          onUpdateFrameCrop={handleUpdateFrameCrop}
          onUpdateFrameMeta={handleUpdateFrameMeta}
          onResetFrameCrop={handleResetFrameCrop}
          onApplyCropToAll={handleApplyCropToAll}
          onRelinkSingle={(fid) => void handleRelinkSingle(fid)}
          onRelinkFolder={() => void handleRelinkFolder()}
          onRemoveFrame={handleRemoveFrame}
          onChangeToolMode={setToolMode}
          onChangePenColor={setActivePenColor}
          onSetFrameMarker={handleSetFrameMarker}
          onSelectNote={setSelectedNoteId}
          onUpdateNote={(noteId, patch) =>
            commitProject((p) => ({
              ...p,
              notes: p.notes.map((n) => (n.id === noteId ? { ...n, ...patch } : n)),
            }))
          }
          onDeleteNote={(noteId) => {
            commitProject((p) => ({
              ...p,
              notes: p.notes.filter((n) => n.id !== noteId),
            }));
            if (selectedNoteId === noteId) setSelectedNoteId(null);
          }}
          onExport={(fmt, res) => void handleExport(fmt, res)}
        />
        </div>
      )}

      {importProgress && (
        <div className="import-progress-toast">
          <div className="import-progress-head">
            <span>
              IMPORTING {importProgress.completed} / {importProgress.total}
            </span>
            <span className="import-progress-file">{importProgress.filename}</span>
          </div>
          <div className="import-progress-track">
            <div
              className="import-progress-fill"
              style={{
                width: `${Math.min(100, Math.round((importProgress.completed / Math.max(1, importProgress.total)) * 100))}%`,
              }}
            />
          </div>
        </div>
      )}

      {appMode === "studio" && (
        <CutFloatingRibbon
          anchor={ribbonAnchor}
          frame={ribbonFrame}
          toolMode={toolMode}
          activePenColor={activePenColor}
          activeNoteFont={activeNoteFont}
          selectedNote={selectedNote}
          pickedCount={project.picked_count}
          rejectedCount={project.rejected_count}
          rollShotDates={project.shot_dates ?? []}
          rollDateEntries={project.date_entries}
          rollCameras={project.cameras ?? []}
          rollLenses={project.lenses ?? []}
          overrideScope={overrideScope}
          onChangeOverrideScope={setOverrideScope}
          manualSplitMarker={ribbonManualSplitMarker}
          onUpsertSplitMarker={handleUpsertSplitMarker}
          onDeleteSplitMarker={handleDeleteSplitMarker}
          onSelectToolForCut={handleSelectToolForCut}
          onUpdateFrameMeta={handleUpdateFrameMeta}
          onEditMetadata={handleEditRollMetadata}
          onUpdateCrop={handleUpdateFrameCrop}
          onApplyCropAll={handleApplyCropToAll}
          onRelinkFrame={(fid) => void handleRelinkSingle(fid)}
          onChangePenColor={setActivePenColor}
          onSetMarker={handleSetFrameMarker}
          onRestrokeMarker={handleRestrokeMarker}
          onChangeNoteFont={(font) => {
            setActiveNoteFont(font);
            if (selectedNote) {
              commitProject((p) => ({
                ...p,
                notes: p.notes.map((n) =>
                  n.id === selectedNote.id ? { ...n, font_family: font } : n,
                ),
              }));
            }
          }}
          onUpdateNote={(noteId, patch) =>
            commitProject((p) => ({
              ...p,
              notes: p.notes.map((n) => (n.id === noteId ? { ...n, ...patch } : n)),
            }))
          }
          onDeleteNote={(noteId) => {
            commitProject((p) => ({
              ...p,
              notes: p.notes.filter((n) => n.id !== noteId),
            }));
            if (selectedNoteId === noteId) setSelectedNoteId(null);
          }}
          onClose={closeRibbon}
        />
      )}

      {appMode === "studio" && frameContextMenu && contextMenuFrame && (
        <FrameContextMenu
          x={frameContextMenu.x}
          y={frameContextMenu.y}
          frame={contextMenuFrame}
          hasManualSplit={contextMenuHasManualSplit}
          editors={installedEditors}
          onClose={() => setFrameContextMenu(null)}
          onRevealInFinder={(path) => void handleRevealFileInFinder(path)}
          onOpenDefault={(path) => void handleOpenFileDefault(path)}
          onOpenWithApp={(filePath, appPath) => void handleOpenFileWithEditor(filePath, appPath)}
          onPickOtherApp={(filePath) => void handlePickOtherAppAndOpen(filePath)}
          onSetMarker={(fid, kind) => handleSetFrameMarker(fid, kind, activePenColor)}
          onEditCutOverride={handleEditCutOverrideFromMenu}
          onToggleSplitHere={handleToggleSplitFromMenu}
          onRelinkFrame={(fid) => void handleRelinkSingle(fid)}
          onRemoveFrame={handleRemoveFrame}
        />
      )}

      {appMode === "studio" && (
        <LoupeOverlay
          active={loupeActive}
          magnification={loupeMag}
          optical={loupeOptical}
          format={project.format}
          cols={project.layout.cols}
          frames={project.frames}
          hoveredFrameId={loupeHoveredFrameId}
          cursorRef={loupeCursorRef}
          layoutKey={loupeLayoutKey}
        />
      )}

      {unsavedModalAction !== null && (
        <div
          className="modal-backdrop"
          onClick={() => {
            if (!saving) setUnsavedModalAction(null);
          }}
        >
          <div
            className="modal-box confirm-modal-box"
            role="dialog"
            aria-modal="true"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="section-label">
              <span>
                {unsavedModalAction.kind === "close"
                  ? "UNSAVED CHANGES · QUIT"
                  : unsavedModalAction.kind === "catalog"
                    ? "UNSAVED CHANGES · CATALOG"
                    : "UNSAVED CHANGES"}
              </span>
              <span>{project.cut_count} CUTS</span>
            </div>
            <div className="confirm-modal-title">
              현재 시트(<strong>{project.roll_title || "UNTITLED"}</strong>)에 저장되지 않은
              작업이 있습니다.
            </div>
            <div className="confirm-modal-desc">
              {unsavedModalAction.kind === "close"
                ? "앱을 종료하기 전에 현재 시트를 카탈로그 라이브러리에 저장할까요?"
                : unsavedModalAction.kind === "catalog"
                  ? `${unsavedModalAction.label} 전에 현재 시트를 현재 카탈로그에 저장할까요?`
                  : "새 롤을 시작하기 전에 현재 시트를 카탈로그 라이브러리에 저장할까요?"}
            </div>
            <div className="confirm-modal-actions">
              <button
                type="button"
                className="lab-btn primary"
                disabled={saving}
                onClick={() => void handleSaveAndProceedUnsaved()}
              >
                {saving
                  ? "SAVING..."
                  : unsavedModalAction.kind === "close"
                    ? "SAVE & QUIT"
                    : unsavedModalAction.kind === "catalog"
                      ? "SAVE & SWITCH"
                      : "SAVE & NEW"}
              </button>
              <button
                type="button"
                className="lab-btn danger"
                disabled={saving}
                onClick={() => void handleDiscardAndProceedUnsaved()}
              >
                {unsavedModalAction.kind === "close"
                  ? "DISCARD & QUIT"
                  : unsavedModalAction.kind === "catalog"
                    ? "DISCARD & SWITCH"
                    : "DISCARD & NEW"}
              </button>
              <button
                type="button"
                className="lab-btn"
                disabled={saving}
                onClick={() => setUnsavedModalAction(null)}
              >
                CANCEL
              </button>
            </div>
          </div>
        </div>
      )}

      {toast && <div className="studio-toast">{toast}</div>}

      <ManualModal open={manualOpen} onClose={() => setManualOpen(false)} />

      <SplashScreen
        visible={splashVisible || aboutOpen}
        fadingOut={splashVisible ? splashFadingOut : false}
        phase={splashVisible ? splashPhase : "about"}
        progressPct={splashProgress}
        statusMessage={splashMessage}
        startupStatus={startupStatus}
        catalogInfo={catalogInfo}
        busy={splashBusy}
        errorMessage={splashError}
        presetCount={presets.length}
        receiverStatus={receiverStatus}
        onClose={() => setAboutOpen(false)}
        onCreateCatalog={handleSplashCreateCatalog}
        onOpenCatalogFile={handleSplashOpenCatalogFile}
        onOpenLegacyFolder={handleSplashOpenLegacyFolder}
        onOpenRecentPath={handleSplashOpenPath}
      />
    </div>
  );
}

export default App;
