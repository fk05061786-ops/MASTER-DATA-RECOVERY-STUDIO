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
import { formatBytes, selectionFields, type ScanResultInfo } from "../types";

interface ScanProps {
  sourceProps: SourceControls;
  devicesState: DevicesState;
  onOpenHelp?: () => void;
  onScanComplete: (
    selection: { kind: SourceControls["kind"]; deviceId: string; imagePath: string },
    result: ScanResultInfo,
  ) => void;
}

export function Scan({ sourceProps, devicesState, onOpenHelp, onScanComplete }: ScanProps) {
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

  const ready = sourceReady(sourceProps.kind, sourceProps.deviceId, sourceProps.imagePath);

  async function runScan() {
    const operationId = begin();
    setRunning(true);
    setError(null);
    try {
      const res = await invoke<ScanResultInfo>("scan", {
        request: { ...selectionFields(sourceProps), operationId },
      });
      onScanComplete(
        {
          kind: sourceProps.kind,
          deviceId: sourceProps.deviceId,
          imagePath: sourceProps.imagePath,
        },
        res,
      );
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
        <h1>Scan</h1>
        <p className="empty-state">Not connected to the engine (run in the desktop app to scan).</p>
      </section>
    );
  }

  const pct =
    progress && progress.total > 0
      ? Math.min(100, Math.floor((progress.done / progress.total) * 100))
      : null;

  return (
    <section>
      <h1>Scan</h1>
      <p className="section-intro">
        Read-only scan of a device or disk image: the source is opened read-only and nothing
        is written. FAT32, exFAT and NTFS volumes are detected automatically; when the scan
        finishes you are taken to Results.
      </p>

      <div className="panel">
        <p className="panel-title">Selected source</p>
        <div className="source-summary">
          <span className="mono">{describeSource(sourceProps.kind, sourceProps.deviceId, sourceProps.imagePath)}</span>
          <span className="badge">READ-ONLY PROTECTED</span>
          {!ready && <span className="warn-note">Pick a device or enter an image path to enable scanning.</span>}
        </div>
        <div className="mt">
          <SourcePicker
            idPrefix="scan"
            {...sourceProps}
            devices={devices}
            devicesLoading={devicesLoading}
            devicesError={devicesError}
            onRefreshDevices={() => void refreshDevices()}
          />
        </div>
        <div className="row">
          <button type="button" className="primary cta" onClick={() => void runScan()} disabled={running || !ready}>
            {running ? "Scanning…" : "Start scan"}
          </button>
          {running && (
            <button type="button" className="danger" onClick={() => void cancel()}>
              Cancel scan
            </button>
          )}
        </div>
      </div>

      {running && (
        <div className="panel" aria-live="polite">
          <p className="panel-title">Scan in progress</p>
          {progress ? (
            <>
              <div className="progress-track" aria-hidden="true">
                <div className="progress-fill" style={{ width: pct !== null ? `${pct}%` : "100%" }} />
              </div>
              <div className="progress-stats">
                <span className="stat">
                  <span className="stat-label">Stage</span>
                  <span className="stat-value">{progress.stage}</span>
                </span>
                <span className="stat">
                  <span className="stat-label">Processed</span>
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
                    <span className="stat-value mono">{formatBytes(progress.badBytes)}</span>
                  </span>
                )}
              </div>
            </>
          ) : (
            <p className="loading">Waiting for engine progress…</p>
          )}
          <p className="warn-note mt">On completion you will be taken to Results automatically.</p>
        </div>
      )}
      {error && <p className="error">Error: {error}</p>}
      <AccessDeniedGuidance
        error={error}
        onSwitchToImage={() => sourceProps.onKindChange("image")}
        onOpenHelp={onOpenHelp}
      />
    </section>
  );
}
