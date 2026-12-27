import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  AlertTriangle,
  ChevronRight,
  Folder,
  FolderOpen,
  FolderPlus,
  SlidersHorizontal,
} from "lucide-react";
import { isTauriRuntime, pickFolderDialog } from "../api";
import type { CatalogInfo, ReceiverStatus, StartupCatalogStatus } from "../types";

export type SplashPhase = "booting" | "ready" | "first_run" | "missing" | "about";

export interface SplashScreenProps {
  visible: boolean;
  fadingOut: boolean;
  phase: SplashPhase;
  progressPct: number;
  statusMessage: string;
  startupStatus: StartupCatalogStatus | null;
  catalogInfo: CatalogInfo | null;
  busy: boolean;
  errorMessage: string | null;
  onClose?: () => void;
  presetCount?: number;
  receiverStatus?: ReceiverStatus;
  onCreateCatalog: (parentDir: string, name: string) => Promise<void>;
  onOpenCatalogFile: () => Promise<void>;
  onOpenLegacyFolder: () => Promise<void>;
  onOpenRecentPath: (path: string) => Promise<void>;
}

const DEFAULT_CATALOG_DISPLAY_NAME = "WarmSheet Library";
const SPROCKET_INDICES = [0, 1, 2, 3, 4, 5];

function stripWcatSuffix(name: string): string {
  const trimmed = name.trim();
  if (trimmed.toLowerCase().endsWith(".wcat")) {
    return trimmed.slice(0, -5);
  }
  return trimmed;
}

function validateCatalogName(rawName: string): string | null {
  if (/[/\\:]/.test(rawName)) {
    return "카탈로그 이름에 /, \\, : 문자는 사용할 수 없습니다.";
  }
  const trimmed = rawName.trim();
  if (!trimmed) return null;
  if (trimmed === "." || trimmed === ".." || trimmed.toLowerCase() === ".wcat") {
    return "유효한 카탈로그 이름을 입력하세요.";
  }
  return null;
}

function formatCatalogPackagePreview(location: string, rawName: string): string {
  const trimmedName = rawName.trim();
  const baseName = trimmedName || DEFAULT_CATALOG_DISPLAY_NAME;
  const pkgName = baseName.toLowerCase().endsWith(".wcat")
    ? baseName
    : `${baseName}.wcat`;
  const cleanDir = location.trim();
  if (!cleanDir) return pkgName;
  const withoutTrailing =
    cleanDir.length > 1 ? cleanDir.replace(/[/\\]+$/, "") : cleanDir;
  if (withoutTrailing === "/") return `/${pkgName}`;
  return `${withoutTrailing}/${pkgName}`;
}

