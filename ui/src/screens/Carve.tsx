import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { SourcePicker, sourceReady, type SourceControls } from "../components/SourcePicker";
import { errorText, useDevices } from "../hooks/useDevices";
import { useOperation } from "../hooks/useOperation";
import { carveExtension, joinPath } from "../lib/paths";
import { loadPrefs } from "../lib/prefs";
import {
  formatBytes,
  selectionFields,
  type CarveHitInfo,
  type CarveResultInfo,
  type ExtractCarveResultInfo,
} from "../types";

interface CarveProps {
  sourceProps: SourceControls;
}

const KINDS = ["png", "jpeg", "pdf"] as const;
type CarveKindFilter = (typeof KINDS)[number];

export function Carve({ sourceProps }: CarveProps) {
  const { devices, isTauri } = useDevices();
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

  return (
    <section>
      <h1>Carve</h1>
      <p>
        Read-only deep scan for PNG/JPEG/PDF signatures across the whole source. Nothing is
        written by this listing step.
      </p>
      <SourcePicker idPrefix="carve" {...sourceProps} devices={devices} />
      <p>
        {KINDS.map((k) => (
          <label key={k}>
            <input
              type="checkbox"
              checked={kindFilter[k]}
              onChange={(e) => setKindFilter((f) => ({ ...f, [k]: e.target.checked }))}
            />{" "}
            {k.toUpperCase()}{" "}
          </label>
        ))}
        <span className="warn-note">
          Display filter only — the backend scans for all three signatures.
        </span>
      </p>
      <button type="button" onClick={() => void runCarve()} disabled={running || extracting || !ready}>
        {running ? "Carving…" : "Start deep scan"}
      </button>{" "}
      {(running || extracting) && (
        <button type="button" onClick={() => void cancel()}>
          Cancel
        </button>
      )}
      {(running || extracting) && progress && (
        <p>
          {progress.stage}: {progress.done} hits so far
        </p>
      )}
      {error && <p className="error">Error: {error}</p>}
      {result && (
        <>
          <p>
            {visibleHits.length} of {result.hits.length} carved hits shown
          </p>
          {visibleHits.length === 0 ? (
            <p className="empty-state">No signature hits found (check the filters above)</p>
          ) : (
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
                    onClick={() => selectHit(h)}
                    style={
                      selectedHit?.offset === h.offset ? { outline: "2px solid #2563eb" } : undefined
                    }
                  >
                    <td>{h.offset}</td>
                    <td>{formatBytes(h.size)}</td>
                    <td>{h.kind}</td>
                    <td>Carved — UNVERIFIED</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <p className="warn-note">
            Carved hits are signature-based and UNVERIFIED — false positives and fragments are
            possible.
          </p>
          <h2>Extract selected hit</h2>
          <p>
            Selected:{" "}
            {selectedHit
              ? `${selectedHit.kind} at offset ${selectedHit.offset}`
              : "(click a row above)"}
            . Output must be a new file, not on the source.
          </p>
          <p>
            <input
              type="text"
              value={destFolder}
              onChange={(e) => changeDestFolder(e.target.value)}
              placeholder="Destination folder"
              size={52}
            />
          </p>
          <p>
            <input
              type="text"
              value={extractOutput}
              onChange={(e) => setExtractOutput(e.target.value)}
              placeholder="Output file path (new file)"
              size={52}
            />
          </p>
          <button
            type="button"
            onClick={() => void runExtract()}
            disabled={extracting || running || !selectedHit || !extractOutput.trim()}
          >
            {extracting ? "Extracting…" : "Extract hit"}
          </button>
          {extractError && <p className="error">Error: {extractError}</p>}
          {extractResult && (
            <p>
              Wrote {formatBytes(extractResult.bytesWritten)} ({extractResult.kind} at offset{" "}
              {extractResult.offset}) to {extractResult.outputName} — UNVERIFIED signature hit
            </p>
          )}
        </>
      )}
    </section>
  );
}
