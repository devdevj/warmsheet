import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  Check,
  Circle,
  Crop,
  Crosshair,
  Link2Off,
  RefreshCw,
  SeparatorVertical,
  SlidersHorizontal,
  Trash2,
  Type,
  X,
} from "lucide-react";
import {
  MARKER_COLOR_HEX,
  isImeComposing,
  type DateSessionEntry,
  type FrameCrop,
  type FrameItem,
  type MarkerColor,
  type MarkerKind,
  type MarkerNote,
  type NoteFontFamily,
  type OverrideScope,
  type SplitMarker,
  type ToolMode,
} from "../types";

export interface RibbonAnchor {
  frameId: string;
  rect: { left: number; top: number; width: number; height: number };
}

export interface CutFloatingRibbonProps {
  anchor: RibbonAnchor | null;
  frame: FrameItem | null;
  toolMode: ToolMode;
  activePenColor: MarkerColor;
  activeNoteFont: NoteFontFamily;
  selectedNote: MarkerNote | null;
  pickedCount: number;
  rejectedCount: number;
  rollShotDates: string[];
  rollDateEntries?: Record<string, DateSessionEntry>;
  rollCameras: string[];
  rollLenses: string[];
  overrideScope: OverrideScope;
  onChangeOverrideScope: (scope: OverrideScope) => void;
  manualSplitMarker: SplitMarker | null;
  onUpsertSplitMarker: (frameId: string, label: string, color: MarkerColor) => void;
  onDeleteSplitMarker: (frameId: string) => void;
  onSelectToolForCut: (tool: Exclude<ToolMode, "select">) => void;
  onUpdateFrameMeta: (
    frameId: string,
    patch: Partial<Pick<FrameItem, "shot_date" | "camera" | "lens">>,
    scope?: OverrideScope,
  ) => void;
  onEditMetadata: () => void;
  onUpdateCrop: (frameId: string, crop: FrameCrop) => void;
  onApplyCropAll: (crop: FrameCrop) => void;
  onRelinkFrame: (frameId: string) => void;
  onChangePenColor: (color: MarkerColor) => void;
  onSetMarker: (frameId: string, kind: MarkerKind, color: MarkerColor) => void;
  onRestrokeMarker: (frameId: string) => void;
  onChangeNoteFont: (font: NoteFontFamily) => void;
  onUpdateNote: (noteId: string, patch: Partial<MarkerNote>) => void;
  onDeleteNote: (noteId: string) => void;
  onClose: () => void;
}

const PEN_COLORS: { id: MarkerColor; label: string }[] = [
  { id: "red", label: "Red grease pencil" },
  { id: "amber", label: "Amber grease pencil" },
  { id: "white", label: "White paint pen" },
  { id: "green", label: "Green grease pencil" },
];

const NOTE_FONTS: { id: NoteFontFamily; label: string }[] = [
  { id: "hand", label: "HAND" },
  { id: "mono", label: "MONO" },
  { id: "sans", label: "SANS" },
];

function formatFrameBadge(frame: FrameItem): string {
  const trimmed = frame.frame_number?.trim();
  if (trimmed) {
    return trimmed.startsWith("#") ? trimmed : `#${trimmed}`;
  }
  return `#${String(frame.index + 1).padStart(2, "0")}`;
}

