import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  AppWindow,
  Check,
  ExternalLink,
  FolderOpen,
  Link2,
  Scissors,
  SlidersHorizontal,
  Trash2,
} from "lucide-react";
import type { ExternalEditorApp, FrameItem, MarkerKind } from "../types";

export interface FrameContextMenuProps {
  x: number;
  y: number;
  frame: FrameItem;
  hasManualSplit: boolean;
  editors: ExternalEditorApp[];
  onClose: () => void;
  onRevealInFinder: (path: string) => void;
  onOpenDefault: (path: string) => void;
  onOpenWithApp: (filePath: string, appPath: string) => void;
  onPickOtherApp: (filePath: string) => void;
  onSetMarker: (frameId: string, kind: MarkerKind) => void;
  onEditCutOverride: (frameId: string) => void;
  onToggleSplitHere: (frameId: string) => void;
  onRelinkFrame: (frameId: string) => void;
  onRemoveFrame: (frameId: string) => void;
}

const VIEWPORT_MARGIN = 8;
const SUBMENU_EST_WIDTH = 268;

export const FrameContextMenu: React.FC<FrameContextMenuProps> = ({
  x,
  y,
  frame,
  hasManualSplit,
  editors,
  onClose,
  onRevealInFinder,
  onOpenDefault,
  onOpenWithApp,
  onPickOtherApp,
  onSetMarker,
  onEditCutOverride,
  onToggleSplitHere,
  onRelinkFrame,
  onRemoveFrame,
}) => {
  const menuRef = useRef<HTMLDivElement | null>(null);
  const submenuRef = useRef<HTMLDivElement | null>(null);
  const closeTimerRef = useRef<number | null>(null);

  const [pos, setPos] = useState<{ left: number; top: number }>({ left: x, top: y });
  const [flipSubmenuLeft, setFlipSubmenuLeft] = useState(false);
  const [submenuOpen, setSubmenuOpen] = useState(false);
  const [submenuTopOffset, setSubmenuTopOffset] = useState(-4);

  const hasOriginal = Boolean(frame.source_abs_path && !frame.source_missing);
  const frameHeaderText = `#${frame.frame_number || frame.index + 1} · ${frame.original_filename}`;

  const clearSubmenuTimer = () => {
    if (closeTimerRef.current !== null) {
      window.clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
  };

  useEffect(() => {
    return () => clearSubmenuTimer();
  }, []);

  useLayoutEffect(() => {
    const el = menuRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const clampedLeft = Math.max(
      VIEWPORT_MARGIN,
      Math.min(x, vw - rect.width - VIEWPORT_MARGIN),
    );
    const clampedTop = Math.max(
      VIEWPORT_MARGIN,
      Math.min(y, vh - rect.height - VIEWPORT_MARGIN),
    );
    setPos({ left: clampedLeft, top: clampedTop });
    setFlipSubmenuLeft(clampedLeft + rect.width + SUBMENU_EST_WIDTH + VIEWPORT_MARGIN > vw);
  }, [x, y, frame.id]);

  useLayoutEffect(() => {
    if (!submenuOpen) {
      setSubmenuTopOffset(-4);
      return;
    }
    const subEl = submenuRef.current;
    const wrapEl = subEl?.parentElement;
    const menuEl = menuRef.current;
    if (!subEl || !wrapEl) return;
    const subRect = subEl.getBoundingClientRect();
    const wrapRect = wrapEl.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;

    if (menuEl) {
      const menuRect = menuEl.getBoundingClientRect();
      const overflowsRight =
        menuRect.right + subRect.width + VIEWPORT_MARGIN > vw;
      const fitsLeft =
        menuRect.left - subRect.width - VIEWPORT_MARGIN >= 0;
      const shouldFlipLeft =
        overflowsRight && (fitsLeft || menuRect.left > vw - menuRect.right);
      if (shouldFlipLeft !== flipSubmenuLeft) {
        setFlipSubmenuLeft(shouldFlipLeft);
      }
    }

    const defaultViewportTop = wrapRect.top - 4;
    const clampedViewportTop = Math.max(
      VIEWPORT_MARGIN,
      Math.min(defaultViewportTop, vh - subRect.height - VIEWPORT_MARGIN),
    );
    setSubmenuTopOffset(Math.round(clampedViewportTop - wrapRect.top));
  }, [submenuOpen, editors.length, flipSubmenuLeft]);

  useEffect(() => {
    const handleMouseDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    const handleResize = () => {
      onClose();
    };
    const handleScroll = (e: Event) => {
      if (menuRef.current && e.target instanceof Node && menuRef.current.contains(e.target)) {
        return;
      }
      onClose();
    };

    document.addEventListener("mousedown", handleMouseDown, true);
    window.addEventListener("keydown", handleKeyDown, true);
    window.addEventListener("resize", handleResize);
    window.addEventListener("scroll", handleScroll, true);

    return () => {
      document.removeEventListener("mousedown", handleMouseDown, true);
      window.removeEventListener("keydown", handleKeyDown, true);
      window.removeEventListener("resize", handleResize);
      window.removeEventListener("scroll", handleScroll, true);
    };
  }, [onClose]);

  const closeSubmenuNow = () => {
    clearSubmenuTimer();
    if (submenuOpen) setSubmenuOpen(false);
  };

  const handleOpenSubmenu = () => {
    if (!hasOriginal) return;
    clearSubmenuTimer();
    setSubmenuOpen(true);
  };

  const handleScheduleCloseSubmenu = () => {
    clearSubmenuTimer();
    closeTimerRef.current = window.setTimeout(() => {
      setSubmenuOpen(false);
      closeTimerRef.current = null;
    }, 110);
  };

  return (
    <div
      ref={menuRef}
      className="frame-context-menu"
      role="menu"
      aria-label={frameHeaderText}
      style={{ left: `${pos.left}px`, top: `${pos.top}px` }}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
      }}
      onClick={(e) => e.stopPropagation()}
    >
      {/* 1. Mini Header */}
      <div className="ctx-header" title={frameHeaderText}>
        {frameHeaderText}
      </div>

      {/* 2. Reveal in Finder */}
      <button
        type="button"
        role="menuitem"
        className="ctx-item"
        disabled={!hasOriginal}
        onMouseEnter={closeSubmenuNow}
        onClick={() => {
          if (!hasOriginal || !frame.source_abs_path) return;
          onClose();
          onRevealInFinder(frame.source_abs_path);
        }}
      >
        <span className="ctx-item-left">
          <span className="ctx-check-slot">
            <FolderOpen size={11} />
          </span>
          <span className="ctx-item-label">원본 파일 Finder에서 보기</span>
        </span>
        <span className="ctx-item-right">
          {hasOriginal ? (
            <span className="ctx-item-hint">Reveal in Finder</span>
          ) : (
            <span className="ctx-item-hint is-missing">원본 누락</span>
          )}
        </span>
      </button>

      {/* 3. Open Default */}
      <button
        type="button"
        role="menuitem"
        className="ctx-item"
        disabled={!hasOriginal}
        onMouseEnter={closeSubmenuNow}
        onClick={() => {
          if (!hasOriginal || !frame.source_abs_path) return;
          onClose();
          onOpenDefault(frame.source_abs_path);
        }}
      >
        <span className="ctx-item-left">
          <span className="ctx-check-slot">
            <ExternalLink size={11} />
          </span>
          <span className="ctx-item-label">기본 앱으로 열기</span>
        </span>
        <span className="ctx-item-right">
          <span className="ctx-item-hint">Open</span>
        </span>
      </button>

      {/* 4. Open With Submenu */}
      <div
        className="ctx-submenu-wrap"
        onMouseEnter={handleOpenSubmenu}
        onMouseLeave={handleScheduleCloseSubmenu}
      >
        <button
          type="button"
          role="menuitem"
          aria-haspopup="menu"
          aria-expanded={hasOriginal && submenuOpen}
          className={`ctx-item ${hasOriginal && submenuOpen ? "is-open" : ""}`}
          disabled={!hasOriginal}
          onClick={() => {
            if (!hasOriginal) return;
            clearSubmenuTimer();
            setSubmenuOpen((prev) => !prev);
          }}
        >
          <span className="ctx-item-left">
            <span className="ctx-check-slot">
              <AppWindow size={11} />
            </span>
            <span className="ctx-item-label">연결 프로그램</span>
          </span>
          <span className="ctx-item-right">
            <span className="ctx-item-hint">Open With ▸</span>
          </span>
        </button>

        {hasOriginal && submenuOpen && (
          <div
            ref={submenuRef}
            role="menu"
            className={`ctx-submenu ${flipSubmenuLeft ? "flip-left" : ""}`}
            style={{ top: `${submenuTopOffset}px` }}
            onMouseEnter={handleOpenSubmenu}
            onMouseLeave={handleScheduleCloseSubmenu}
          >
            {editors.length > 0 ? (
              editors.map((editor) => (
                <button
                  key={editor.path}
                  type="button"
                  role="menuitem"
                  className="ctx-item"
                  title={editor.path}
                  onClick={() => {
                    if (!frame.source_abs_path) return;
                    onClose();
                    onOpenWithApp(frame.source_abs_path, editor.path);
                  }}
                >
                  <span className="ctx-item-left">
                    <span className="ctx-item-label">{editor.name}</span>
                  </span>
                  {editor.is_custom && (
                    <span className="ctx-item-right">
                      <span className="ctx-item-hint is-custom">CUSTOM</span>
                    </span>
                  )}
                </button>
              ))
            ) : (
              <div className="ctx-empty-item">설치된 편집 앱 없음</div>
            )}

            <div className="ctx-divider" />

            <button
              type="button"
              role="menuitem"
              className="ctx-item"
              onClick={() => {
                if (!frame.source_abs_path) return;
                onClose();
                onPickOtherApp(frame.source_abs_path);
              }}
            >
              <span className="ctx-item-left">
                <span className="ctx-item-label">다른 앱 선택...</span>
              </span>
            </button>
          </div>
        )}
      </div>

      {/* 5. Divider */}
      <div className="ctx-divider" />

      {/* 6. PICK */}
      <button
        type="button"
        role="menuitemcheckbox"
        aria-checked={frame.marker.kind === "pick"}
        className={`ctx-item ${frame.marker.kind === "pick" ? "is-checked" : ""}`}
        onMouseEnter={closeSubmenuNow}
        onClick={() => {
          onClose();
          onSetMarker(frame.id, "pick");
        }}
      >
        <span className="ctx-item-left">
          <span className="ctx-check-slot">
            {frame.marker.kind === "pick" ? <Check size={12} /> : null}
          </span>
          <span className="ctx-item-label">PICK</span>
        </span>
        <span className="ctx-item-right">
          <span className="ctx-item-hint">P</span>
        </span>
      </button>

      {/* 7. REJECT */}
      <button
        type="button"
        role="menuitemcheckbox"
        aria-checked={frame.marker.kind === "reject"}
        className={`ctx-item ${frame.marker.kind === "reject" ? "is-checked" : ""}`}
        onMouseEnter={closeSubmenuNow}
        onClick={() => {
          onClose();
          onSetMarker(frame.id, "reject");
        }}
      >
        <span className="ctx-item-left">
          <span className="ctx-check-slot">
            {frame.marker.kind === "reject" ? <Check size={12} /> : null}
          </span>
          <span className="ctx-item-label">REJECT</span>
        </span>
        <span className="ctx-item-right">
          <span className="ctx-item-hint">X</span>
        </span>
      </button>

      {/* 8. Clear Marking */}
      <button
        type="button"
        role="menuitemcheckbox"
        aria-checked={frame.marker.kind === "none"}
        className={`ctx-item ${frame.marker.kind === "none" ? "is-checked" : ""}`}
        onMouseEnter={closeSubmenuNow}
        onClick={() => {
          onClose();
          onSetMarker(frame.id, "none");
        }}
      >
        <span className="ctx-item-left">
          <span className="ctx-check-slot">
            {frame.marker.kind === "none" ? <Check size={12} /> : null}
          </span>
          <span className="ctx-item-label">마킹 해제</span>
        </span>
      </button>

      {/* 9. Edit Cut Override */}
      <button
        type="button"
        role="menuitem"
        className="ctx-item"
        onMouseEnter={closeSubmenuNow}
        onClick={() => {
          onClose();
          onEditCutOverride(frame.id);
        }}
      >
        <span className="ctx-item-left">
          <span className="ctx-check-slot">
            <SlidersHorizontal size={11} />
          </span>
          <span className="ctx-item-label">컷 정보 편집 (Cut Override)</span>
        </span>
      </button>

      {/* 10. Toggle Split Here */}
      <button
        type="button"
        role="menuitem"
        className="ctx-item"
        onMouseEnter={closeSubmenuNow}
        onClick={() => {
          onClose();
          onToggleSplitHere(frame.id);
        }}
      >
        <span className="ctx-item-left">
          <span className="ctx-check-slot">
            <Scissors size={11} />
          </span>
          <span className="ctx-item-label">
            {hasManualSplit ? "이 컷 앞 분할선 제거" : "이 컷 앞에 분할선 추가"}
          </span>
        </span>
        <span className="ctx-item-right">
          <span className="ctx-item-hint">Split Here</span>
        </span>
      </button>

      {/* 11. Divider */}
      <div className="ctx-divider" />

      {/* 12. Relink Frame */}
      <button
        type="button"
        role="menuitem"
        className="ctx-item"
        onMouseEnter={closeSubmenuNow}
        onClick={() => {
          onClose();
          onRelinkFrame(frame.id);
        }}
      >
        <span className="ctx-item-left">
          <span className="ctx-check-slot">
            <Link2 size={11} />
          </span>
          <span className="ctx-item-label">원본 파일 다시 연결 (Relink)...</span>
        </span>
      </button>

      {/* 13. Remove Frame */}
      <button
        type="button"
        role="menuitem"
        className="ctx-item is-danger"
        onMouseEnter={closeSubmenuNow}
        onClick={() => {
          onClose();
          onRemoveFrame(frame.id);
        }}
      >
        <span className="ctx-item-left">
          <span className="ctx-check-slot">
            <Trash2 size={11} />
          </span>
          <span className="ctx-item-label">이 컷 제거 (Remove)</span>
        </span>
      </button>
    </div>
  );
};
