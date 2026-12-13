import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { formatBytes } from "../types";
import { useDevices } from "../hooks/useDevices";

interface ScanEntry {
  path: string;
  sizeBytes: number;
  firstCluster: number;
  deleted: boolean;
  confidence: string;
}

interface ScanResult {
  filesystem: string;
  entries: ScanEntry[];
}

type Source = "device" | "image";

export function Scan() {
  const { devices, isTauri } = useDevices();
  const [source, setSource] = useState<Source>("device");
  const [deviceId, setDeviceId] = useState("");
  const [imagePath, setImagePath] = useState("");
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<ScanResult | null>(null);

  async function runScan() {
    setRunning(true);
    setError(null);
    setResult(null);
    try {
      const request =
        source === "device"
          ? { deviceId: deviceId || null, imagePath: null }
          : { imagePath: imagePath || null, deviceId: null };
      const res = await invoke<ScanResult>("scan", { request });
      setResult(res);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setRunning(false);
    }
  }

  if (!isTauri) {
    return (
      <section>
        <h1>Scan</h1>
        <p className="empty-state">Not connected to engine yet (run in Tauri to scan)</p>
      </section>
    );
  }

  return (
    <section>
      <h1>Scan</h1>
      <p>Read-only scan: the source is opened read-only and nothing is written.</p>
      <label>
        <input
          type="radio"
          name="source"
          checked={source === "device"}
          onChange={() => setSource("device")}
        />{" "}
        Device
      </label>{" "}
      <label>
        <input
          type="radio"
          name="source"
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
        onClick={runScan}
        disabled={running || (source === "device" ? !deviceId : !imagePath.trim())}
      >
        {running ? "Scanning…" : "Start scan"}
      </button>
      {error && <p className="error">Error: {error}</p>}
      {result && (
        <>
          <p>
            Filesystem: {result.filesystem} — {result.entries.length} entries
          </p>
          {result.entries.length === 0 ? (
            <p className="empty-state">No entries found</p>
          ) : (
            <table className="device-table">
              <thead>
                <tr>
                  <th>Path</th>
                  <th>Size</th>
                  <th>Cluster</th>
                  <th>State</th>
                  <th>Confidence</th>
                </tr>
              </thead>
              <tbody>
                {result.entries.map((e, i) => (
                  <tr key={`${e.firstCluster}-${i}`}>
                    <td>{e.path}</td>
                    <td>{formatBytes(e.sizeBytes)}</td>
                    <td>{e.firstCluster}</td>
                    <td>{e.deleted ? "Deleted" : "Live"}</td>
                    <td>{e.confidence}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <p className="sample-note">
            Deleted and carved entries are unverified guesses — never treat them as verified
            recovered data.
          </p>
        </>
      )}
    </section>
  );
}
