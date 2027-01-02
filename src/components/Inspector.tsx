import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  Check,
  Download,
  FolderSearch,
  Link2,
  Plus,
  RotateCcw,
  Trash2,
  X,
} from "lucide-react";
import {
  DEVELOPMENT_PROCESSES,
  FORMAT_META,
  MARKER_COLOR_HEX,
  formatCameraLensSummary,
  formatCutDistribution,
  formatDatesSummary,
  formatLocalIsoDate,
  getEffectiveFrameMeta,
  getRollMetadataDefaults,
  isImeComposing,
  isVerticalStripFormat,
  normalizeFrameMetaAgainstDefaults,
  type BarcodeStyle,
  type BurnBleedMode,
  type CatalogFacets,
  type DateSessionEntry,
  type ExportFormat,
  type ExportProgressEvent,
  type ExportResolution,
  type ExportResult,
  type FilmCategory,
  type FilmFormat,
  type FilmStockPreset,
  type FrameCrop,
  type FrameItem,
  type InspectorTab,
  type MarkerColor,
  type MarkerKind,
  type MarkerNote,
  type NoteFontFamily,
  type OverrideScope,
  type PerfStyle,
  type ReceiverStatus,
  type RollBurnDetection,
  type SheetLayout,
  type StripCutAnchor,
  type ToolMode,
  type WsheetProject,
} from "../types";

interface InspectorProps {
  activeTab: InspectorTab;
  onChangeTab: (tab: InspectorTab) => void;
  project: WsheetProject;
  presets: FilmStockPreset[];
  catalogFacets: CatalogFacets;
  selectedFrame: FrameItem | null;
  selectedNote: MarkerNote | null;
  toolMode: ToolMode;
  activePenColor: MarkerColor;
  overrideScope: OverrideScope;
  onChangeOverrideScope: (scope: OverrideScope) => void;
  detectedBurn: RollBurnDetection;
  receiverStatus: ReceiverStatus;
  exporting: boolean;
  exportProgress: ExportProgressEvent | null;
  lastExport: ExportResult | null;
  exportError: string | null;
  onSelectStock: (stockId: string) => void;
  onSaveCustomPreset: (preset: FilmStockPreset) => Promise<void>;
  onDeleteCustomPreset: (presetId: string) => Promise<void>;
  onChangeFormat: (format: FilmFormat) => void;
  onChangeLayout: (layout: SheetLayout) => void;
  onUpdateProjectMeta: (patch: Partial<WsheetProject>) => void;
  onUpdateOptions: (patch: Partial<WsheetProject["options"]>) => void;
  onUpdateFrameCrop: (frameId: string, crop: FrameCrop) => void;
  onUpdateFrameMeta: (
    frameId: string,
    patch: Partial<Pick<FrameItem, "shot_date" | "camera" | "lens">>,
    scope?: OverrideScope,
  ) => void;
  onResetFrameCrop: (frameId: string) => void;
  onApplyCropToAll: (crop: FrameCrop) => void;
  onRelinkSingle: (frameId: string) => void;
  onRelinkFolder: () => void;
  onRemoveFrame: (frameId: string) => void;
  onChangeToolMode: (mode: ToolMode) => void;
  onChangePenColor: (color: MarkerColor) => void;
  onSetFrameMarker: (frameId: string, kind: MarkerKind, color: MarkerColor) => void;
  onSelectNote: (noteId: string | null) => void;
  onUpdateNote: (noteId: string, patch: Partial<MarkerNote>) => void;
  onDeleteNote: (noteId: string) => void;
  onExport: (format: ExportFormat, resolution: ExportResolution) => void;
}

const CATEGORY_LABELS: Record<FilmCategory, string> = {
  color_negative: "COLOR NEGATIVE",
  color_positive: "COLOR POSITIVE / E-6 SLIDE",
  black_and_white: "B&W NEGATIVE",
};

