import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  SourcePicker,
  describeSource,
  sourceReady,
  type SourceControls,
} from "../components/SourcePicker";
import { AccessDeniedGuidance } from "../components/ErrorGuidance";
import { errorText, type DevicesState } from "../hooks/useDevices";
import { useOperation } from "../hooks/useOperation";
import { formatBytes, selectionFields, type ImageResultInfo } from "../types";

interface ImageProps {
  sourceProps: SourceControls;
  devicesState: DevicesState;
  onOpenHelp?: () => void;
}

export function Image({ sourceProps, devicesState, onOpenHelp }: ImageProps) {
  const {
    devices,
    loading: devicesLoading,
    error: devicesError,
    isTauri,
    refresh: refreshDevices,
  } = devicesState;
  const { progress, begin, end, cancel } = useOperation(isTauri);
  const [outputPath, setOutputPath] = useState("");
  const [mapPath, setMapPath] = useState("");
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<ImageResultInfo | null>(null);

  const ready = sourceReady(sourceProps.kind, sourceProps.deviceId, sourceProps.imagePath);

  async function runImage() {
    const operationId = begin();
    setRunning(true);
    setError(null);
    setResult(null);
    try {
      const res = await invoke<ImageResultInfo>("create_image", {
        request: {
          ...selectionFields(sourceProps),
          outputPath: outputPath.trim(),
          mapPath: mapPath.trim() || null,
          operationId,
        },
      });
      setResult(res);
    } catch (e) {
      setError(errorText(e));
    } finally {
      end(operationId);
      setRunning(false);
    }
  }

  if (!isTauri) {
    return (
      <section>
        <h1>Image</h1>
        <p className="empty-state">
          Not connected to the engine (run in the desktop app to image).
        </p>
      </section>
    );
  }

  const pct =
    progress && progress.total > 0
      ? Math.min(100, Math.floor((progress.done / progress.total) * 100))
      : null;

  return (
    <section>
      <h1>Image</h1>
      <p className="section-intro">
        Read-only raw image: the source is opened read-only; output is a new file (or an
        existing image+map pair to resume). Unreadable sectors are zero-filled and recorded
        in the map.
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
              idPrefix="image"
              {...sourceProps}
              devices={devices}
              devicesLoading={devicesLoading}
              devicesError={devicesError}
              onRefreshDevices={() => void refreshDevices()}
            />
          </div>
          <span className="field-label">Output image (.img)</span>
          <input
            type="text"
            className="mono"
            value={outputPath}
            onChange={(e) => setOutputPath(e.target.value)}
            placeholder="New file, not on the source"
            size={52}
          />
          <span className="field-label">Bad-sector map (.map, optional)</span>
          <input
            type="text"
            className="mono"
            value={mapPath}
            onChange={(e) => setMapPath(e.target.value)}
            placeholder="Blank = output + .map"
            size={52}
          />
          <p className="row mt">
            <button
              type="button"
              className="primary cta"
              onClick={() => void runImage()}
              disabled={running || !ready || !outputPath.trim()}
            >
              {running ? "Imaging…" : "Start imaging"}
            </button>
            {running && (
              <button type="button" className="danger" onClick={() => void cancel()}>
                Cancel
              </button>
            )}
          </p>
          <p className="warn-note">
            To resume, point at the existing image+map pair — cancelling keeps the map so the
            run can continue. An existing image without its map (or vice versa) is refused.
          </p>
        </div>

        <div className="panel">
          <p className="panel-title">Progress &amp; result</p>
          {running && progress && (
            <div aria-live="polite">
              <div className="progress-track">
                <div className="progress-fill" style={{ width: pct !== null ? `${pct}%` : "100%" }} />
              </div>
              <div className="progress-stats">
                <span className="stat">
                  <span className="stat-label">Stage</span>
                  <span className="stat-value">{progress.stage}</span>
                </span>
                <span className="stat">
                  <span className="stat-label">Copied</span>
                  <span className="stat-value mono">
                    {formatBytes(progress.done)}
                    {progress.total > 0 ? ` / ${formatBytes(progress.total)}` : ""}
                  </span>
                </span>
                {pct !== null && (
                  <span className="stat">
                    <span className="stat-label">Progress</span>
                    <span className="stat-value mono">{pct}%</span>
                  </span>
                )}
                {progress.badBytes > 0 && (
                  <span className="stat">
                    <span className="stat-label">Bad bytes</span>
                    <span className="stat-value mono" style={{ color: "var(--amber)" }}>
                      {formatBytes(progress.badBytes)}
                    </span>
                  </span>
                )}
              </div>
            </div>
          )}
          {running && !progress && <p className="loading">Waiting for engine progress…</p>}
          {error && <p className="error">Error: {error}</p>}
          <AccessDeniedGuidance
            error={error}
            onSwitchToImage={() => sourceProps.onKindChange("image")}
            onOpenHelp={onOpenHelp}
          />
          {!running && !error && !result && (
            <p className="empty-state">
              No imaging run yet. Configure the source and output, then start imaging — bad
              sectors, verdict and resume state will appear here.
            </p>
          )}
          {result && (
            <>
              <p className="row">
                <span className={result.verdict === "COMPLETE" ? "pill pill-verified" : "pill pill-deleted"}>
                  {result.verdict}
                </span>
                {result.badBytes > 0 && (
                  <span className="pill pill-deleted">BAD {formatBytes(result.badBytes)}</span>
                )}
                {result.resumedFrom > 0 && (
                  <span className="pill">RESUMED FROM {formatBytes(result.resumedFrom)}</span>
                )}
              </p>
              <div className="progress-stats">
                <span className="stat">
                  <span className="stat-label">Total</span>
                  <span className="stat-value mono">{formatBytes(result.totalBytes)}</span>
                </span>
                <span className="stat">
                  <span className="stat-label">Good</span>
                  <span className="stat-value mono">{formatBytes(result.goodBytes)}</span>
                </span>
                <span className="stat">
                  <span className="stat-label">Bad</span>
                  <span className="stat-value mono">{formatBytes(result.badBytes)}</span>
                </span>
              </div>
              <p className="mono" style={{ color: "var(--muted)" }}>
                {result.outputName} · map {result.mapName}
              </p>
              {result.badRanges.length > 0 && (
                <div className="table-wrap mt">
                  <table className="device-table">
                    <thead>
                      <tr>
                        <th>Bad offset</th>
                        <th>Length</th>
                      </tr>
                    </thead>
                    <tbody>
                      {result.badRanges.map((r) => (
                        <tr key={r.offset}>
                          <td className="mono">{r.offset}</td>
                          <td className="mono">{formatBytes(r.length)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
              <p className="warn-note mt">
                Bad sectors are zero-filled in the image — those bytes are NOT recovered data.
              </p>
            </>
          )}
        </div>
      </div>
    </section>
  );
}
