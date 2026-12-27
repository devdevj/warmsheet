import React, { useLayoutEffect, useRef } from "react";
import {
  CalendarDays,
  Circle,
  Crop,
  Download,
  FileDown,
  FilePlus2,
  FolderOpen,
  Grid,
  ImagePlus,
  Layers,
  Link2Off,
  MousePointer2,
  Rows3,
  Save,
  Search,
  Type,
  X,
} from "lucide-react";
import type {
  CatalogInfo,
  ReceiverStatus,
  ToolMode,
  ViewMode,
  WsheetProject,
} from "../types";

export type AppMode = "catalog" | "studio";

interface TopBarProps {
  appMode: AppMode;
  project: WsheetProject;
  catalogInfo: CatalogInfo | null;
  viewMode: ViewMode;
  toolMode: ToolMode;
  loupeActive: boolean;
  loupeShortcut: string;
  receiverStatus: ReceiverStatus;
  missingCount: number;
  saving: boolean;
  isDirty: boolean;
  onChangeAppMode: (mode: AppMode) => void;
  onChangeRollTitle: (title: string) => void;
  onChangeViewMode: (mode: ViewMode) => void;
  onToggleToolMode: (tool: ToolMode) => void;
  onToggleLoupe: () => void;
  onToggleAnalogFeel: () => void;
  onTogglePlainStamp: () => void;
  onNewProject: () => void;
  onOpenProject: () => void;
  onSaveProject: () => void;
  onSaveAsProject: () => void;
  onImportImages: () => void;
  onBatchRelink: () => void;
  onOpenExportTab: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  appMode,
  project,
  catalogInfo,
  viewMode,
  toolMode,
  loupeActive,
  loupeShortcut,
  receiverStatus,
  missingCount,
  saving,
  isDirty,
  onChangeAppMode,
  onChangeRollTitle,
  onChangeViewMode,
  onToggleToolMode,
  onToggleLoupe,
  onToggleAnalogFeel,
  onTogglePlainStamp,
  onNewProject,
  onOpenProject,
  onSaveProject,
  onSaveAsProject,
  onImportImages,
  onBatchRelink,
  onOpenExportTab,
}) => {
  const loupeKeyLabel = loupeShortcut.toUpperCase();
  const headerRef = useRef<HTMLElement | null>(null);

  useLayoutEffect(() => {
    const el = headerRef.current;
    if (!el || typeof document === "undefined") return;
    const syncHeight = () => {
      const h = Math.max(44, Math.ceil(el.getBoundingClientRect().height));
      document.documentElement.style.setProperty("--topbar-h", `${h}px`);
    };
    syncHeight();
    if (typeof ResizeObserver !== "undefined") {
      const ro = new ResizeObserver(syncHeight);
      ro.observe(el);
      return () => ro.disconnect();
    }
    window.addEventListener("resize", syncHeight);
    return () => window.removeEventListener("resize", syncHeight);
  }, []);

  return (
    <header ref={headerRef} className="topbar">
      {/* LEFT: Brand, CATALOG/STUDIO Switcher, Project Actions */}
      <div className="topbar-group">
        <div className="brand-mark">
          <div className="brand-dot" />
          <span className="brand-name">WARMSHEET</span>
        </div>

        <div className="seg-group" role="group" aria-label="Workspace Mode">
          <button
            type="button"
            className={`seg-btn ${appMode === "catalog" ? "active" : ""}`}
            onClick={() => onChangeAppMode("catalog")}
            title="카탈로그 아카이브 (연/월/일 캘린더 & 필터)"
          >
            <CalendarDays size={11} />
            <span>CATALOG</span>
          </button>
          <button
            type="button"
            className={`seg-btn ${appMode === "studio" ? "active" : ""}`}
            onClick={() => onChangeAppMode("studio")}
            title="밀착 시트 편집 스튜디오"
          >
            <Layers size={11} />
            <span>STUDIO</span>
          </button>
        </div>

        {appMode === "studio" ? (
          <>
            <div className="roll-title-wrap">
              <input
                className="roll-title-input"
                value={project.roll_title}
                onChange={(e) => onChangeRollTitle(e.target.value)}
                placeholder="ROLL TITLE"
                title="Roll Title"
              />
              {isDirty && (
                <span
                  className="dirty-indicator-dot"
                  title="저장되지 않은 변경사항이 있습니다"
                  aria-label="Unsaved changes"
                />
              )}
            </div>

            <div className="divider-v" />

            <button
              type="button"
              className="lab-btn"
              onClick={onNewProject}
              title="새 롤 시작 (New .wsheet)"
            >
              <FilePlus2 size={12} />
              <span>NEW</span>
            </button>

            <button
              type="button"
              className="lab-btn"
              onClick={onOpenProject}
              title="외부 .wsheet 파일 열기 (⌘O)"
            >
              <FolderOpen size={12} />
              <span>OPEN</span>
            </button>

            <button
              type="button"
              className="lab-btn active"
              disabled={saving}
              onClick={onSaveProject}
              title="WarmSheet Library 카탈로그에 저장 + 썸네일 생성 (⌘S)"
            >
              <Save size={12} />
              <span>{saving ? "SAVING" : "SAVE"}</span>
            </button>

            <button
              type="button"
              className="lab-btn"
              disabled={saving}
              onClick={onSaveAsProject}
              title="외부 경로에 .wsheet 파일로 별도 저장 (SAVE AS)"
            >
              <FileDown size={12} />
              <span>SAVE AS</span>
            </button>

            <button
              type="button"
              className="lab-btn"
              onClick={onImportImages}
              title="스캔 이미지 불러오기 (JPEG, PNG, TIFF)"
            >
              <ImagePlus size={12} />
              <span>IMPORT</span>
            </button>

            {missingCount > 0 && (
              <button
                type="button"
                className="lab-btn danger"
                onClick={onBatchRelink}
                title="원본 다시 연결 — Missing original files detected"
              >
                <Link2Off size={12} />
                <span>RELINK ({missingCount})</span>
              </button>
            )}
          </>
        ) : (
          <div className="catalog-topbar-summary">
            <span>{catalogInfo ? `${catalogInfo.total_sheets} ROLLS` : "0 ROLLS"}</span>
            {catalogInfo && (
              <>
                <span className="summary-sep">·</span>
                <span className="summary-path" title={catalogInfo.library_dir}>
                  {catalogInfo.catalog_name ||
                    catalogInfo.library_dir.split(/[\\/]/).pop() ||
                    catalogInfo.library_dir}
                </span>
              </>
            )}
          </div>
        )}
      </div>

      {/* CENTER: Studio View Switcher & Toggleable Tools with Kbd Badges */}
      {appMode === "studio" && (
        <div className="topbar-group">
          <div className="seg-group" role="group" aria-label="View Mode">
            <button
              type="button"
              className={`seg-btn ${viewMode === "grid" ? "active" : ""}`}
              onClick={() => onChangeViewMode("grid")}
            >
              <Grid size={11} />
              <span>GRID</span>
            </button>
            <button
              type="button"
              className={`seg-btn ${viewMode === "strip" ? "active" : ""}`}
              onClick={() => onChangeViewMode("strip")}
            >
              <Rows3 size={11} />
              <span>STRIP</span>
            </button>
          </div>

          <div className="seg-group" role="group" aria-label="Studio Tools">
            <button
              type="button"
              className={`seg-btn ${toolMode === "select" ? "active" : ""}`}
              onClick={() => onToggleToolMode("select")}
              title="기본 선택 & 자유 스크롤 (V) — 컷 클릭 시 퀵 런처 & 오버라이드 칩 표시"
            >
              <MousePointer2 size={11} />
              <span>SELECT</span>
              <kbd className="kbd-badge">V</kbd>
            </button>
            <button
              type="button"
              className={`seg-btn ${toolMode === "crop" ? "active" : ""}`}
              onClick={() => onToggleToolMode("crop")}
              title="크롭 & 팬 (C) — 다시 클릭하거나 Esc로 SELECT 복귀"
            >
              <Crop size={11} />
              <span>CROP</span>
              <kbd className="kbd-badge">C</kbd>
            </button>
            <button
              type="button"
              className={`seg-btn ${toolMode === "pick" ? "active-pick" : ""}`}
              onClick={() => onToggleToolMode("pick")}
              title="그리스 펜슬 ○ PICK (P) — 다시 클릭하거나 Esc로 SELECT 복귀"
            >
              <Circle size={11} />
              <span>PICK</span>
              <kbd className="kbd-badge">P</kbd>
            </button>
            <button
              type="button"
              className={`seg-btn ${toolMode === "reject" ? "active-pick" : ""}`}
              onClick={() => onToggleToolMode("reject")}
              title="그리스 펜슬 ✕ REJECT (X) — 다시 클릭하거나 Esc로 SELECT 복귀"
            >
              <X size={11} />
              <span>REJECT</span>
              <kbd className="kbd-badge">X</kbd>
            </button>
            <button
              type="button"
              className={`seg-btn ${toolMode === "note" ? "active" : ""}`}
              onClick={() => onToggleToolMode("note")}
              title="자유 배치 텍스트 노트 (T) — 다시 클릭하거나 Esc로 SELECT 복귀"
            >
              <Type size={11} />
              <span>NOTE</span>
              <kbd className="kbd-badge">T</kbd>
            </button>
          </div>

          <button
            type="button"
            className={`lab-btn ${loupeActive ? "active" : ""}`}
            onClick={onToggleLoupe}
            title={`WebGL 광학 루뻬 ON/OFF (${loupeKeyLabel}) · 휠: 2×–8× · F: OPT/FLAT · O/P: PICK · X: REJECT`}
          >
            <Search size={11} />
            <span>LOUPE</span>
            <kbd className="kbd-badge">{loupeKeyLabel}</kbd>
          </button>
        </div>
      )}

      {/* RIGHT: Mode-specific controls + Warmscan receiver */}
      <div className="topbar-group">
        {appMode === "studio" ? (
          <>
            <button
              type="button"
              className={`lab-btn ${project.options.analog_feel ? "active" : ""}`}
              onClick={onToggleAnalogFeel}
              title="Subtle strip tilt, micro spacing variance & organic feel"
            >
              ANALOG FEEL
            </button>

            <button
              type="button"
              className={`lab-btn ${!project.options.plain_stamp ? "active" : ""}`}
              onClick={onTogglePlainStamp}
              title={
                !project.options.plain_stamp
                  ? "PLAIN 모드 활성 (우하단 WARMSHEET 스탬프 숨김) — 클릭하여 스탬프 표시"
                  : "우하단 WARMSHEET 스탬프 표시 중 — 클릭하여 PLAIN 모드(스탬프 숨김) 전환"
              }
            >
              PLAIN
            </button>

            <div
              className="receiver-pill"
              title={`Warmscan local receiver ${receiverStatus.endpoint}`}
            >
              <span className={`receiver-dot ${receiverStatus.listening ? "online" : ""}`} />
              <span>47891</span>
            </div>

            <button type="button" className="lab-btn primary" onClick={onOpenExportTab}>
              <Download size={12} />
              <span>EXPORT</span>
            </button>
          </>
        ) : (
          <>
            <div
              className="receiver-pill"
              title={`Warmscan local receiver ${receiverStatus.endpoint}`}
            >
              <span className={`receiver-dot ${receiverStatus.listening ? "online" : ""}`} />
              <span>47891</span>
            </div>

            <button type="button" className="lab-btn primary" onClick={onNewProject}>
              <FilePlus2 size={12} />
              <span>+ NEW ROLL</span>
            </button>
          </>
        )}
      </div>
    </header>
  );
};
