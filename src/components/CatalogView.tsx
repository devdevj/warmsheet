import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  BarChart3,
  Calendar,
  CalendarRange,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  FilePlus2,
  Folder,
  FolderInput,
  FolderOpen,
  FolderPlus,
  LayoutGrid,
  RefreshCw,
  RotateCcw,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { CatalogStatsPanel } from "./CatalogStatsPanel";
import {
  deleteCatalogSheet,
  importWsheetToCatalog,
  isTauriRuntime,
  openCatalogPackageDialog,
  openLegacyCatalogFolderDialog,
  openWsheetDialog,
  pickFolderDialog,
  queryCatalogSheets,
  rescanCatalogLibrary,
  toAssetUrl,
} from "../api";
import {
  formatCatalogPackagePreview,
  formatLocalIsoDate,
  isImeComposing,
  validateCatalogName,
  type CatalogFacets,
  type CatalogFilter,
  type CatalogInfo,
  type CatalogSheetEntry,
  type FilmStockPreset,
} from "../types";

type CatalogViewMode = "year" | "month" | "grid";
type DateDisplayMode = "all" | "start";

interface CatalogViewProps {
  presets: FilmStockPreset[];
  catalogInfo: CatalogInfo | null;
  facets: CatalogFacets;
  refreshTick: number;
  onOpenSheet: (entry: CatalogSheetEntry) => void;
  onNewRoll: () => void;
  onCatalogMutated: () => Promise<void>;
  onRequestCreateCatalog: (parentDir: string, name: string) => void;
  onRequestOpenCatalog: (path: string) => void;
  onRemoveRecentCatalog: (path: string) => Promise<void>;
  onRevealCatalog: () => Promise<void>;
  onToast: (msg: string) => void;
}

function getParentDir(fullPath: string): string {
  const trimmed = fullPath.trim();
  if (!trimmed) return "";
  const normalized =
    trimmed.length > 1 ? trimmed.replace(/[/\\]+$/, "") : trimmed;
  const lastSep = Math.max(normalized.lastIndexOf("/"), normalized.lastIndexOf("\\"));
  if (lastSep < 0) return "";
  if (lastSep === 0) return "/";
  return normalized.slice(0, lastSep);
}

function getEntryStartDate(entry: CatalogSheetEntry): string {
  const cleanDates = (entry.shot_dates ?? [])
    .map((d) => d.trim())
    .filter(Boolean)
    .sort();
  return cleanDates[0] || entry.primary_date?.trim() || "";
}

const MONTH_NAMES = [
  "JAN",
  "FEB",
  "MAR",
  "APR",
  "MAY",
  "JUN",
  "JUL",
  "AUG",
  "SEP",
  "OCT",
  "NOV",
  "DEC",
];

const WEEKDAYS = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];

const STACK_OFFSETS = [
  { rot: -3.2, x: -6, y: 4 },
  { rot: 2.6, x: 5, y: 2 },
  { rot: -1.4, x: -2, y: 1 },
  { rot: 0.4, x: 0, y: 0 },
];

const MiniSheetPlaceholder: React.FC<{ title: string }> = ({ title }) => (
  <div className="sheet-thumb-placeholder">
    <div className="placeholder-header-bar" />
    <div className="placeholder-strips">
      {[0, 1, 2, 3].map((row) => (
        <div key={row} className="placeholder-strip">
          <span />
          <span />
          <span />
          <span />
        </div>
      ))}
    </div>
    <div className="placeholder-caption">{title}</div>
  </div>
);

const SheetThumbnailStack: React.FC<{
  entries: CatalogSheetEntry[];
  compact?: boolean;
}> = ({ entries, compact = false }) => {
  const visible = entries.slice(0, compact ? 3 : 4).reverse(); // newest on top
  const count = visible.length;
  if (count === 0) return null;

  return (
    <div className={`sheet-stack ${compact ? "compact" : ""}`}>
      {visible.map((entry, idx) => {
        const isTop = idx === count - 1;
        const styleIdx = Math.min(
          STACK_OFFSETS.length - 1,
          STACK_OFFSETS.length - count + idx,
        );
        const off = isTop ? { rot: 0, x: 0, y: 0 } : STACK_OFFSETS[styleIdx];
        const scaleX = compact ? 0.65 : 1;
        const thumbUrl = toAssetUrl(entry.thumb_path);

        return (
          <div
            key={entry.id}
            className={`sheet-stack-card ${isTop ? "top" : ""}`}
            style={{
              transform: `translate(${(off.x * scaleX).toFixed(1)}px, ${(off.y * scaleX).toFixed(1)}px) rotate(${off.rot}deg)`,
              zIndex: idx + 1,
            }}
          >
            {thumbUrl ? (
              <img
                src={thumbUrl}
                alt={entry.roll_title}
                className="sheet-stack-img"
                draggable={false}
              />
            ) : (
              <MiniSheetPlaceholder title={entry.roll_title} />
            )}
          </div>
        );
      })}
    </div>
  );
};

interface SheetDetailCardProps {
  entry: CatalogSheetEntry;
  stockName: string;
  activeDate?: string;
  confirmDeleteId: string | null;
  onRequestDelete: (id: string | null) => void;
  onConfirmDelete: (id: string, deleteFiles: boolean) => void;
  onOpen: (entry: CatalogSheetEntry) => void;
}

function summarizeEntryDateNotes(entry: CatalogSheetEntry, excludeNote?: string): string {
  const entries = entry.date_entries ?? {};
  const keys = Object.keys(entries).sort();
  const seen = new Set<string>();
  const notes: string[] = [];
  for (const k of keys) {
    const clean = entries[k]?.note?.trim() ?? "";
    if (!clean || clean === excludeNote || seen.has(clean)) continue;
    seen.add(clean);
    notes.push(clean);
  }
  return notes.join(" · ");
}

