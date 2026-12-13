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

  async function runCarve() {
    const operationId = begin();
    setRunning(true);
    setError(null);
    setResult(null);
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
      <button type="button" onClick={runCarve} disabled={running || !sourceReady}>
        {running ? "Carving…" : "Start deep scan"}
      </button>{" "}
      {running && (
        <button type="button" onClick={() => void cancel()}>
          Cancel
        </button>
      )}
      {running && progress && (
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
                  <tr key={h.offset}>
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
            possible. Extraction is a separate step.
          </p>
        </>
      )}
    </section>
  );
}
