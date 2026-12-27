import React, { useMemo, useState } from "react";
import type { CatalogSheetEntry, FilmCategory, FilmStockPreset } from "../types";

export interface CatalogStatsPanelProps {
  view?: "year" | "month" | "grid";
  entries: CatalogSheetEntry[];
  rhythmEntries: CatalogSheetEntry[];
  presets: FilmStockPreset[];
  dateMode: "all" | "start";
  rhythmYear: number | null;
  activeMonth: number | null;
  activeStockFilter: string;
  activeProcessFilter: string;
  activeCameraFilter: string;
  activeLensFilter: string;
  activeLabFilter: string;
  activeSearchQuery: string;
  onSelectMonth: (month: number) => void;
  onToggleStockFilter: (stockId: string) => void;
  onToggleProcessFilter: (process: string) => void;
  onToggleCameraFilter: (camera: string) => void;
  onToggleLensFilter: (lens: string) => void;
  onToggleLabFilter: (lab: string) => void;
  onToggleNoteSearch: (note: string) => void;
}

const MONTH_LETTERS = ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"];
const MONTH_SHORT_NAMES = [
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

const CANONICAL_PROCESSES = ["C-41", "B&W", "E-6", "ECN-2"] as const;

const PROCESS_COLORS: Record<string, string> = {
  "C-41": "#e09f3e",
  "B&W": "#b4b2bc",
  "E-6": "#56b6a2",
  "ECN-2": "#649bd6",
};

const FALLBACK_PROCESS_COLOR = "#8d8a96";

function getProcessColor(proc: string): string {
  const upper = proc.trim().toUpperCase();
  if (upper === "C-41" || upper === "C41") return PROCESS_COLORS["C-41"];
  if (upper === "B&W" || upper === "BW" || upper === "BLACK & WHITE") {
    return PROCESS_COLORS["B&W"];
  }
  if (upper === "E-6" || upper === "E6") return PROCESS_COLORS["E-6"];
  if (upper === "ECN-2" || upper === "ECN2") return PROCESS_COLORS["ECN-2"];
  return FALLBACK_PROCESS_COLOR;
}

function categoryToFallbackProcess(category: FilmCategory | undefined): string {
  if (category === "color_negative") return "C-41";
  if (category === "black_and_white") return "B&W";
  if (category === "color_positive") return "E-6";
  return "";
}

function canonicalProcessOrderIndex(proc: string): number {
  const idx = (CANONICAL_PROCESSES as readonly string[]).indexOf(proc);
  return idx >= 0 ? idx : CANONICAL_PROCESSES.length;
}

function getEntryStartDate(entry: CatalogSheetEntry): string {
  const cleanDates = (entry.shot_dates ?? [])
    .map((d) => d.trim())
    .filter(Boolean)
    .sort();
  return cleanDates[0] || entry.primary_date?.trim() || "";
}

function getEffectiveDates(entry: CatalogSheetEntry, dateMode: "all" | "start"): string[] {
  if (dateMode === "start") {
    const start = getEntryStartDate(entry);
    return start ? [start] : [];
  }
  const shotDates = (entry.shot_dates ?? []).map((d) => d.trim()).filter(Boolean);
  if (shotDates.length > 0) return shotDates;
  const primary = entry.primary_date?.trim() || "";
  return primary ? [primary] : [];
}

export const CatalogStatsPanel: React.FC<CatalogStatsPanelProps> = ({
  view,
  entries,
  rhythmEntries,
  presets,
  dateMode,
  rhythmYear,
  activeMonth,
  activeStockFilter,
  activeProcessFilter,
  activeCameraFilter,
  activeLensFilter,
  activeLabFilter,
  activeSearchQuery,
  onSelectMonth,
  onToggleStockFilter,
  onToggleProcessFilter,
  onToggleCameraFilter,
  onToggleLensFilter,
  onToggleLabFilter,
  onToggleNoteSearch,
}) => {
  const [gearTab, setGearTab] = useState<"camera" | "lens">("camera");

  const resolvedView: "year" | "month" | "grid" =
    view ?? (rhythmYear === null ? "grid" : activeMonth !== null ? "month" : "year");
  const effectiveDateMode: "all" | "start" = resolvedView === "grid" ? "all" : dateMode;
  const dateScopePrefix = useMemo(() => {
    if (resolvedView === "month" && rhythmYear !== null && activeMonth !== null) {
      return `${String(rhythmYear).padStart(4, "0")}-${String(activeMonth).padStart(2, "0")}-`;
    }
    if (resolvedView === "year" && rhythmYear !== null) {
      return `${String(rhythmYear).padStart(4, "0")}-`;
    }
    return null;
  }, [activeMonth, resolvedView, rhythmYear]);

  const scopedEntries = useMemo(() => {
    if (effectiveDateMode !== "start" || !dateScopePrefix) return entries;
    return entries.filter((entry) => getEntryStartDate(entry).startsWith(dateScopePrefix));
  }, [dateScopePrefix, effectiveDateMode, entries]);

  const scopedRhythmEntries = useMemo(() => {
    if (effectiveDateMode !== "start" || rhythmYear === null) return rhythmEntries;
    const yPrefix = `${String(rhythmYear).padStart(4, "0")}-`;
    return rhythmEntries.filter((entry) => getEntryStartDate(entry).startsWith(yPrefix));
  }, [effectiveDateMode, rhythmEntries, rhythmYear]);

  const presetMap = useMemo(() => {
    const map = new Map<string, FilmStockPreset>();
    for (const preset of presets) {
      map.set(preset.id, preset);
    }
    return map;
  }, [presets]);

  // 1. KPI Summary
  const kpi = useMemo(() => {
    let count135 = 0;
    let count120 = 0;
    let totalFrames = 0;
    let totalPicked = 0;
    const uniqueDays = new Set<string>();
    const uniqueStocks = new Set<string>();
    const uniqueProcesses = new Set<string>();

    for (const entry of scopedEntries) {
      const fmt = entry.format.trim();
      if (fmt.startsWith("135")) count135 += 1;
      else if (fmt.startsWith("120")) count120 += 1;

      totalFrames += entry.cut_count || 0;
      totalPicked += entry.picked_count || 0;

      const dates = getEffectiveDates(entry, effectiveDateMode);
      for (const clean of dates) {
        if (!clean) continue;
        if (dateScopePrefix && !clean.startsWith(dateScopePrefix)) continue;
        uniqueDays.add(clean);
      }

      const stockId = entry.film_stock_id.trim();
      if (stockId) uniqueStocks.add(stockId);

      const proc = entry.development_process.trim();
      if (proc) uniqueProcesses.add(proc);
    }

    const keepRate =
      totalFrames > 0 ? ((totalPicked / totalFrames) * 100).toFixed(1) : "0.0";

    return {
      totalRolls: scopedEntries.length,
      count135,
      count120,
      totalFrames,
      totalPicked,
      keepRate,
      uniqueDays: uniqueDays.size,
      uniqueStocks: uniqueStocks.size,
      uniqueProcesses: uniqueProcesses.size,
    };
  }, [dateScopePrefix, effectiveDateMode, scopedEntries]);

  // 2. Monthly Rhythm (12 months from scopedRhythmEntries)
  const rhythm = useMemo(() => {
    const counts = new Array<number>(12).fill(0);
    const yearPrefix =
      rhythmYear !== null ? `${String(rhythmYear).padStart(4, "0")}-` : null;

    for (const entry of scopedRhythmEntries) {
      const dates = getEffectiveDates(entry, effectiveDateMode);
      const matchedMonths = new Set<number>();
      for (const d of dates) {
        if (yearPrefix && !d.startsWith(yearPrefix)) continue;
        if (d.length >= 7 && /^\d{4}-\d{2}/.test(d)) {
          const monthNum = Number(d.slice(5, 7));
          if (monthNum >= 1 && monthNum <= 12) {
            matchedMonths.add(monthNum);
          }
        }
      }
      for (const m of matchedMonths) {
        counts[m - 1] += 1;
      }
    }

    const maxCount = counts.reduce((acc, c) => (c > acc ? c : acc), 0);
    return { counts, maxCount, totalRolls: scopedRhythmEntries.length };
  }, [scopedRhythmEntries, effectiveDateMode, rhythmYear]);

  // 3. Top Film Stocks (Top 5)
  const stockStats = useMemo(() => {
    const groups = new Map<
      string,
      { count: number; procCounts: Map<string, number> }
    >();

    for (const entry of scopedEntries) {
      const stockId = entry.film_stock_id.trim();
      if (!stockId) continue;
      let group = groups.get(stockId);
      if (!group) {
        group = { count: 0, procCounts: new Map() };
        groups.set(stockId, group);
      }
      group.count += 1;
      const proc = entry.development_process.trim();
      if (proc) {
        group.procCounts.set(proc, (group.procCounts.get(proc) ?? 0) + 1);
      }
    }

    const totalRolls = scopedEntries.length;
    const ranked = Array.from(groups.entries())
      .map(([id, group]) => {
        const preset = presetMap.get(id);
        const name = preset?.name ?? id;

        let dominantProcess = "";
        let dominantCount = -1;
        for (const [proc, pCount] of group.procCounts.entries()) {
          if (
            pCount > dominantCount ||
            (pCount === dominantCount &&
              (canonicalProcessOrderIndex(proc) <
                canonicalProcessOrderIndex(dominantProcess) ||
                (canonicalProcessOrderIndex(proc) ===
                  canonicalProcessOrderIndex(dominantProcess) &&
                  proc.localeCompare(dominantProcess) < 0)))
          ) {
            dominantProcess = proc;
            dominantCount = pCount;
          }
        }

        const resolvedProcess =
          dominantProcess || categoryToFallbackProcess(preset?.category);
        const color = getProcessColor(resolvedProcess);
        const pct = totalRolls > 0 ? Math.round((group.count / totalRolls) * 100) : 0;

        return {
          id,
          name,
          count: group.count,
          pct,
          color,
        };
      })
      .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));

    const topItems = ranked.slice(0, 5);
    const maxCount = topItems[0]?.count ?? 0;

    return {
      totalUnique: ranked.length,
      items: topItems.map((item) => ({
        ...item,
        barWidth: maxCount > 0 ? (item.count / maxCount) * 100 : 0,
      })),
    };
  }, [scopedEntries, presetMap]);

  // 4. Process Mix (Ordered buckets: C-41, B&W, E-6, ECN-2, ...others)
  const processStats = useMemo(() => {
    const counts = new Map<string, number>();
    let total = 0;

    for (const entry of scopedEntries) {
      const proc = entry.development_process.trim();
      if (!proc) continue;
      counts.set(proc, (counts.get(proc) ?? 0) + 1);
      total += 1;
    }

    const orderedKeys: string[] = [];
    for (const canonical of CANONICAL_PROCESSES) {
      if (counts.has(canonical)) {
        orderedKeys.push(canonical);
      }
    }

    const otherKeys = Array.from(counts.keys())
      .filter((k) => !(CANONICAL_PROCESSES as readonly string[]).includes(k))
      .sort((a, b) => (counts.get(b) ?? 0) - (counts.get(a) ?? 0) || a.localeCompare(b));

    orderedKeys.push(...otherKeys);

    const items = orderedKeys.map((proc) => {
      const count = counts.get(proc) ?? 0;
      return {
        proc,
        count,
        widthPct: total > 0 ? (count / total) * 100 : 0,
        pct: total > 0 ? Math.round((count / total) * 100) : 0,
        color: getProcessColor(proc),
      };
    });

    return { total, items };
  }, [scopedEntries]);

  // 5. Gear Usage (Top 5 Cameras or Lenses)
  const gearStats = useMemo(() => {
    const counts = new Map<string, number>();
    for (const entry of scopedEntries) {
      const rawList = gearTab === "camera" ? entry.cameras : entry.lenses;
      const uniqueInRoll = new Set<string>();
      for (const raw of rawList ?? []) {
        const clean = raw.trim();
        if (clean) uniqueInRoll.add(clean);
      }
      for (const name of uniqueInRoll) {
        counts.set(name, (counts.get(name) ?? 0) + 1);
      }
    }

    const totalRolls = scopedEntries.length;
    const ranked = Array.from(counts.entries())
      .map(([name, count]) => ({
        name,
        count,
        pct: totalRolls > 0 ? Math.round((count / totalRolls) * 100) : 0,
      }))
      .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));

    const topItems = ranked.slice(0, 5);
    const maxCount = topItems[0]?.count ?? 0;

    return {
      totalUnique: ranked.length,
      items: topItems.map((item) => ({
        ...item,
        barWidth: maxCount > 0 ? (item.count / maxCount) * 100 : 0,
      })),
    };
  }, [scopedEntries, gearTab]);

  // 6. Lab / Developer (Top 3)
  const labStats = useMemo(() => {
    const counts = new Map<string, number>();
    for (const entry of scopedEntries) {
      const lab = entry.developer_or_lab.trim();
      if (!lab) continue;
      counts.set(lab, (counts.get(lab) ?? 0) + 1);
    }

    const totalRolls = scopedEntries.length;
    const ranked = Array.from(counts.entries())
      .map(([name, count]) => ({
        name,
        count,
        pct: totalRolls > 0 ? Math.round((count / totalRolls) * 100) : 0,
      }))
      .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));

    const topItems = ranked.slice(0, 3);
    const maxCount = topItems[0]?.count ?? 0;

    return {
      totalUnique: ranked.length,
      items: topItems.map((item) => ({
        ...item,
        barWidth: maxCount > 0 ? (item.count / maxCount) * 100 : 0,
      })),
    };
  }, [scopedEntries]);

  // 7. Frequent Places / Notes (Top 8 chips)
  const noteStats = useMemo(() => {
    const groups = new Map<
      string,
      { count: number; variants: Map<string, number> }
    >();

    for (const entry of scopedEntries) {
      const dateEntries = entry.date_entries ?? {};
      const startDate = effectiveDateMode === "start" ? getEntryStartDate(entry) : "";
      for (const [rawDateKey, session] of Object.entries(dateEntries)) {
        const dateKey = rawDateKey.trim();
        if (dateScopePrefix && !dateKey.startsWith(dateScopePrefix)) continue;
        if (effectiveDateMode === "start" && startDate && dateKey !== startDate) continue;
        const clean = session?.note?.trim() ?? "";
        if (!clean) continue;
        const key = clean.toLowerCase();
        let group = groups.get(key);
        if (!group) {
          group = { count: 0, variants: new Map() };
          groups.set(key, group);
        }
        group.count += 1;
        group.variants.set(clean, (group.variants.get(clean) ?? 0) + 1);
      }
    }

    const ranked = Array.from(groups.entries())
      .map(([key, group]) => {
        let label = key;
        let bestVariantCount = -1;
        for (const [variant, vCount] of group.variants.entries()) {
          if (vCount > bestVariantCount) {
            label = variant;
            bestVariantCount = vCount;
          }
        }
        return { key, note: label, count: group.count };
      })
      .sort((a, b) => b.count - a.count || a.note.localeCompare(b.note));

    return {
      totalUnique: ranked.length,
      items: ranked.slice(0, 8),
    };
  }, [dateScopePrefix, effectiveDateMode, scopedEntries]);

  const normalizedSearch = activeSearchQuery.trim().toLowerCase();

  return (
    <div className="catalog-stats-body">
      {/* 1. KPI 2×2 Summary Grid */}
      <section className="stats-card">
        <div className="stats-kpi-grid">
          <div className="stats-kpi-box">
            <span className="stats-kpi-label">ROLLS</span>
            <span className="stats-kpi-value">{kpi.totalRolls.toLocaleString()}</span>
            <span className="stats-kpi-sub">
              135: {kpi.count135} · 120: {kpi.count120}
            </span>
          </div>

          <div className="stats-kpi-box">
            <span className="stats-kpi-label">FRAMES</span>
            <span className="stats-kpi-value">{kpi.totalFrames.toLocaleString()}</span>
            <span className="stats-kpi-sub">{kpi.uniqueDays} DAYS</span>
          </div>

          <div className="stats-kpi-box">
            <span className="stats-kpi-label">KEEP RATE</span>
            <span className="stats-kpi-value amber">{kpi.keepRate}%</span>
            <span className="stats-kpi-sub">{kpi.totalPicked} PICKED</span>
          </div>

          <div className="stats-kpi-box">
            <span className="stats-kpi-label">STOCKS</span>
            <span className="stats-kpi-value">{kpi.uniqueStocks}</span>
            <span className="stats-kpi-sub">{kpi.uniqueProcesses} PROC</span>
          </div>
        </div>
      </section>

      {/* 2. Monthly Rhythm (12-month mini sparkbars) */}
      <section className="stats-card">
        <div className="stats-card-head">
          <span className="stats-card-title">MONTHLY RHYTHM</span>
          <span className="stats-card-meta">
            {rhythmYear !== null ? `${rhythmYear}` : "ALL YEARS"} · {rhythm.totalRolls}R
          </span>
        </div>

        <div className="stats-rhythm-chart" role="group" aria-label="Monthly Rhythm">
          {rhythm.counts.map((count, idx) => {
            const monthNum = idx + 1;
            const isActive = activeMonth === monthNum;
            const hasData = count > 0;
            const barHeight =
              hasData && rhythm.maxCount > 0
                ? `${Math.max(12, Math.round((count / rhythm.maxCount) * 100))}%`
                : "2px";

            return (
              <button
                key={monthNum}
                type="button"
                className={`stats-rhythm-col${isActive ? " is-active" : ""}${hasData ? " has-data" : " is-empty"}`}
                onClick={() => onSelectMonth(monthNum)}
                title={`${rhythmYear !== null ? `${rhythmYear} ` : ""}${MONTH_SHORT_NAMES[idx]}: ${count} ${count === 1 ? "roll" : "rolls"} — 클릭하여 이동`}
              >
                <span className="stats-rhythm-count">{hasData ? count : ""}</span>
                <span className="stats-rhythm-bar-wrap">
                  <span
                    className="stats-rhythm-bar"
                    style={{ height: barHeight }}
                  />
                </span>
                <span className="stats-rhythm-label">{MONTH_LETTERS[idx]}</span>
              </button>
            );
          })}
        </div>
      </section>

      {/* 3. Top Film Stocks (Top 5 horizontal bars · click filter) */}
      <section className="stats-card">
        <div className="stats-card-head">
          <span className="stats-card-title">TOP FILM STOCKS</span>
          <span className="stats-card-meta">
            {stockStats.totalUnique > 5
              ? `TOP 5 / ${stockStats.totalUnique}`
              : `${stockStats.totalUnique} STOCK${stockStats.totalUnique === 1 ? "" : "S"}`}
          </span>
        </div>

        {stockStats.items.length > 0 ? (
          <div className="stats-bar-list">
            {stockStats.items.map((item) => {
              const isActive = activeStockFilter === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  className={`stats-bar-row${isActive ? " is-active" : ""}`}
                  onClick={() => onToggleStockFilter(item.id)}
                  title={`${item.name} · ${item.count} rolls (${item.pct}%) — 클릭하여 필터`}
                >
                  <div className="stats-bar-top">
                    <span className="stats-bar-name">{item.name}</span>
                    <span className="stats-bar-val">
                      {item.count} · {item.pct}%
                    </span>
                  </div>
                  <div className="stats-bar-track">
                    <div
                      className="stats-bar-fill"
                      style={{
                        width: `${item.barWidth}%`,
                        backgroundColor: item.color,
                      }}
                    />
                  </div>
                </button>
              );
            })}
          </div>
        ) : (
          <div className="stats-empty-hint">기록된 필름 스톡이 없습니다.</div>
        )}
      </section>

      {/* 4. Process Mix (1-line stacked bar + legend) */}
      <section className="stats-card">
        <div className="stats-card-head">
          <span className="stats-card-title">PROCESS MIX</span>
          <span className="stats-card-meta">
            {processStats.total > 0 ? `${processStats.total} ROLLS` : "NONE"}
          </span>
        </div>

        {processStats.items.length > 0 ? (
          <>
            <div className="stats-stack-bar" role="group" aria-label="Process Mix">
              {processStats.items.map((item) => (
                <button
                  key={item.proc}
                  type="button"
                  className="stats-stack-seg"
                  style={{
                    width: `${item.widthPct}%`,
                    backgroundColor: item.color,
                  }}
                  onClick={() => onToggleProcessFilter(item.proc)}
                  title={`${item.proc}: ${item.count} rolls (${item.pct}%) — 클릭하여 필터`}
                  aria-label={`${item.proc} ${item.pct}%`}
                />
              ))}
            </div>

            <div className="stats-stack-legend">
              {processStats.items.map((item) => {
                const isActive = activeProcessFilter === item.proc;
                return (
                  <button
                    key={item.proc}
                    type="button"
                    className={`stats-legend-item${isActive ? " is-active" : ""}`}
                    onClick={() => onToggleProcessFilter(item.proc)}
                    title={`${item.proc}: ${item.count} rolls (${item.pct}%) — 클릭하여 필터`}
                  >
                    <span
                      className="stats-legend-dot"
                      style={{ backgroundColor: item.color }}
                    />
                    <span>
                      {item.proc} {item.pct}%
                    </span>
                  </button>
                );
              })}
            </div>
          </>
        ) : (
          <div className="stats-empty-hint">기록된 현상 프로세스가 없습니다.</div>
        )}
      </section>

      {/* 5. Gear Usage ([ CAMERA | LENS ] mini .seg-group toggle) */}
      <section className="stats-card">
        <div className="stats-card-head">
          <span className="stats-card-title">GEAR USAGE</span>
          <div className="seg-group" role="group" aria-label="Gear Usage Mode">
            <button
              type="button"
              className={`seg-btn ${gearTab === "camera" ? "active" : ""}`}
              onClick={() => setGearTab("camera")}
            >
              CAMERA
            </button>
            <button
              type="button"
              className={`seg-btn ${gearTab === "lens" ? "active" : ""}`}
              onClick={() => setGearTab("lens")}
            >
              LENS
            </button>
          </div>
        </div>

        {gearStats.items.length > 0 ? (
          <div className="stats-bar-list">
            {gearStats.items.map((item) => {
              const isActive =
                gearTab === "camera"
                  ? activeCameraFilter === item.name
                  : activeLensFilter === item.name;
              return (
                <button
                  key={item.name}
                  type="button"
                  className={`stats-bar-row${isActive ? " is-active" : ""}`}
                  onClick={() =>
                    gearTab === "camera"
                      ? onToggleCameraFilter(item.name)
                      : onToggleLensFilter(item.name)
                  }
                  title={`${item.name} · ${item.count} rolls (${item.pct}%) — 클릭하여 필터`}
                >
                  <div className="stats-bar-top">
                    <span className="stats-bar-name">{item.name}</span>
                    <span className="stats-bar-val">
                      {item.count} · {item.pct}%
                    </span>
                  </div>
                  <div className="stats-bar-track">
                    <div
                      className="stats-bar-fill"
                      style={{ width: `${item.barWidth}%` }}
                    />
                  </div>
                </button>
              );
            })}
          </div>
        ) : (
          <div className="stats-empty-hint">
            {gearTab === "camera"
              ? "기록된 카메라가 없습니다."
              : "기록된 렌즈가 없습니다."}
          </div>
        )}
      </section>

      {/* 6. Lab / Developer (Top 3 · click filter) */}
      <section className="stats-card">
        <div className="stats-card-head">
          <span className="stats-card-title">LAB / DEVELOPER</span>
          <span className="stats-card-meta">
            {labStats.totalUnique > 3
              ? `TOP 3 / ${labStats.totalUnique}`
              : labStats.totalUnique > 0
                ? `${labStats.totalUnique}`
                : "NONE"}
          </span>
        </div>

        {labStats.items.length > 0 ? (
          <div className="stats-bar-list">
            {labStats.items.map((item) => {
              const isActive = activeLabFilter === item.name;
              return (
                <button
                  key={item.name}
                  type="button"
                  className={`stats-bar-row${isActive ? " is-active" : ""}`}
                  onClick={() => onToggleLabFilter(item.name)}
                  title={`${item.name} · ${item.count} rolls (${item.pct}%) — 클릭하여 필터`}
                >
                  <div className="stats-bar-top">
                    <span className="stats-bar-name">{item.name}</span>
                    <span className="stats-bar-val">
                      {item.count} · {item.pct}%
                    </span>
                  </div>
                  <div className="stats-bar-track">
                    <div
                      className="stats-bar-fill"
                      style={{ width: `${item.barWidth}%` }}
                    />
                  </div>
                </button>
              );
            })}
          </div>
        ) : (
          <div className="stats-empty-hint">기록된 현상소 / 현상액이 없습니다.</div>
        )}
      </section>

      {/* 7. Frequent Places / Notes (Top 8 chips · click filter) */}
      <section className="stats-card">
        <div className="stats-card-head">
          <span className="stats-card-title">FREQUENT PLACES / NOTES</span>
          <span className="stats-card-meta">
            {noteStats.totalUnique > 8
              ? `TOP 8 / ${noteStats.totalUnique}`
              : noteStats.totalUnique > 0
                ? `${noteStats.totalUnique}`
                : "NONE"}
          </span>
        </div>

        {noteStats.items.length > 0 ? (
          <div className="stats-note-chips">
            {noteStats.items.map((item) => {
              const isActive =
                normalizedSearch.length > 0 && normalizedSearch === item.key;
              return (
                <button
                  key={item.key}
                  type="button"
                  className={`stats-note-chip${isActive ? " is-active" : ""}`}
                  onClick={() => onToggleNoteSearch(item.note)}
                  title={`${item.note} (${item.count}) — 클릭하여 검색 필터`}
                >
                  <span
                    style={{
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      whiteSpace: "nowrap",
                    }}
                  >
                    {item.note}
                  </span>
                  <span className="stats-note-chip-count">{item.count}</span>
                </button>
              );
            })}
          </div>
        ) : (
          <div className="stats-empty-hint">기록된 촬영 장소 / 메모가 없습니다.</div>
        )}
      </section>
    </div>
  );
};
