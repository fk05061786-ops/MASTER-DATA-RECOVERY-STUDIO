import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { formatBytes } from "../types";
import { useDevices } from "../hooks/useDevices";
import { useOperation } from "../hooks/useOperation";

interface ImageResult {
  totalBytes: number;
  goodBytes: number;
  badBytes: number;
  badRanges: { offset: number; length: number }[];
  resumedFrom: number;
  verdict: string;
  outputName: string;
  mapName: string;
}

type Source = "device" | "image";

export function Image() {
  const { devices, isTauri } = useDevices();
  const { progress, begin, end, cancel } = useOperation(isTauri);
  const [source, setSource] = useState<Source>("device");
  const [deviceId, setDeviceId] = useState("");
  const [imagePath, setImagePath] = useState("");
  const [outputPath, setOutputPath] = useState("");
  const [mapPath, setMapPath] = useState("");
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<ImageResult | null>(null);

  async function runImage() {
    const operationId = begin();
    setRunning(true);
    setError(null);
    setResult(null);
    try {
      const base =
        source === "device"
          ? { deviceId: deviceId || null, imagePath: null }
          : { imagePath: imagePath || null, deviceId: null };
      const res = await invoke<ImageResult>("create_image", {
        request: {
          ...base,
          outputPath: outputPath.trim(),
          mapPath: mapPath.trim() || null,
          operationId,
        },
      });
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
        <h1>Image</h1>
        <p className="empty-state">Not connected to engine yet (run in Tauri to image)</p>
      </section>
    );
  }

  const sourceReady = source === "device" ? !!deviceId : !!imagePath.trim();

  return (
    <section>
      <h1>Image</h1>
      <p>
        Read-only raw image: the source is opened read-only; output is a new file (or an
        existing image+map pair to resume). Unreadable sectors are zero-filled and recorded in
        the map.
      </p>
      <label>
        <input
          type="radio"
          name="imgsource"
          checked={source === "device"}
          onChange={() => setSource("device")}
        />{" "}
        Device
      </label>{" "}
      <label>
        <input
          type="radio"
          name="imgsource"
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
            placeholder="Path to source image (.img)"
            size={48}
          />
        </p>
      )}
      <p>
        <input
          type="text"
          value={outputPath}
          onChange={(e) => setOutputPath(e.target.value)}
          placeholder="Output image path (new file, not on the source)"
          size={48}
        />
      </p>
      <p>
        <input
          type="text"
          value={mapPath}
          onChange={(e) => setMapPath(e.target.value)}
          placeholder="Map path (blank = output + .map)"
          size={48}
        />
      </p>
      <button
        type="button"
        onClick={runImage}
        disabled={running || !sourceReady || !outputPath.trim()}
      >
        {running ? "Imaging…" : "Start imaging"}
      </button>{" "}
      {running && (
        <button type="button" onClick={() => void cancel()}>
          Cancel
        </button>
      )}
      {running && progress && (
        <p>
          {progress.stage}: {formatBytes(progress.done)}
          {progress.total > 0 ? ` / ${formatBytes(progress.total)}` : ""}
          {progress.badBytes > 0 ? ` — bad bytes: ${formatBytes(progress.badBytes)}` : ""}
        </p>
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
          <p className="sample-note">
            Bad sectors are zero-filled in the image — those bytes are NOT recovered data.
          </p>
        </>
      )}
    </section>
  );
}