const SheetDetailCard: React.FC<SheetDetailCardProps> = ({
  entry,
  stockName,
  activeDate,
  confirmDeleteId,
  onRequestDelete,
  onConfirmDelete,
  onOpen,
}) => {
  const thumbUrl = toAssetUrl(entry.thumb_path);
  const devSummary = [entry.development_process, entry.developer_or_lab]
    .map((s) => s.trim())
    .filter(Boolean)
    .join(" · ");
  const activeDayNote = activeDate
    ? (entry.date_entries?.[activeDate]?.note?.trim() ?? "")
    : "";
  const allNotesSummary = summarizeEntryDateNotes(entry, activeDayNote || undefined);
  const isConfirming = confirmDeleteId === entry.id;

  return (
    <div
      className="catalog-detail-card"
      onDoubleClick={() => onOpen(entry)}
      title="더블클릭하여 STUDIO에서 열기"
    >
      <div className="catalog-detail-thumb-wrap" onClick={() => onOpen(entry)}>
        {thumbUrl ? (
          <img
            src={thumbUrl}
            alt={entry.roll_title}
            className="catalog-detail-thumb"
            draggable={false}
          />
        ) : (
          <MiniSheetPlaceholder title={entry.roll_title} />
        )}
        <div className="catalog-detail-stats-badge">
          {entry.cut_count}C · {entry.picked_count}P · {entry.rejected_count}R
        </div>
      </div>

      <div className="catalog-detail-body">
        <div className="catalog-detail-title">{entry.roll_title || "UNTITLED ROLL"}</div>
        {activeDayNote && (
          <div className="catalog-detail-day-note" title={`${activeDate} · ${activeDayNote}`}>
            {activeDayNote}
          </div>
        )}
        <div className="catalog-detail-meta">
          <span>{entry.dates_display || entry.primary_date || "NO DATE"}</span>
          <span>·</span>
          <span className="stock-highlight">{stockName}</span>
        </div>

        {allNotesSummary && (
          <div className="catalog-detail-notes-summary" title={allNotesSummary}>
            {allNotesSummary}
          </div>
        )}

        {devSummary && <div className="catalog-detail-dev">{devSummary}</div>}

        {(entry.cameras.length > 0 || entry.lenses.length > 0) && (
          <div className="chip-list" style={{ marginTop: "4px" }}>
            {entry.cameras.map((cam) => (
              <span key={`c-${cam}`} className="meta-chip catalog-chip">
                {cam}
              </span>
            ))}
            {entry.lenses.map((lens) => (
              <span key={`l-${lens}`} className="meta-chip catalog-chip lens">
                {lens}
              </span>
            ))}
          </div>
        )}

        {isConfirming ? (
          <div className="delete-confirm-bar">
            <div className="delete-confirm-label">삭제 방식을 선택하세요</div>
            <div className="delete-confirm-actions">
              <button
                type="button"
                className="lab-btn"
                onClick={() => onConfirmDelete(entry.id, false)}
              >
                DB만 제거
              </button>
              <button
                type="button"
                className="lab-btn danger"
                onClick={() => onConfirmDelete(entry.id, true)}
              >
                파일까지 삭제
              </button>
              <button
                type="button"
                className="lab-btn"
                onClick={() => onRequestDelete(null)}
              >
                취소
              </button>
            </div>
          </div>
        ) : (
          <div className="catalog-detail-actions">
            <button
              type="button"
              className="lab-btn active"
              style={{ flex: 1 }}
              onClick={() => onOpen(entry)}
            >
              <ExternalLink size={11} />
              <span>OPEN IN STUDIO</span>
            </button>
            <button
              type="button"
              className="lab-btn danger"
              title="시트 삭제"
              onClick={() => onRequestDelete(entry.id)}
            >
              <Trash2 size={11} />
            </button>
          </div>
        )}
      </div>
    </div>
  );
};

