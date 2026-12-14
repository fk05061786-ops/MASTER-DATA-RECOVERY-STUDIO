import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { SourcePicker, sourceReady, type SourceControls } from "../components/SourcePicker";
import { errorText, useDevices } from "../hooks/useDevices";
import { useOperation } from "../hooks/useOperation";
import { formatBytes, selectionFields, type ImageResultInfo } from "../types";

interface ImageProps {
  sourceProps: SourceControls;
}

export function Image({ sourceProps }: ImageProps) {
  const { devices, isTauri } = useDevices();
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
      <p>
        Read-only raw image: the source is opened read-only; output is a new file (or an
        existing image+map pair to resume). Unreadable sectors are zero-filled and recorded in
        the map.
      </p>
      <SourcePicker idPrefix="image" {...sourceProps} devices={devices} />
      <p>
        <input
          type="text"
          value={outputPath}
          onChange={(e) => setOutputPath(e.target.value)}
          placeholder="Output image path (.img, new file, not on the source)"
          size={52}
        />
      </p>
      <p>
        <input
          type="text"
          value={mapPath}
          onChange={(e) => setMapPath(e.target.value)}
          placeholder="Map path (blank = output + .map)"
          size={52}
        />
      </p>
      <button
        type="button"
        onClick={() => void runImage()}
        disabled={running || !ready || !outputPath.trim()}
      >
        {running ? "Imaging…" : "Start imaging"}
      </button>{" "}
      {running && (
        <button type="button" onClick={() => void cancel()}>
          Cancel
        </button>
      )}
      {running && progress && (
        <div>
          <p>
            {progress.stage}: {formatBytes(progress.done)}
            {progress.total > 0 ? ` / ${formatBytes(progress.total)}` : ""}
            {pct !== null ? ` (${pct}%)` : ""}
            {progress.badBytes > 0 ? ` — bad bytes: ${formatBytes(progress.badBytes)}` : ""}
          </p>
          {pct !== null && (
            <div className="progress-track" aria-hidden="true">
              <div className="progress-fill" style={{ width: `${pct}%` }} />
            </div>
          )}
        </div>
      )}
      {error && <p className="error">Error: {error}</p>}
      {result && (
        <>
          <p>
            Verdict: {result.verdict} — total {formatBytes(result.totalBytes)}, good{" "}
            {formatBytes(result.goodBytes)}, bad {formatBytes(result.badBytes)}
            {result.resumedFrom > 0 ? `, resumed from ${formatBytes(result.resumedFrom)}` : ""}
          </p>
          <p>
            Output: {result.outputName}, map: {result.mapName}
          </p>
          {result.badRanges.length > 0 && (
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
                    <td>{r.offset}</td>
                    <td>{formatBytes(r.length)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <p className="warn-note">
            Bad sectors are zero-filled in the image — those bytes are NOT recovered data.
          </p>
        </>
      )}
    </section>
  );
}
