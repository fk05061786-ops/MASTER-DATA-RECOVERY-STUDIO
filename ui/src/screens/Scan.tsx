import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { SourcePicker, sourceReady, type SourceControls } from "../components/SourcePicker";
import { errorText, useDevices } from "../hooks/useDevices";
import { useOperation } from "../hooks/useOperation";
import { selectionFields, type ScanResultInfo } from "../types";

interface ScanProps {
  sourceProps: SourceControls;
  onScanComplete: (
    selection: { kind: SourceControls["kind"]; deviceId: string; imagePath: string },
    result: ScanResultInfo,
  ) => void;
}

export function Scan({ sourceProps, onScanComplete }: ScanProps) {
  const { devices, isTauri } = useDevices();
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
      <p>
        Read-only scan of a device or disk image: the source is opened read-only and nothing
        is written. When the scan finishes you are taken to Results.
      </p>
      <SourcePicker idPrefix="scan" {...sourceProps} devices={devices} />
      <button type="button" onClick={() => void runScan()} disabled={running || !ready}>
        {running ? "Scanning…" : "Start scan"}
      </button>{" "}
      {running && (
        <button type="button" onClick={() => void cancel()}>
          Cancel
        </button>
      )}
      {running && progress && (
        <div>
          <p>
            {progress.stage}: {progress.done}
            {progress.total > 0 ? ` / ${progress.total}` : ""}
            {pct !== null ? ` (${pct}%)` : ""}
            {progress.badBytes > 0 ? ` — bad bytes: ${progress.badBytes}` : ""}
          </p>
          {pct !== null && (
            <div className="progress-track" aria-hidden="true">
              <div className="progress-fill" style={{ width: `${pct}%` }} />
            </div>
          )}
        </div>
      )}
      {error && <p className="error">Error: {error}</p>}
    </section>
  );
}
