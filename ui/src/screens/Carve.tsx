import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  SourcePicker,
  describeSource,
  sourceReady,
  type SourceControls,
} from "../components/SourcePicker";
import { AccessDeniedGuidance } from "../components/ErrorGuidance";
import { PreviewModal } from "../components/PreviewModal";
import { errorText, type DevicesState } from "../hooks/useDevices";
import { useOperation } from "../hooks/useOperation";
import { carveExtension, joinPath } from "../lib/paths";
import { loadPrefs } from "../lib/prefs";
import {
  formatBytes,
  selectionFields,
  type CarveHitInfo,
  type CarveResultInfo,
  type PreviewResultInfo,
  type ExtractCarveResultInfo,
} from "../types";

interface CarveProps {
  sourceProps: SourceControls;
  devicesState: DevicesState;
  onOpenHelp?: () => void;
}

const KINDS = ["png", "jpeg", "pdf"] as const;
type CarveKindFilter = (typeof KINDS)[number];

export function Carve({ sourceProps, devicesState, onOpenHelp }: CarveProps) {
  const {
    devices,
    loading: devicesLoading,
    error: devicesError,
    isTauri,
    refresh: refreshDevices,
  } = devicesState;
  const { progress, begin, end, cancel } = useOperation(isTauri);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<CarveResultInfo | null>(null);
  const [kindFilter, setKindFilter] = useState<Record<CarveKindFilter, boolean>>({
    png: true,
    jpeg: true,
    pdf: true,
  });
  const [destFolder, setDestFolder] = useState(() => loadPrefs().defaultDestFolder);
  const [selectedHit, setSelectedHit] = useState<CarveHitInfo | null>(null);
  const [extractOutput, setExtractOutput] = useState("");
  const [extracting, setExtracting] = useState(false);
  const [extractError, setExtractError] = useState<string | null>(null);
  const [extractResult, setExtractResult] = useState<ExtractCarveResultInfo | null>(null);
  const [previewTitle, setPreviewTitle] = useState<string | null>(null);
  const [previewResult, setPreviewResult] = useState<PreviewResultInfo | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);

  const ready = sourceReady(sourceProps.kind, sourceProps.deviceId, sourceProps.imagePath);

  function outputFor(hit: CarveHitInfo, folder: string): string {
    const name = `carved-${hit.offset}.${carveExtension(hit.kind)}`;
    return folder.trim() ? joinPath(folder, name) : name;
  }

  function selectHit(hit: CarveHitInfo) {
    setSelectedHit(hit);
    setExtractOutput(outputFor(hit, destFolder));
  }

  function changeDestFolder(folder: string) {
    setDestFolder(folder);
    if (selectedHit) setExtractOutput(outputFor(selectedHit, folder));
  }

  async function runCarve() {
    const operationId = begin();
    setRunning(true);
    setError(null);
    setResult(null);
    setSelectedHit(null);
    setExtractOutput("");
    setExtractError(null);
    setExtractResult(null);
    try {
      const res = await invoke<CarveResultInfo>("carve", {
        request: { ...selectionFields(sourceProps), operationId },
      });
      setResult(res);
    } catch (e) {
      setError(errorText(e));
    } finally {
      end(operationId);
      setRunning(false);
    }
  }

  async function runExtract() {
    if (!selectedHit) return;
    const operationId = begin();
    setExtracting(true);
    setExtractError(null);
    setExtractResult(null);
    try {
      const res = await invoke<ExtractCarveResultInfo>("extract_carve", {
        request: {
          ...selectionFields(sourceProps),
          offset: selectedHit.offset,
          outputPath: extractOutput.trim(),
          operationId,
        },
      });
      setExtractResult(res);
    } catch (e) {
      setExtractError(errorText(e));
    } finally {
      end(operationId);
      setExtracting(false);
    }
  }

  async function runPreviewHit() {
    if (!selectedHit) return;
    setPreviewTitle(`${selectedHit.kind} @ ${selectedHit.offset}`);
    setPreviewResult(null);
    setPreviewError(null);
    setPreviewLoading(true);
    try {
      const res = await invoke<PreviewResultInfo>("preview_bytes", {
        request: {
          ...selectionFields(sourceProps),
          offset: selectedHit.offset,
          size: selectedHit.size,
        },
      });
      setPreviewResult(res);
    } catch (e) {
      setPreviewError(errorText(e));
    } finally {
      setPreviewLoading(false);
    }
  }

  if (!isTauri) {
    return (
      <section>
        <h1>Carve</h1>
        <p className="empty-state">
          Not connected to the engine (run in the desktop app to carve).
        </p>
      </section>
    );
  }

  const visibleHits = result
    ? result.hits.filter(
        (h) =>
          (h.kind === "png" && kindFilter.png) ||
          (h.kind === "jpeg" && kindFilter.jpeg) ||
          (h.kind === "pdf" && kindFilter.pdf),
      )
    : [];
  const carvePct =
    progress && progress.total > 0
      ? Math.min(100, Math.floor((progress.done / progress.total) * 100))
      : null;

  return (
    <section>
      <h1>Carve</h1>
      <p className="section-intro">
        Read-only deep scan for PNG/JPEG/PDF signatures across the whole source. Nothing is
        written by this listing step. Carved files are <strong>unverified signature hits</strong> —
        false positives, fragments and embedded thumbnails are possible.
      </p>

      <div className="split">
        <div className="panel">
          <p className="panel-title">Configuration</p>
          <div className="source-summary">
            <span className="mono" style={{ color: "var(--muted)" }}>
              {describeSource(sourceProps.kind, sourceProps.deviceId, sourceProps.imagePath)}
            </span>
            <span className="badge">READ-ONLY PROTECTED</span>
          </div>
          <div className="mt">
            <SourcePicker
              idPrefix="carve"
              {...sourceProps}
              devices={devices}
              devicesLoading={devicesLoading}
              devicesError={devicesError}
              onRefreshDevices={() => void refreshDevices()}
            />
          </div>
          <span className="field-label">Signature display filter</span>
          <p className="row" style={{ margin: 0 }}>
            {KINDS.map((k) => (
              <label key={k}>
                <input
                  type="checkbox"
                  checked={kindFilter[k]}
                  onChange={(e) => setKindFilter((f) => ({ ...f, [k]: e.target.checked }))}
                />{" "}
                {k.toUpperCase()}
              </label>
            ))}
          </p>
          <p className="warn-note" style={{ marginTop: 4 }}>
            Display filter only — the backend scans for all three signatures.
          </p>
          <p className="row mt">
            <button
              type="button"
              className="primary cta"
              onClick={() => void runCarve()}
              disabled={running || extracting || !ready}
            >
              {running ? "Carving…" : "Start deep scan"}
            </button>
            {(running || extracting) && (
              <button type="button" className="danger" onClick={() => void cancel()}>
                Cancel
              </button>
            )}
          </p>
          {(running || extracting) && progress && (
            <div className="mt" aria-live="polite">
              <div className="progress-track">
                <div
                  className="progress-fill"
                  style={{ width: carvePct !== null ? `${carvePct}%` : "100%" }}
                />
              </div>
              <p className="mono" style={{ color: "var(--muted)" }}>
                {progress.stage}: {formatBytes(progress.done)}
                {progress.total > 0 ? ` / ${formatBytes(progress.total)}` : ""} scanned
                {carvePct !== null ? ` (${carvePct}%)` : ""}
              </p>
            </div>
          )}
          {error && <p className="error">Error: {error}</p>}
          <AccessDeniedGuidance
            error={error}
            onSwitchToImage={() => sourceProps.onKindChange("image")}
            onOpenHelp={onOpenHelp}
          />

          <h3>Extract selected hit</h3>
          <p>
            Selected:{" "}
            {selectedHit ? (
              <>
                <span className="mono">
                  {selectedHit.kind} @ {selectedHit.offset}
                </span>{" "}
                <span className="pill pill-unverified">UNVERIFIED</span>
              </>
            ) : (
              "(click a row on the right)"
            )}
            . Output must be a new file, not on the source.
          </p>
          <span className="field-label">Destination folder</span>
          <input
            type="text"
            className="mono"
            value={destFolder}
            onChange={(e) => changeDestFolder(e.target.value)}
            placeholder="Destination folder"
            size={52}
          />
          {loadPrefs().defaultDestFolder &&
            destFolder !== loadPrefs().defaultDestFolder && (
              <div className="row mt">
                <button
                  type="button"
                  onClick={() => changeDestFolder(loadPrefs().defaultDestFolder)}
                >
                  Use default destination folder
                </button>
              </div>
            )}
          <p className="mt" style={{ color: "var(--muted)", marginBottom: 0 }}>
            Folder must exist; output is a new file; the backend checks free space first.
          </p>
          <span className="field-label">Output file</span>
          <input
            type="text"
            className="mono"
            value={extractOutput}
            onChange={(e) => setExtractOutput(e.target.value)}
            placeholder="Output file path (new file)"
            size={52}
          />
          <p className="row mt">
            <button
              type="button"
              className="primary"
              onClick={() => void runExtract()}
              disabled={extracting || running || !selectedHit || !extractOutput.trim()}
            >
              {extracting ? "Extracting…" : "Extract hit"}
            </button>
            <button
              type="button"
              disabled={running || extracting || !selectedHit}
              onClick={() => void runPreviewHit()}
            >
              Preview hit
            </button>
          </p>
          {extractError && <p className="error">Error: {extractError}</p>}
          <AccessDeniedGuidance
            error={extractError}
            onSwitchToImage={() => sourceProps.onKindChange("image")}
            onOpenHelp={onOpenHelp}
          />
          {extractResult && (
            <p>
              Wrote <span className="mono">{formatBytes(extractResult.bytesWritten)}</span> (
              {extractResult.kind} at offset <span className="mono">{extractResult.offset}</span>) to{" "}
              <span className="mono">{extractResult.outputName}</span>{" "}
              <span className="pill pill-unverified">UNVERIFIED</span>
            </p>
          )}
        </div>

        <div className="panel">
          <p className="panel-title">Carved hits</p>
          {!result ? (
            <p className="empty-state">
              No deep scan yet. Signature hits (offset, size, kind) will be listed here.
            </p>
          ) : (
            <>
              <p>
                <span className="mono">{visibleHits.length}</span> of{" "}
                <span className="mono">{result.hits.length}</span> carved hits shown{" "}
                <span className="pill pill-unverified">UNVERIFIED SIGNATURE HITS</span>
              </p>
              {visibleHits.length === 0 ? (
                <p className="empty-state">No signature hits found (check the filters)</p>
              ) : (
                <div className="table-wrap">
                  <table className="device-table">
                    <thead>
                      <tr>
                        <th>Offset</th>
                        <th>Size</th>
                        <th>Kind</th>
                        <th>Status</th>
                      </tr>
                    </thead>
                    <tbody>
                      {visibleHits.map((h) => (
                        <tr
                          key={h.offset}
                          className={
                            selectedHit?.offset === h.offset ? "clickable row-selected" : "clickable"
                          }
                          onClick={() => selectHit(h)}
                        >
                          <td className="mono">{h.offset}</td>
                          <td className="mono">{formatBytes(h.size)}</td>
                          <td>{h.kind.toUpperCase()}</td>
                          <td>
                            <span className="pill pill-unverified">UNVERIFIED</span>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
              <p className="warn-note mt">
                Carved hits are signature-based and UNVERIFIED — verify contents yourself before
                trusting an extraction. Extracted output is always written as a new file.
              </p>
            </>
          )}
        </div>
      </div>
      {previewTitle && (
        <PreviewModal
          title={previewTitle}
          unverified={true}
          loading={previewLoading}
          error={previewError}
          result={previewResult}
          onClose={() => setPreviewTitle(null)}
          onSwitchToImage={() => sourceProps.onKindChange("image")}
          onOpenHelp={onOpenHelp}
        />
      )}
    </section>
  );
}