export const CutFloatingRibbon: React.FC<CutFloatingRibbonProps> = ({
  anchor,
  frame,
  toolMode,
  activePenColor,
  activeNoteFont,
  selectedNote,
  pickedCount,
  rejectedCount,
  rollShotDates,
  rollDateEntries,
  rollCameras,
  rollLenses,
  overrideScope,
  onChangeOverrideScope,
  manualSplitMarker,
  onUpsertSplitMarker,
  onDeleteSplitMarker,
  onSelectToolForCut,
  onUpdateFrameMeta,
  onEditMetadata,
  onUpdateCrop,
  onApplyCropAll,
  onRelinkFrame,
  onChangePenColor,
  onSetMarker,
  onRestrokeMarker,
  onChangeNoteFont,
  onUpdateNote,
  onDeleteNote,
  onClose,
}) => {
  const ribbonRef = useRef<HTMLDivElement | null>(null);
  const [measuredHalfWidth, setMeasuredHalfWidth] = useState<number>(220);
  const [measuredHeight, setMeasuredHeight] = useState<number>(96);
  const [topBarBottom, setTopBarBottom] = useState<number>(44);
  const [viewportWidth, setViewportWidth] = useState<number>(() =>
    typeof window !== "undefined" ? window.innerWidth : 1280,
  );
  const [viewportHeight, setViewportHeight] = useState<number>(() =>
    typeof window !== "undefined" ? window.innerHeight : 800,
  );
  const [splitEditorOpen, setSplitEditorOpen] = useState<boolean>(false);
  const [splitLabelDraft, setSplitLabelDraft] = useState<string>("");
  const [splitColorDraft, setSplitColorDraft] = useState<MarkerColor>("amber");

  useEffect(() => {
    setSplitEditorOpen(false);
  }, [frame?.id, toolMode]);

  useLayoutEffect(() => {
    const updateMetrics = () => {
      if (typeof window !== "undefined") {
        setViewportWidth(window.innerWidth);
        setViewportHeight(window.innerHeight);
      }
      if (typeof document !== "undefined") {
        const topBarEl = document.querySelector(".topbar");
        if (topBarEl) {
          const rect = topBarEl.getBoundingClientRect();
          if (rect.bottom > 0) {
            setTopBarBottom(Math.ceil(rect.bottom));
          }
        }
      }
      if (ribbonRef.current) {
        const w = ribbonRef.current.offsetWidth;
        const h = ribbonRef.current.offsetHeight;
        if (w > 0) {
          setMeasuredHalfWidth(Math.max(180, Math.ceil(w / 2) + 12));
        }
        if (h > 0) {
          setMeasuredHeight(Math.ceil(h));
        }
      }
    };
    updateMetrics();
    window.addEventListener("resize", updateMetrics);
    let ro: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined" && ribbonRef.current) {
      ro = new ResizeObserver(updateMetrics);
      ro.observe(ribbonRef.current);
    }
    return () => {
      window.removeEventListener("resize", updateMetrics);
      ro?.disconnect();
    };
  }, [
    anchor,
    frame?.id,
    frame?.source_missing,
    toolMode,
    selectedNote?.id,
    rollShotDates.length,
    rollCameras.length,
    rollLenses.length,
    splitEditorOpen,
    manualSplitMarker?.id,
    overrideScope,
  ]);

  if (!anchor || !frame) return null;

  const isSelectMode = toolMode === "select";
  const fallbackHeight = isSelectMode ? (splitEditorOpen ? 132 : 96) : 40;
  const ribbonHeight = measuredHeight > 0 ? measuredHeight : fallbackHeight;
  const minTop = Math.max(52, topBarBottom + 8);
  const maxTop = Math.max(minTop, viewportHeight - ribbonHeight - 8);
  const anchorBottom = anchor.rect.top + anchor.rect.height;
  const aboveTop = anchor.rect.top - 10 - ribbonHeight;
  const belowTop = anchorBottom + 10;
  const flipBelow =
    aboveTop < minTop &&
    (belowTop <= maxTop ||
      viewportHeight - 8 - anchorBottom >= anchor.rect.top - minTop);
  const rawTop = flipBelow ? belowTop : aboveTop;
  const top = Math.round(Math.max(minTop, Math.min(maxTop, rawTop)));
  const transform = "translate(-50%, 0)";

  const centerX = anchor.rect.left + anchor.rect.width / 2;
  const minMargin = Math.min(measuredHalfWidth, Math.max(16, viewportWidth / 2 - 8));
  const clampedLeft = Math.max(minMargin, Math.min(viewportWidth - minMargin, centerX));

  const stopAll = (e: React.SyntheticEvent) => {
    e.stopPropagation();
  };

  const activeNoteColor: MarkerColor = selectedNote?.color ?? activePenColor;
  const currentNoteFont: NoteFontFamily = selectedNote?.font_family ?? activeNoteFont;
  const currentNoteSize = selectedNote?.font_size ?? 20;
  const currentNoteTilt = selectedNote?.tilt_deg ?? -2.5;
  const markerKind = frame.marker.kind;
  const hasAnyRollChips =
    rollShotDates.length > 0 || rollCameras.length > 0 || rollLenses.length > 0;
  const defaultDate = rollShotDates[0]?.trim() || null;
  const defaultCamera = rollCameras[0]?.trim() || null;
  const defaultLens = rollLenses[0]?.trim() || null;

  const renderOverrideChips = (
    field: "shot_date" | "camera" | "lens",
    values: string[],
    defaultVal: string | null,
  ) => {
    const rawVal = frame[field]?.trim() || null;
    return values.map((val) => {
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
          ? rollDateEntries?.[cleanVal]?.note?.trim() || rollDateEntries?.[val]?.note?.trim() || ""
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
              frame.id,
              { [field]: isDefaultChip ? null : isExplicitActive ? null : val },
              overrideScope,
            )
          }
          title={title}
        >
          {val}
        </button>
      );
    });
  };

  const handleToggleSplit = () => {
    if (!manualSplitMarker) {
      setSplitLabelDraft("");
      setSplitColorDraft("amber");
      onUpsertSplitMarker(frame.id, "", "amber");
      setSplitEditorOpen(true);
      return;
    }
    if (splitEditorOpen) {
      setSplitEditorOpen(false);
    } else {
      setSplitLabelDraft(manualSplitMarker.label);
      setSplitColorDraft(manualSplitMarker.color);
      setSplitEditorOpen(true);
    }
  };

  const handleSaveSplit = () => {
    onUpsertSplitMarker(frame.id, splitLabelDraft.trim(), splitColorDraft);
    setSplitEditorOpen(false);
  };

  const handleDeleteSplit = () => {
    onDeleteSplitMarker(frame.id);
    setSplitEditorOpen(false);
  };

  return (
    <div
      ref={ribbonRef}
      className={`cut-floating-ribbon ${flipBelow ? "below" : "above"} mode-${toolMode} ${isSelectMode ? "is-select-ribbon" : ""}`}
      style={{
        position: "fixed",
        left: `${clampedLeft}px`,
        top: `${top}px`,
        transform,
        zIndex: 88,
      }}
      role="toolbar"
      aria-label={`Cut ${formatFrameBadge(frame)} tools`}
      onClick={stopAll}
      onPointerDown={stopAll}
      onMouseDown={stopAll}
    >
      {/* STATE A: SELECT mode — 4-tool quick launcher + per-cut roll override chips */}
      {isSelectMode && (
        <>
          <div className="ribbon-top-row">
            <div className="ribbon-group">
              <span className="ribbon-readout ribbon-frame-badge">{formatFrameBadge(frame)}</span>
            </div>
            <span className="ribbon-sep" aria-hidden="true" />
            <div className="ribbon-group">
              <button
                type="button"
                className="lab-btn ribbon-launch-btn"
                onClick={() => onSelectToolForCut("crop")}
                title="Crop & pan cut (C)"
              >
                <Crop size={11} />
                <span>CROP</span>
                <kbd className="kbd-badge">C</kbd>
              </button>
              <button
                type="button"
                className="lab-btn ribbon-launch-btn"
                onClick={() => onSelectToolForCut("pick")}
                title="Circle pick cut (P)"
              >
                <Circle size={11} />
                <span>PICK</span>
                <kbd className="kbd-badge">P</kbd>
              </button>
              <button
                type="button"
                className="lab-btn ribbon-launch-btn"
                onClick={() => onSelectToolForCut("reject")}
                title="Cross out cut (X)"
              >
                <X size={11} />
                <span>REJECT</span>
                <kbd className="kbd-badge">X</kbd>
              </button>
              <button
                type="button"
                className="lab-btn ribbon-launch-btn"
                onClick={() => onSelectToolForCut("note")}
                title="Add annotation note (T)"
              >
                <Type size={11} />
                <span>NOTE</span>
                <kbd className="kbd-badge">T</kbd>
              </button>
            </div>
            <span className="ribbon-sep" aria-hidden="true" />
            <div className="ribbon-group">
              <button
                type="button"
                className={`lab-btn ribbon-split-btn ${manualSplitMarker !== null ? "has-split" : ""}`}
                onClick={handleToggleSplit}
                title={
                  manualSplitMarker !== null
                    ? "컷 앞 분할선 메모/색상 편집 또는 삭제"
                    : "이 컷 앞에 분할선 추가"
                }
              >
                <SeparatorVertical size={11} />
                <span>SPLIT</span>
              </button>
            </div>
            <span className="ribbon-sep" aria-hidden="true" />
            <button
              type="button"
              className="lab-btn ribbon-close-btn"
              onClick={onClose}
              title="Close ribbon (Esc)"
              aria-label="Close floating ribbon"
            >
              <X size={12} />
            </button>
          </div>

          {splitEditorOpen && (
            <div className="ribbon-split-editor-row">
              <span className="ribbon-override-label">SPLIT |</span>
              <input
                type="text"
                className="ribbon-split-input"
                autoFocus
                placeholder="챕터 메모 (예: 성수동 → 을지로)"
                value={splitLabelDraft}
                onChange={(e) => setSplitLabelDraft(e.target.value)}
                onKeyDown={(e) => {
                  e.stopPropagation();
                  if (isImeComposing(e)) return;
                  if (e.key === "Enter") {
                    e.preventDefault();
                    handleSaveSplit();
                  } else if (e.key === "Escape") {
                    e.preventDefault();
                    setSplitEditorOpen(false);
                  }
                }}
              />
              <div
                className="pen-swatches"
                role="group"
                aria-label="Split marker color"
                style={{ height: "24px" }}
              >
                {PEN_COLORS.map((c) => (
                  <button
                    key={c.id}
                    type="button"
                    className={`pen-swatch ${splitColorDraft === c.id ? "active" : ""}`}
                    style={{ backgroundColor: MARKER_COLOR_HEX[c.id] }}
                    title={c.label}
                    aria-label={c.label}
                    onClick={() => {
                      setSplitColorDraft(c.id);
                      onUpsertSplitMarker(frame.id, splitLabelDraft.trim(), c.id);
                    }}
                  />
                ))}
              </div>
              <button
                type="button"
                className="lab-btn primary"
                style={{ height: "24px", padding: "0 7px" }}
                onClick={handleSaveSplit}
                title="분할선 메모 저장 (Enter)"
              >
                <span>SAVE</span>
              </button>
              <button
                type="button"
                className="lab-btn danger"
                style={{ height: "24px", padding: "0 7px" }}
                onClick={handleDeleteSplit}
                title="수동 분할선 삭제"
              >
                <Trash2 size={10} />
                <span>DEL</span>
              </button>
            </div>
          )}

          <div className="ribbon-override-row">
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

            {rollShotDates.length > 0 && (
              <div className="ribbon-override-group">
                <span className="ribbon-override-label">DATE</span>
                <div className="ribbon-override-chips">
                  {renderOverrideChips("shot_date", rollShotDates, defaultDate)}
                </div>
              </div>
            )}

            {rollCameras.length > 0 && (
              <div className="ribbon-override-group">
                <span className="ribbon-override-label">CAM</span>
                <div className="ribbon-override-chips">
                  {renderOverrideChips("camera", rollCameras, defaultCamera)}
                </div>
              </div>
            )}

            {rollLenses.length > 0 && (
              <div className="ribbon-override-group">
                <span className="ribbon-override-label">LENS</span>
                <div className="ribbon-override-chips">
                  {renderOverrideChips("lens", rollLenses, defaultLens)}
                </div>
              </div>
            )}

            {!hasAnyRollChips && (
              <span className="ribbon-override-empty">NO ROLL METADATA CHIPS</span>
            )}

            <button
              type="button"
              className="lab-btn ribbon-edit-btn"
              onClick={onEditMetadata}
              title="FILM 탭 ARCHIVE METADATA 편집으로 이동"
            >
              <SlidersHorizontal size={10} />
              <span>EDIT</span>
            </button>
          </div>
        </>
      )}

      {/* STATE B1: CROP mode */}
      {toolMode === "crop" && (
        <>
          <div className="ribbon-group">
            <span className="ribbon-readout ribbon-frame-badge">{formatFrameBadge(frame)}</span>
          </div>
          <span className="ribbon-sep" aria-hidden="true" />
          <div className="ribbon-group">
            <input
              type="range"
              className="ribbon-range"
              min={1}
              max={2}
              step={0.01}
              value={frame.crop.zoom}
              aria-label="Cut zoom"
              onChange={(e) =>
                onUpdateCrop(frame.id, {
                  ...frame.crop,
                  zoom: Number(e.target.value),
                })
              }
            />
            <span className="ribbon-readout">{frame.crop.zoom.toFixed(2)}×</span>
          </div>
          <span className="ribbon-sep" aria-hidden="true" />
          <div className="ribbon-group">
            <button
              type="button"
              className={`lab-btn ${Math.abs(frame.crop.zoom - 1) < 0.005 ? "active" : ""}`}
              onClick={() => onUpdateCrop(frame.id, { ...frame.crop, zoom: 1 })}
              title="Reset zoom to 1:1"
            >
              1:1
            </button>
            <button
              type="button"
              className="lab-btn"
              onClick={() => onUpdateCrop(frame.id, { ...frame.crop, dx: 0, dy: 0 })}
              title="Center pan offset"
            >
              <Crosshair size={11} />
              <span>CENTER</span>
            </button>
            <button
              type="button"
              className="lab-btn"
              onClick={() => onApplyCropAll(frame.crop)}
              title="Apply current crop to all cuts in roll"
            >
              <Check size={11} />
              <span>APPLY ALL</span>
            </button>
            {frame.source_missing && (
              <button
                type="button"
                className="lab-btn danger"
                onClick={() => onRelinkFrame(frame.id)}
                title="Relink missing source file"
              >
                <Link2Off size={11} />
                <span>RELINK</span>
              </button>
            )}
          </div>
        </>
      )}

      {/* STATE B2: PICK / REJECT mode */}
      {(toolMode === "pick" || toolMode === "reject") && (
        <>
          <div className="ribbon-group">
            <div className="pen-swatches" role="group" aria-label="Grease pencil color">
              {PEN_COLORS.map((c) => {
                const isActive =
                  (markerKind !== "none" ? frame.marker.color : activePenColor) === c.id;
                return (
                  <button
                    key={c.id}
                    type="button"
                    className={`pen-swatch ${isActive ? "active" : ""}`}
                    style={{ backgroundColor: MARKER_COLOR_HEX[c.id] }}
                    title={c.label}
                    aria-label={c.label}
                    onClick={() => {
                      onChangePenColor(c.id);
                      if (markerKind !== "none") {
                        onSetMarker(frame.id, markerKind, c.id);
                      }
                    }}
                  />
                );
              })}
            </div>
          </div>
          <span className="ribbon-sep" aria-hidden="true" />
          <div className="ribbon-group">
            <div className="seg-group" role="group" aria-label="Cut marker">
              <button
                type="button"
                className={`seg-btn ${markerKind === "pick" ? "active-pick" : ""}`}
                onClick={() => onSetMarker(frame.id, "pick", activePenColor)}
                title="Mark cut as PICK"
              >
                <Circle size={10} />
                <span>PICK</span>
              </button>
              <button
                type="button"
                className={`seg-btn ${markerKind === "reject" ? "active-pick" : ""}`}
                onClick={() => onSetMarker(frame.id, "reject", activePenColor)}
                title="Mark cut as REJECT"
              >
                <X size={11} />
                <span>REJECT</span>
              </button>
              <button
                type="button"
                className={`seg-btn ${markerKind === "none" ? "active" : ""}`}
                onClick={() => onSetMarker(frame.id, "none", activePenColor)}
                title="Clear cut marker"
              >
                <span>CLEAR</span>
              </button>
            </div>
            <button
              type="button"
              className="lab-btn"
              disabled={markerKind === "none"}
              onClick={() => onRestrokeMarker(frame.id)}
              title="Re-generate hand-drawn grease pencil stroke"
            >
              <RefreshCw size={11} />
              <span>RE-STROKE</span>
            </button>
          </div>
          <span className="ribbon-sep" aria-hidden="true" />
          <div className="ribbon-group">
            <span className="ribbon-readout" title="Roll pick / reject tally">
              {pickedCount}P / {rejectedCount}R
            </span>
          </div>
        </>
      )}

      {/* STATE B3: NOTE mode */}
      {toolMode === "note" && (
        <>
          <div className="ribbon-group">
            <div className="pen-swatches" role="group" aria-label="Note ink color">
              {PEN_COLORS.map((c) => (
                <button
                  key={c.id}
                  type="button"
                  className={`pen-swatch ${activeNoteColor === c.id ? "active" : ""}`}
                  style={{ backgroundColor: MARKER_COLOR_HEX[c.id] }}
                  title={c.label}
                  aria-label={c.label}
                  onClick={() => {
                    onChangePenColor(c.id);
                    if (selectedNote) {
                      onUpdateNote(selectedNote.id, { color: c.id });
                    }
                  }}
                />
              ))}
            </div>
          </div>
          <span className="ribbon-sep" aria-hidden="true" />
          <div className="ribbon-group">
            <div className="seg-group" role="group" aria-label="Note font style">
              {NOTE_FONTS.map((f) => (
                <button
                  key={f.id}
                  type="button"
                  className={`seg-btn ${currentNoteFont === f.id ? "active" : ""}`}
                  onClick={() => {
                    onChangeNoteFont(f.id);
                    if (selectedNote) {
                      onUpdateNote(selectedNote.id, { font_family: f.id });
                    }
                  }}
                  title={`${f.label} typography`}
                >
                  {f.label}
                </button>
              ))}
            </div>
          </div>
          <span className="ribbon-sep" aria-hidden="true" />
          <div className="ribbon-group">
            <input
              type="range"
              className="ribbon-range"
              min={12}
              max={40}
              step={1}
              value={currentNoteSize}
              disabled={!selectedNote}
              aria-label="Note font size"
              title={selectedNote ? "Font size (px)" : "Select a note to adjust size"}
              onChange={(e) => {
                if (selectedNote) {
                  onUpdateNote(selectedNote.id, { font_size: Number(e.target.value) });
                }
              }}
            />
            <span className="ribbon-readout">{Math.round(currentNoteSize)}px</span>
          </div>
          <span className="ribbon-sep" aria-hidden="true" />
          <div className="ribbon-group">
            <input
              type="range"
              className="ribbon-range"
              min={-6}
              max={4}
              step={0.5}
              value={currentNoteTilt}
              disabled={!selectedNote}
              aria-label="Note tilt angle"
              title={selectedNote ? "Tilt angle (deg)" : "Select a note to adjust tilt"}
              onChange={(e) => {
                if (selectedNote) {
                  onUpdateNote(selectedNote.id, { tilt_deg: Number(e.target.value) });
                }
              }}
            />
            <button
              type="button"
              className="lab-btn"
              disabled={!selectedNote}
              onClick={() => {
                if (selectedNote) {
                  onUpdateNote(selectedNote.id, { tilt_deg: -2.5 });
                }
              }}
              title="Reset tilt to -2.5°"
            >
              -2.5°
            </button>
          </div>
          {selectedNote && (
            <>
              <span className="ribbon-sep" aria-hidden="true" />
              <div className="ribbon-group">
                <button
                  type="button"
                  className="lab-btn danger"
                  onClick={() => onDeleteNote(selectedNote.id)}
                  title="Delete selected note"
                >
                  <Trash2 size={11} />
                  <span>DEL</span>
                </button>
              </div>
            </>
          )}
        </>
      )}

      {/* Compact Close Button (non-SELECT single-row modes) */}
      {!isSelectMode && (
        <>
          <span className="ribbon-sep" aria-hidden="true" />
          <button
            type="button"
            className="lab-btn ribbon-close-btn"
            onClick={onClose}
            title="Close ribbon (Esc)"
            aria-label="Close floating ribbon"
          >
            <X size={12} />
          </button>
        </>
      )}
    </div>
  );
};
