import { useEffect } from "react";
import { formatBytes, type PreviewResultInfo } from "../types";
import { AccessDeniedGuidance } from "./ErrorGuidance";

interface PreviewModalProps {
  title: string;
  unverified: boolean;
  loading: boolean;
  error: string | null;
  result: PreviewResultInfo | null;
  onClose: () => void;
  onSwitchToImage?: () => void;
  onOpenHelp?: () => void;
}

/**
 * Bounded in-memory preview (max 256 KiB from the read-only source; no temp
 * files). Carved and non-live previews are always labelled UNVERIFIED.
 */
export function PreviewModal({
  title,
  unverified,
  loading,
  error,
  result,
  onClose,
  onSwitchToImage,
  onOpenHelp,
}: PreviewModalProps) {
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [onClose]);
  const showUnverified = unverified || (result?.confidence.toLowerCase() ?? "") !== "live";
  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={`Preview ${title}`}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-card" onClick={(e) => e.stopPropagation()}>
        <div className="modal-head">
          <p className="panel-title" style={{ margin: 0 }}>
            Preview: <span className="mono">{title}</span>
          </p>
          <button type="button" autoFocus onClick={onClose}>
            Close
          </button>
        </div>
        <p className="row" style={{ marginTop: 0 }}>
          {showUnverified && <span className="pill pill-unverified">UNVERIFIED</span>}
          {result?.truncated && <span className="pill">FIRST 256 KiB ONLY</span>}
          {result && <span className="pill">{result.filesystem}</span>}
          {result && <span className="mono">{formatBytes(result.sizeBytes)}</span>}
        </p>
        {loading && <p className="loading">Loading preview…</p>}
        {!loading && error && <p className="error">Error: {error}</p>}
        {!loading && error && (
          <AccessDeniedGuidance
            error={error}
            onSwitchToImage={onSwitchToImage}
            onOpenHelp={onOpenHelp}
          />
        )}
        {!loading && !error && result && result.kind === "image" && (
          <img src={`data:${result.mime};base64,${result.dataBase64}`} alt={title} />
        )}
        {!loading && !error && result && result.kind === "text" && (
          <pre className="preview-text">{result.text ?? ""}</pre>
        )}
        {!loading && !error && result && result.kind !== "image" && result.kind !== "text" && (
          <p className="empty-state">
            No preview available for this file type ({result.kind} / {result.mime}). Recover or
            extract the file to view it. Size: {formatBytes(result.sizeBytes)}.
          </p>
        )}
      </div>
    </div>
  );
}
