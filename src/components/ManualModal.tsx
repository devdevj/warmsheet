import React, { useEffect, useRef } from "react";
import { BookOpen, X } from "lucide-react";

export interface ManualModalProps {
  open: boolean;
  onClose: () => void;
}

export const ManualModal: React.FC<ManualModalProps> = ({ open, onClose }) => {
  const iframeRef = useRef<HTMLIFrameElement | null>(null);

  useEffect(() => {
    if (!open) return;
    iframeRef.current?.contentWindow?.focus();
    const onMessage = (event: MessageEvent) => {
      if (
        event.data &&
        typeof event.data === "object" &&
        (event.data as { type?: unknown }).type === "warmsheet-manual-close"
      ) {
        onClose();
      }
    };
    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, [open, onClose]);

  if (!open) return null;

  return (
    <div
      className="manual-modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="WarmSheet User Manual"
      onClick={onClose}
    >
      <div
        className="manual-modal-window"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="manual-modal-header">
          <div className="manual-modal-title">
            <BookOpen size={13} className="manual-modal-icon" />
            <span>WARMSHEET MANUAL</span>
            <span className="manual-modal-tag">OFFLINE GUIDE · v0.2.3</span>
          </div>
          <button
            type="button"
            className="lab-btn manual-modal-close-btn"
            onClick={onClose}
            title="Close Manual (ESC)"
          >
            <span>CLOSE</span>
            <kbd className="manual-modal-kbd">ESC</kbd>
            <X size={12} />
          </button>
        </div>
        <div className="manual-modal-body">
          <iframe
            ref={iframeRef}
            className="manual-modal-iframe"
            src="/manual.html"
            title="WarmSheet User Manual"
            onLoad={() => {
              iframeRef.current?.contentWindow?.focus();
            }}
          />
        </div>
      </div>
    </div>
  );
};

export default ManualModal;
