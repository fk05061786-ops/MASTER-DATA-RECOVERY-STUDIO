import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { formatBytes } from "../types";
import { useDevices } from "../hooks/useDevices";
import { useOperation } from "../hooks/useOperation";

interface CarveHit {
  offset: number;
  size: number;
  kind: string;
}

interface CarveResult {
  hits: CarveHit[];
}

interface ExtractResult {
  offset: number;
  size: number;
  kind: string;
  bytesWritten: number;
  outputName: string;
}

type Source = "device" | "image";

export function Carve() {
  const { devices, isTauri } = useDevices();
  const { progress, begin, end, cancel } = useOperation(isTauri);
  const [source, setSource] = useState<Source>("device");
  const [deviceId, setDeviceId] = useState("");
  const [imagePath, setImagePath] = useState("");
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<CarveResult | null>(null);
  const [selectedOffset, setSelectedOffset] = useState<number | null>(null);
  const [extractOutput, setExtractOutput] = useState("");
  const [extracting, setExtracting] = useState(false);
  const [extractError, setExtractError] = useState<string | null>(null);
  const [extractResult, setExtractResult] = useState<ExtractResult | null>(null);

  async function runCarve() {
    const operationId = begin();
    setRunning(true);
    setError(null);
    setResult(null);
    setSelectedOffset(null);
    setExtractError(null);
    setExtractResult(null);
    try {
      const request =
        source === "device"
          ? { deviceId: deviceId || null, imagePath: null, operationId }
          : { imagePath: imagePath || null, deviceId: null, operationId };
      const res = await invoke<CarveResult>("carve", { request });
      setResult(res);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      end(operationId);
      setRunning(false);
    }
  }

  async function runExtract() {
    if (selectedOffset === null) return;
    const operationId = begin();
    setExtracting(true);
    setExtractError(null);
    setExtractResult(null);
    try {
      const base =
        source === "device"
          ? { deviceId: deviceId || null, imagePath: null }
          : { imagePath: imagePath || null, deviceId: null };
      const res = await invoke<ExtractResult>("extract_carve", {
        request: {
          ...base,
          offset: selectedOffset,
          outputPath: extractOutput.trim(),
          operationId,
        },
      });
      setExtractResult(res);
    } catch (e) {
      setExtractError(e instanceof Error ? e.message : String(e));
    } finally {
      end(operationId);
      setExtracting(false);
    }
  }

  if (!isTauri) {
    return (
      <section>
        <h1>Carve</h1>
        <p className="empty-state">Not connected to engine yet (run in Tauri to carve)</p>
      </section>
    );
  }

  const sourceReady = source === "device" ? !!deviceId : !!imagePath.trim();

  return (
    <section>
      <h1>Carve</h1>
      <p>
        Read-only deep scan for PNG/JPEG/PDF signatures across the whole source. Nothing is
        written by this listing step.
      </p>
      <label>
        <input
          type="radio"
          name="carvesource"
          checked={source === "device"}
          onChange={() => setSource("device")}
        />{" "}
        Device
      </label>{" "}
      <label>
        <input
          type="radio"
          name="carvesource"
          checked={source === "image"}
          onChange={() => setSource("image")}
        />{" "}
        Image file
      </label>
      {source === "device" ? (
        <p>
          <select value={deviceId} onChange={(e) => setDeviceId(e.target.value)}>
            <option value="">Select a device…</option>
            {devices.map((d) => (
              <option key={d.id} value={d.id}>
                {d.name} ({d.id})
              </option>
            ))}
          </select>
        </p>
      ) : (
        <p>
          <input
            type="text"
            value={imagePath}
            onChange={(e) => setImagePath(e.target.value)}
            placeholder="Path to disk image (.img)"
            size={48}
          />
        </p>
      )}
      <button
        type="button"
        onClick={runCarve}
        disabled={running || extracting || !sourceReady}
      >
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
          <p>{result.hits.length} carved hits</p>
          {result.hits.length === 0 ? (
            <p className="empty-state">No signature hits found</p>
          ) : (
            <table className="device-table">
              <thead>
                <tr>
                  <th>Offset</th>
                  <th>Size</th>
                  <th>Kind</th>
                </tr>
              </thead>
              <tbody>
                {result.hits.map((h) => (
                  <tr
                    key={h.offset}
                    onClick={() => setSelectedOffset(h.offset)}
                    style={
                      h.offset === selectedOffset ? { outline: "2px solid #2563eb" } : undefined
                    }
                  >
                    <td>{h.offset}</td>
                    <td>{formatBytes(h.size)}</td>
                    <td>{h.kind}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <p className="sample-note">
            Carved hits are signature-based and UNVERIFIED — false positives and fragments are
            possible.
          </p>
          <h2>Extract selected hit</h2>
          <p>
            Selected offset: {selectedOffset ?? "(click a row above)"}. Output must be a new
            file, not on the source.
          </p>
          <p>
            <input
              type="text"
              value={extractOutput}
              onChange={(e) => setExtractOutput(e.target.value)}
              placeholder="Destination file path (new file)"
              size={48}
            />
          </p>
          <button
            type="button"
            onClick={runExtract}
            disabled={extracting || running || selectedOffset === null || !extractOutput.trim()}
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