export const CatalogView: React.FC<CatalogViewProps> = ({
  presets,
  catalogInfo,
  facets,
  refreshTick,
  onOpenSheet,
  onNewRoll,
  onCatalogMutated,
  onRequestCreateCatalog,
  onRequestOpenCatalog,
  onRemoveRecentCatalog,
  onRevealCatalog,
  onToast,
}) => {
  const [viewMode, setViewMode] = useState<CatalogViewMode>("month");
  const [dateMode, setDateMode] = useState<DateDisplayMode>("all");
  const [selectedYear, setSelectedYear] = useState<number>(() => new Date().getFullYear());
  const [selectedMonth, setSelectedMonth] = useState<number>(() => new Date().getMonth() + 1);
  const [selectedDate, setSelectedDate] = useState<string>(() =>
    formatLocalIsoDate(),
  );

  // Compound Filters
  const [cameraFilter, setCameraFilter] = useState("");
  const [lensFilter, setLensFilter] = useState("");
  const [stockFilter, setStockFilter] = useState("");
  const [processFilter, setProcessFilter] = useState("");
  const [labFilter, setLabFilter] = useState("");
  const [searchQuery, setSearchQuery] = useState("");

  const [entries, setEntries] = useState<CatalogSheetEntry[]>([]);
  const [yearEntries, setYearEntries] = useState<CatalogSheetEntry[]>([]);
  const [showStatsPanel, setShowStatsPanel] = useState(true);
  const [monthDrawerTab, setMonthDrawerTab] = useState<"day" | "stats">("day");
  const [loading, setLoading] = useState(false);
  const fetchSeqRef = useRef(0);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  // Catalog Switcher Dropdown & New Catalog Modal
  const [switcherOpen, setSwitcherOpen] = useState(false);
  const switcherRef = useRef<HTMLDivElement | null>(null);
  const [showCreateModal, setShowCreateModal] = useState(false);
  const [createName, setCreateName] = useState("");
  const [createLocation, setCreateLocation] = useState("");

  const recentCatalogs = useMemo(
    () => (catalogInfo?.recent_catalogs ?? []).slice(0, 8),
    [catalogInfo?.recent_catalogs],
  );

  const createNameError = useMemo(() => validateCatalogName(createName), [createName]);
  const createPreviewPath = useMemo(
    () => formatCatalogPackagePreview(createLocation, createName, "2026_Japan_Trip"),
    [createLocation, createName],
  );
  const canSubmitCreate =
    createName.trim().length > 0 &&
    createLocation.trim().length > 0 &&
    createNameError === null;

  useEffect(() => {
    if (!switcherOpen) return;
    const handleMouseDown = (e: MouseEvent) => {
      if (switcherRef.current && !switcherRef.current.contains(e.target as Node)) {
        setSwitcherOpen(false);
      }
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (isImeComposing(e)) return;
      if (e.key === "Escape") {
        e.stopPropagation();
        setSwitcherOpen(false);
      }
    };
    document.addEventListener("mousedown", handleMouseDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("mousedown", handleMouseDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [switcherOpen]);

  useEffect(() => {
    if (!showCreateModal) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (isImeComposing(e)) return;
      if (e.key === "Escape") {
        e.stopPropagation();
        setShowCreateModal(false);
      }
    };
    document.addEventListener("keydown", handleKeyDown);
    return () => document.removeEventListener("keydown", handleKeyDown);
  }, [showCreateModal]);

  const presetMap = useMemo(() => {
    const m = new Map<string, FilmStockPreset>();
    for (const p of presets) m.set(p.id, p);
    return m;
  }, [presets]);

  const getStockName = useCallback(
    (id: string) => presetMap.get(id)?.name ?? id,
    [presetMap],
  );

  const hasActiveFilters = Boolean(
    cameraFilter || lensFilter || stockFilter || processFilter || labFilter || searchQuery.trim(),
  );

  const resetFilters = () => {
    setCameraFilter("");
    setLensFilter("");
    setStockFilter("");
    setProcessFilter("");
    setLabFilter("");
    setSearchQuery("");
  };

  const handleToggleStockFilter = useCallback((stockId: string) => {
    setStockFilter((prev) => (prev === stockId ? "" : stockId));
  }, []);

  const handleToggleProcessFilter = useCallback((process: string) => {
    setProcessFilter((prev) => (prev === process ? "" : process));
  }, []);

  const handleToggleCameraFilter = useCallback((camera: string) => {
    setCameraFilter((prev) => (prev === camera ? "" : camera));
  }, []);

  const handleToggleLensFilter = useCallback((lens: string) => {
    setLensFilter((prev) => (prev === lens ? "" : lens));
  }, []);

  const handleToggleLabFilter = useCallback((lab: string) => {
    setLabFilter((prev) => (prev === lab ? "" : lab));
  }, []);

  const handleToggleNoteSearch = useCallback((note: string) => {
    setSearchQuery((prev) =>
      prev.trim().toLowerCase() === note.trim().toLowerCase() ? "" : note,
    );
  }, []);

  const syncSelectedDateForMonth = useCallback((year: number, monthNum: number) => {
    const today = formatLocalIsoDate();
    const targetPrefix = `${String(year).padStart(4, "0")}-${String(monthNum).padStart(2, "0")}-`;
    setSelectedDate(today.startsWith(targetPrefix) ? today : `${targetPrefix}01`);
  }, []);

  const handleSelectMonth = useCallback(
    (monthNum: number) => {
      setSelectedMonth(monthNum);
      syncSelectedDateForMonth(selectedYear, monthNum);
      setViewMode("month");
    },
    [selectedYear, syncSelectedDateForMonth],
  );

  // Query SQLite catalog whenever view/date/filter/refresh changes
  const fetchSheets = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const seq = ++fetchSeqRef.current;
    setLoading(true);
    try {
      const activeFilters = {
        camera: cameraFilter || null,
        lens: lensFilter || null,
        film_stock_id: stockFilter || null,
        development_process: processFilter || null,
        developer_or_lab: labFilter || null,
        search_query: searchQuery.trim() || null,
      };
      const filter: CatalogFilter = {
        year: viewMode === "year" || viewMode === "month" ? selectedYear : null,
        month: viewMode === "month" ? selectedMonth : null,
        ...activeFilters,
      };
      if (viewMode === "month") {
        const yearFilter: CatalogFilter = {
          year: selectedYear,
          month: null,
          ...activeFilters,
        };
        const [rows, yRows] = await Promise.all([
          queryCatalogSheets(filter),
          queryCatalogSheets(yearFilter),
        ]);
        if (seq !== fetchSeqRef.current) return;
        setEntries(rows);
        setYearEntries(yRows);
      } else {
        const rows = await queryCatalogSheets(filter);
        if (seq !== fetchSeqRef.current) return;
        setEntries(rows);
        if (viewMode === "year") {
          setYearEntries(rows);
        }
      }
    } catch (err) {
      if (seq !== fetchSeqRef.current) return;
      onToast(`카탈로그 조회 오류: ${String(err)}`);
    } finally {
      if (seq === fetchSeqRef.current) {
        setLoading(false);
      }
    }
  }, [
    cameraFilter,
    labFilter,
    lensFilter,
    onToast,
    processFilter,
    searchQuery,
    selectedMonth,
    selectedYear,
    stockFilter,
    viewMode,
  ]);

  useEffect(() => {
    void fetchSheets();
  }, [fetchSheets, refreshTick]);

  // Helper: effective dates for a sheet according to ALL DATES vs START DATE toggle
  const getDatesForEntry = useCallback(
    (entry: CatalogSheetEntry): string[] => {
      if (dateMode === "start") {
        const start = getEntryStartDate(entry);
        return start ? [start] : [];
      }
      const clean = (entry.shot_dates ?? []).map((d) => d.trim()).filter(Boolean);
      if (clean.length > 0) return clean;
      const primary = entry.primary_date?.trim() || "";
      return primary ? [primary] : [];
    },
    [dateMode],
  );

  const yearPrefix = `${String(selectedYear).padStart(4, "0")}-`;
  const monthPrefix = `${yearPrefix}${String(selectedMonth).padStart(2, "0")}-`;

  // Scoped entries for stats & counts so START DATE mode matches visible YEAR / MONTH calendar 100%
  const scopedEntries = useMemo(() => {
    if (viewMode === "grid" || dateMode !== "start") return entries;
    const targetPrefix = viewMode === "month" ? monthPrefix : yearPrefix;
    return entries.filter((entry) => getEntryStartDate(entry).startsWith(targetPrefix));
  }, [dateMode, entries, monthPrefix, viewMode, yearPrefix]);

  const scopedRhythmEntries = useMemo(() => {
    if (viewMode === "grid") return entries;
    const source = viewMode === "month" ? yearEntries : entries;
    if (dateMode !== "start") return source;
    return source.filter((entry) => getEntryStartDate(entry).startsWith(yearPrefix));
  }, [dateMode, entries, viewMode, yearEntries, yearPrefix]);

  // YEAR VIEW grouping: month (1..12) -> unique sheets in that month
  const sheetsByMonth = useMemo(() => {
    const map = new Map<number, CatalogSheetEntry[]>();
    for (let m = 1; m <= 12; m++) map.set(m, []);
    const yPrefix = `${String(selectedYear).padStart(4, "0")}-`;

    for (const entry of entries) {
      const dates = getDatesForEntry(entry);
      const monthsMatched = new Set<number>();
      for (const d of dates) {
        if (d.startsWith(yPrefix) && d.length >= 7) {
          const m = Number(d.slice(5, 7));
          if (m >= 1 && m <= 12) monthsMatched.add(m);
        }
      }
      for (const m of monthsMatched) {
        map.get(m)?.push(entry);
      }
    }
    return map;
  }, [entries, getDatesForEntry, selectedYear]);

  // MONTH VIEW grouping: "YYYY-MM-DD" -> unique sheets on that day
  const sheetsByDay = useMemo(() => {
    const map = new Map<string, CatalogSheetEntry[]>();
    for (const entry of entries) {
      const dates = getDatesForEntry(entry);
      const seen = new Set<string>();
      for (const d of dates) {
        if (seen.has(d)) continue;
        seen.add(d);
        const list = map.get(d);
        if (list) list.push(entry);
        else map.set(d, [entry]);
      }
    }
    return map;
  }, [entries, getDatesForEntry]);

  // Calendar grid cells for (selectedYear, selectedMonth)
  const calendarCells = useMemo(() => {
    const firstOfMonth = new Date(selectedYear, selectedMonth - 1, 1);
    const startWeekday = firstOfMonth.getDay(); // 0=SUN .. 6=SAT
    const daysInMonth = new Date(selectedYear, selectedMonth, 0).getDate();
    const prevMonthDays = new Date(selectedYear, selectedMonth - 1, 0).getDate();
    const totalCells = startWeekday + daysInMonth <= 35 ? 35 : 42;

    const cells: Array<{
      dateStr: string;
      year: number;
      month: number;
      dayNum: number;
      inCurrentMonth: boolean;
    }> = [];

    for (let i = 0; i < totalCells; i++) {
      if (i < startWeekday) {
        const dayNum = prevMonthDays - startWeekday + i + 1;
        const d = new Date(selectedYear, selectedMonth - 2, dayNum);
        const y = d.getFullYear();
        const m = d.getMonth() + 1;
        const dateStr = `${y}-${String(m).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
        cells.push({ dateStr, year: y, month: m, dayNum, inCurrentMonth: false });
      } else if (i < startWeekday + daysInMonth) {
        const dayNum = i - startWeekday + 1;
        const dateStr = `${selectedYear}-${String(selectedMonth).padStart(2, "0")}-${String(dayNum).padStart(2, "0")}`;
        cells.push({
          dateStr,
          year: selectedYear,
          month: selectedMonth,
          dayNum,
          inCurrentMonth: true,
        });
      } else {
        const dayNum = i - (startWeekday + daysInMonth) + 1;
        const d = new Date(selectedYear, selectedMonth, dayNum);
        const y = d.getFullYear();
        const m = d.getMonth() + 1;
        const dateStr = `${y}-${String(m).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
        cells.push({ dateStr, year: y, month: m, dayNum, inCurrentMonth: false });
      }
    }
    return cells;
  }, [selectedMonth, selectedYear]);

  const todayStr = formatLocalIsoDate();

  const selectedDayEntries = useMemo(
    () => sheetsByDay.get(selectedDate) ?? [],
    [selectedDate, sheetsByDay],
  );

  // Navigation handlers
  const handleStepPrev = () => {
    if (viewMode === "year") {
      const nextYear = selectedYear - 1;
      setSelectedYear(nextYear);
      syncSelectedDateForMonth(nextYear, selectedMonth);
    } else if (viewMode === "month") {
      const nextYear = selectedMonth === 1 ? selectedYear - 1 : selectedYear;
      const nextMonth = selectedMonth === 1 ? 12 : selectedMonth - 1;
      setSelectedYear(nextYear);
      setSelectedMonth(nextMonth);
      syncSelectedDateForMonth(nextYear, nextMonth);
    }
  };

  const handleStepNext = () => {
    if (viewMode === "year") {
      const nextYear = selectedYear + 1;
      setSelectedYear(nextYear);
      syncSelectedDateForMonth(nextYear, selectedMonth);
    } else if (viewMode === "month") {
      const nextYear = selectedMonth === 12 ? selectedYear + 1 : selectedYear;
      const nextMonth = selectedMonth === 12 ? 1 : selectedMonth + 1;
      setSelectedYear(nextYear);
      setSelectedMonth(nextMonth);
      syncSelectedDateForMonth(nextYear, nextMonth);
    }
  };

  const handleGoToday = () => {
    const d = new Date();
    setSelectedYear(d.getFullYear());
    setSelectedMonth(d.getMonth() + 1);
    setSelectedDate(formatLocalIsoDate(d));
  };

  // Library management actions
  const handleImportExternalWsheet = async () => {
    if (!isTauriRuntime()) return;
    const path = await openWsheetDialog();
    if (!path) return;
    setBusyAction("import");
    try {
      const entry = await importWsheetToCatalog(path);
      await onCatalogMutated();
      await fetchSheets();
      onToast(`카탈로그에 등록됨: ${entry.roll_title}`);
    } catch (err) {
      onToast(`가져오기 실패: ${String(err)}`);
    } finally {
      setBusyAction(null);
    }
  };

  const handleRescan = async () => {
    if (!isTauriRuntime()) return;
    setBusyAction("rescan");
    try {
      const report = await rescanCatalogLibrary();
      await onCatalogMutated();
      await fetchSheets();
      onToast(
        `라이브러리 재스캔 완료: ${report.indexed_count}개 인덱싱 / ${report.removed_count}개 정리`,
      );
    } catch (err) {
      onToast(`재스캔 실패: ${String(err)}`);
    } finally {
      setBusyAction(null);
    }
  };

  const handleOpenCreateModal = () => {
    setSwitcherOpen(false);
    setCreateName("");
    setCreateLocation(getParentDir(catalogInfo?.library_dir ?? ""));
    setShowCreateModal(true);
  };

  const handlePickCreateLocation = async () => {
    if (!isTauriRuntime()) return;
    try {
      const folder = await pickFolderDialog("새 카탈로그 저장 위치 선택");
      if (folder) {
        setCreateLocation(folder);
      }
    } catch (err) {
      onToast(`저장 위치 선택 실패: ${String(err)}`);
    }
  };

  const handleSubmitCreateCatalog = (e: React.FormEvent) => {
    e.preventDefault();
    if (!canSubmitCreate) return;
    const trimmedName = createName.trim();
    const targetDir = createLocation.trim();
    setShowCreateModal(false);
    onRequestCreateCatalog(targetDir, trimmedName);
  };

  const handleOpenCatalogPackage = async () => {
    setSwitcherOpen(false);
    if (!isTauriRuntime()) return;
    try {
      const picked = await openCatalogPackageDialog();
      if (picked) {
        onRequestOpenCatalog(picked);
      }
    } catch (err) {
      onToast(`카탈로그 열기 실패: ${String(err)}`);
    }
  };

  const handleOpenLegacyCatalogFolder = async () => {
    setSwitcherOpen(false);
    if (!isTauriRuntime()) return;
    try {
      const picked = await openLegacyCatalogFolderDialog();
      if (picked) {
        onRequestOpenCatalog(picked);
      }
    } catch (err) {
      onToast(`폴더 카탈로그 열기 실패: ${String(err)}`);
    }
  };

  const handleRevealInFinder = () => {
    setSwitcherOpen(false);
    void onRevealCatalog();
  };

  const handleConfirmDelete = async (sheetId: string, deleteFiles: boolean) => {
    if (!isTauriRuntime()) return;
    try {
      await deleteCatalogSheet(sheetId, deleteFiles);
      setConfirmDeleteId(null);
      await onCatalogMutated();
      await fetchSheets();
      onToast(
        deleteFiles
          ? "시트와 연결된 라이브러리 파일을 삭제했습니다."
          : "카탈로그 DB에서 항목을 제거했습니다.",
      );
    } catch (err) {
      onToast(`삭제 실패: ${String(err)}`);
    }
  };

  return (
    <div className="catalog-shell">
      {/* CATALOG TOOLBAR & COMPOUND FILTERS */}
      <div className="catalog-header-panel">
        <div className="catalog-toolbar-row">
          {/* View Mode Segment */}
          <div className="topbar-group">
            <div className="seg-group" role="group" aria-label="Catalog View Mode">
              <button
                type="button"
                className={`seg-btn ${viewMode === "year" ? "active" : ""}`}
                onClick={() => setViewMode("year")}
              >
                <CalendarRange size={11} />
                <span>YEAR</span>
              </button>
              <button
                type="button"
                className={`seg-btn ${viewMode === "month" ? "active" : ""}`}
                onClick={() => setViewMode("month")}
              >
                <Calendar size={11} />
                <span>MONTH</span>
              </button>
              <button
                type="button"
                className={`seg-btn ${viewMode === "grid" ? "active" : ""}`}
                onClick={() => setViewMode("grid")}
              >
                <LayoutGrid size={11} />
                <span>GRID</span>
              </button>
            </div>

            {viewMode !== "grid" ? (
              <div className="catalog-date-nav">
                <button
                  type="button"
                  className="lab-btn"
                  style={{ padding: "0 6px" }}
                  onClick={handleStepPrev}
                >
                  <ChevronLeft size={12} />
                </button>
                <span className="catalog-date-readout">
                  {viewMode === "year"
                    ? `${selectedYear}`
                    : `${selectedYear}.${String(selectedMonth).padStart(2, "0")}`}
                </span>
                <button
                  type="button"
                  className="lab-btn"
                  style={{ padding: "0 6px" }}
                  onClick={handleStepNext}
                >
                  <ChevronRight size={12} />
                </button>
                <button type="button" className="lab-btn" onClick={handleGoToday}>
                  TODAY
                </button>
              </div>
            ) : (
              <div className="catalog-date-readout" style={{ paddingLeft: "4px" }}>
                {entries.length} ROLLS
              </div>
            )}

            {viewMode !== "grid" && (
              <div
                className="seg-group"
                role="group"
                aria-label="Multi-date roll display mode"
                title="여러 날에 걸쳐 촬영한 롤을 모든 촬영일에 표시할지 시작일에만 표시할지 선택"
              >
                <button
                  type="button"
                  className={`seg-btn ${dateMode === "all" ? "active" : ""}`}
                  onClick={() => setDateMode("all")}
                >
                  ALL DATES
                </button>
                <button
                  type="button"
                  className={`seg-btn ${dateMode === "start" ? "active" : ""}`}
                  onClick={() => setDateMode("start")}
                >
                  START DATE
                </button>
              </div>
            )}
          </div>

          {/* Right Library Actions */}
          <div className="topbar-group">
            {(viewMode === "year" || viewMode === "grid") && (
              <button
                type="button"
                className={`lab-btn ${showStatsPanel ? "active" : ""}`}
                onClick={() => setShowStatsPanel((prev) => !prev)}
                title="우측 아카이브 통계 패널 열기/닫기"
              >
                <BarChart3 size={11} />
                <span>STATS PANEL</span>
              </button>
            )}
            <button type="button" className="lab-btn active" onClick={onNewRoll}>
              <FilePlus2 size={11} />
              <span>+ NEW ROLL</span>
            </button>
            <button
              type="button"
              className="lab-btn"
              disabled={busyAction !== null}
              onClick={() => void handleImportExternalWsheet()}
              title="외부 .wsheet 파일을 카탈로그에 인덱싱"
            >
              <FolderInput size={11} />
              <span>IMPORT</span>
            </button>
            <button
              type="button"
              className="lab-btn"
              disabled={busyAction !== null}
              onClick={() => void handleRescan()}
              title="라이브러리 폴더의 모든 .wsheet 파일을 다시 스캔해 DB 재구축"
            >
              <RefreshCw size={11} />
              <span>{busyAction === "rescan" ? "SCANNING..." : "RESCAN"}</span>
            </button>
            <div className="catalog-switcher-wrap" ref={switcherRef}>
              <button
                type="button"
                className={`lab-btn catalog-switcher-btn ${switcherOpen ? "active" : ""}`}
                disabled={busyAction !== null}
                aria-haspopup="menu"
                aria-expanded={switcherOpen}
                onClick={() => setSwitcherOpen((open) => !open)}
                title={catalogInfo?.library_dir ?? "카탈로그 전환"}
              >
                <span className="catalog-switcher-dot" aria-hidden="true" />
                <span className="catalog-switcher-name">
                  {catalogInfo?.catalog_name || "WarmSheet Library"}
                </span>
                <ChevronDown size={11} />
              </button>

              {switcherOpen && (
                <div className="catalog-switcher-menu" role="menu">
                  {/* Section 1: Active Catalog */}
                  <div className="switcher-section">
                    <div className="switcher-section-label">
                      <span>ACTIVE CATALOG</span>
                      <span>{catalogInfo?.total_sheets ?? 0} ROLLS</span>
                    </div>
                    <div className="switcher-active-box">
                      <div className="switcher-active-name">
                        {catalogInfo?.catalog_name || "WarmSheet Library"}
                      </div>
                      <div
                        className="switcher-active-path"
                        title={catalogInfo?.library_dir ?? ""}
                      >
                        {catalogInfo?.library_dir || "미설정"}
                      </div>
                    </div>
                  </div>

                  {/* Section 2: Actions */}
                  <div className="switcher-section">
                    <div className="switcher-section-label">
                      <span>ACTIONS</span>
                    </div>
                    <div className="switcher-actions-list">
                      <button
                        type="button"
                        className="switcher-action-btn"
                        role="menuitem"
                        onClick={handleOpenCreateModal}
                      >
                        <span className="switcher-action-label">
                          <FolderPlus size={12} />
                          <span>새 카탈로그 만들기...</span>
                        </span>
                        <span className="switcher-action-tag">NEW CATALOG</span>
                      </button>
                      <button
                        type="button"
                        className="switcher-action-btn"
                        role="menuitem"
                        onClick={() => void handleOpenCatalogPackage()}
                      >
                        <span className="switcher-action-label">
                          <FolderOpen size={12} />
                          <span>카탈로그 열기 (.wcat)...</span>
                        </span>
                        <span className="switcher-action-tag">OPEN</span>
                      </button>
                      <button
                        type="button"
                        className="switcher-action-btn"
                        role="menuitem"
                        onClick={() => void handleOpenLegacyCatalogFolder()}
                      >
                        <span className="switcher-action-label">
                          <Folder size={12} />
                          <span>폴더로 카탈로그 열기...</span>
                        </span>
                        <span className="switcher-action-tag">LEGACY / FOLDER</span>
                      </button>
                      <button
                        type="button"
                        className="switcher-action-btn"
                        role="menuitem"
                        onClick={handleRevealInFinder}
                      >
                        <span className="switcher-action-label">
                          <ExternalLink size={12} />
                          <span>Finder에서 위치 보기</span>
                        </span>
                        <span className="switcher-action-tag">REVEAL</span>
                      </button>
                    </div>
                  </div>

                  {/* Section 3: Recent Catalogs */}
                  <div className="switcher-section">
                    <div className="switcher-section-label">
                      <span>RECENT CATALOGS</span>
                      <span>{recentCatalogs.length}</span>
                    </div>
                    {recentCatalogs.length > 0 ? (
                      <div className="switcher-recent-list">
                        {recentCatalogs.map((entry) => {
                          const isActive = entry.path === catalogInfo?.library_dir;
                          const isMissing = !entry.exists;
                          const parentHint = getParentDir(entry.path) || entry.path;

                          return (
                            <div
                              key={entry.path}
                              className={`switcher-recent-row ${isActive ? "is-active" : ""} ${isMissing ? "is-missing" : ""}`}
                              title={entry.path}
                            >
                              <button
                                type="button"
                                className="switcher-recent-main"
                                role="menuitem"
                                disabled={isMissing}
                                onClick={() => {
                                  if (isMissing) return;
                                  setSwitcherOpen(false);
                                  if (!isActive) {
                                    onRequestOpenCatalog(entry.path);
                                  }
                                }}
                              >
                                <div className="switcher-recent-top">
                                  <span className="switcher-recent-badge">
                                    {entry.is_package ? "WCAT" : "DIR"}
                                  </span>
                                  <span className="switcher-recent-name">
                                    {entry.name}
                                  </span>
                                  {isMissing && (
                                    <span className="switcher-recent-missing-badge">
                                      없음
                                    </span>
                                  )}
                                </div>
                                <div className="switcher-recent-path">{parentHint}</div>
                              </button>

                              {!isActive && (
                                <button
                                  type="button"
                                  className="switcher-recent-remove"
                                  title="최근 목록에서 제거"
                                  aria-label={`${entry.name} 최근 목록에서 제거`}
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    void onRemoveRecentCatalog(entry.path);
                                  }}
                                >
                                  <X size={11} />
                                </button>
                              )}
                            </div>
                          );
                        })}
                      </div>
                    ) : (
                      <div className="switcher-recent-empty">
                        최근 열어본 카탈로그가 없습니다.
                      </div>
                    )}
                  </div>
                </div>
              )}
            </div>
          </div>
        </div>

        {/* Compound Filter Row */}
        <div className="catalog-filter-row">
          <select
            className="lab-select filter-select"
            value={cameraFilter}
            onChange={(e) => setCameraFilter(e.target.value)}
            aria-label="Filter by Camera"
          >
            <option value="">CAMERA: ALL</option>
            {facets.cameras.map((cam) => (
              <option key={cam} value={cam}>
                {cam}
              </option>
            ))}
          </select>

          <select
            className="lab-select filter-select"
            value={lensFilter}
            onChange={(e) => setLensFilter(e.target.value)}
            aria-label="Filter by Lens"
          >
            <option value="">LENS: ALL</option>
            {facets.lenses.map((lens) => (
              <option key={lens} value={lens}>
                {lens}
              </option>
            ))}
          </select>

          <select
            className="lab-select filter-select"
            value={stockFilter}
            onChange={(e) => setStockFilter(e.target.value)}
            aria-label="Filter by Film Stock"
          >
            <option value="">FILM STOCK: ALL</option>
            {facets.film_stock_ids.map((id) => (
              <option key={id} value={id}>
                {getStockName(id)}
              </option>
            ))}
          </select>

          <select
            className="lab-select filter-select"
            value={processFilter}
            onChange={(e) => setProcessFilter(e.target.value)}
            aria-label="Filter by Process"
          >
            <option value="">PROCESS: ALL</option>
            {facets.development_processes.map((proc) => (
              <option key={proc} value={proc}>
                {proc}
              </option>
            ))}
          </select>

          <select
            className="lab-select filter-select"
            value={labFilter}
            onChange={(e) => setLabFilter(e.target.value)}
            aria-label="Filter by Lab or Developer"
          >
            <option value="">LAB / DEV: ALL</option>
            {facets.developers_or_labs.map((lab) => (
              <option key={lab} value={lab}>
                {lab}
              </option>
            ))}
          </select>

          <div className="catalog-search-wrap">
            <Search size={11} className="catalog-search-icon" />
            <input
              className="lab-input catalog-search-input"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="롤 제목 · 장소 · 내용 검색..."
            />
          </div>

          {hasActiveFilters && (
            <button type="button" className="lab-btn danger" onClick={resetFilters}>
              <RotateCcw size={10} />
              <span>RESET</span>
            </button>
          )}
        </div>
      </div>

      {/* MAIN CATALOG WORKSPACE BODY */}
      <div className="catalog-workspace">
        {/* ① YEAR VIEW: 12-Month Contact Sheet Stack Grid + Right Archive Stats */}
        {viewMode === "year" && (
          <div className="catalog-split-layout">
            <div className="catalog-canvas-scroll">
              <div className="year-grid">
                {Array.from({ length: 12 }, (_, idx) => {
                  const monthNum = idx + 1;
                  const monthEntries = sheetsByMonth.get(monthNum) ?? [];
                  const totalCuts = monthEntries.reduce((acc, e) => acc + e.cut_count, 0);
                  const topStocks = Array.from(
                    new Set(monthEntries.map((e) => getStockName(e.film_stock_id))),
                  ).slice(0, 2);

                  return (
                    <button
                      key={monthNum}
                      type="button"
                      className={`year-month-card ${monthEntries.length > 0 ? "has-rolls" : ""}`}
                      onClick={() => handleSelectMonth(monthNum)}
                    >
                      <div className="year-month-head">
                        <span className="year-month-title">
                          {String(monthNum).padStart(2, "0")} {MONTH_NAMES[idx]}
                        </span>
                        <span
                          className={`roll-count-badge ${monthEntries.length > 0 ? "active" : ""}`}
                        >
                          {monthEntries.length} {monthEntries.length === 1 ? "ROLL" : "ROLLS"}
                        </span>
                      </div>

                      <div className="year-month-stage">
                        {monthEntries.length > 0 ? (
                          <SheetThumbnailStack entries={monthEntries} />
                        ) : (
                          <span className="month-empty-dash">—</span>
                        )}
                      </div>

                      <div className="year-month-foot">
                        <span>{totalCuts > 0 ? `${totalCuts} CUTS` : "EMPTY"}</span>
                        <span className="year-month-stocks">
                          {topStocks.join(" · ")}
                        </span>
                      </div>
                    </button>
                  );
                })}
              </div>
            </div>

            {showStatsPanel && (
              <aside className="catalog-stats-aside">
                <div className="catalog-stats-header">
                  <div>
                    <div className="catalog-stats-title">ARCHIVE STATS</div>
                    <div className="catalog-stats-scope">
                      {scopedEntries.length} ROLL{scopedEntries.length === 1 ? "" : "S"}
                      {hasActiveFilters ? " · FILTERED" : ""}
                      {loading && (
                        <span
                          className="day-drawer-loading"
                          style={{ marginLeft: "6px" }}
                        >
                          SYNC
                        </span>
                      )}
                    </div>
                  </div>
                  <span className="roll-count-badge active">{selectedYear}</span>
                </div>

                <div className="catalog-stats-scroll">
                  <CatalogStatsPanel
                    view="year"
                    entries={scopedEntries}
                    rhythmEntries={scopedRhythmEntries}
                    presets={presets}
                    dateMode={dateMode}
                    rhythmYear={selectedYear}
                    activeMonth={null}
                    activeStockFilter={stockFilter}
                    activeProcessFilter={processFilter}
                    activeCameraFilter={cameraFilter}
                    activeLensFilter={lensFilter}
                    activeLabFilter={labFilter}
                    activeSearchQuery={searchQuery}
                    onSelectMonth={handleSelectMonth}
                    onToggleStockFilter={handleToggleStockFilter}
                    onToggleProcessFilter={handleToggleProcessFilter}
                    onToggleCameraFilter={handleToggleCameraFilter}
                    onToggleLensFilter={handleToggleLensFilter}
                    onToggleLabFilter={handleToggleLabFilter}
                    onToggleNoteSearch={handleToggleNoteSearch}
                  />
                </div>
              </aside>
            )}
          </div>
        )}

        {/* ② MONTH VIEW: 7-Column Calendar Grid + Right Day Detail Drawer */}
        {viewMode === "month" && (
          <div className="month-split-layout">
            <div className="catalog-canvas-scroll" style={{ flex: 1 }}>
              <div className="calendar-container">
                <div className="calendar-weekday-row">
                  {WEEKDAYS.map((day) => (
                    <div key={day} className="calendar-weekday-cell">
                      {day}
                    </div>
                  ))}
                </div>

                <div className="calendar-grid">
                  {calendarCells.map((cell) => {
                    const dayEntries = sheetsByDay.get(cell.dateStr) ?? [];
                    const isSelected = selectedDate === cell.dateStr;
                    const isToday = todayStr === cell.dateStr;
                    const hasMultiDateRoll = dayEntries.some((e) => e.shot_dates.length > 1);
                    const dayNotes = Array.from(
                      new Set(
                        dayEntries
                          .map((e) => e.date_entries?.[cell.dateStr]?.note?.trim() ?? "")
                          .filter(Boolean),
                      ),
                    );
                    const dayNoteText =
                      dayNotes.length > 1
                        ? `${dayNotes[0]} +${dayNotes.length - 1}`
                        : dayNotes[0] ?? "";

                    return (
                      <div
                        key={cell.dateStr}
                        className={`calendar-day-cell ${cell.inCurrentMonth ? "" : "outside"} ${isSelected ? "selected" : ""} ${dayEntries.length > 0 ? "has-rolls" : ""}`}
                        onClick={() => {
                          if (!cell.inCurrentMonth) {
                            setSelectedYear(cell.year);
                            setSelectedMonth(cell.month);
                          }
                          setSelectedDate(cell.dateStr);
                          setMonthDrawerTab("day");
                        }}
                        onDoubleClick={() => {
                          if (dayEntries.length === 1) {
                            onOpenSheet(dayEntries[0]);
                          }
                        }}
                      >
                        <div className="calendar-day-top">
                          <span className={`calendar-day-num ${isToday ? "today" : ""}`}>
                            {cell.dayNum}
                          </span>

                          <div className="calendar-day-badges">
                            {hasMultiDateRoll && (
                              <span
                                className="multi-date-dot"
                                title="여러 날에 걸쳐 촬영된 롤 포함"
                              />
                            )}
                            {dayEntries.length > 1 && (
                              <span className="day-count-pill">+{dayEntries.length - 1}</span>
                            )}
                          </div>
                        </div>

                        <div className="calendar-day-stage">
                          {dayEntries.length > 0 && (
                            <SheetThumbnailStack entries={dayEntries} compact />
                          )}
                        </div>

                        {dayNoteText && (
                          <div className="calendar-day-note" title={dayNotes.join(" · ")}>
                            {dayNoteText}
                          </div>
                        )}
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>

            {/* Right Day Detail / Stats Drawer (~344px) */}
            <aside className="day-detail-drawer">
              <div className="day-drawer-header">
                <div style={{ minWidth: 0 }}>
                  <div className="day-drawer-date">
                    {monthDrawerTab === "day"
                      ? selectedDate
                      : `${selectedYear}.${String(selectedMonth).padStart(2, "0")} STATS`}
                  </div>
                  <div className="day-drawer-sub">
                    {monthDrawerTab === "day" ? (
                      <>
                        {selectedDayEntries.length} ROLL
                        {selectedDayEntries.length === 1 ? "" : "S"} ARCHIVED
                      </>
                    ) : (
                      <>
                        {scopedEntries.length} ROLL{scopedEntries.length === 1 ? "" : "S"} IN MONTH
                      </>
                    )}
                    {loading && (
                      <span className="day-drawer-loading" style={{ marginLeft: "6px" }}>
                        SYNC
                      </span>
                    )}
                  </div>
                </div>
                <div className="seg-group" role="group" aria-label="Month Drawer Tab">
                  <button
                    type="button"
                    className={`seg-btn ${monthDrawerTab === "day" ? "active" : ""}`}
                    onClick={() => setMonthDrawerTab("day")}
                  >
                    DAY
                  </button>
                  <button
                    type="button"
                    className={`seg-btn ${monthDrawerTab === "stats" ? "active" : ""}`}
                    onClick={() => setMonthDrawerTab("stats")}
                  >
                    STATS
                  </button>
                </div>
              </div>

              <div className="day-drawer-scroll">
                {monthDrawerTab === "stats" ? (
                  <CatalogStatsPanel
                    view="month"
                    entries={scopedEntries}
                    rhythmEntries={scopedRhythmEntries}
                    presets={presets}
                    dateMode={dateMode}
                    rhythmYear={selectedYear}
                    activeMonth={selectedMonth}
                    activeStockFilter={stockFilter}
                    activeProcessFilter={processFilter}
                    activeCameraFilter={cameraFilter}
                    activeLensFilter={lensFilter}
                    activeLabFilter={labFilter}
                    activeSearchQuery={searchQuery}
                    onSelectMonth={handleSelectMonth}
                    onToggleStockFilter={handleToggleStockFilter}
                    onToggleProcessFilter={handleToggleProcessFilter}
                    onToggleCameraFilter={handleToggleCameraFilter}
                    onToggleLensFilter={handleToggleLensFilter}
                    onToggleLabFilter={handleToggleLabFilter}
                    onToggleNoteSearch={handleToggleNoteSearch}
                  />
                ) : selectedDayEntries.length > 0 ? (
                  selectedDayEntries.map((entry) => (
                    <SheetDetailCard
                      key={entry.id}
                      entry={entry}
                      stockName={getStockName(entry.film_stock_id)}
                      activeDate={selectedDate}
                      confirmDeleteId={confirmDeleteId}
                      onRequestDelete={setConfirmDeleteId}
                      onConfirmDelete={(id, delFiles) => void handleConfirmDelete(id, delFiles)}
                      onOpen={onOpenSheet}
                    />
                  ))
                ) : (
                  <div className="day-drawer-empty">
                    <div>이 날짜에 기록된 시트가 없습니다.</div>
                    <div className="day-drawer-empty-actions">
                      <button
                        type="button"
                        className="lab-btn"
                        onClick={onNewRoll}
                      >
                        <FilePlus2 size={11} />
                        <span>새 롤 만들기</span>
                      </button>
                      <button
                        type="button"
                        className="lab-btn active"
                        onClick={() => setMonthDrawerTab("stats")}
                      >
                        <BarChart3 size={11} />
                        <span>이 달의 통계 보기 (STATS)</span>
                      </button>
                    </div>
                  </div>
                )}
              </div>
            </aside>
          </div>
        )}

        {/* ③ GRID VIEW: Full Filtered Contact Sheet Archive Grid + Right Archive Stats */}
        {viewMode === "grid" && (
          <div className="catalog-split-layout">
            <div className="catalog-canvas-scroll">
              {entries.length > 0 ? (
                <div className="catalog-full-grid">
                  {entries.map((entry) => (
                    <SheetDetailCard
                      key={entry.id}
                      entry={entry}
                      stockName={getStockName(entry.film_stock_id)}
                      confirmDeleteId={confirmDeleteId}
                      onRequestDelete={setConfirmDeleteId}
                      onConfirmDelete={(id, delFiles) => void handleConfirmDelete(id, delFiles)}
                      onOpen={onOpenSheet}
                    />
                  ))}
                </div>
              ) : (
                <div className="catalog-empty-state">
                  <div className="catalog-empty-title">
                    {hasActiveFilters
                      ? "필터 조건에 일치하는 시트가 없습니다"
                      : "아직 카탈로그에 저장된 롤이 없습니다"}
                  </div>
                  <div className="catalog-empty-sub">
                    STUDIO에서 밀착 시트를 만들고 SAVE(⌘S)를 누르거나, 외부 .wsheet 파일을 IMPORT하세요.
                  </div>
                  <div className="topbar-group" style={{ marginTop: "10px" }}>
                    <button type="button" className="lab-btn primary" onClick={onNewRoll}>
                      <FilePlus2 size={12} />
                      <span>+ NEW ROLL</span>
                    </button>
                    <button
                      type="button"
                      className="lab-btn"
                      onClick={() => void handleImportExternalWsheet()}
                    >
                      <FolderInput size={12} />
                      <span>IMPORT .WSHEET</span>
                    </button>
                  </div>
                </div>
              )}
            </div>

            {showStatsPanel && (
              <aside className="catalog-stats-aside">
                <div className="catalog-stats-header">
                  <div>
                    <div className="catalog-stats-title">ARCHIVE STATS</div>
                    <div className="catalog-stats-scope">
                      {entries.length} ROLL{entries.length === 1 ? "" : "S"}
                      {hasActiveFilters ? " · FILTERED" : ""}
                      {loading && (
                        <span
                          className="day-drawer-loading"
                          style={{ marginLeft: "6px" }}
                        >
                          SYNC
                        </span>
                      )}
                    </div>
                  </div>
                  <span className="roll-count-badge active">ALL YEARS</span>
                </div>

                <div className="catalog-stats-scroll">
                  <CatalogStatsPanel
                    view="grid"
                    entries={entries}
                    rhythmEntries={entries}
                    presets={presets}
                    dateMode="all"
                    rhythmYear={null}
                    activeMonth={null}
                    activeStockFilter={stockFilter}
                    activeProcessFilter={processFilter}
                    activeCameraFilter={cameraFilter}
                    activeLensFilter={lensFilter}
                    activeLabFilter={labFilter}
                    activeSearchQuery={searchQuery}
                    onSelectMonth={handleSelectMonth}
                    onToggleStockFilter={handleToggleStockFilter}
                    onToggleProcessFilter={handleToggleProcessFilter}
                    onToggleCameraFilter={handleToggleCameraFilter}
                    onToggleLensFilter={handleToggleLensFilter}
                    onToggleLabFilter={handleToggleLabFilter}
                    onToggleNoteSearch={handleToggleNoteSearch}
                  />
                </div>
              </aside>
            )}
          </div>
        )}
      </div>

      {/* NEW CATALOG MODAL */}
      {showCreateModal && (
        <div
          className="modal-backdrop"
          onClick={() => setShowCreateModal(false)}
        >
          <div
            className="modal-box catalog-create-modal"
            role="dialog"
            aria-modal="true"
            aria-label="새 카탈로그 만들기"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="section-label">
              <span>NEW CATALOG PACKAGE</span>
              <span>.WCAT</span>
            </div>

            <form
              className="catalog-create-form"
              onSubmit={handleSubmitCreateCatalog}
            >
              <div className="field-row">
                <label className="field-label" htmlFor="new-catalog-name-input">
                  <span>CATALOG NAME</span>
                  <span>PACKAGE</span>
                </label>
                <input
                  id="new-catalog-name-input"
                  className="lab-input"
                  autoFocus
                  value={createName}
                  onChange={(e) => setCreateName(e.target.value)}
                  onKeyDown={(e) => {
                    if (isImeComposing(e)) {
                      if (e.key === "Enter" || e.key === "Escape") {
                        e.preventDefault();
                        e.stopPropagation();
                      }
                      return;
                    }
                    if (e.key === "Escape") {
                      e.preventDefault();
                      e.stopPropagation();
                      setShowCreateModal(false);
                    }
                  }}
                  placeholder="2026_Japan_Trip"
                />
                {createNameError && (
                  <div className="catalog-create-error">{createNameError}</div>
                )}
                <div
                  className={`catalog-path-preview ${canSubmitCreate ? "is-ready" : ""}`}
                  title={createPreviewPath}
                >
                  {createPreviewPath}
                </div>
              </div>

              <div className="field-row">
                <div className="field-label">
                  <span>LOCATION</span>
                  <span>PARENT FOLDER</span>
                </div>
                <div className="catalog-location-row">
                  <div
                    className={`catalog-location-path ${createLocation.trim() ? "" : "is-empty"}`}
                    title={createLocation || "저장 위치를 선택하세요"}
                  >
                    {createLocation.trim() || "저장 위치를 선택하세요"}
                  </div>
                  <button
                    type="button"
                    className="lab-btn"
                    onClick={() => void handlePickCreateLocation()}
                  >
                    CHOOSE...
                  </button>
                </div>
              </div>

              <div className="confirm-modal-actions">
                <button
                  type="button"
                  className="lab-btn"
                  onClick={() => setShowCreateModal(false)}
                >
                  취소
                </button>
                <button
                  type="submit"
                  className="lab-btn primary"
                  disabled={!canSubmitCreate}
                >
                  생성 및 전환
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
};