export const SplashScreen: React.FC<SplashScreenProps> = ({
  visible,
  fadingOut,
  phase,
  progressPct,
  statusMessage,
  startupStatus,
  catalogInfo,
  busy,
  errorMessage,
  onClose,
  presetCount,
  receiverStatus,
  onCreateCatalog,
  onOpenCatalogFile,
  onOpenLegacyFolder,
  onOpenRecentPath,
}) => {
  const [showCustomForm, setShowCustomForm] = useState(false);
  const [customName, setCustomName] = useState(DEFAULT_CATALOG_DISPLAY_NAME);
  const [customLocation, setCustomLocation] = useState("");
  const [hasUserEditedForm, setHasUserEditedForm] = useState(false);
  const customNameInputRef = useRef<HTMLInputElement | null>(null);

  const defaultCatalogName = useMemo(() => {
    const raw = startupStatus?.default_catalog_name?.trim();
    return raw ? stripWcatSuffix(raw) : DEFAULT_CATALOG_DISPLAY_NAME;
  }, [startupStatus?.default_catalog_name]);

  const defaultParentDir = useMemo(
    () => startupStatus?.default_parent_dir?.trim() ?? "",
    [startupStatus?.default_parent_dir],
  );

  // Sync default values when startupStatus arrives unless user already edited the inline form.
  useEffect(() => {
    if (hasUserEditedForm) return;
    setCustomName(defaultCatalogName);
    setCustomLocation(defaultParentDir);
  }, [defaultCatalogName, defaultParentDir, hasUserEditedForm]);

  // Collapse inline custom form when returning to loading/ready/about states.
  useEffect(() => {
    if (phase === "booting" || phase === "ready" || phase === "about") {
      setShowCustomForm(false);
    }
  }, [phase]);

  const availableRecents = useMemo(
    () => (startupStatus?.recent_catalogs ?? []).filter((r) => r.exists).slice(0, 3),
    [startupStatus?.recent_catalogs],
  );

  const customNameError = useMemo(() => validateCatalogName(customName), [customName]);
  const customPreviewPath = useMemo(
    () => formatCatalogPackagePreview(customLocation, customName),
    [customLocation, customName],
  );
  const canSubmitCustom =
    !busy &&
    customName.trim().length > 0 &&
    customLocation.trim().length > 0 &&
    customNameError === null;

  if (!visible) return null;

  const clampedProgress = Math.max(0, Math.min(100, progressPct));
  const roundedProgress = Math.round(clampedProgress);
  const resolvedPresetCount = presetCount && presetCount > 0 ? presetCount : 43;
  const receiverOnline = Boolean(receiverStatus?.listening);
  const receiverHost = receiverStatus?.endpoint
    ? receiverStatus.endpoint.replace(/^https?:\/\//i, "")
    : "127.0.0.1:47891";

  const railStatusText =
    phase === "about"
      ? "ABOUT"
      : phase === "booting"
        ? "INITIALIZING..."
        : phase === "first_run"
          ? "FIRST LAUNCH"
          : phase === "missing"
            ? "CATALOG OFFLINE"
            : clampedProgress >= 100
              ? "READY"
              : "INITIALIZING...";

  const railStatusClass =
    phase === "about"
      ? "is-about"
      : phase === "ready" && clampedProgress >= 100
        ? "is-ready"
        : phase === "missing"
          ? "is-missing"
          : "is-active";

  const handleToggleCustomForm = () => {
    if (busy) return;
    setShowCustomForm((prev) => {
      const next = !prev;
      if (next && !hasUserEditedForm) {
        setCustomName(defaultCatalogName);
        setCustomLocation(defaultParentDir);
      }
      return next;
    });
  };

  const handleQuickCreateCatalog = () => {
    if (busy) return;
    if (showCustomForm) {
      if (canSubmitCustom) {
        void onCreateCatalog(customLocation.trim(), customName.trim());
      } else {
        customNameInputRef.current?.focus();
      }
      return;
    }
    if (!defaultParentDir) {
      setShowCustomForm(true);
      return;
    }
    const targetName = startupStatus?.default_catalog_name?.trim() || defaultCatalogName;
    void onCreateCatalog(defaultParentDir, targetName);
  };

  const handleChooseCustomLocation = async () => {
    if (busy || !isTauriRuntime()) return;
    try {
      const picked = await pickFolderDialog("새 카탈로그 저장 위치 선택");
      if (picked) {
        setHasUserEditedForm(true);
        setCustomLocation(picked);
      }
    } catch {
      // Dialog cancellation or error is non-fatal here; user can retry.
    }
  };

  const handleSubmitCustomForm = (e: React.FormEvent) => {
    e.preventDefault();
    if (!canSubmitCustom) return;
    void onCreateCatalog(customLocation.trim(), customName.trim());
  };

  const renderCustomForm = () => (
    <form className="splash-custom-form" onSubmit={handleSubmitCustomForm}>
      <div className="splash-custom-field">
        <label className="splash-custom-label" htmlFor="splash-catalog-name-input">
          CATALOG NAME
        </label>
        <input
          ref={customNameInputRef}
          id="splash-catalog-name-input"
          className="lab-input splash-custom-input"
          type="text"
          value={customName}
          disabled={busy}
          autoFocus
          placeholder={DEFAULT_CATALOG_DISPLAY_NAME}
          onChange={(e) => {
            setHasUserEditedForm(true);
            setCustomName(e.target.value);
          }}
        />
        {customNameError && (
          <div className="splash-custom-error">{customNameError}</div>
        )}
      </div>

      <div className="splash-custom-field">
        <span className="splash-custom-label">LOCATION</span>
        <div className="splash-custom-location-row">
          <div
            className={`splash-custom-location-readout ${customLocation.trim() ? "" : "is-empty"}`}
            title={customLocation || "저장 위치를 선택하세요"}
          >
            {customLocation.trim() || "저장 위치를 선택하세요"}
          </div>
          <button
            type="button"
            className="lab-btn splash-custom-choose-btn"
            disabled={busy}
            onClick={() => void handleChooseCustomLocation()}
          >
            CHOOSE...
          </button>
        </div>
      </div>

      <div
        className={`splash-custom-preview ${canSubmitCustom ? "is-ready" : ""}`}
        title={customPreviewPath}
      >
        {customPreviewPath}
      </div>

      <div className="splash-custom-footer">
        <button
          type="button"
          className="lab-btn splash-custom-cancel-btn"
          disabled={busy}
          onClick={() => setShowCustomForm(false)}
        >
          닫기
        </button>
        <button
          type="submit"
          className="lab-btn primary splash-custom-submit-btn"
          disabled={!canSubmitCustom}
        >
          생성 및 시작
        </button>
      </div>
    </form>
  );

  return (
    <div
      className={`splash-backdrop${fadingOut ? " is-fading" : ""}${phase === "about" ? " is-about" : ""}`}
      role="dialog"
      aria-modal="true"
      aria-label={phase === "about" ? "About WarmSheet" : "WarmSheet Studio Startup"}
      onClick={() => {
        if (phase === "about") {
          onClose?.();
        }
      }}
    >
      <div
        className="splash-card"
        onClick={(e) => {
          if (phase === "about") {
            e.stopPropagation();
          }
        }}
      >
        {/* TOP 35MM SPROCKET RAIL */}
        <div className="splash-rail top">
          <div className="splash-sprockets" aria-hidden="true">
            {SPROCKET_INDICES.map((idx) => (
              <span key={idx} className="splash-sprocket-hole" />
            ))}
          </div>
          <span className="splash-rail-meta">ISO 1007 · CONTACT SHEET STUDIO</span>
        </div>

        {/* MAIN CONTENT AREA */}
        <div className="splash-content">
          <div className="splash-main-left">
            {/* LEFT BRAND HEADER */}
            <div className="splash-brand">
              <div className="splash-eyebrow">
                <span className="splash-eyebrow-dot" aria-hidden="true" />
                <span>ANALOG ARCHIVE WORKSTATION</span>
              </div>
              <div className="splash-wordmark">
                WARM<span className="accent">SHEET</span>
              </div>
              <div className="splash-sub">
                35MM &amp; 120 CONTACT SHEET STUDIO · v0.2.0
              </div>
            </div>

            {/* PHASE 1: BOOTING / READY LOADING SPLASH */}
            {(phase === "booting" || phase === "ready") && (
              <div className="splash-progress-panel">
                <div className="splash-progress-header">
                  <span className="splash-progress-status" title={statusMessage}>
                    {statusMessage}
                  </span>
                  <span className="splash-progress-pct">{roundedProgress}%</span>
                </div>
                <div
                  className="splash-progress-track"
                  role="progressbar"
                  aria-valuenow={roundedProgress}
                  aria-valuemin={0}
                  aria-valuemax={100}
                >
                  <div
                    className="splash-progress-fill"
                    style={{ width: `${clampedProgress}%` }}
                  />
                </div>
                {catalogInfo && (
                  <div
                    className="splash-progress-catalog"
                    title={`${catalogInfo.catalog_name} (${catalogInfo.total_sheets} ROLLS)`}
                  >
                    CATALOG: {catalogInfo.catalog_name} ({catalogInfo.total_sheets} ROLLS)
                  </div>
                )}
              </div>
            )}

            {/* PHASE 2: FIRST-RUN CATALOG LAUNCHER */}
            {phase === "first_run" && (
              <div className="splash-launcher">
                <p className="splash-launcher-desc">
                  시작할 카탈로그를 선택해 주세요. 필름 롤과 밀착 시트는 .wcat 패키지 단위로 안전하게 보관됩니다.
                </p>

                <div className="splash-launcher-actions">
                  <div className="splash-action-row">
                    <button
                      type="button"
                      className="lab-btn primary splash-btn splash-btn-grow"
                      disabled={busy}
                      onClick={handleQuickCreateCatalog}
                    >
                      <FolderPlus size={13} />
                      <span>+ 새 카탈로그 만들기</span>
                    </button>
                    <button
                      type="button"
                      className={`lab-btn splash-btn splash-btn-compact ${showCustomForm ? "active" : ""}`}
                      disabled={busy}
                      onClick={handleToggleCustomForm}
                      title="카탈로그 이름과 저장 위치를 직접 지정"
                    >
                      <SlidersHorizontal size={11} />
                      <span>이름·위치 직접 지정</span>
                    </button>
                  </div>

                  {showCustomForm && renderCustomForm()}

                  <button
                    type="button"
                    className="lab-btn splash-btn splash-btn-secondary"
                    disabled={busy}
                    onClick={() => void onOpenCatalogFile()}
                  >
                    <FolderOpen size={13} />
                    <span>기존 카탈로그 열기 (.wcat)...</span>
                  </button>
                </div>

                <button
                  type="button"
                  className="splash-link-btn"
                  disabled={busy}
                  onClick={() => void onOpenLegacyFolder()}
                >
                  <Folder size={11} />
                  <span>레거시 폴더로 열기...</span>
                </button>
              </div>
            )}

            {/* PHASE 3: MISSING CATALOG RECOVERY LAUNCHER */}
            {phase === "missing" && (
              <div className="splash-launcher">
                <div className="splash-warning">
                  <AlertTriangle size={13} className="splash-warning-icon" />
                  <span>이전 카탈로그를 찾을 수 없습니다.</span>
                </div>

                {startupStatus?.expected_path && (
                  <div
                    className="splash-missing-path"
                    title={startupStatus.expected_path}
                  >
                    {startupStatus.expected_path}
                  </div>
                )}

                <div className="splash-launcher-actions">
                  <button
                    type="button"
                    className="lab-btn primary splash-btn"
                    disabled={busy}
                    onClick={() => void onOpenCatalogFile()}
                  >
                    <FolderOpen size={13} />
                    <span>다른 카탈로그 열기 (.wcat)...</span>
                  </button>

                  <div className="splash-action-row">
                    <button
                      type="button"
                      className="lab-btn splash-btn splash-btn-secondary splash-btn-grow"
                      disabled={busy}
                      onClick={handleQuickCreateCatalog}
                    >
                      <FolderPlus size={13} />
                      <span>+ 새 카탈로그 만들기</span>
                    </button>
                    <button
                      type="button"
                      className={`lab-btn splash-btn splash-btn-compact ${showCustomForm ? "active" : ""}`}
                      disabled={busy}
                      onClick={handleToggleCustomForm}
                      title="카탈로그 이름과 저장 위치를 직접 지정"
                    >
                      <SlidersHorizontal size={11} />
                      <span>이름·위치 직접 지정</span>
                    </button>
                  </div>

                  {showCustomForm && renderCustomForm()}
                </div>

                {availableRecents.length > 0 && (
                  <div className="splash-recent-list">
                    <div className="splash-recent-label">RECENT AVAILABLE</div>
                    {availableRecents.map((entry) => (
                      <button
                        key={entry.path}
                        type="button"
                        className="splash-recent-btn"
                        disabled={busy}
                        title={entry.path}
                        onClick={() => void onOpenRecentPath(entry.path)}
                      >
                        <span
                          className={`splash-recent-badge ${entry.is_package ? "is-pkg" : ""}`}
                        >
                          {entry.is_package ? "WCAT" : "DIR"}
                        </span>
                        <span className="splash-recent-name">{entry.name}</span>
                        <ChevronRight size={12} className="splash-recent-chevron" />
                      </button>
                    ))}
                  </div>
                )}

                <button
                  type="button"
                  className="splash-link-btn"
                  disabled={busy}
                  onClick={() => void onOpenLegacyFolder()}
                >
                  <Folder size={11} />
                  <span>레거시 폴더로 열기...</span>
                </button>
              </div>
            )}

            {/* PHASE 4: ABOUT WORKSTATION CARD */}
            {phase === "about" && (
              <div className="splash-about-panel">
                <div className="splash-about-card">
                  <div className="splash-about-row">
                    <span className="splash-about-key">VERSION</span>
                    <span className="splash-about-val">
                      <span>v0.2.0</span>
                      <span className="splash-about-sub">Tauri v2 · Rust + WebGL</span>
                    </span>
                  </div>
                  <div className="splash-about-row">
                    <span className="splash-about-key">CATALOG</span>
                    <span
                      className="splash-about-val splash-about-ellipsis"
                      title={
                        catalogInfo
                          ? `${catalogInfo.catalog_name} · ${catalogInfo.total_sheets} ROLLS`
                          : "NONE"
                      }
                    >
                      {catalogInfo
                        ? `${catalogInfo.catalog_name} · ${catalogInfo.total_sheets} ROLLS`
                        : "NONE"}
                    </span>
                  </div>
                  <div className="splash-about-row">
                    <span className="splash-about-key">STOCKS</span>
                    <span className="splash-about-val">{resolvedPresetCount} FILM PRESETS</span>
                  </div>
                  <div className="splash-about-row">
                    <span className="splash-about-key">WARMSCAN</span>
                    <span className="splash-about-val splash-about-receiver">
                      <span>{receiverHost}</span>
                      <span
                        className={`splash-about-badge ${receiverOnline ? "is-online" : "is-standby"}`}
                      >
                        <span className="splash-about-badge-dot" aria-hidden="true" />
                        {receiverOnline ? "ONLINE" : "STANDBY"}
                      </span>
                    </span>
                  </div>
                </div>

                <div className="splash-about-footer">
                  <span className="splash-about-copy">© WarmSheet Studio</span>
                  <button
                    type="button"
                    className="lab-btn splash-about-close-btn"
                    onClick={() => onClose?.()}
                  >
                    <span>CLOSE</span>
                    <kbd className="splash-about-kbd">ESC</kbd>
                  </button>
                </div>
              </div>
            )}

            {/* INLINE ERROR BANNER */}
            {phase !== "about" && errorMessage && (
              <div className="splash-error" role="alert">
                <AlertCircle size={12} className="splash-error-icon" />
                <span>{errorMessage}</span>
              </div>
            )}
          </div>
        </div>

        {/* BOTTOM 35MM SPROCKET RAIL */}
        <div className="splash-rail bottom">
          <span className="splash-rail-meta">
            {resolvedPresetCount} FILM PRESETS · WARMSCAN RECEIVER :47891
          </span>
          <span className={`splash-rail-status ${railStatusClass}`}>
            {railStatusText}
          </span>
        </div>
      </div>
    </div>
  );
};

export default SplashScreen;