export const Inspector: React.FC<InspectorProps> = ({
  activeTab,
  onChangeTab,
  project,
  presets,
  catalogFacets,
  selectedFrame,
  selectedNote,
  toolMode,
  activePenColor,
  overrideScope,
  onChangeOverrideScope,
  detectedBurn,
  receiverStatus,
  exporting,
  exportProgress,
  lastExport,
  exportError,
  onSelectStock,
  onSaveCustomPreset,
  onDeleteCustomPreset,
  onChangeFormat,
  onChangeLayout,
  onUpdateProjectMeta,
  onUpdateOptions,
  onUpdateFrameCrop,
  onUpdateFrameMeta,
  onResetFrameCrop,
  onApplyCropToAll,
  onRelinkSingle,
  onRelinkFolder,
  onRemoveFrame,
  onChangeToolMode,
  onChangePenColor,
  onSetFrameMarker,
  onSelectNote,
  onUpdateNote,
  onDeleteNote,
  onExport,
}) => {
  const [stockSearch, setStockSearch] = useState("");
  const [showCustomModal, setShowCustomModal] = useState(false);
  const [customDraft, setCustomDraft] = useState<{
    name: string;
    rebate_label: string;
    secondary_code: string;
    category: FilmCategory;
    base_color: string;
    text_color: string;
    perf_style: PerfStyle;
    barcode_style: BarcodeStyle;
    blank_rebate: boolean;
  }>({
    name: "My Custom Stock 400",
    rebate_label: "CUSTOM LAB 400",
    secondary_code: "CL 400",
    category: "color_negative",
    base_color: "#28180E",
    text_color: "#E8A64B",
    perf_style: "ks",
    barcode_style: "dx135",
    blank_rebate: false,
  });

  const [exportFormat, setExportFormat] = useState<ExportFormat>("png");
  const [exportRes, setExportRes] = useState<ExportResolution>("print300");
  const [newDateInput, setNewDateInput] = useState(() => formatLocalIsoDate());
  const [newCameraInput, setNewCameraInput] = useState("");
  const [newLensInput, setNewLensInput] = useState("");
  const [cutCameraDraft, setCutCameraDraft] = useState("");
  const [cutLensDraft, setCutLensDraft] = useState("");
  const skipCameraBlurRef = useRef(false);
  const skipLensBlurRef = useRef(false);

  useEffect(() => {
    if (!showCustomModal) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (isImeComposing(e)) return;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setShowCustomModal(false);
      }
    };
    document.addEventListener("keydown", handleKeyDown);
    return () => document.removeEventListener("keydown", handleKeyDown);
  }, [showCustomModal]);

  const rollDefaults = useMemo(
    () => getRollMetadataDefaults(project),
    [project.shot_dates, project.cameras, project.lenses],
  );
  const effectiveMeta = useMemo(
    () => (selectedFrame ? getEffectiveFrameMeta(selectedFrame, rollDefaults) : null),
    [selectedFrame, rollDefaults],
  );

  const currentNormCamera = useMemo(() => {
    if (!selectedFrame) return null;
    return (
      normalizeFrameMetaAgainstDefaults({ camera: selectedFrame.camera ?? null }, rollDefaults)
        .camera ?? null
    );
  }, [selectedFrame, rollDefaults]);

  const currentNormLens = useMemo(() => {
    if (!selectedFrame) return null;
    return (
      normalizeFrameMetaAgainstDefaults({ lens: selectedFrame.lens ?? null }, rollDefaults).lens ??
      null
    );
  }, [selectedFrame, rollDefaults]);

  useEffect(() => {
    setCutCameraDraft(currentNormCamera ?? "");
    setCutLensDraft(currentNormLens ?? "");
  }, [selectedFrame?.id, currentNormCamera, currentNormLens]);

  const commitCutCamera = (rawValue?: string, force = false) => {
    if (!selectedFrame) return;
    const rawStr = rawValue ?? cutCameraDraft;
    const normalized = normalizeFrameMetaAgainstDefaults({ camera: rawStr }, rollDefaults);
    const nextVal = normalized.camera ?? null;
    const rawCurrent = selectedFrame.camera?.trim() || null;
    const shouldApplyFromHere =
      force && overrideScope === "from_here" && (rawValue !== undefined || rawStr.trim() !== "");
    if (nextVal === rawCurrent && !shouldApplyFromHere) {
      setCutCameraDraft(nextVal ?? "");
      return;
    }
    setCutCameraDraft(nextVal ?? "");
    onUpdateFrameMeta(selectedFrame.id, { camera: nextVal }, overrideScope);
  };

  const commitCutLens = (rawValue?: string, force = false) => {
    if (!selectedFrame) return;
    const rawStr = rawValue ?? cutLensDraft;
    const normalized = normalizeFrameMetaAgainstDefaults({ lens: rawStr }, rollDefaults);
    const nextVal = normalized.lens ?? null;
    const rawCurrent = selectedFrame.lens?.trim() || null;
    const shouldApplyFromHere =
      force && overrideScope === "from_here" && (rawValue !== undefined || rawStr.trim() !== "");
    if (nextVal === rawCurrent && !shouldApplyFromHere) {
      setCutLensDraft(nextVal ?? "");
      return;
    }
    setCutLensDraft(nextVal ?? "");
    onUpdateFrameMeta(selectedFrame.id, { lens: nextVal }, overrideScope);
  };

  const addChip = (field: "shot_dates" | "cameras" | "lenses", raw: string) => {
    const clean = raw.trim();
    if (!clean) return;
    const current = project[field] ?? [];
    if (current.includes(clean)) return;
    const next = [...current, clean];
    if (field === "shot_dates") {
      onUpdateProjectMeta({
        shot_dates: next,
        shot_date: formatDatesSummary(next),
      });
    } else if (field === "cameras") {
      onUpdateProjectMeta({
        cameras: next,
        camera_lens: formatCameraLensSummary(next, project.lenses ?? []),
      });
    } else {
      onUpdateProjectMeta({
        lenses: next,
        camera_lens: formatCameraLensSummary(project.cameras ?? [], next),
      });
    }
  };

  const promoteChipToDefault = (field: "shot_dates" | "cameras" | "lenses", value: string) => {
    const current = project[field] ?? [];
    const next = [value, ...current.filter((item) => item !== value)];
    if (field === "shot_dates") {
      const nextFrames = project.frames.map((f) =>
        f.shot_date?.trim() === value ? { ...f, shot_date: null } : f,
      );
      onUpdateProjectMeta({
        shot_dates: next,
        shot_date: formatDatesSummary(next),
        frames: nextFrames,
      });
    } else if (field === "cameras") {
      const nextFrames = project.frames.map((f) =>
        f.camera?.trim() === value ? { ...f, camera: null } : f,
      );
      onUpdateProjectMeta({
        cameras: next,
        camera_lens: formatCameraLensSummary(next, project.lenses ?? []),
        frames: nextFrames,
      });
    } else {
      const nextFrames = project.frames.map((f) =>
        f.lens?.trim() === value ? { ...f, lens: null } : f,
      );
      onUpdateProjectMeta({
        lenses: next,
        camera_lens: formatCameraLensSummary(project.cameras ?? [], next),
        frames: nextFrames,
      });
    }
  };

  const updateDateEntryNote = (date: string, nextNote: string) => {
    const nextEntries: Record<string, DateSessionEntry> = { ...(project.date_entries ?? {}) };
    const prevEntry = nextEntries[date];
    if (nextNote === "" && prevEntry?.lat == null && prevEntry?.lng == null) {
      delete nextEntries[date];
    } else {
      nextEntries[date] = { ...(prevEntry ?? {}), note: nextNote };
    }
    onUpdateProjectMeta({ date_entries: nextEntries });
  };

  const removeChip = (field: "shot_dates" | "cameras" | "lenses", value: string) => {
    const current = project[field] ?? [];
    const next = current.filter((item) => item !== value);
    const nextDefault = next[0]?.trim() || null;
    // Also clear matching per-cut overrides so recomputeStats does not re-add the removed chip
    if (field === "shot_dates") {
      const nextFrames = project.frames.map((f) => {
        const trimmed = f.shot_date?.trim() || null;
        return trimmed === value || (nextDefault !== null && trimmed === nextDefault)
          ? { ...f, shot_date: null }
          : f;
      });
      const nextEntries: Record<string, DateSessionEntry> = { ...(project.date_entries ?? {}) };
      delete nextEntries[value];
      onUpdateProjectMeta({
        shot_dates: next,
        shot_date: formatDatesSummary(next),
        date_entries: nextEntries,
        frames: nextFrames,
      });
    } else if (field === "cameras") {
      const nextFrames = project.frames.map((f) => {
        const trimmed = f.camera?.trim() || null;
        return trimmed === value || (nextDefault !== null && trimmed === nextDefault)
          ? { ...f, camera: null }
          : f;
      });
      onUpdateProjectMeta({
        cameras: next,
        camera_lens: formatCameraLensSummary(next, project.lenses ?? []),
        frames: nextFrames,
      });
    } else {
      const nextFrames = project.frames.map((f) => {
        const trimmed = f.lens?.trim() || null;
        return trimmed === value || (nextDefault !== null && trimmed === nextDefault)
          ? { ...f, lens: null }
          : f;
      });
      onUpdateProjectMeta({
        lenses: next,
        camera_lens: formatCameraLensSummary(project.cameras ?? [], next),
        frames: nextFrames,
      });
    }
  };

  const clearChips = (field: "shot_dates" | "cameras" | "lenses") => {
    if (field === "shot_dates") {
      onUpdateProjectMeta({
        shot_dates: [],
        shot_date: "",
        date_entries: {},
        frames: project.frames.map((f) => ({ ...f, shot_date: null })),
      });
    } else if (field === "cameras") {
      onUpdateProjectMeta({
        cameras: [],
        camera_lens: formatCameraLensSummary([], project.lenses ?? []),
        frames: project.frames.map((f) => ({ ...f, camera: null })),
      });
    } else {
      onUpdateProjectMeta({
        lenses: [],
        camera_lens: formatCameraLensSummary(project.cameras ?? [], []),
        frames: project.frames.map((f) => ({ ...f, lens: null })),
      });
    }
  };

  const activePreset = useMemo(
    () => presets.find((p) => p.id === project.film_stock_id) ?? presets[0],
    [presets, project.film_stock_id],
  );

  const groupedPresets = useMemo(() => {
    const q = stockSearch.trim().toLowerCase();
    const filtered = presets.filter((p) => {
      if (!q) return true;
      return (
        p.name.toLowerCase().includes(q) ||
        p.rebate_label.toLowerCase().includes(q) ||
        p.secondary_code.toLowerCase().includes(q) ||
        p.manufacturer.toLowerCase().includes(q)
      );
    });
    const custom = filtered.filter((p) => p.is_custom);
    const cn = filtered.filter((p) => !p.is_custom && p.category === "color_negative");
    const cp = filtered.filter((p) => !p.is_custom && p.category === "color_positive");
    const bw = filtered.filter((p) => !p.is_custom && p.category === "black_and_white");
    return { custom, cn, cp, bw };
  }, [presets, stockSearch]);

  const missingCount = project.frames.filter((f) => f.source_missing).length;
  const currentFormatMeta = FORMAT_META[project.format];
  const isVerticalStrips = isVerticalStripFormat(project.format);

  const handleCreateCustom = async () => {
    const trimmedName = customDraft.name.trim() || "Custom Film";
    const slug = trimmedName
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-|-$/g, "");
    const existingIds = new Set(presets.map((p) => p.id));
    const baseId = `custom-${slug || Date.now().toString(36)}`;
    let uniqueId = baseId;
    if (existingIds.has(uniqueId)) {
      const suffix = Date.now().toString(36).slice(-4);
      uniqueId = `${baseId}-${suffix}`;
      let counter = 2;
      while (existingIds.has(uniqueId)) {
        uniqueId = `${baseId}-${suffix}-${counter}`;
        counter += 1;
      }
    }
    const preset: FilmStockPreset = {
      id: uniqueId,
      name: trimmedName,
      manufacturer: "Custom",
      category: customDraft.category,
      rebate_label: customDraft.blank_rebate ? "" : customDraft.rebate_label.trim(),
      secondary_code: customDraft.secondary_code.trim(),
      fallback_label: customDraft.blank_rebate ? customDraft.rebate_label.trim() : null,
      blank_rebate: customDraft.blank_rebate,
      base_color: customDraft.base_color,
      base_clear_pet: false,
      text_color: customDraft.text_color,
      glow_color: customDraft.text_color,
      glow_strength: 0.4,
      perf_style: customDraft.perf_style,
      barcode_style: customDraft.barcode_style,
      color_patch_style: "none",
      keykode_prefix: customDraft.barcode_style === "keykode_uss128" ? "CS 00 1000" : null,
      has_zero_frame_dots: customDraft.perf_style === "bh1866",
      has_half_frame_indices: customDraft.perf_style === "ks",
      bold_frame_indices: false,
      font_style: customDraft.perf_style === "bh1866" ? "cinema_keykode" : "kodak_gothic",
      is_custom: true,
    };
    await onSaveCustomPreset(preset);
    onSelectStock(preset.id);
    setShowCustomModal(false);
  };

  const renderStockRows = (items: FilmStockPreset[]) =>
    items.map((p) => (
      <button
        key={p.id}
        type="button"
        className={`stock-row ${project.film_stock_id === p.id ? "active" : ""}`}
        onClick={() => onSelectStock(p.id)}
      >
        <span className="stock-swatch" style={{ backgroundColor: p.base_color }}>
          <span className="stock-swatch-bar" style={{ backgroundColor: p.text_color }} />
        </span>
        <span className="stock-row-name">{p.name}</span>
        {p.blank_rebate && <span className="stock-row-badge">BLANK</span>}
        <span className="stock-row-badge">{p.perf_style === "bh1866" ? "BH" : "KS"}</span>
        {p.is_custom && (
          <span
            role="button"
            tabIndex={0}
            title="Delete custom preset"
            aria-label={`Delete custom preset ${p.name}`}
            onClick={(e) => {
              e.stopPropagation();
              void onDeleteCustomPreset(p.id);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                e.stopPropagation();
                void onDeleteCustomPreset(p.id);
              }
            }}
            style={{ color: "var(--accent-red)", display: "inline-flex" }}
          >
            <Trash2 size={11} />
          </span>
        )}
      </button>
    ));

  const renderArchiveChips = (
    field: "shot_dates" | "cameras" | "lenses",
    list: string[],
    removeTitle: string,
  ) => {
    const showDefaultControls = list.length >= 2;
    return list.map((val, idx) => {
      const isDefault = showDefaultControls && idx === 0;
      return (
        <span key={val} className={`meta-chip ${isDefault ? "is-default" : ""}`}>
          {isDefault ? (
            <>
              <span>{val}</span>
              <span className="chip-def-badge" title="롤 기본값 (미지정 컷에 자동 상속)">
                DEF
              </span>
            </>
          ) : showDefaultControls ? (
            <button
              type="button"
              className="chip-promote-btn"
              onClick={() => promoteChipToDefault(field, val)}
              title="클릭하여 롤 기본값(DEF)으로 지정"
            >
              {val}
            </button>
          ) : (
            <span>{val}</span>
          )}
          <button
            type="button"
            className="chip-remove"
            title={removeTitle}
            onClick={() => removeChip(field, val)}
          >
            <X size={9} />
          </button>
        </span>
      );
    });
  };

  const renderCutQuickChips = (
    field: "shot_date" | "camera" | "lens",
    values: string[],
    defaultVal: string | null,
  ) => {
    if (!selectedFrame || values.length === 0) return null;
    const rawVal = selectedFrame[field]?.trim() || null;
    return (
      <div className="inspector-quick-chips">
        {values.map((val) => {
          const cleanVal = val.trim();
          const isDefaultChip = defaultVal !== null && cleanVal === defaultVal;
          const isExplicitActive = rawVal === cleanVal && !isDefaultChip;
          const isInheritedDefault = (rawVal === null || rawVal === defaultVal) && isDefaultChip;

          let baseTitle: string;
          if (isInheritedDefault) {
            baseTitle =
              overrideScope === "from_here"
                ? "롤 기본값 적용 중 · 클릭 시 이 컷부터 끝까지 기본값으로 복귀"
                : "롤 기본값 적용 중";
          } else if (isDefaultChip) {
            baseTitle =
              overrideScope === "from_here"
                ? `클릭하여 이 컷부터 끝까지 롤 기본값(${val})으로 복귀`
                : `클릭하여 이 컷을 롤 기본값(${val})으로 복귀`;
          } else if (isExplicitActive) {
            baseTitle =
              overrideScope === "from_here"
                ? "오버라이드 적용 중 · 클릭하여 이 컷부터 끝까지 롤 기본값으로 복귀"
                : "오버라이드 적용 중 · 클릭하여 해제 (롤 기본값 복귀)";
          } else {
            baseTitle =
              overrideScope === "from_here"
                ? `이 컷부터 끝까지 ${val}로 지정`
                : `이 컷을 ${val}로 지정`;
          }
          const dateNote =
            field === "shot_date"
              ? project.date_entries?.[cleanVal]?.note?.trim() ||
                project.date_entries?.[val]?.note?.trim() ||
                ""
              : "";
          const title = dateNote ? `${val} (${dateNote}) · ${baseTitle}` : baseTitle;

          const chipClass = isExplicitActive
            ? "ribbon-override-chip active"
            : isInheritedDefault
              ? "ribbon-override-chip active-default"
              : "ribbon-override-chip";

          return (
            <button
              key={val}
              type="button"
              className={chipClass}
              onClick={() =>
                onUpdateFrameMeta(
                  selectedFrame.id,
                  { [field]: isDefaultChip ? null : isExplicitActive ? null : val },
                  overrideScope,
                )
              }
              title={title}
            >
              {val}
            </button>
          );
        })}
      </div>
    );
  };

  return (
    <aside className="inspector">
      <div className="inspector-tabs">
        {(["film", "crop", "mark", "export"] as InspectorTab[]).map((tab) => (
          <button
            key={tab}
            type="button"
            className={`inspector-tab ${activeTab === tab ? "active" : ""}`}
            onClick={() => onChangeTab(tab)}
          >
            {tab.toUpperCase()}
          </button>
        ))}
      </div>

      <div className="inspector-scroll">
        {/* ============================================================
            TAB 1: FILM STOCK, FORMAT, LAYOUT & ARCHIVE METADATA
           ============================================================ */}
        {activeTab === "film" && (
          <>
            <div className="panel-section">
              <div className="section-label">
                <span>FILM STOCK ({presets.length})</span>
                <button
                  type="button"
                  className="lab-btn"
                  style={{ height: "20px", padding: "0 6px" }}
                  onClick={() => setShowCustomModal(true)}
                >
                  <Plus size={10} />
                  <span>CUSTOM</span>
                </button>
              </div>

              <input
                className="lab-input"
                value={stockSearch}
                onChange={(e) => setStockSearch(e.target.value)}
                placeholder="Filter 43 stocks (Portra, Vision3, HP5...)"
              />

              <div className="stock-list">
                {groupedPresets.custom.length > 0 && (
                  <>
                    <div className="stock-category-header">CUSTOM PRESETS ({groupedPresets.custom.length})</div>
                    {renderStockRows(groupedPresets.custom)}
                  </>
                )}
                {groupedPresets.cn.length > 0 && (
                  <>
                    <div className="stock-category-header">
                      {CATEGORY_LABELS.color_negative} ({groupedPresets.cn.length})
                    </div>
                    {renderStockRows(groupedPresets.cn)}
                  </>
                )}
                {groupedPresets.cp.length > 0 && (
                  <>
                    <div className="stock-category-header">
                      {CATEGORY_LABELS.color_positive} ({groupedPresets.cp.length})
                    </div>
                    {renderStockRows(groupedPresets.cp)}
                  </>
                )}
                {groupedPresets.bw.length > 0 && (
                  <>
                    <div className="stock-category-header">
                      {CATEGORY_LABELS.black_and_white} ({groupedPresets.bw.length})
                    </div>
                    {renderStockRows(groupedPresets.bw)}
                  </>
                )}
              </div>

              {activePreset && (
                <div className="status-banner">
                  <div>
                    REBATE:{" "}
                    <strong>
                      {activePreset.blank_rebate
                        ? activePreset.fallback_label ?? "(BLANK)"
                        : activePreset.rebate_label}
                    </strong>
                  </div>
                  <div>
                    PERF: {activePreset.perf_style === "bh1866" ? "BH-1866 Cinema" : "KS Stills"} ·{" "}
                    CODE: {activePreset.barcode_style.toUpperCase()}
                  </div>
                </div>
              )}
            </div>

            <div className="panel-section">
              <div className="section-label">
                <span>FORMAT &amp; SHEET LAYOUT</span>
              </div>

              <div className="field-row">
                <span className="field-label">FILM FORMAT</span>
                <select
                  className="lab-select"
                  value={project.format}
                  onChange={(e) => onChangeFormat(e.target.value as FilmFormat)}
                >
                  {(Object.keys(FORMAT_META) as FilmFormat[]).map((fmt) => (
                    <option key={fmt} value={fmt}>
                      {FORMAT_META[fmt].label}
                    </option>
                  ))}
                </select>
              </div>

              <div className="field-row">
                <span className="field-label">
                  <span>STRIP LAYOUT</span>
                  <span>
                    {project.layout.cols} {isVerticalStrips ? "CUTS / STRIP" : "COLS / STRIP"}
                  </span>
                </span>
                <div className="button-grid-3">
                  {currentFormatMeta.layouts.map((lay) => (
                    <button
                      key={lay.preset_id}
                      type="button"
                      className={`lab-btn ${project.layout.preset_id === lay.preset_id ? "active" : ""}`}
                      onClick={() =>
                        onChangeLayout({
                          ...lay,
                          target_frame_count: project.layout.target_frame_count ?? null,
                          cut_anchor: project.layout.cut_anchor ?? "start",
                        })
                      }
                    >
                      {lay.cols}×{lay.rows}
                    </button>
                  ))}
                </div>
              </div>

              <div className="field-row">
                <span className="field-label">
                  <span>CUTS</span>
                  <span style={{ color: "var(--accent-amber)" }}>
                    {formatCutDistribution(project.layout, project.frames.length)}
                  </span>
                </span>
                <div className="cuts-preset-row">
                  <button
                    type="button"
                    className={`lab-btn ${project.layout.target_frame_count == null ? "active" : ""}`}
                    onClick={() =>
                      onChangeLayout({ ...project.layout, target_frame_count: null })
                    }
                    title="임포트된 컷 수에 맞춰 자동으로 스트립 생성 (마지막 스트립 자연 절단)"
                  >
                    AUTO
                  </button>
                  {currentFormatMeta.cutPresets.map((count) => (
                    <button
                      key={count}
                      type="button"
                      className={`lab-btn ${project.layout.target_frame_count === count ? "active" : ""}`}
                      onClick={() =>
                        onChangeLayout({ ...project.layout, target_frame_count: count })
                      }
                    >
                      {count}
                    </button>
                  ))}
                  <input
                    type="number"
                    min={1}
                    max={120}
                    className="lab-input cuts-number-input"
                    placeholder="직접"
                    title="원하는 총 컷 수 직접 입력 (비우면 AUTO)"
                    value={project.layout.target_frame_count ?? ""}
                    onChange={(e) => {
                      const raw = e.target.value.trim();
                      if (!raw) {
                        onChangeLayout({ ...project.layout, target_frame_count: null });
                        return;
                      }
                      const parsed = parseInt(raw, 10);
                      if (!Number.isNaN(parsed)) {
                        const clamped = Math.max(1, Math.min(120, parsed));
                        onChangeLayout({ ...project.layout, target_frame_count: clamped });
                      }
                    }}
                  />
                </div>
              </div>

              <div className="field-row">
                <span className="field-label">
                  <span>STRIP CUT</span>
                  <span>
                    {isVerticalStrips
                      ? (project.layout.cut_anchor ?? "start") === "end"
                        ? "END · TOP"
                        : "START · BOTTOM"
                      : (project.layout.cut_anchor ?? "start") === "end"
                        ? "END · RIGHT"
                        : "START · LEFT"}
                  </span>
                </span>
                <div className="inspector-seg-group cols-2" role="group" aria-label="Strip cut anchor">
                  {(
                    [
                      { id: "start" as StripCutAnchor, label: "START (앞부터)" },
                      { id: "end" as StripCutAnchor, label: "END (뒤부터)" },
                    ] as const
                  ).map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      className={`inspector-seg-btn ${(project.layout.cut_anchor ?? "start") === opt.id ? "active" : ""}`}
                      onClick={() =>
                        onChangeLayout({
                          ...project.layout,
                          cut_anchor: opt.id,
                        })
                      }
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
                {isVerticalStrips ? (
                  <div className="cut-anchor-hint">
                    {(project.layout.cut_anchor ?? "start") === "end"
                      ? "짧은 첫 세로 스트립을 상단 끝에 정렬"
                      : "짧은 마지막 세로 스트립을 하단 끝에 정렬"}
                  </div>
                ) : (
                  (project.layout.cut_anchor ?? "start") === "end" && (
                    <div className="cut-anchor-hint">
                      짧은 앞 스트립을 첫 줄 우측 끝에 정렬
                    </div>
                  )
                )}
              </div>
            </div>

            <div className="panel-section">
              <div className="section-label">
                <span>DARKROOM &amp; REBATE OPTIONS</span>
              </div>

              <div className="field-row">
                <span className="field-label">
                  <span>STRIP RENDER MODE</span>
                  <span>
                    {activePreset?.category === "color_positive"
                      ? "E-6 5000K LIGHTBOX"
                      : (project.options.strip_render_mode ?? "contact_print") === "contact_print"
                        ? "CONTACT PRINT"
                        : "FILM BASE"}
                  </span>
                </span>
                <div className="button-grid-2">
                  <button
                    type="button"
                    className={`lab-btn ${(project.options.strip_render_mode ?? "contact_print") === "contact_print" ? "active" : ""}`}
                    disabled={activePreset?.category === "color_positive"}
                    onClick={() => onUpdateOptions({ strip_render_mode: "contact_print" })}
                    title="암실 인화지 밀착 스타일 (#09090B 배경 + #111114 스트립)"
                  >
                    CONTACT PRINT
                  </button>
                  <button
                    type="button"
                    className={`lab-btn ${(project.options.strip_render_mode ?? "contact_print") === "film_base" ? "active" : ""}`}
                    disabled={activePreset?.category === "color_positive"}
                    onClick={() => onUpdateOptions({ strip_render_mode: "film_base" })}
                    title="필름별 고유 베이스 컬러 및 에지 마킹 컬러 표시"
                  >
                    FILM BASE
                  </button>
                </div>
              </div>

              {(() => {
                const burnMode: BurnBleedMode = project.options.burn_bleed_mode ?? "auto";
                const leaderPct = Math.round(detectedBurn.leader_ratio * 100);
                const tailPct = Math.round(detectedBurn.tail_ratio * 100);
                const hasDetected = leaderPct > 0 || tailPct > 0;
                const autoBadgeText = isVerticalStrips
                  ? leaderPct > 0 && tailPct > 0
                    ? `DETECTED · #1 B ${leaderPct}% · #${project.frames.length} T ${tailPct}%`
                    : leaderPct > 0
                      ? `DETECTED · #1 BOTTOM ${leaderPct}%`
                      : tailPct > 0
                        ? `DETECTED · #${project.frames.length} TOP ${tailPct}%`
                        : "NONE"
                  : leaderPct > 0 && tailPct > 0
                    ? `DETECTED · #1 L ${leaderPct}% · #${project.frames.length} R ${tailPct}%`
                    : leaderPct > 0
                      ? `DETECTED · #1 LEFT ${leaderPct}%`
                      : tailPct > 0
                        ? `DETECTED · #${project.frames.length} RIGHT ${tailPct}%`
                        : "NONE";

                const manualLeaderPct = Math.round((project.options.leader_burn_width ?? 0) * 100);
                const manualTailPct = Math.round((project.options.tail_burn_width ?? 0) * 100);
                const manualFeatherPct = Math.round((project.options.burn_feather ?? 0.09) * 100);
                const manualHalationPct = Math.round((project.options.burn_halation ?? 0.6) * 100);

                return (
                  <div className="field-row">
                    <span className="field-label">
                      <span>LEADER / TAIL BURN</span>
                      <span>{burnMode.toUpperCase()}</span>
                    </span>
                    <div
                      className="inspector-seg-group cols-3"
                      role="group"
                      aria-label="Leader and tail burn bleed mode"
                    >
                      {(["auto", "off", "manual"] as BurnBleedMode[]).map((mode) => (
                        <button
                          key={mode}
                          type="button"
                          className={`inspector-seg-btn ${burnMode === mode ? "active" : ""}`}
                          onClick={() => {
                            if (mode === "manual") {
                              onUpdateOptions({
                                burn_bleed_mode: "manual",
                                leader_burn_width:
                                  project.options.leader_burn_width ??
                                  Math.min(0.85, Math.round(detectedBurn.leader_ratio * 100) / 100),
                                tail_burn_width:
                                  project.options.tail_burn_width ??
                                  Math.min(0.85, Math.round(detectedBurn.tail_ratio * 100) / 100),
                              });
                            } else {
                              onUpdateOptions({ burn_bleed_mode: mode });
                            }
                          }}
                        >
                          {mode.toUpperCase()}
                        </button>
                      ))}
                    </div>

                    {burnMode === "auto" && (
                      <div className={`burn-status-badge ${hasDetected ? "is-detected" : ""}`}>
                        <span className="burn-status-dot" />
                        <span className="burn-status-text">{autoBadgeText}</span>
                      </div>
                    )}

                    {burnMode === "manual" && (
                      <div className="burn-sliders-panel">
                        <div className="burn-slider-row">
                          <span className="field-label">
                            <span>{isVerticalStrips ? "LEADER (#1 BOTTOM)" : "LEADER (#1 LEFT)"}</span>
                            <span>{manualLeaderPct}%</span>
                          </span>
                          <input
                            type="range"
                            className="lab-range"
                            min={0}
                            max={85}
                            step={1}
                            value={manualLeaderPct}
                            onChange={(e) =>
                              onUpdateOptions({
                                leader_burn_width: Number(e.target.value) / 100,
                              })
                            }
                          />
                        </div>

                        <div className="burn-slider-row">
                          <span className="field-label">
                            <span>{isVerticalStrips ? "TAIL (LAST TOP)" : "TAIL (LAST RIGHT)"}</span>
                            <span>{manualTailPct}%</span>
                          </span>
                          <input
                            type="range"
                            className="lab-range"
                            min={0}
                            max={85}
                            step={1}
                            value={manualTailPct}
                            onChange={(e) =>
                              onUpdateOptions({
                                tail_burn_width: Number(e.target.value) / 100,
                              })
                            }
                          />
                        </div>

                        <div className="burn-slider-row">
                          <span className="field-label">
                            <span>FEATHER</span>
                            <span>{manualFeatherPct}%</span>
                          </span>
                          <input
                            type="range"
                            className="lab-range"
                            min={2}
                            max={30}
                            step={1}
                            value={manualFeatherPct}
                            onChange={(e) =>
                              onUpdateOptions({
                                burn_feather: Number(e.target.value) / 100,
                              })
                            }
                          />
                        </div>

                        <div className="burn-slider-row">
                          <span className="field-label">
                            <span>HALATION</span>
                            <span>{manualHalationPct}%</span>
                          </span>
                          <input
                            type="range"
                            className="lab-range"
                            min={0}
                            max={100}
                            step={5}
                            value={manualHalationPct}
                            onChange={(e) =>
                              onUpdateOptions({
                                burn_halation: Number(e.target.value) / 100,
                              })
                            }
                          />
                        </div>
                      </div>
                    )}
                  </div>
                );
              })()}

              <div
                className="toggle-row"
                onClick={() =>
                  onUpdateOptions({
                    show_blank_rebate_numbers: !project.options.show_blank_rebate_numbers,
                  })
                }
              >
                <div>
                  <div className="toggle-row-title">블랭크 리베이트 번호 표시</div>
                  <div className="toggle-row-sub">Aerocolor IV / Aviphot fallback label</div>
                </div>
                <div className={`flat-switch ${project.options.show_blank_rebate_numbers ? "on" : ""}`} />
              </div>

              <div
                className="toggle-row"
                onClick={() => onUpdateOptions({ analog_feel: !project.options.analog_feel })}
              >
                <div>
                  <div className="toggle-row-title">ANALOG FEEL</div>
                  <div className="toggle-row-sub">0.1°–0.3° strip tilt &amp; spacing micro-jitter</div>
                </div>
                <div className={`flat-switch ${project.options.analog_feel ? "on" : ""}`} />
              </div>

              <div
                className="toggle-row"
                onClick={() => onUpdateOptions({ paper_texture: !project.options.paper_texture })}
              >
                <div>
                  <div className="toggle-row-title">DARKROOM PAPER TEXTURE</div>
                  <div className="toggle-row-sub">Subtle fiber matte grain on contact sheet</div>
                </div>
                <div className={`flat-switch ${project.options.paper_texture ? "on" : ""}`} />
              </div>

              <div
                className="toggle-row"
                onClick={() =>
                  onUpdateOptions({
                    surface: project.options.surface === "darkroom" ? "matte_paper" : "darkroom",
                  })
                }
              >
                <div>
                  <div className="toggle-row-title">SHEET SURFACE</div>
                  <div className="toggle-row-sub">
                    {project.options.surface === "darkroom" ? "DARKROOM BLACK" : "MATTE ARCHIVAL PAPER"}
                  </div>
                </div>
                <div className={`flat-switch ${project.options.surface === "matte_paper" ? "on" : ""}`} />
              </div>

              <div
                className="toggle-row"
                onClick={() => onUpdateOptions({ plain_stamp: !project.options.plain_stamp })}
              >
                <div>
                  <div className="toggle-row-title">WARMSHEET CORNER STAMP</div>
                  <div className="toggle-row-sub">
                    {project.options.plain_stamp
                      ? "우하단 스탬프 표시 중 (PLAIN OFF)"
                      : "우하단 스탬프 숨김 (PLAIN ON)"}
                  </div>
                </div>
                <div className={`flat-switch ${project.options.plain_stamp ? "on" : ""}`} />
              </div>

              <div
                className="toggle-row"
                onClick={() =>
                  onUpdateOptions({ show_header_metadata: !project.options.show_header_metadata })
                }
              >
                <div>
                  <div className="toggle-row-title">HEADER ARCHIVE STRIP</div>
                  <div className="toggle-row-sub">Roll title, camera, scanner &amp; stats</div>
                </div>
                <div className={`flat-switch ${project.options.show_header_metadata ? "on" : ""}`} />
              </div>

              <div
                className="toggle-row"
                onClick={() =>
                  onUpdateOptions({
                    show_split_and_cut_marks: !(project.options.show_split_and_cut_marks !== false),
                  })
                }
              >
                <div>
                  <div className="toggle-row-title">SPLIT &amp; CUT MARKINGS</div>
                  <div className="toggle-row-sub">
                    컷 사이 분할선 &amp; 단독 오버라이드 마킹 (Export 포함)
                  </div>
                </div>
                <div
                  className={`flat-switch ${project.options.show_split_and_cut_marks !== false ? "on" : ""}`}
                />
              </div>
            </div>

            <div id="ws-archive-metadata" className="panel-section">
              <div className="section-label">
                <span>ARCHIVE METADATA (.WSHEET V1)</span>
              </div>

              {/* Multi Shot Dates (Chips + Date Picker) */}
              <div className="field-row">
                <span className="field-label">
                  <span>SHOT DATES</span>
                  <span style={{ display: "inline-flex", alignItems: "center", gap: "6px" }}>
                    <span>{(project.shot_dates ?? []).length}</span>
                    {(project.shot_dates ?? []).length > 1 && (
                      <button
                        type="button"
                        className="chip-remove"
                        title="모든 촬영일 비우기"
                        onClick={() => clearChips("shot_dates")}
                        style={{ fontSize: "8.5px", letterSpacing: "0.06em" }}
                      >
                        CLEAR
                      </button>
                    )}
                  </span>
                </span>
                {(project.shot_dates ?? []).length > 0 && (
                  <div className="date-entry-list">
                    {(project.shot_dates ?? []).map((d, idx, dates) => {
                      const showDefaultControls = dates.length >= 2;
                      const isDefault = showDefaultControls && idx === 0;
                      return (
                        <div key={d} className={`date-entry-row ${isDefault ? "is-default" : ""}`}>
                          <div className="date-entry-head">
                            {isDefault ? (
                              <>
                                <span className="date-entry-date">{d}</span>
                                <span
                                  className="chip-def-badge"
                                  title="롤 기본값 (미지정 컷에 자동 상속)"
                                >
                                  DEF
                                </span>
                              </>
                            ) : showDefaultControls ? (
                              <button
                                type="button"
                                className="chip-promote-btn date-entry-date"
                                onClick={() => promoteChipToDefault("shot_dates", d)}
                                title="클릭하여 롤 기본값(DEF)으로 지정"
                              >
                                {d}
                              </button>
                            ) : (
                              <span className="date-entry-date">{d}</span>
                            )}
                          </div>
                          <input
                            type="text"
                            className="date-note-input"
                            list="ws-catalog-date-notes"
                            placeholder="장소 / 촬영 내용 (선택)"
                            value={project.date_entries?.[d]?.note ?? ""}
                            onChange={(e) => updateDateEntryNote(d, e.target.value)}
                          />
                          <button
                            type="button"
                            className="chip-remove"
                            title="Remove date"
                            onClick={() => removeChip("shot_dates", d)}
                          >
                            <X size={9} />
                          </button>
                        </div>
                      );
                    })}
                  </div>
                )}
                <div className="chip-input-row">
                  <input
                    type="date"
                    className="lab-input date-input"
                    value={newDateInput}
                    onChange={(e) => setNewDateInput(e.target.value)}
                  />
                  <button
                    type="button"
                    className="lab-btn"
                    style={{ height: "28px", padding: "0 8px" }}
                    onClick={() => addChip("shot_dates", newDateInput)}
                    title="촬영일 추가"
                  >
                    <Plus size={11} />
                  </button>
                </div>
              </div>

              {/* Multi Cameras (Chips + Text Input) */}
              <div className="field-row">
                <span className="field-label">
                  <span>CAMERAS</span>
                  <span style={{ display: "inline-flex", alignItems: "center", gap: "6px" }}>
                    <span>{(project.cameras ?? []).length}</span>
                    {(project.cameras ?? []).length > 1 && (
                      <button
                        type="button"
                        className="chip-remove"
                        title="모든 카메라 비우기"
                        onClick={() => clearChips("cameras")}
                        style={{ fontSize: "8.5px", letterSpacing: "0.06em" }}
                      >
                        CLEAR
                      </button>
                    )}
                  </span>
                </span>
                <div className="chip-list">
                  {renderArchiveChips("cameras", project.cameras ?? [], "Remove camera")}
                </div>
                <div className="chip-input-row">
                  <input
                    className="lab-input"
                    list="ws-catalog-cameras"
                    value={newCameraInput}
                    placeholder="Add camera (Enter)"
                    onChange={(e) => setNewCameraInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (isImeComposing(e)) return;
                      if (e.key === "Enter") {
                        e.preventDefault();
                        addChip("cameras", newCameraInput);
                        setNewCameraInput("");
                      }
                    }}
                  />
                  <button
                    type="button"
                    className="lab-btn"
                    style={{ height: "28px", padding: "0 8px" }}
                    onClick={() => {
                      addChip("cameras", newCameraInput);
                      setNewCameraInput("");
                    }}
                    title="카메라 추가"
                  >
                    <Plus size={11} />
                  </button>
                </div>
              </div>

              {/* Multi Lenses (Chips + Text Input) */}
              <div className="field-row">
                <span className="field-label">
                  <span>LENSES</span>
                  <span style={{ display: "inline-flex", alignItems: "center", gap: "6px" }}>
                    <span>{(project.lenses ?? []).length}</span>
                    {(project.lenses ?? []).length > 1 && (
                      <button
                        type="button"
                        className="chip-remove"
                        title="모든 렌즈 비우기"
                        onClick={() => clearChips("lenses")}
                        style={{ fontSize: "8.5px", letterSpacing: "0.06em" }}
                      >
                        CLEAR
                      </button>
                    )}
                  </span>
                </span>
                <div className="chip-list">
                  {renderArchiveChips("lenses", project.lenses ?? [], "Remove lens")}
                </div>
                <div className="chip-input-row">
                  <input
                    className="lab-input"
                    list="ws-catalog-lenses"
                    value={newLensInput}
                    placeholder="Add lens (Enter)"
                    onChange={(e) => setNewLensInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (isImeComposing(e)) return;
                      if (e.key === "Enter") {
                        e.preventDefault();
                        addChip("lenses", newLensInput);
                        setNewLensInput("");
                      }
                    }}
                  />
                  <button
                    type="button"
                    className="lab-btn"
                    style={{ height: "28px", padding: "0 8px" }}
                    onClick={() => {
                      addChip("lenses", newLensInput);
                      setNewLensInput("");
                    }}
                    title="렌즈 추가"
                  >
                    <Plus size={11} />
                  </button>
                </div>
              </div>

              {/* Development Process & Developer / Lab */}
              <div className="button-grid-2">
                <div className="field-row">
                  <span className="field-label">PROCESS</span>
                  <select
                    className="lab-select"
                    value={project.development_process || "C-41"}
                    onChange={(e) => onUpdateProjectMeta({ development_process: e.target.value })}
                  >
                    {DEVELOPMENT_PROCESSES.map((proc) => (
                      <option key={proc} value={proc}>
                        {proc}
                      </option>
                    ))}
                  </select>
                </div>
                <div className="field-row">
                  <span className="field-label">DEVELOPER / LAB</span>
                  <input
                    className="lab-input"
                    list="ws-catalog-labs"
                    value={project.developer_or_lab ?? ""}
                    placeholder="Rodinal 1+50 / 현상소"
                    onChange={(e) => onUpdateProjectMeta({ developer_or_lab: e.target.value })}
                  />
                </div>
              </div>

              <div className="field-row">
                <span className="field-label">SCANNER MODEL</span>
                <input
                  className="lab-input"
                  value={project.scanner_model}
                  onChange={(e) => onUpdateProjectMeta({ scanner_model: e.target.value })}
                />
              </div>
              <div className="field-row">
                <span className="field-label">NEGATIVE ENGINE</span>
                <input
                  className="lab-input"
                  value={project.negative_engine}
                  onChange={(e) => onUpdateProjectMeta({ negative_engine: e.target.value })}
                />
              </div>
              <div className="field-row">
                <span className="field-label">LAB LOOK</span>
                <input
                  className="lab-input"
                  value={project.lab_look}
                  onChange={(e) => onUpdateProjectMeta({ lab_look: e.target.value })}
                />
              </div>
            </div>

            {selectedFrame && (() => {
              const rawDate = selectedFrame.shot_date?.trim() || null;
              const rawCamera = selectedFrame.camera?.trim() || null;
              const rawLens = selectedFrame.lens?.trim() || null;
              const isDateOverridden = Boolean(rawDate && rawDate !== rollDefaults.shot_date);
              const isCameraOverridden = Boolean(rawCamera && rawCamera !== rollDefaults.camera);
              const isLensOverridden = Boolean(rawLens && rawLens !== rollDefaults.lens);
              const effectiveDateNote = effectiveMeta?.shot_date
                ? project.date_entries?.[effectiveMeta.shot_date]?.note?.trim() || ""
                : "";

              return (
                <div id="ws-cut-override" className="panel-section">
                  <div className="section-label cut-override-header">
                    <span>CUT OVERRIDE (#{selectedFrame.frame_number})</span>
                    <div
                      className="ribbon-scope-toggle"
                      role="group"
                      aria-label="Metadata override scope"
                    >
                      <button
                        type="button"
                        className={`ribbon-scope-btn ${overrideScope === "single" ? "active" : ""}`}
                        onClick={() => onChangeOverrideScope("single")}
                        title="현재 선택한 컷에만 단독 오버라이드 적용"
                      >
                        ONLY THIS
                      </button>
                      <button
                        type="button"
                        className={`ribbon-scope-btn ${overrideScope === "from_here" ? "active" : ""}`}
                        onClick={() => onChangeOverrideScope("from_here")}
                        title="이 컷부터 롤 마지막 컷까지 일괄 적용 (자동 분할선 생성)"
                      >
                        FROM HERE →
                      </button>
                    </div>
                  </div>

                  <div className="cut-effective-summary" aria-label="Effective cut metadata">
                    <div className="cut-effective-row">
                      <span className="cut-effective-key">DATE</span>
                      <span
                        className={`cut-effective-val ${!effectiveMeta?.shot_date ? "is-empty" : ""}`}
                        title={
                          effectiveMeta?.shot_date
                            ? effectiveDateNote
                              ? `${effectiveMeta.shot_date} · ${effectiveDateNote}`
                              : effectiveMeta.shot_date
                            : undefined
                        }
                      >
                        {effectiveMeta?.shot_date ? (
                          <>
                            {effectiveMeta.shot_date}
                            {effectiveDateNote && (
                              <span className="cut-effective-note"> · {effectiveDateNote}</span>
                            )}
                          </>
                        ) : (
                          "—"
                        )}
                      </span>
                      {effectiveMeta?.shot_date && (
                        <span
                          className={`cut-effective-tag ${isDateOverridden ? "is-ovr" : "is-def"}`}
                          title={isDateOverridden ? "컷 단독 오버라이드" : "롤 기본값 상속"}
                        >
                          {isDateOverridden ? "OVR" : "DEF"}
                        </span>
                      )}
                    </div>
                    <div className="cut-effective-row">
                      <span className="cut-effective-key">CAM</span>
                      <span
                        className={`cut-effective-val ${!effectiveMeta?.camera ? "is-empty" : ""}`}
                      >
                        {effectiveMeta?.camera ?? "—"}
                      </span>
                      {effectiveMeta?.camera && (
                        <span
                          className={`cut-effective-tag ${isCameraOverridden ? "is-ovr" : "is-def"}`}
                          title={isCameraOverridden ? "컷 단독 오버라이드" : "롤 기본값 상속"}
                        >
                          {isCameraOverridden ? "OVR" : "DEF"}
                        </span>
                      )}
                    </div>
                    <div className="cut-effective-row">
                      <span className="cut-effective-key">LENS</span>
                      <span
                        className={`cut-effective-val ${!effectiveMeta?.lens ? "is-empty" : ""}`}
                      >
                        {effectiveMeta?.lens ?? "—"}
                      </span>
                      {effectiveMeta?.lens && (
                        <span
                          className={`cut-effective-tag ${isLensOverridden ? "is-ovr" : "is-def"}`}
                          title={isLensOverridden ? "컷 단독 오버라이드" : "롤 기본값 상속"}
                        >
                          {isLensOverridden ? "OVR" : "DEF"}
                        </span>
                      )}
                    </div>
                  </div>

                  <div className="field-row">
                    <span className="field-label">SHOT DATE</span>
                    {renderCutQuickChips(
                      "shot_date",
                      project.shot_dates ?? [],
                      rollDefaults.shot_date,
                    )}
                    <div className="chip-input-row">
                      <input
                        type="date"
                        className="lab-input date-input"
                        value={selectedFrame.shot_date ?? rollDefaults.shot_date ?? ""}
                        onChange={(e) => {
                          const normalized = normalizeFrameMetaAgainstDefaults(
                            { shot_date: e.target.value || null },
                            rollDefaults,
                          );
                          onUpdateFrameMeta(
                            selectedFrame.id,
                            { shot_date: normalized.shot_date ?? null },
                            overrideScope,
                          );
                        }}
                      />
                      {selectedFrame.shot_date && (
                        <button
                          type="button"
                          className="lab-btn"
                          style={{ height: "28px", padding: "0 7px" }}
                          title="날짜 오버라이드 해제 (롤 기본값 복귀)"
                          onClick={() =>
                            onUpdateFrameMeta(
                              selectedFrame.id,
                              { shot_date: null },
                              overrideScope,
                            )
                          }
                        >
                          <X size={10} />
                        </button>
                      )}
                    </div>
                  </div>

                  <div className="field-row">
                    <span className="field-label">
                      <span>CAMERA</span>
                      <span>ENTER / BLUR 적용</span>
                    </span>
                    {renderCutQuickChips("camera", project.cameras ?? [], rollDefaults.camera)}
                    <div className="chip-input-row">
                      <input
                        className="lab-input"
                        list="ws-catalog-cameras"
                        value={cutCameraDraft}
                        placeholder={
                          rollDefaults.camera
                            ? `기본: ${rollDefaults.camera}`
                            : "카메라 입력 (Enter)"
                        }
                        onChange={(e) => setCutCameraDraft(e.target.value)}
                        onBlur={() => {
                          if (skipCameraBlurRef.current) {
                            skipCameraBlurRef.current = false;
                            return;
                          }
                          commitCutCamera();
                        }}
                        onKeyDown={(e) => {
                          if (isImeComposing(e)) return;
                          if (e.key === "Enter") {
                            e.preventDefault();
                            skipCameraBlurRef.current = true;
                            commitCutCamera(undefined, true);
                            e.currentTarget.blur();
                          } else if (e.key === "Escape") {
                            e.preventDefault();
                            skipCameraBlurRef.current = true;
                            setCutCameraDraft(currentNormCamera ?? "");
                            e.currentTarget.blur();
                          }
                        }}
                      />
                      {cutCameraDraft.trim() !== (currentNormCamera ?? "") && (
                        <button
                          type="button"
                          className="lab-btn primary"
                          style={{ height: "28px", padding: "0 7px" }}
                          title="카메라 적용"
                          onMouseDown={(e) => e.preventDefault()}
                          onClick={() => commitCutCamera(undefined, true)}
                        >
                          <Check size={10} />
                        </button>
                      )}
                      {(selectedFrame.camera || cutCameraDraft) && (
                        <button
                          type="button"
                          className="lab-btn"
                          style={{ height: "28px", padding: "0 7px" }}
                          title="카메라 오버라이드 해제 (롤 기본값 복귀)"
                          onMouseDown={(e) => e.preventDefault()}
                          onClick={() => commitCutCamera("", true)}
                        >
                          <X size={10} />
                        </button>
                      )}
                    </div>
                  </div>

                  <div className="field-row">
                    <span className="field-label">
                      <span>LENS</span>
                      <span>ENTER / BLUR 적용</span>
                    </span>
                    {renderCutQuickChips("lens", project.lenses ?? [], rollDefaults.lens)}
                    <div className="chip-input-row">
                      <input
                        className="lab-input"
                        list="ws-catalog-lenses"
                        value={cutLensDraft}
                        placeholder={
                          rollDefaults.lens ? `기본: ${rollDefaults.lens}` : "렌즈 입력 (Enter)"
                        }
                        onChange={(e) => setCutLensDraft(e.target.value)}
                        onBlur={() => {
                          if (skipLensBlurRef.current) {
                            skipLensBlurRef.current = false;
                            return;
                          }
                          commitCutLens();
                        }}
                        onKeyDown={(e) => {
                          if (isImeComposing(e)) return;
                          if (e.key === "Enter") {
                            e.preventDefault();
                            skipLensBlurRef.current = true;
                            commitCutLens(undefined, true);
                            e.currentTarget.blur();
                          } else if (e.key === "Escape") {
                            e.preventDefault();
                            skipLensBlurRef.current = true;
                            setCutLensDraft(currentNormLens ?? "");
                            e.currentTarget.blur();
                          }
                        }}
                      />
                      {cutLensDraft.trim() !== (currentNormLens ?? "") && (
                        <button
                          type="button"
                          className="lab-btn primary"
                          style={{ height: "28px", padding: "0 7px" }}
                          title="렌즈 적용"
                          onMouseDown={(e) => e.preventDefault()}
                          onClick={() => commitCutLens(undefined, true)}
                        >
                          <Check size={10} />
                        </button>
                      )}
                      {(selectedFrame.lens || cutLensDraft) && (
                        <button
                          type="button"
                          className="lab-btn"
                          style={{ height: "28px", padding: "0 7px" }}
                          title="렌즈 오버라이드 해제 (롤 기본값 복귀)"
                          onMouseDown={(e) => e.preventDefault()}
                          onClick={() => commitCutLens("", true)}
                        >
                          <X size={10} />
                        </button>
                      )}
                    </div>
                  </div>
                </div>
              );
            })()}
          </>
        )}

        {/* ============================================================
            TAB 2: PER-FRAME ZOOM, PAN & ASSET RELINK
           ============================================================ */}
        {activeTab === "crop" && (
          <>
            <div className="panel-section">
              <div className="section-label">
                <span>SELECTED FRAME CROP</span>
                {selectedFrame && <span>#{selectedFrame.frame_number}</span>}
              </div>

              {selectedFrame ? (
                <>
                  <div className="status-banner">
                    <div>FILE: {selectedFrame.original_filename}</div>
                    <div>
                      RES: {selectedFrame.width}×{selectedFrame.height} ·{" "}
                      {selectedFrame.is_live_ingested
                        ? "WARMSCAN LIVE (2000px)"
                        : selectedFrame.source_missing
                          ? "ORIGINAL MISSING (CACHED 1400px)"
                          : "LINKED ORIGINAL"}
                    </div>
                  </div>

                  <div className="field-row">
                    <span className="field-label">
                      <span>ZOOM (BORDER CROP)</span>
                      <span>{selectedFrame.crop.zoom.toFixed(2)}×</span>
                    </span>
                    <input
                      type="range"
                      className="lab-range"
                      min={1}
                      max={2}
                      step={0.01}
                      value={selectedFrame.crop.zoom}
                      onChange={(e) =>
                        onUpdateFrameCrop(selectedFrame.id, {
                          ...selectedFrame.crop,
                          zoom: parseFloat(e.target.value),
                        })
                      }
                    />
                  </div>

                  <div className="field-row">
                    <span className="field-label">
                      <span>PAN X (DX)</span>
                      <span>{selectedFrame.crop.dx.toFixed(2)}</span>
                    </span>
                    <input
                      type="range"
                      className="lab-range"
                      min={-0.5}
                      max={0.5}
                      step={0.01}
                      value={selectedFrame.crop.dx}
                      onChange={(e) =>
                        onUpdateFrameCrop(selectedFrame.id, {
                          ...selectedFrame.crop,
                          dx: parseFloat(e.target.value),
                        })
                      }
                    />
                  </div>

                  <div className="field-row">
                    <span className="field-label">
                      <span>PAN Y (DY)</span>
                      <span>{selectedFrame.crop.dy.toFixed(2)}</span>
                    </span>
                    <input
                      type="range"
                      className="lab-range"
                      min={-0.5}
                      max={0.5}
                      step={0.01}
                      value={selectedFrame.crop.dy}
                      onChange={(e) =>
                        onUpdateFrameCrop(selectedFrame.id, {
                          ...selectedFrame.crop,
                          dy: parseFloat(e.target.value),
                        })
                      }
                    />
                  </div>

                  <div className="button-grid-2">
                    <button
                      type="button"
                      className="lab-btn"
                      onClick={() => onResetFrameCrop(selectedFrame.id)}
                    >
                      <RotateCcw size={11} />
                      <span>초기화</span>
                    </button>
                    <button
                      type="button"
                      className="lab-btn active"
                      onClick={() => onApplyCropToAll(selectedFrame.crop)}
                    >
                      <Check size={11} />
                      <span>전체 컷 적용</span>
                    </button>
                  </div>

                  <div className="button-grid-2" style={{ marginTop: "4px" }}>
                    <button
                      type="button"
                      className="lab-btn"
                      onClick={() => onRelinkSingle(selectedFrame.id)}
                    >
                      <Link2 size={11} />
                      <span>원본 다시 연결</span>
                    </button>
                    <button
                      type="button"
                      className="lab-btn danger"
                      onClick={() => onRemoveFrame(selectedFrame.id)}
                    >
                      <Trash2 size={11} />
                      <span>REMOVE CUT</span>
                    </button>
                  </div>
                </>
              ) : (
                <div className="status-banner">
                  Click any frame on the lightbox to adjust zoom (1.00×–2.00×) and pan to crop
                  scanned black borders. You can also drag directly inside a frame and scroll to
                  zoom.
                </div>
              )}
            </div>

            <div className="panel-section">
              <div className="section-label">
                <span>ASSET LINK HEALTH</span>
                <span>{missingCount} MISSING</span>
              </div>

              <button type="button" className="lab-btn" onClick={onRelinkFolder}>
                <FolderSearch size={12} />
                <span>폴더 일괄 원본 연결 (BATCH RELINK)</span>
              </button>
            </div>
          </>
        )}

        {/* ============================================================
            TAB 3: GREASE PENCIL MARKERS & HANDWRITTEN NOTES
           ============================================================ */}
        {activeTab === "mark" && (
          <>
            <div className="panel-section">
              <div className="section-label">
                <span>ROLL SELECTION STATS</span>
              </div>
              <div className="stat-grid">
                <div className="stat-card">
                  <span className="stat-val">{project.cut_count}</span>
                  <span className="stat-lbl">CUTS</span>
                </div>
                <div className="stat-card">
                  <span className="stat-val" style={{ color: "var(--accent-red)" }}>
                    {project.picked_count}
                  </span>
                  <span className="stat-lbl">PICKED</span>
                </div>
                <div className="stat-card">
                  <span className="stat-val" style={{ color: "var(--text-secondary)" }}>
                    {project.rejected_count}
                  </span>
                  <span className="stat-lbl">REJECT</span>
                </div>
              </div>
            </div>

            <div className="panel-section">
              <div className="section-label">
                <span>STUDIO TOOL</span>
              </div>
              <div className="button-grid-2">
                <button
                  type="button"
                  className={`lab-btn ${toolMode === "select" ? "active" : ""}`}
                  onClick={() => onChangeToolMode("select")}
                >
                  SELECT (V)
                </button>
                <button
                  type="button"
                  className={`lab-btn ${toolMode === "crop" ? "active" : ""}`}
                  onClick={() => onChangeToolMode("crop")}
                >
                  CROP (C)
                </button>
                <button
                  type="button"
                  className={`lab-btn ${toolMode === "pick" ? "active-red" : ""}`}
                  onClick={() => onChangeToolMode("pick")}
                >
                  ○ PICK (P)
                </button>
                <button
                  type="button"
                  className={`lab-btn ${toolMode === "reject" ? "active-red" : ""}`}
                  onClick={() => onChangeToolMode("reject")}
                >
                  ✕ REJECT (X)
                </button>
              </div>
              <button
                type="button"
                className={`lab-btn ${toolMode === "note" ? "active" : ""}`}
                onClick={() => onChangeToolMode("note")}
                style={{ width: "100%" }}
              >
                T NOTE (T)
              </button>

              <div className="field-row" style={{ marginTop: "4px" }}>
                <span className="field-label">PEN COLOR</span>
                <div className="button-grid-2">
                  {(["red", "amber", "white", "green"] as MarkerColor[]).map((c) => (
                    <button
                      key={c}
                      type="button"
                      className={`lab-btn ${activePenColor === c ? "active" : ""}`}
                      onClick={() => onChangePenColor(c)}
                    >
                      <span
                        style={{
                          width: 8,
                          height: 8,
                          backgroundColor: MARKER_COLOR_HEX[c],
                          display: "inline-block",
                        }}
                      />
                      <span>{c.toUpperCase()}</span>
                    </button>
                  ))}
                </div>
              </div>

              {selectedFrame && (
                <div className="field-row" style={{ marginTop: "6px" }}>
                  <span className="field-label">QUICK MARK FRAME #{selectedFrame.frame_number}</span>
                  <div className="button-grid-3">
                    <button
                      type="button"
                      className={`lab-btn ${selectedFrame.marker.kind === "pick" ? "active-red" : ""}`}
                      onClick={() => onSetFrameMarker(selectedFrame.id, "pick", activePenColor)}
                    >
                      ○ PICK
                    </button>
                    <button
                      type="button"
                      className={`lab-btn ${selectedFrame.marker.kind === "reject" ? "active-red" : ""}`}
                      onClick={() => onSetFrameMarker(selectedFrame.id, "reject", activePenColor)}
                    >
                      ✕ REJ
                    </button>
                    <button
                      type="button"
                      className="lab-btn"
                      onClick={() => onSetFrameMarker(selectedFrame.id, "none", activePenColor)}
                    >
                      CLEAR
                    </button>
                  </div>
                </div>
              )}
            </div>

            <div className="panel-section">
              <div className="section-label">
                <span>MARKER NOTES ({project.notes.length})</span>
              </div>

              {selectedNote ? (
                <>
                  <div className="field-row">
                    <span className="field-label">NOTE TEXT</span>
                    <input
                      className="lab-input"
                      value={selectedNote.text}
                      onChange={(e) => onUpdateNote(selectedNote.id, { text: e.target.value })}
                    />
                  </div>

                  <div className="field-row">
                    <span className="field-label">FONT STYLE</span>
                    <div className="button-grid-3">
                      {(["hand", "mono", "sans"] as NoteFontFamily[]).map((ff) => (
                        <button
                          key={ff}
                          type="button"
                          className={`lab-btn ${(selectedNote.font_family ?? "hand") === ff ? "active" : ""}`}
                          onClick={() => onUpdateNote(selectedNote.id, { font_family: ff })}
                        >
                          {ff.toUpperCase()}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div className="field-row">
                    <span className="field-label">
                      <span>RIGHT-HAND SLANT (TILT)</span>
                      <span>{selectedNote.tilt_deg.toFixed(1)}°</span>
                    </span>
                    <input
                      type="range"
                      className="lab-range"
                      min={-6}
                      max={4}
                      step={0.5}
                      value={selectedNote.tilt_deg}
                      onChange={(e) =>
                        onUpdateNote(selectedNote.id, { tilt_deg: parseFloat(e.target.value) })
                      }
                    />
                  </div>

                  <div className="field-row">
                    <span className="field-label">
                      <span>PEN SIZE</span>
                      <span>{Math.round(selectedNote.font_size)}px</span>
                    </span>
                    <input
                      type="range"
                      className="lab-range"
                      min={12}
                      max={40}
                      step={1}
                      value={selectedNote.font_size}
                      onChange={(e) =>
                        onUpdateNote(selectedNote.id, { font_size: parseFloat(e.target.value) })
                      }
                    />
                  </div>

                  <div className="button-grid-2">
                    {(["red", "amber", "white", "green"] as MarkerColor[]).map((c) => (
                      <button
                        key={c}
                        type="button"
                        className={`lab-btn ${selectedNote.color === c ? "active" : ""}`}
                        onClick={() => onUpdateNote(selectedNote.id, { color: c })}
                      >
                        <span
                          style={{
                            width: 8,
                            height: 8,
                            backgroundColor: MARKER_COLOR_HEX[c],
                            display: "inline-block",
                          }}
                        />
                        <span>{c}</span>
                      </button>
                    ))}
                  </div>

                  <button
                    type="button"
                    className="lab-btn danger"
                    onClick={() => onDeleteNote(selectedNote.id)}
                  >
                    <Trash2 size={11} />
                    <span>DELETE NOTE</span>
                  </button>
                </>
              ) : (
                <div className="status-banner">
                  Select <strong>T NOTE</strong> and click anywhere on the contact sheet or a frame
                  to write slanted Sharpie / paint-pen notes.
                </div>
              )}

              {project.notes.length > 0 && (
                <div style={{ display: "flex", flexDirection: "column", gap: "4px" }}>
                  {project.notes.map((n) => (
                    <div
                      key={n.id}
                      className={`note-list-item ${selectedNote?.id === n.id ? "active" : ""}`}
                      onClick={() => onSelectNote(n.id)}
                    >
                      <span
                        style={{
                          fontFamily: "var(--font-hand)",
                          fontSize: "14px",
                          color: MARKER_COLOR_HEX[n.color],
                          overflow: "hidden",
                          textOverflow: "ellipsis",
                          whiteSpace: "nowrap",
                        }}
                      >
                        {n.text}
                      </span>
                      <button
                        type="button"
                        className="lab-btn"
                        style={{ height: "20px", padding: "0 5px" }}
                        onClick={(e) => {
                          e.stopPropagation();
                          onDeleteNote(n.id);
                        }}
                      >
                        <Trash2 size={10} />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </>
        )}

        {/* ============================================================
            TAB 4: HIGH-RES RUST EXPORT & WARMSCAN RECEIVER
           ============================================================ */}
        {activeTab === "export" && (
          <>
            <div className="panel-section">
              <div className="section-label">
                <span>HIGH-RES RUST EXPORT</span>
              </div>

              <div className="field-row">
                <span className="field-label">OUTPUT FORMAT</span>
                <div className="button-grid-3">
                  {(["png", "jpeg", "pdf"] as ExportFormat[]).map((fmt) => (
                    <button
                      key={fmt}
                      type="button"
                      className={`lab-btn ${exportFormat === fmt ? "active" : ""}`}
                      onClick={() => setExportFormat(fmt)}
                    >
                      {fmt.toUpperCase()}
                    </button>
                  ))}
                </div>
              </div>

              <div className="field-row">
                <span className="field-label">RESOLUTION</span>
                <select
                  className="lab-select"
                  value={exportRes}
                  onChange={(e) => setExportRes(e.target.value as ExportResolution)}
                >
                  <option value="web2400">Web — 2400×3000px</option>
                  <option value="print300">Print 300 DPI — 2550×3300px</option>
                  <option value="archival600">Archival 600 DPI — 5100×6600px</option>
                </select>
              </div>

              <button
                type="button"
                className="lab-btn primary"
                style={{ height: "34px", marginTop: "4px" }}
                disabled={exporting}
                onClick={() => onExport(exportFormat, exportRes)}
              >
                <Download size={13} />
                <span>{exporting ? "EXPORTING..." : `EXPORT ${exportFormat.toUpperCase()}`}</span>
              </button>

              {(exporting || exportProgress) && (
                <div className="export-progress-box">
                  <div className="export-progress-head">
                    <span className="export-progress-msg">
                      {exportProgress?.message || "PREPARING EXPORT..."}
                    </span>
                    <span className="export-progress-pct">
                      {exportProgress ? `${exportProgress.percent}%` : "0%"}
                    </span>
                  </div>
                  <div className="export-progress-track">
                    <div
                      className="export-progress-fill"
                      style={{ width: `${exportProgress?.percent ?? 4}%` }}
                    />
                  </div>
                </div>
              )}

              {lastExport && (
                <div className="status-banner success">
                  <div>
                    EXPORTED {lastExport.width}×{lastExport.height}px (
                    {(lastExport.bytes_written / 1024 / 1024).toFixed(2)} MB)
                  </div>
                  <div>{lastExport.output_path}</div>
                </div>
              )}

              {exportError && <div className="status-banner error">{exportError}</div>}
            </div>

            <div className="panel-section">
              <div className="section-label">
                <span>WARMSCAN RECEIVER</span>
                <span style={{ color: receiverStatus.listening ? "var(--accent-green)" : "var(--text-muted)" }}>
                  {receiverStatus.listening ? "LISTENING" : "OFFLINE"}
                </span>
              </div>

              <div className="status-banner">
                <div>HTTP: {receiverStatus.endpoint}</div>
                <div>GET  /api/v1/health</div>
                <div>POST /api/v1/session/start</div>
                <div>POST /api/v1/ingest</div>
                <div style={{ marginTop: "5px", opacity: 0.8 }}>
                  CLI: --import &lt;manifest.json&gt;
                </div>
                <div style={{ opacity: 0.8 }}>URL: warmsheet://import?manifest=...</div>
              </div>
            </div>
          </>
        )}
      </div>

      {/* Catalog Equipment & Lab Autocomplete Datalists */}
      <datalist id="ws-catalog-cameras">
        {catalogFacets.cameras.map((cam) => (
          <option key={cam} value={cam} />
        ))}
      </datalist>
      <datalist id="ws-catalog-lenses">
        {catalogFacets.lenses.map((lens) => (
          <option key={lens} value={lens} />
        ))}
      </datalist>
      <datalist id="ws-catalog-labs">
        {catalogFacets.developers_or_labs.map((lab) => (
          <option key={lab} value={lab} />
        ))}
      </datalist>
      <datalist id="ws-catalog-date-notes">
        {(catalogFacets.date_notes ?? []).map((note) => (
          <option key={note} value={note} />
        ))}
      </datalist>

      {/* Custom Film Stock Preset Modal */}
      {showCustomModal && (
        <div className="modal-backdrop" onClick={() => setShowCustomModal(false)}>
          <div
            className="modal-box"
            role="dialog"
            aria-modal="true"
            aria-label="New Custom Film Stock Preset"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="section-label">
              <span>NEW CUSTOM FILM STOCK PRESET</span>
            </div>

            <div className="field-row">
              <span className="field-label">STOCK NAME</span>
              <input
                className="lab-input"
                value={customDraft.name}
                onChange={(e) => setCustomDraft({ ...customDraft, name: e.target.value })}
              />
            </div>

            <div className="field-row">
              <span className="field-label">REBATE EDGE MARKING</span>
              <input
                className="lab-input"
                value={customDraft.rebate_label}
                onChange={(e) => setCustomDraft({ ...customDraft, rebate_label: e.target.value })}
              />
            </div>

            <div className="button-grid-2">
              <div className="field-row">
                <span className="field-label">SECONDARY CODE</span>
                <input
                  className="lab-input"
                  value={customDraft.secondary_code}
                  onChange={(e) =>
                    setCustomDraft({ ...customDraft, secondary_code: e.target.value })
                  }
                />
              </div>
              <div className="field-row">
                <span className="field-label">CATEGORY</span>
                <select
                  className="lab-select"
                  value={customDraft.category}
                  onChange={(e) =>
                    setCustomDraft({ ...customDraft, category: e.target.value as FilmCategory })
                  }
                >
                  <option value="color_negative">Color Negative</option>
                  <option value="color_positive">Color Positive (E-6)</option>
                  <option value="black_and_white">B&amp;W Negative</option>
                </select>
              </div>
            </div>

            <div className="button-grid-2">
              <div className="field-row">
                <span className="field-label">BASE HEX</span>
                <input
                  className="lab-input"
                  value={customDraft.base_color}
                  onChange={(e) => setCustomDraft({ ...customDraft, base_color: e.target.value })}
                />
              </div>
              <div className="field-row">
                <span className="field-label">TEXT HEX</span>
                <input
                  className="lab-input"
                  value={customDraft.text_color}
                  onChange={(e) => setCustomDraft({ ...customDraft, text_color: e.target.value })}
                />
              </div>
            </div>

            <div className="button-grid-2">
              <div className="field-row">
                <span className="field-label">PERFORATION</span>
                <select
                  className="lab-select"
                  value={customDraft.perf_style}
                  onChange={(e) =>
                    setCustomDraft({ ...customDraft, perf_style: e.target.value as PerfStyle })
                  }
                >
                  <option value="ks">KS (Stills)</option>
                  <option value="bh1866">BH-1866 (Cinema)</option>
                </select>
              </div>
              <div className="field-row">
                <span className="field-label">BARCODE</span>
                <select
                  className="lab-select"
                  value={customDraft.barcode_style}
                  onChange={(e) =>
                    setCustomDraft({
                      ...customDraft,
                      barcode_style: e.target.value as BarcodeStyle,
                    })
                  }
                >
                  <option value="dx135">135 DX Barcode</option>
                  <option value="keykode_uss128">Cinema USS-128 Keykode</option>
                  <option value="none">None</option>
                </select>
              </div>
            </div>

            <div
              className="toggle-row"
              onClick={() =>
                setCustomDraft({ ...customDraft, blank_rebate: !customDraft.blank_rebate })
              }
            >
              <div className="toggle-row-title">Blank Rebate Stock (Hidden by default)</div>
              <div className={`flat-switch ${customDraft.blank_rebate ? "on" : ""}`} />
            </div>

            <div className="button-grid-2" style={{ marginTop: "6px" }}>
              <button type="button" className="lab-btn" onClick={() => setShowCustomModal(false)}>
                CANCEL
              </button>
              <button type="button" className="lab-btn primary" onClick={handleCreateCustom}>
                SAVE PRESET
              </button>
            </div>
          </div>
        </div>
      )}
    </aside>
  );
};
