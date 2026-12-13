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

interface RecoverResult {
  filesystem: string;
  confidence: string;
  bytesWritten: number;
  outputName: string;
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
  const [selectedPath, setSelectedPath] = useState<string | null>(null);
  const [outputPath, setOutputPath] = useState("");
  const [recovering, setRecovering] = useState(false);
  const [recoverError, setRecoverError] = useState<string | null>(null);
  const [recoverResult, setRecoverResult] = useState<RecoverResult | null>(null);

  async function runScan() {
    setRunning(true);
    setError(null);
    setResult(null);
    setSelectedPath(null);
    setRecoverError(null);
    setRecoverResult(null);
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

  async function runRecover() {
    if (!selectedPath) return;
    setRecovering(true);
    setRecoverError(null);
    setRecoverResult(null);
    try {
      const base =
        source === "device"
          ? { deviceId: deviceId || null, imagePath: null }
          : { imagePath: imagePath || null, deviceId: null };
      const res = await invoke<RecoverResult>("recover", {
        request: { ...base, entryPath: selectedPath, outputPath: outputPath.trim() },
      });
      setRecoverResult(res);
    } catch (e) {
      setRecoverError(e instanceof Error ? e.message : String(e));
    } finally {
      setRecovering(false);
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
                  <tr
                    key={`${e.firstCluster}-${i}`}
                    onClick={() => setSelectedPath(e.path)}
                    style={
                      e.path === selectedPath ? { outline: "2px solid #2563eb" } : undefined
                    }
                  >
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
          <h2>Recover selected entry</h2>
          <p>
            Selected: {selectedPath ?? "(click a row above)"}. The output file must not exist
            yet and must not be on the source image/device.
          </p>
          <p>
            <input
              type="text"
              value={outputPath}
              onChange={(e) => setOutputPath(e.target.value)}
              placeholder="Destination file path (new file)"
              size={48}
            />
          </p>
          <button
            type="button"
            onClick={runRecover}
            disabled={recovering || !selectedPath || !outputPath.trim()}
          >
            {recovering ? "Recovering…" : "Recover to destination"}
          </button>
          {recoverError && <p className="error">Error: {recoverError}</p>}
          {recoverResult && (
            <p>
              Wrote {formatBytes(recoverResult.bytesWritten)} to {recoverResult.outputName} (
              {recoverResult.filesystem}, {recoverResult.confidence}
              {recoverResult.confidence === "Live" ? "" : " — UNVERIFIED"})
            </p>
          )}
        </>
      )}
    </section>
  );
}
